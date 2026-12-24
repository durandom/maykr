//! How the adapter runs `git`: which program, in which environment, and for
//! how long.
//!
//! Nothing of the environment the daemon was started in reaches `git`: no
//! user or system configuration, no hook of the host, no credential helper,
//! no prompt, no `GIT_DIR` of a hook the daemon might run under. What a
//! `git` of the adapter sees is made here, plus what whoever builds the
//! adapter adds by name.

use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// How long one `git` may take unless told otherwise.
pub const DEFAULT_PATIENCE: Duration = Duration::from_secs(120);

/// The `git` an adapter runs, and what it sees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Git {
    program: PathBuf,
    home: PathBuf,
    extra: Vec<(OsString, OsString)>,
    patience: Duration,
}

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
        }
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

    /// A `git` command in a directory, in the adapter's environment and
    /// with no hook of the repository it acts on.
    pub fn command(&self, cwd: &Path) -> Command {
        let mut command = Command::new(&self.program);
        command.env_clear().envs(self.environment());
        command.current_dir(cwd);
        // No hook runs for anything the adapter does, whoever put it there.
        command.args(["-c", "core.hooksPath=/dev/null"]);
        command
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
        let mut command = self.command(cwd);
        command.args(args).envs(env.iter().copied());
        run_bounded(&mut command, self.patience, "git")
    }
}

/// Runs a command to its end with nobody at its input, or kills it when
/// it takes longer than `patience`. `what` names the program in a reason.
/// An exit code that says "no" is an answer, not a failure.
pub fn run_bounded(command: &mut Command, patience: Duration, what: &str) -> Result<Ran, Failure> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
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
                let _ = child.kill();
                let _ = child.wait();
                let seconds = patience.as_secs_f32();
                return Err(Failure::new(format!(
                    "{what} did not come back within {seconds} seconds"
                )));
            }
            Ok(None) => thread::sleep(Duration::from_millis(2)),
            Err(error) => {
                let _ = child.kill();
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

fn read_all(mut from: impl Read + Send + 'static) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = from.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    })
}
