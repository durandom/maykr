//! "Run this command on that Arena" for the one Arena that is this host:
//! the command is a process of the daemon's own user.

use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use maykr_bounded::{Failure, Limit};
use maykr_core::{ArenaExec, ArenaName, Call, ExecError, Ran};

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

impl ArenaExec for LocalExec {
    fn run(&self, arena: &ArenaName, call: &Call) -> Result<Ran, ExecError> {
        let unreachable = |reason: String| ExecError::Unreachable {
            arena: arena.clone(),
            reason,
        };
        let broke_off = |reason: String| ExecError::BrokeOff {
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
            .envs(&call.env);
        let input = call.stdin.clone().unwrap_or_default().into_bytes();
        let ran = maykr_bounded::run(&mut command, Some(input), Limit::InJob(self.patience));
        let program = &call.program;
        match ran {
            Ok(ran) => Ok(Ran {
                code: ran.code,
                stdout: ran.stdout,
                stderr: ran.stderr,
            }),
            // As a shell on the Arena would say it: the Arena was reached,
            // and the program is not one that can be run there.
            Err(Failure::NotRun(error)) => {
                let code = match error.kind() {
                    std::io::ErrorKind::NotFound => 127,
                    std::io::ErrorKind::PermissionDenied => 126,
                    _ => return Err(unreachable(format!("{program} cannot be run: {error}"))),
                };
                Ok(Ran {
                    code: Some(code),
                    stdout: String::new(),
                    stderr: format!("{program} cannot be run: {error}"),
                })
            }
            Err(Failure::GaveUp(after)) if after.is_zero() => Err(unreachable(format!(
                "the time of this job is over, and {program} was not begun"
            ))),
            Err(Failure::GaveUp(after)) => Err(broke_off(format!(
                "{program} gave no answer within {after:?}"
            ))),
            Err(Failure::Lost(error)) => Err(broke_off(format!(
                "{program} could not be waited for: {error}"
            ))),
        }
    }
}
