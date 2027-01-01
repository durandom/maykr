//! The one way a test puts a program in place that is started afterwards.

use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

/// Puts a program with this text there, which everybody may run. What was
/// there before is written over.
///
/// Linux does not start a file that anybody has open for writing ("Text file
/// busy"). A test that writes its program itself closes it again, but the
/// tests of one test program are threads of one process: one that starts a
/// program meanwhile forks, and its child holds every open file of the process
/// until its own exec. So this process never opens the program for writing:
/// the text goes into another file, and a process of its own, which no test
/// can fork, makes the program of it and has ended when this returns.
#[track_caller]
pub fn put_program(path: impl AsRef<Path>, text: impl AsRef<[u8]>) {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let nth = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = format!("maykr-program-{}-{nth}", std::process::id());
    let draft = std::env::temp_dir().join(name);
    std::fs::write(&draft, text).expect("the text of the program");
    copy_program(&draft, path);
    std::fs::remove_file(&draft).expect("the text of the program goes");
}

/// The same with a program that is there already, under another name.
#[track_caller]
pub fn copy_program(from: impl AsRef<Path>, to: impl AsRef<Path>) {
    let to = to.as_ref();
    let written = Command::new("/bin/sh")
        .args(["-c", "cp -- \"$1\" \"$2\" && chmod 0755 \"$2\"", "sh"])
        .arg(from.as_ref())
        .arg(to)
        .status()
        .expect("a shell");
    assert!(written.success(), "no program at {}", to.display());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    struct Dir(PathBuf);

    impl Dir {
        fn new(what: &str) -> Self {
            let name = format!("maykr-put-{what}-{}", std::process::id());
            let dir = Self(std::env::temp_dir().join(name));
            fs::create_dir_all(&dir.0).unwrap();
            dir
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn says(program: &Path) -> String {
        let out = Command::new(program).output();
        let out = out.unwrap_or_else(|error| panic!("{}: {error}", program.display()));
        String::from_utf8(out.stdout).unwrap()
    }

    #[test]
    fn a_program_is_there_to_be_run_and_written_over() {
        let dir = Dir::new("there");
        let (program, copy) = (dir.0.join("it's a \"program\""), dir.0.join("-copy"));
        put_program(&program, "#!/bin/sh\necho one\n");
        copy_program(&program, &copy);
        assert_eq!(
            (says(&program), says(&copy)),
            ("one\n".into(), "one\n".into())
        );
        put_program(&program, "#!/bin/sh\necho 2\n");
        assert_eq!(says(&program), "2\n");
        let mode = fs::metadata(&program).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
    }

    /// On Linux this is red with a program this process writes itself.
    #[test]
    #[ignore = "full check: starts hundreds of processes"]
    fn a_program_is_never_busy_while_other_threads_start_theirs() {
        let dir = Dir::new("busy");
        std::thread::scope(|scope| {
            for thread in 0..8 {
                let dir = &dir.0;
                scope.spawn(move || {
                    for nth in 0..40 {
                        let program = dir.join(format!("{thread}-{nth}"));
                        put_program(&program, format!("#!/bin/sh\necho {nth}\n"));
                        assert_eq!(says(&program), format!("{nth}\n"));
                    }
                });
            }
        });
    }
}
