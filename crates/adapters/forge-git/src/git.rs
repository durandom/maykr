//! How the adapter runs `git`: which program, in which environment, and for
//! how long.
//!
//! Nothing of the environment the daemon was started in reaches `git`: no
//! user or system configuration, no hook of the host, no credential helper,
//! no prompt, no `GIT_DIR` of a hook the daemon might run under. What a
//! `git` of the adapter sees is made here, plus what whoever builds the
//! adapter adds by name.
//!
//! A clone may lie on another Arena than the daemon's host (`Git::on`).
//! Then every `git`, and every look at a directory, is a command run there
//! through `vega_core::ArenaExec`, and every path is one of that Arena.

use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use vega_core::{ArenaExec, ArenaName, Call};

/// How long one `git` may take unless told otherwise.
pub const DEFAULT_PATIENCE: Duration = Duration::from_secs(120);

/// The `git` an adapter runs, and what it sees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Git {
    program: PathBuf,
    home: PathBuf,
    extra: Vec<(OsString, OsString)>,
    patience: Duration,
    /// The Arena it runs on, when that is not this host.
    there: Option<There>,
}

/// An Arena that is not this host.
#[derive(Clone)]
struct There {
    exec: Rc<dyn ArenaExec>,
    arena: ArenaName,
}

impl std::fmt::Debug for There {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "There({})", self.arena)
    }
}

impl PartialEq for There {
    fn eq(&self, other: &Self) -> bool {
        self.arena == other.arena && Rc::ptr_eq(&self.exec, &other.exec)
    }
}

impl Eq for There {}

/// `$1` is the directory, the rest the program and its arguments.
const IN_DIR: &str = r#"cd -- "$1" || exit 97
shift
exec "$@""#;

/// The exit code of `IN_DIR` for a directory that cannot be entered.
const NO_DIR: i32 = 97;

/// Makes a directory and prints it with its links followed.
const REAL_DIR: &str = r#"set -eu
umask 077
mkdir -p "$1"
cd -- "$1"
pwd -P"#;

/// What a `git` that ran to its end left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ran {
    /// The exit code; `None` when a signal ended it.
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl Ran {
    pub fn ok(&self) -> bool {
        self.code == Some(0)
    }

    /// What it printed, without the blanks around it.
    pub fn text(&self) -> &str {
        self.stdout.trim()
    }

    /// The first line of what it complained about, for a reason.
    pub fn complaint(&self) -> String {
        let lines = self.stderr.lines().chain(self.stdout.lines());
        let mut said = lines.map(str::trim).filter(|line| !line.is_empty());
        let line = said.next().unwrap_or("git failed and said nothing");
        let line = line.strip_prefix("fatal: ").unwrap_or(line);
        line.strip_prefix("error: ").unwrap_or(line).to_owned()
    }
}

/// Why a `git` did not run to an end the adapter can use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub reason: String,
}

impl Failure {
    pub(crate) fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.reason)
    }
}

impl Git {
    /// The `git` at an absolute path, with `home` as its home directory: a
    /// directory of the daemon's, not the home of an account, so that no
    /// configuration of a person is read.
    pub fn new(program: impl Into<PathBuf>, home: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            home: home.into(),
            extra: Vec::new(),
            patience: DEFAULT_PATIENCE,
            there: None,
        }
    }

    /// The same `git` on an Arena that is not this host. The program, the
    /// home and every directory are paths of that Arena. How long one
    /// command may take is then the limit of `exec`.
    #[must_use]
    pub fn on(mut self, exec: Rc<dyn ArenaExec>, arena: ArenaName) -> Self {
        self.there = Some(There { exec, arena });
        self
    }

    /// One more variable for every `git`: what the remote needs to be
    /// reached, such as the socket of an ssh agent. It is set after the
    /// fixed ones, so it can also replace one of them.
    pub fn env(mut self, name: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.extra.push((name.into(), value.into()));
        self
    }

    /// How long one `git` may take before it is killed.
    pub fn patience(mut self, patience: Duration) -> Self {
        self.patience = patience;
        self
    }

    pub fn program(&self) -> &Path {
        &self.program
    }

    /// The whole environment of a `git` of the adapter.
    pub fn environment(&self) -> Vec<(OsString, OsString)> {
        let mut path = OsString::new();
        if let Some(dir) = self.program.parent().filter(|dir| dir.is_absolute()) {
            path.push(dir);
            path.push(":");
        }
        path.push("/usr/bin:/bin");
        let fixed: [(&str, OsString); 10] = [
            ("PATH", path),
            ("HOME", self.home.clone().into()),
            ("XDG_CONFIG_HOME", self.home.join("xdg").into()),
            ("GIT_CONFIG_NOSYSTEM", "1".into()),
            ("GIT_CONFIG_SYSTEM", "/dev/null".into()),
            ("GIT_CONFIG_GLOBAL", "/dev/null".into()),
            ("GIT_TERMINAL_PROMPT", "0".into()),
            ("LC_ALL", "C".into()),
            // Who writes, for the reflog too. Without it git makes an
            // address from the full name of the host, and asks the
            // resolver for that: seconds for each command when it does
            // not answer. A merge commit names its own.
            ("GIT_COMMITTER_NAME", "vega".into()),
            ("GIT_COMMITTER_EMAIL", "vega@localhost".into()),
        ];
        let fixed = fixed.into_iter().map(|(name, value)| (name.into(), value));
        fixed.chain(self.extra.iter().cloned()).collect()
    }

    /// Runs `git` in a directory to its end, or kills it when it takes too
    /// long. An exit code that says "no" is an answer, not a failure.
    pub fn run<S: AsRef<OsStr>>(&self, cwd: &Path, args: &[S]) -> Result<Ran, Failure> {
        self.run_with(cwd, args, &[])
    }

    /// As `run`, with more variables for this one call.
    pub fn run_with<S: AsRef<OsStr>>(
        &self,
        cwd: &Path,
        args: &[S],
        env: &[(&str, &str)],
    ) -> Result<Ran, Failure> {
        // No hook runs for anything the adapter does, whoever put it there.
        let mut all: Vec<&OsStr> = vec!["-c".as_ref(), "core.hooksPath=/dev/null".as_ref()];
        all.extend(args.iter().map(AsRef::as_ref));
        let mut environment = self.environment();
        let more = env.iter().map(|(name, value)| (name.into(), value.into()));
        environment.extend(more);
        self.run_program(&self.program, cwd, &all, &environment, self.patience)
    }

    /// Runs another program where this `git` runs, in a directory and with
    /// this environment and no other. On another Arena `patience` is the
    /// limit of the way there.
    pub fn run_program(
        &self,
        program: &Path,
        cwd: &Path,
        args: &[&OsStr],
        env: &[(OsString, OsString)],
        patience: Duration,
    ) -> Result<Ran, Failure> {
        let what = program.file_name().unwrap_or(program.as_os_str());
        let what = what.to_string_lossy();
        let Some(there) = &self.there else {
            let mut command = Command::new(program);
            command.env_clear().envs(env.iter().cloned());
            command.current_dir(cwd).args(args);
            return run_bounded(&mut command, patience, &what);
        };
        let mut words = vec![text(cwd.as_os_str())?, text(program.as_os_str())?];
        for arg in args {
            words.push(text(arg)?);
        }
        let mut call = Call::sh(IN_DIR, &words);
        for (name, value) in env {
            call = call.env(text(name)?, text(value)?);
        }
        let ran = there.run(&call)?;
        if ran.code == Some(NO_DIR) {
            return Err(Failure::new(ran.complaint()));
        }
        Ok(ran)
    }

    /// Whether something is at a path, where this `git` runs.
    pub fn is_there(&self, path: &Path) -> Result<bool, Failure> {
        let Some(there) = &self.there else {
            return Ok(path.exists());
        };
        let ran = there.run(&Call::sh(r#"test -e "$1""#, &[text(path.as_os_str())?]))?;
        match ran.code {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err(Failure::new(ran.complaint())),
        }
    }

    /// Makes a directory, when it is not there, and gives its path without
    /// the links in it, as git names it.
    pub fn real_dir(&self, path: &Path) -> Result<PathBuf, Failure> {
        let failed = |why: &dyn std::fmt::Display| {
            Failure::new(format!("{} cannot be made: {why}", path.display()))
        };
        let Some(there) = &self.there else {
            std::fs::create_dir_all(path).map_err(|error| failed(&error))?;
            return path.canonicalize().map_err(|error| failed(&error));
        };
        let ran = there.run(&Call::sh(REAL_DIR, &[text(path.as_os_str())?]))?;
        match ran.stdout.strip_suffix('\n') {
            Some(real) if ran.ok() && real.starts_with('/') => Ok(real.into()),
            _ => Err(failed(&ran.complaint())),
        }
    }

    /// Makes an empty file.
    pub fn mark(&self, path: &Path) -> Result<(), Failure> {
        let failed = |why: &dyn std::fmt::Display| {
            Failure::new(format!("{} cannot be written: {why}", path.display()))
        };
        let Some(there) = &self.there else {
            return std::fs::write(path, "").map_err(|error| failed(&error));
        };
        let ran = there.run(&Call::sh(r#": > "$1""#, &[text(path.as_os_str())?]))?;
        if !ran.ok() {
            return Err(failed(&ran.complaint()));
        }
        Ok(())
    }

    /// Removes a file, or a directory with everything in it. What is not
    /// there is removed already.
    pub fn take_off(&self, path: &Path) -> Result<(), Failure> {
        let failed = |why: &dyn std::fmt::Display| {
            Failure::new(format!("{} cannot be removed: {why}", path.display()))
        };
        let Some(there) = &self.there else {
            let removed = std::fs::symlink_metadata(path).and_then(|found| {
                if found.is_dir() {
                    std::fs::remove_dir_all(path)
                } else {
                    std::fs::remove_file(path)
                }
            });
            return match removed {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(failed(&error)),
                _ => Ok(()),
            };
        };
        let ran = there.run(&Call::sh(r#"rm -rf -- "$1""#, &[text(path.as_os_str())?]))?;
        if !ran.ok() {
            return Err(failed(&ran.complaint()));
        }
        Ok(())
    }
}

/// A command for another Arena is text.
fn text(word: &OsStr) -> Result<&str, Failure> {
    let word = word.to_str();
    word.ok_or_else(|| {
        Failure::new(format!(
            "{word:?} is not text, and an arena takes only text"
        ))
    })
}

impl There {
    fn run(&self, call: &Call) -> Result<Ran, Failure> {
        let ran = self.exec.run(&self.arena, call);
        let ran = ran.map_err(|error| Failure::new(error.to_string()))?;
        Ok(Ran {
            code: ran.code,
            stdout: ran.stdout,
            stderr: ran.stderr,
        })
    }
}

/// Runs a command to its end with nobody at its input, or kills it, with
/// everything it started, when it takes longer than `patience`. `what` names the program in a reason.
/// An exit code that says "no" is an answer, not a failure.
pub fn run_bounded(command: &mut Command, patience: Duration, what: &str) -> Result<Ran, Failure> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // A group of its own, so that what it starts can be ended with it.
        .process_group(0);
    let program = command.get_program().to_owned();
    let mut child = command
        .spawn()
        .map_err(|error| Failure::new(format!("{program:?} cannot be run: {error}")))?;
    let stdout = child.stdout.take().map(read_all);
    let stderr = child.stderr.take().map(read_all);
    let deadline = Instant::now() + patience;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                give_up(&mut child);
                let seconds = patience.as_secs_f32();
                return Err(Failure::new(format!(
                    "{what} did not come back within {seconds} seconds"
                )));
            }
            Ok(None) => thread::sleep(Duration::from_millis(2)),
            Err(error) => {
                give_up(&mut child);
                return Err(Failure::new(format!(
                    "{what} cannot be waited for: {error}"
                )));
            }
        }
    };
    let read = |reader: Option<thread::JoinHandle<String>>| {
        reader
            .and_then(|reader| reader.join().ok())
            .unwrap_or_default()
    };
    Ok(Ran {
        code: status.code(),
        stdout: read(stdout),
        stderr: read(stderr),
    })
}

/// Kills a command that leads a process group, and the whole group: what
/// it started would run on otherwise, such as a hook of a Project in a
/// worktree the next try works in.
fn give_up(child: &mut Child) {
    let script = r#"kill -s KILL -- "-$1""#;
    let _ = Command::new("/bin/sh")
        .args(["-c", script, "sh", &child.id().to_string()])
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = child.kill();
    let _ = child.wait();
}

fn read_all(mut from: impl Read + Send + 'static) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = from.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    })
}
