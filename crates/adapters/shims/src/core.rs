//! What every shim does, whatever tool it stands for: find the original
//! past every shim, hand the call over unchanged, and stop a call that
//! comes back to the shim it left.
//!
//! This is the shim core of vega 1.0 (`crates/vega-shim`), with its tests.
//! What it knew of the old multiplexer and of hints once per session is
//! not here; the variables are 2.0's own (`VEGA2_`), so a shim of 1.0 on
//! the same PATH is a tool like any other and neither stops the other.

use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::Read;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// How many shims a call may pass through, one inside the other.
const HOP_LIMIT: u8 = 8;

/// The variable that counts the shims a call passed through.
pub const HOPS_ENV: &str = "VEGA2_SHIM_HOPS";

/// The exit code of a call that came back to the shim it left: the tool
/// was found and could not be run.
pub const LOOP: u8 = 126;

/// The exit code of a shim that found no original.
pub const NOT_FOUND: u8 = 127;

/// The variable that says which process is the shim of a tool.
fn marker(tool: &str) -> String {
    format!(
        "VEGA2_{}_SHIM_ACTIVE",
        tool.to_ascii_uppercase().replace('-', "_")
    )
}

/// A shim that may go on: what it gives the processes it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entered {
    marker: String,
    hops: u8,
}

impl Entered {
    /// Marks a process the shim starts or becomes: the marker of the tool
    /// with the shim's process id, and one hop more.
    pub fn mark(&self, command: &mut Command) {
        command.env(&self.marker, std::process::id().to_string());
        command.env(HOPS_ENV, (self.hops + 1).to_string());
    }
}

/// Whether the shim of `tool` may go on, by what its environment says.
///
/// An exec keeps the process id, so a marker that names this process is a
/// call that came back to the shim it left: a loop. An ordinary subprocess
/// (git in a git hook) has another id and passes. The hop count bounds
/// chains that start new processes or drop the marker.
fn entered(tool: &str, active: Option<&OsStr>, hops: Option<&OsStr>) -> Result<Entered, String> {
    let hops = hops.map_or(0, |value| {
        let text = value.to_str();
        text.and_then(|text| text.parse().ok()).unwrap_or(HOP_LIMIT)
    });
    let pid = std::process::id().to_string();
    let reason = if hops >= HOP_LIMIT {
        "hop limit reached"
    } else if active.is_some_and(|value| value == pid.as_str()) {
        "re-entered the same shim"
    } else {
        return Ok(Entered {
            marker: marker(tool),
            hops,
        });
    };
    Err(format!(
        "{tool} shim: recursive invocation blocked ({reason}); invoke the original {tool} by absolute path or fix PATH"
    ))
}

/// Enters the shim of `tool`. A call that came back to the shim it left
/// is stopped with one line on stderr and exit code 126.
pub fn enter(tool: &str) -> Result<Entered, ExitCode> {
    let active = env::var_os(marker(tool));
    let hops = env::var_os(HOPS_ENV);
    entered(tool, active.as_deref(), hops.as_deref()).map_err(|message| {
        eprintln!("{message}");
        ExitCode::from(LOOP)
    })
}

/// The executable of this process, with every link followed.
pub fn this_executable() -> Option<PathBuf> {
    env::current_exe().ok().and_then(|p| p.canonicalize().ok())
}

/// Replaces this process with the original `tool`: the same arguments
/// (`argv[0]` too) and the same stdio, so stdout, the terminal, the
/// signals and the exit code are the original's. Returns only when that
/// fails: 127 when there is no original, 126 when it cannot be run.
pub fn exec_real(tool: &str, entered: &Entered) -> ExitCode {
    let mut args = env::args_os();
    let arg0 = args.next().unwrap_or_else(|| OsString::from(tool));
    let path = env::var_os("PATH");
    let Some(real) = resolve_real(tool, path.as_deref(), this_executable().as_deref()) else {
        eprintln!("{tool}: command not found ({SHIM_SIGNATURE} {tool} on PATH)");
        return ExitCode::from(NOT_FOUND);
    };
    let mut command = Command::new(&real);
    command.arg0(arg0).args(args);
    entered.mark(&mut command);
    let error = command.exec();
    eprintln!("{tool} shim: cannot run {}: {error}", real.display());
    ExitCode::from(LOOP)
}

/// The original: the first `tool` on `path` that is no shim. The shim's
/// own directory, links to the shim and other builds of it are skipped.
pub fn resolve_real(tool: &str, path: Option<&OsStr>, self_path: Option<&Path>) -> Option<PathBuf> {
    let dirs = path.into_iter().flat_map(env::split_paths);
    dirs.map(|dir| dir.join(tool))
        .find(|candidate| is_executable(candidate) && !is_shim(candidate, self_path))
        .and_then(|candidate| candidate.canonicalize().ok())
}

fn is_executable(path: &Path) -> bool {
    path.metadata()
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

fn is_self(candidate: &Path, self_path: Option<&Path>) -> bool {
    match (
        candidate.metadata(),
        self_path.and_then(|s| s.metadata().ok()),
    ) {
        (Ok(c), Some(s)) => c.dev() == s.dev() && c.ino() == s.ino(),
        _ => false,
    }
}

fn in_self_dir(candidate: &Path, self_path: Option<&Path>) -> bool {
    let dir = candidate.parent().and_then(|p| p.canonicalize().ok());
    let own = self_path
        .and_then(Path::parent)
        .and_then(|p| p.canonicalize().ok());
    dir.is_some() && dir == own
}

/// Words every build of the shim holds, in what it says when it finds no
/// original. A copy of the shim elsewhere, and a build of another day, is
/// known by them.
const SHIM_SIGNATURE: &str = "vega 2.0 shim: no original";

fn is_shim(candidate: &Path, self_path: Option<&Path>) -> bool {
    if in_self_dir(candidate, self_path) || is_self(candidate, self_path) {
        return true;
    }
    if !is_executable(candidate) {
        return false;
    }
    let Ok(mut file) = fs::File::open(candidate) else {
        return false;
    };
    // Only a compiled program is read through: ELF, Mach-O, and Mach-O for
    // more than one machine.
    let mut magic = [0; 4];
    if file.read_exact(&mut magic).is_err()
        || !matches!(
            u32::from_be_bytes(magic),
            0x7f45_4c46
                | 0xfeed_face
                | 0xcefa_edfe
                | 0xfeed_facf
                | 0xcffa_edfe
                | 0xcafe_babe
                | 0xbeba_feca
                | 0xcafe_babf
                | 0xbfba_feca
        )
    {
        return false;
    }

    let signature = SHIM_SIGNATURE.as_bytes();
    let finder = memchr::memmem::Finder::new(signature);
    let overlap = signature.len() - 1;
    let mut buf = vec![0; 64 * 1024];
    let mut carry = 0;
    while let Ok(n) = file.read(&mut buf[carry..]) {
        if n == 0 {
            break;
        }
        let end = carry + n;
        if finder.find(&buf[..end]).is_some() {
            return true;
        }
        carry = end.min(overlap);
        buf.copy_within(end - carry..end, 0);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A directory of this test, removed when the value is dropped.
    struct Dir(PathBuf);

    impl Dir {
        fn new(what: &str) -> Self {
            let name = format!("v2-shim-core-{what}-{}", std::process::id());
            let path = env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("a directory");
            Self(path.canonicalize().expect("a real path"))
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn tool(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "#!/bin/sh\n").unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn resolve_skips_self_and_missing() {
        let tmp = Dir::new("resolve");
        let bin = tmp.0.join("shims/faketool");
        tool(&bin);
        let elsewhere = tmp.0.join("tools/faketool");
        tool(&elsewhere);
        let path = |dirs: &[&str]| {
            let dirs = dirs.iter().map(|dir| tmp.0.join(dir));
            env::join_paths(dirs).unwrap()
        };

        // Nobody is the shim: the first on PATH is the original.
        let first = path(&["shims", "tools"]);
        assert_eq!(
            resolve_real("faketool", Some(&first), None),
            Some(bin.clone())
        );
        // The first is this shim: skipped, the next is the original.
        assert_eq!(
            resolve_real("faketool", Some(&first), Some(&bin)),
            Some(elsewhere.clone())
        );
        // No other on PATH, no PATH at all, no such tool.
        let alone = path(&["shims", "nothing-here"]);
        assert_eq!(resolve_real("faketool", Some(&alone), Some(&bin)), None);
        assert_eq!(resolve_real("faketool", None, Some(&bin)), None);
        assert_eq!(resolve_real("no-such-tool", Some(&first), None), None);
        // A hard link to the shim is the shim.
        let alias = tmp.0.join("links/faketool");
        fs::create_dir_all(alias.parent().unwrap()).unwrap();
        fs::hard_link(&bin, &alias).unwrap();
        assert!(is_self(&alias, Some(&bin)));
        let linked = path(&["links", "tools"]);
        assert_eq!(
            resolve_real("faketool", Some(&linked), Some(&bin)),
            Some(elsewhere)
        );
        // Even a different executable in the shim's directory is no target.
        let other = tmp.0.join("shims/othertool");
        tool(&other);
        assert_eq!(resolve_real("othertool", Some(&first), Some(&bin)), None);
        // A file nobody may run and a directory of the name are no tools.
        let dull = tmp.0.join("dull/faketool");
        tool(&dull);
        fs::set_permissions(&dull, fs::Permissions::from_mode(0o644)).unwrap();
        fs::create_dir_all(tmp.0.join("dir/faketool")).unwrap();
        let none = path(&["dull", "dir"]);
        assert_eq!(resolve_real("faketool", Some(&none), None), None);
    }

    #[test]
    fn a_program_with_the_words_of_a_shim_is_a_shim_wherever_it_lies() {
        let tmp = Dir::new("signature");
        let build = |name: &str, head: &[u8], words: &str| {
            let path = tmp.0.join(name).join("faketool");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let mut bytes = head.to_vec();
            // The words lie across the edge of what is read at once.
            bytes.resize(64 * 1024 - 7, 0);
            bytes.extend_from_slice(words.as_bytes());
            bytes.resize(200 * 1024, 0);
            fs::write(&path, bytes).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        let elf = [0x7f, b'E', b'L', b'F'];
        let other_build = build("a", &elf, SHIM_SIGNATURE);
        let program = build("b", &elf, "an ordinary program");
        let script = build("c", b"#!/bin/sh\n", SHIM_SIGNATURE);

        assert!(is_shim(&other_build, None));
        assert!(!is_shim(&program, None));
        // A script that only names the words is no build of the shim.
        assert!(!is_shim(&script, None));
    }

    #[test]
    fn a_call_that_comes_back_is_stopped_and_a_subprocess_is_not() {
        let me = std::process::id().to_string();
        let os = |text: &str| OsString::from(text);

        // A first call, and a subprocess of a shim: another process id.
        let first = entered("git", None, None).unwrap();
        assert_eq!(
            (first.marker.as_str(), first.hops),
            ("VEGA2_GIT_SHIM_ACTIVE", 0)
        );
        let child = entered("git", Some(&os("1")), Some(&os("3"))).unwrap();
        assert_eq!(child.hops, 3);
        // The marker names this process: the call came back.
        let back = entered("git", Some(&os(&me)), Some(&os("1"))).unwrap_err();
        assert!(back.contains("recursive invocation blocked"), "{back}");
        assert!(back.contains("re-entered the same shim"), "{back}");
        // Too many shims, one inside the other, and a count nobody can read.
        for hops in ["8", "200", "many"] {
            let deep = entered("work-store", None, Some(&os(hops))).unwrap_err();
            assert!(deep.contains("hop limit reached"), "{hops}: {deep}");
            assert!(deep.starts_with("work-store shim: "), "{deep}");
        }
        assert_eq!(marker("work-store"), "VEGA2_WORK_STORE_SHIM_ACTIVE");
    }

    #[test]
    fn what_a_shim_starts_is_marked_with_its_process_and_one_hop_more() {
        let entered = entered("git", None, Some(OsStr::new("2"))).unwrap();
        let mut command = Command::new("/usr/bin/true");

        entered.mark(&mut command);

        let set: Vec<(String, String)> = command
            .get_envs()
            .map(|(name, value)| {
                let value = value.expect("set, not removed");
                (
                    name.to_str().unwrap().to_owned(),
                    value.to_str().unwrap().to_owned(),
                )
            })
            .collect();
        let me = std::process::id().to_string();
        assert!(set.contains(&("VEGA2_GIT_SHIM_ACTIVE".to_owned(), me)));
        assert!(set.contains(&(HOPS_ENV.to_owned(), "3".to_owned())));
    }
}
