//! The old tool makes the file for a caller who names where its store is.
//!
//! It runs with the rights of the caller, in the directory named, with the
//! command `HOW` names and nothing else. The file lies in a new directory
//! that only the caller may enter, and is gone before anything is done with
//! what it held.
//!
//! A person may interrupt this, and a process that is ended cleans up
//! nothing. So a watcher is started before the tool. It holds the
//! other end of a pipe, and when that closes, whatever closed it, it ends
//! the tool and takes the directory away. Should the watcher be ended with
//! the command, the next export takes away what they left.

use std::ffi::OsStr;
use std::fs;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use maykr_core::Backlog;

use crate::{HOW, read};

/// The tool, as the caller's `PATH` finds it.
const TOOL: &str = "bd";

/// What it is told, before the name of the file.
const EXPORT: [&str; 4] = ["--readonly", "export", "--include-infra", "-o"];

/// Whether a variable could have it open another store than the one in the
/// directory it runs in. Its own name a directory, a server, a database on
/// one and the way they are kept, and there are more with every version. So
/// it gets none of them but the ones that say who asks. In a worktree it has
/// git tell it where the main checkout is, and git listens to variables too.
fn leads_elsewhere(name: &OsStr) -> bool {
    const WHO: [&str; 8] = [
        "BEADS_DOLT_SERVER_USER",
        "BEADS_DOLT_PASSWORD",
        "BEADS_DOLT_CREDENTIAL_COMMAND",
        "BEADS_CREDENTIALS_FILE",
        "BEADS_PROXIED_SERVER_EXTERNAL_PASSWORD",
        "BEADS_HTTP_TOKEN",
        "BEADS_HTTP_TOKEN_COMMAND",
        "BD_DISABLE_METRICS",
    ];
    const GIT: [&str; 3] = ["GIT_DIR", "GIT_COMMON_DIR", "GIT_WORK_TREE"];
    let bytes = name.as_encoded_bytes();
    let its_own = bytes.starts_with(b"BEADS_") || bytes.starts_with(b"BD_");
    its_own && !WHO.iter().any(|who| name == *who) || GIT.iter().any(|git| name == *git)
}

/// How long an export may take. One of ten thousand beads takes seconds.
const PATIENCE: Duration = Duration::from_secs(600);

/// How much of what the tool says about an error is repeated.
const LINES: usize = 12;
const CHARACTERS: usize = 1500;

/// Reads a line with the number of the tool's group, waits for the pipe to
/// close, and cleans up. A second line says that the tool has ended: its
/// number may be somebody else's by then. The directory stays until the pipe
/// closes, also after that line: the caller reads the file then. The signal
/// is named with `-s`: one shell takes no `--` behind `-KILL`.
const WATCH: &str = r#"
dir=$1 group= ended=
read -r group && read -r ended
[ -z "$group" ] || [ -n "$ended" ] || kill -s KILL -- "-$group"
[ -z "$ended" ] || read -r closed
rm -rf -- "$dir"
"#;

/// Has the old tool export the store of `dir`, and reads the beads. `tool`
/// names the tool where it is not the one on the `PATH`.
pub fn export(dir: &Path, tool: Option<&Path>) -> Result<Backlog, String> {
    export_within(dir, tool, PATIENCE)
}

fn export_within(dir: &Path, tool: Option<&Path>, patience: Duration) -> Result<Backlog, String> {
    exported(dir, tool, patience).map_err(|error| {
        let place = dir.display();
        format!(
            "the old beads of {place} could not be exported: {error}. Nothing was sent. The file \
             can be made by hand, too. {HOW}"
        )
    })
}

fn exported(dir: &Path, tool: Option<&Path>, patience: Duration) -> Result<Backlog, String> {
    // From here on the tool runs somewhere else: a path from here has to be
    // one from everywhere. A bare name is looked for on the `PATH`.
    let tool = tool.unwrap_or(Path::new(TOOL));
    let program = match tool.components().count() {
        1 => tool.to_owned(),
        _ => std::path::absolute(tool).map_err(|error| error.to_string())?,
    };
    let place = fs::canonicalize(dir).map_err(|error| error.to_string())?;
    if !place.is_dir() {
        return Err("it is no directory".to_owned());
    }
    let mut private = Private::make(&place)?;
    let file = private.dir.join("old.jsonl");
    let said = private.run(&program, &place, &file, patience)?;
    let text = match fs::read_to_string(&file) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("its file cannot be read: {error}")),
    };
    drop(private);
    if text.trim().is_empty() {
        return Err(format!("the export is empty ({said})"));
    }
    read(&text)
}

/// A directory of the caller's alone, and the one who watches over it.
struct Private {
    dir: PathBuf,
    watcher: Child,
    /// Closed when this process is gone, whatever ended it.
    pipe: Option<ChildStdin>,
}

impl Private {
    /// Makes one where the system keeps its temporary files, unless that is
    /// in `place`: a checkout is no place for old beads.
    fn make(place: &Path) -> Result<Self, String> {
        let temp = std::env::temp_dir();
        let temp = fs::canonicalize(&temp).map_err(|e| format!("{}: {e}", temp.display()))?;
        if temp.starts_with(place) {
            return Err(format!(
                "the directory for temporary files, {}, lies in it: name another in TMPDIR",
                temp.display()
            ));
        }
        let dir = new_directory(&temp)?;
        clear_away(&temp, &dir);
        let watcher = Command::new("/bin/sh")
            .args(["-c", WATCH, "sh"])
            .arg(&dir)
            .current_dir("/")
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // An interrupt at the terminal is not for the watcher.
            .process_group(0)
            .spawn();
        let mut watcher = watcher.map_err(|error| {
            let _ = fs::remove_dir(&dir);
            format!("/bin/sh cannot be run: {error}")
        })?;
        let pipe = watcher.stdin.take();
        Ok(Self { dir, watcher, pipe })
    }

    fn tell(&mut self, line: &str) -> Result<(), String> {
        let pipe = self.pipe.as_mut().ok_or("nobody watches")?;
        writeln!(pipe, "{line}").map_err(|error| format!("nobody watches: {error}"))
    }

    /// Runs the tool to its end and gives what it said. An error has it, too.
    fn run(
        &mut self,
        program: &Path,
        place: &Path,
        file: &Path,
        patience: Duration,
    ) -> Result<String, String> {
        let name = program.display();
        let said = self.dir.join("said");
        let out = fs::File::create(&said).map_err(|error| error.to_string())?;
        let err = out.try_clone().map_err(|error| error.to_string())?;
        let mut command = Command::new(program);
        command.args(EXPORT).arg(file).current_dir(place);
        for (name, _) in std::env::vars_os().filter(|(name, _)| leads_elsewhere(name)) {
            command.env_remove(name);
        }
        let tool = command
            .stdin(Stdio::null())
            .stdout(out)
            .stderr(err)
            // What it starts is ended with it.
            .process_group(0)
            .spawn();
        let mut tool = tool.map_err(|error| format!("`{name}` cannot be run: {error}"))?;
        // Should nobody be told, the tool is ended below.
        let told = self.tell(&tool.id().to_string());
        let begun = Instant::now();
        let ended = loop {
            match tool.try_wait() {
                Ok(None) if told.is_ok() && begun.elapsed() < patience => {
                    thread::sleep(Duration::from_millis(5));
                }
                Ok(Some(status)) => break Some(status),
                Ok(None) | Err(_) => break None,
            }
        };
        let Some(status) = ended else {
            // The watcher ends all of it.
            drop(self.pipe.take());
            let _ = self.watcher.wait();
            let _ = tool.kill();
            let _ = tool.wait();
            told?;
            return Err(format!("`{name}` was not done after {patience:?}"));
        };
        self.tell("ended")?;
        let said = shortened(&fs::read(&said).unwrap_or_default());
        if status.success() {
            return Ok(said);
        }
        Err(format!("`{name}` failed ({status}): {said}"))
    }
}

impl Drop for Private {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
        drop(self.pipe.take());
        let _ = self.watcher.wait();
    }
}

/// What the name of such a directory begins with. The number of the process
/// that made it follows, and a number of its own.
const NAME: &str = "maykr-old-";

/// Takes away the directories of runs that have ended. Only what the owner
/// of `own` made goes, and nothing behind a link.
fn clear_away(temp: &Path, own: &Path) {
    let Ok(me) = fs::metadata(own).map(|own| own.uid()) else {
        return;
    };
    for entry in fs::read_dir(temp).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let words = name.to_str().and_then(|name| name.strip_prefix(NAME));
        let numbers = words.and_then(|words| words.split_once('-'));
        let Some((Ok(pid), Ok(_))) = numbers.map(|(p, n)| (p.parse::<u32>(), n.parse::<u32>()))
        else {
            continue;
        };
        // Of the entry itself: a link is not followed.
        let mine = entry.metadata().is_ok_and(|e| e.is_dir() && e.uid() == me);
        if mine && !runs(pid) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Whether a process of the caller's has this number. When nobody can say,
/// it has.
fn runs(pid: u32) -> bool {
    let mut asked = Command::new("/bin/kill");
    asked.args(["-0", &pid.to_string()]);
    asked.stdout(Stdio::null()).stderr(Stdio::null());
    asked.status().map_or(true, |status| status.success())
}

/// A new directory of a name nobody has, for the caller alone.
fn new_directory(temp: &Path) -> Result<PathBuf, String> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = temp.join(format!("{NAME}{}-{n}", std::process::id()));
        match fs::DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => return Ok(dir),
            // Whoever made it, it is not this one's.
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(format!("{} cannot be made: {error}", dir.display())),
        }
    }
}

/// What a tool said, in one line.
fn shortened(said: &[u8]) -> String {
    let said = String::from_utf8_lossy(said);
    let lines = said.lines().map(str::trim).filter(|line| !line.is_empty());
    let line = lines.take(LINES).collect::<Vec<_>>().join(" / ");
    match line.char_indices().nth(CHARACTERS) {
        Some((end, _)) => format!("{}...", &line[..end]),
        None if line.is_empty() => "it said nothing".to_owned(),
        None => line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_that_does_not_end_is_ended_with_all_it_started() {
        let scratch = new_directory(&std::env::temp_dir()).expect("a directory");
        let scratch = fs::canonicalize(scratch).expect("its path");
        let (tool, pids) = (scratch.join("tool"), scratch.join("pids"));
        let place = scratch.join("shop");
        fs::create_dir(&place).unwrap();
        let script = format!(
            "#!/bin/sh\nsleep 600 &\necho $! $$ > '{0}.new'\nmv '{0}.new' '{0}'\nwait\n",
            pids.display()
        );
        fs::write(&tool, script).unwrap();
        let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        fs::set_permissions(&tool, mode).unwrap();

        // Long enough for the script to have written its numbers down.
        let patience = Duration::from_millis(1500);
        let error = export_within(&place, Some(&tool), patience).unwrap_err();

        assert!(error.contains("was not done after 1.5s"), "{error}");
        let pids = fs::read_to_string(&pids).expect("the numbers");
        for pid in pids.split_whitespace() {
            let asked = Command::new("/bin/kill").args(["-0", pid]).output();
            assert!(!asked.unwrap().status.success(), "{pid} lives on");
        }
        fs::remove_dir_all(&scratch).unwrap();
    }

    /// The shell of the system is not the same everywhere, and one of them
    /// takes no `--` behind the short form of a signal.
    #[test]
    fn the_watcher_ends_the_group_in_every_shell_of_the_system() {
        for shell in ["/bin/sh", "/bin/dash", "/bin/bash"] {
            if !Path::new(shell).exists() {
                continue;
            }
            let dir = new_directory(&std::env::temp_dir()).expect("a directory");
            let mut tool = Command::new("/bin/sleep")
                .arg("600")
                .process_group(0)
                .spawn()
                .expect("a tool");
            let mut watcher = Command::new(shell)
                .args(["-c", WATCH, "sh"])
                .arg(&dir)
                .stdin(Stdio::piped())
                .spawn()
                .expect("a watcher");
            let mut pipe = watcher.stdin.take().expect("its pipe");
            writeln!(pipe, "{}", tool.id()).unwrap();

            drop(pipe);

            assert!(watcher.wait().unwrap().success(), "{shell}");
            let begun = Instant::now();
            let ended = loop {
                match tool.try_wait().unwrap() {
                    Some(ended) => break Some(ended),
                    None if begun.elapsed() < Duration::from_secs(5) => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    None => break None,
                }
            };
            // A tool that lives on is ended here, so that nothing waits for it.
            let _ = tool.kill();
            let _ = tool.wait();
            let ended = ended.unwrap_or_else(|| panic!("{shell}: the tool lives on"));
            let signal = std::os::unix::process::ExitStatusExt::signal(&ended);
            assert_eq!(signal, Some(9), "{shell}");
            assert!(!dir.exists(), "{shell}");
        }
    }

    /// The caller still reads the file when the tool has ended.
    #[test]
    fn the_directory_stays_until_the_caller_is_done_with_it() {
        for shell in ["/bin/sh", "/bin/dash", "/bin/bash"] {
            if !Path::new(shell).exists() {
                continue;
            }
            let dir = new_directory(&std::env::temp_dir()).expect("a directory");
            let mut watcher = Command::new(shell)
                .args(["-c", WATCH, "sh"])
                .arg(&dir)
                .stdin(Stdio::piped())
                .spawn()
                .expect("a watcher");
            let mut pipe = watcher.stdin.take().expect("its pipe");
            // No group has this number: nothing is to be ended here.
            writeln!(pipe, "{}\nended", u32::MAX).unwrap();

            thread::sleep(Duration::from_millis(300));
            let stayed = dir.exists();
            drop(pipe);

            assert!(watcher.wait().unwrap().success(), "{shell}");
            assert!(stayed, "{shell}: taken away under the caller");
            assert!(!dir.exists(), "{shell}");
        }
    }

    #[test]
    fn only_a_variable_that_says_who_asks_reaches_the_tool() {
        for name in [
            "BEADS_DIR",
            "BEADS_DB",
            "BD_DB",
            "BD_BACKEND",
            "BEADS_CENTRAL_CONFIG",
            "BEADS_DOLT_DATA_DIR",
            "BEADS_DOLT_SERVER_DATABASE",
            "BEADS_DOLT_SERVER_HOST",
            "BEADS_DOLT_SERVER_MODE",
            "BEADS_DOLT_SERVER_PORT",
            "BEADS_DOLT_SHARED_SERVER",
            "GIT_DIR",
            "GIT_COMMON_DIR",
            "GIT_WORK_TREE",
        ] {
            assert!(leads_elsewhere(OsStr::new(name)), "{name}");
        }
        for name in [
            "BEADS_DOLT_PASSWORD",
            "BEADS_DOLT_SERVER_USER",
            "BD_DISABLE_METRICS",
            "HOME",
            "PATH",
            "GIT_SSH_COMMAND",
        ] {
            assert!(!leads_elsewhere(OsStr::new(name)), "{name}");
        }
    }

    #[test]
    fn what_a_tool_says_becomes_one_line_that_is_not_too_long() {
        assert_eq!(
            shortened(b"Error: no\n\n  Hint: yes\n"),
            "Error: no / Hint: yes"
        );
        assert_eq!(shortened(b" \n"), "it said nothing");
        let long = shortened("\u{fc}".repeat(5000).as_bytes());
        assert_eq!(long.chars().count(), CHARACTERS + 3);
        assert_eq!(
            shortened("a\n".repeat(50).as_bytes()).matches('a').count(),
            LINES
        );
    }

    #[test]
    fn the_command_is_the_one_a_person_is_told() {
        let line = format!("`{TOOL} {} <file>`", EXPORT.join(" "));
        assert!(HOW.contains(&line), "{line}");
    }
}
