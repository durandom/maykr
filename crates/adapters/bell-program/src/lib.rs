//! The Bell facade over a program the Slayer names.
//!
//! The program is run once for every ring. At its standard input it finds
//! the title, which is the first line, and then the text. When it ends with
//! exit code 0 it has taken the ring; with any other code it has not. One
//! that is not started, takes longer than its time or is killed gave no
//! answer. What it leaves behind counts as itself for as long as that holds
//! its output open.
//!
//! Its environment is built from nothing: `HOME`, because a tool keeps
//! below it what it was paired with, and the system's own directories as
//! `PATH`. It runs in `/`. So it finds the same whether the daemon rings or
//! a person tries it by hand, and nothing of the daemon's environment
//! reaches it.
//!
//! Its arguments are the Slayer's and may hold a secret. What it prints may
//! repeat them. So no error holds either, and a `ProgramBell` has no
//! `Debug` form.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use maykr_bounded::{Failure, Limit, Ran};
use maykr_core::{Bell, BellError, Ring};

/// Where the program finds others: the system's own directories, and
/// nothing a person or a package manager added.
const PATH: &str = "/usr/bin:/bin";

/// A bell that is a program. See the head of this file.
pub struct ProgramBell {
    program: PathBuf,
    args: Vec<String>,
    home: Option<OsString>,
    patience: Duration,
}

impl ProgramBell {
    /// Runs `program` with these arguments, as they are written, and gives
    /// it so much time for one ring.
    pub fn new(program: impl Into<PathBuf>, args: Vec<String>, patience: Duration) -> Self {
        Self {
            program: program.into(),
            args,
            home: None,
            patience,
        }
    }

    /// The same, with this directory as its `HOME`.
    #[must_use]
    pub fn at_home(mut self, home: impl Into<OsString>) -> Self {
        self.home = Some(home.into());
        self
    }
}

fn silent(reason: String) -> BellError {
    BellError::Unreachable { reason }
}

impl Bell for ProgramBell {
    /// The path of the program.
    fn channel(&self) -> String {
        self.program.display().to_string()
    }

    fn ring(&mut self, ring: &Ring) -> Result<(), BellError> {
        let mut command = Command::new(&self.program);
        command
            .args(&self.args)
            .current_dir("/")
            .env_clear()
            .env("PATH", PATH);
        if let Some(home) = &self.home {
            command.env("HOME", home);
        }
        let input = format!("{}\n{}", ring.title, ring.text).into_bytes();
        match maykr_bounded::run(&mut command, Some(input), Limit::Own(self.patience)) {
            Ok(Ran { code: Some(0), .. }) => Ok(()),
            Ok(Ran {
                code: Some(code), ..
            }) => Err(BellError::Refused {
                reason: format!("the program ended with exit code {code}"),
            }),
            Ok(Ran { code: None, .. }) => Err(silent("a signal ended the program".to_owned())),
            Err(Failure::NotRun(error)) => {
                Err(silent(format!("the program was not started: {error}")))
            }
            Err(Failure::GaveUp(limit)) => {
                Err(silent(format!("the program did not end within {limit:?}")))
            }
            Err(Failure::Lost(error)) => Err(silent(format!(
                "how the program ended is not known: {error}"
            ))),
        }
    }
}
