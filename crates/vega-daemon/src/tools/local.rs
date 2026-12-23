//! "Run this command on that Arena" for the one Arena that is this host:
//! the command is a process of the daemon's own user.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use vega_core::{ArenaExec, ArenaName, Call, ExecError, Ran};

/// Where the commands of the steps are found: the system's own
/// directories, and nothing a person or a package manager added.
const PATH: &str = "/usr/bin:/bin";

/// How long one command may take. A download of a tool is the longest.
const PATIENCE: Duration = Duration::from_secs(900);

/// Runs commands on this host, for the Arena this host is.
///
/// The environment of a command is built from nothing: the home it is
/// told, the system's `PATH`, and what the call itself names. Nothing of
/// the daemon's own environment reaches it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalExec {
    arena: ArenaName,
    home: PathBuf,
    patience: Duration,
}

impl LocalExec {
    /// Commands for `arena` run on this host, with `home` as their home
    /// directory. It is created when it is missing.
    pub fn new(arena: ArenaName, home: impl Into<PathBuf>) -> Self {
        Self {
            arena,
            home: home.into(),
            patience: PATIENCE,
        }
    }

    /// The same, with another limit for one command.
    #[must_use]
    pub fn with_patience(mut self, patience: Duration) -> Self {
        self.patience = patience;
        self
    }
}

fn read_all(mut from: impl Read + Send + 'static) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = from.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

impl ArenaExec for LocalExec {
    fn run(&self, arena: &ArenaName, call: &Call) -> Result<Ran, ExecError> {
        let unreachable = |reason: String| ExecError::Unreachable {
            arena: arena.clone(),
            reason,
        };
        if *arena != self.arena {
            return Err(unreachable(format!(
                "this host is the arena {}, and no other is reached from here",
                self.arena
            )));
        }
        if !self.home.is_absolute() {
            let home = self.home.display();
            return Err(unreachable(format!("the home {home} is not absolute")));
        }
        std::fs::create_dir_all(&self.home).map_err(|error| {
            unreachable(format!(
                "the home {} cannot be made: {error}",
                self.home.display()
            ))
        })?;

        let mut command = Command::new(&call.program);
        command
            .args(&call.args)
            .current_dir(&self.home)
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", PATH)
            .envs(&call.env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = match command.spawn() {
            Ok(child) => child,
            // As a shell on the Arena would say it: the Arena was reached,
            // and the program is not one that can be run there.
            Err(error) => {
                let code = match error.kind() {
                    std::io::ErrorKind::NotFound => 127,
                    std::io::ErrorKind::PermissionDenied => 126,
                    _ => {
                        let program = &call.program;
                        return Err(unreachable(format!("{program} cannot be run: {error}")));
                    }
                };
                return Ok(Ran {
                    code: Some(code),
                    stdout: String::new(),
                    stderr: format!("{} cannot be run: {error}", call.program),
                });
            }
        };

        // The text may be larger than a pipe takes at once, and the
        // program need not read it: write it from a thread of its own.
        let input = child.stdin.take().map(|mut pipe| {
            let text = call.stdin.clone().unwrap_or_default();
            thread::spawn(move || {
                let _ = pipe.write_all(text.as_bytes());
            })
        });
        let stdout = child.stdout.take().map(read_all);
        let stderr = child.stderr.take().map(read_all);

        let started = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if started.elapsed() < self.patience => {
                    thread::sleep(Duration::from_millis(2));
                }
                Ok(None) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(unreachable(format!(
                        "{} gave no answer within {:?}",
                        call.program, self.patience
                    )));
                }
                Err(error) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(unreachable(format!(
                        "{} could not be waited for: {error}",
                        call.program
                    )));
                }
            }
        };
        if let Some(input) = input {
            let _ = input.join();
        }
        let collect = |reader: Option<thread::JoinHandle<String>>| {
            reader
                .and_then(|reader| reader.join().ok())
                .unwrap_or_default()
        };
        Ok(Ran {
            code: status.code(),
            stdout: collect(stdout),
            stderr: collect(stderr),
        })
    }
}
