//! The ArenaExec facade: "run this command on that Arena".
//!
//! A tool of an Arena lives in the home of the Arena's user, not on the
//! daemon's host. Whatever installs or checks it there does every step as
//! a command that is run through this facade, so the same steps work on
//! the daemon's own host and on another one.

use std::collections::BTreeMap;

use thiserror::Error;

use crate::ArenaName;

/// The shell every Arena has.
const SHELL: &str = "/bin/sh";

/// One command: a program and its arguments, started as they are.
/// What it shows of itself is without the text for its standard input: a
/// secret goes in there, and nowhere else.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Call {
    pub program: String,
    pub args: Vec<String>,
    /// Variables for the program, beside the few an Arena gives every
    /// command.
    pub env: BTreeMap<String, String>,
    /// What the program reads on its standard input. `None`: nothing.
    pub stdin: Option<String>,
}

impl std::fmt::Debug for Call {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let stdin = self.stdin.as_ref();
        f.debug_struct("Call")
            .field("program", &self.program)
            .field("args", &self.args)
            .field("env", &self.env)
            .field("stdin", &stdin.map(|text| format!("{} bytes", text.len())))
            .finish()
    }
}

impl Call {
    pub fn new<S: AsRef<str>>(program: &str, args: &[S]) -> Self {
        Self {
            program: program.to_owned(),
            args: args.iter().map(|arg| arg.as_ref().to_owned()).collect(),
            ..Self::default()
        }
    }

    /// A script for the shell with its arguments (`$1`, `$2`, ...). The
    /// text of the script is fixed; what varies goes in as an argument and
    /// is never part of the text, so nothing in it is read as shell.
    pub fn sh<S: AsRef<str>>(script: &str, args: &[S]) -> Self {
        let mut all = vec!["-c".to_owned(), script.to_owned(), "sh".to_owned()];
        all.extend(args.iter().map(|arg| arg.as_ref().to_owned()));
        Self {
            program: SHELL.to_owned(),
            args: all,
            ..Self::default()
        }
    }

    /// The same call with one more variable.
    #[must_use]
    pub fn env(mut self, name: &str, value: &str) -> Self {
        self.env.insert(name.to_owned(), value.to_owned());
        self
    }

    /// The same call with a text on its standard input.
    #[must_use]
    pub fn stdin(mut self, text: &str) -> Self {
        self.stdin = Some(text.to_owned());
        self
    }
}

/// What a command that ran left behind.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ran {
    /// Its exit code. `None`: a signal ended it.
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl Ran {
    /// Whether the command ended with exit code 0.
    pub fn ok(&self) -> bool {
        self.code == Some(0)
    }

    /// The first line the command wrote that says something: on its
    /// standard error, else on its standard output.
    pub fn said(&self) -> String {
        let line = |text: &str| {
            let line = text.lines().find(|line| !line.trim().is_empty());
            line.map(|line| line.trim().to_owned())
        };
        line(&self.stderr)
            .or_else(|| line(&self.stdout))
            .unwrap_or_else(|| "it said nothing".to_owned())
    }
}

/// Why a command gave no answer.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ExecError {
    /// The command never began: the Arena could not be reached, nothing
    /// could start it there, or no time was left for it. So nothing was
    /// done there.
    #[error("no command can be run on the arena {arena}: {reason}")]
    Unreachable { arena: ArenaName, reason: String },

    /// The command was handed over, and nobody knows what became of it: it
    /// was given up on, or the connection ended before it did. It may have
    /// done everything, a part or nothing.
    #[error("a command broke off on the arena {arena}: {reason}")]
    BrokeOff { arena: ArenaName, reason: String },
}

/// The ArenaExec facade.
///
/// A command that ran and failed is an answer (`Ran` with its exit code),
/// not an error. The facade holds no policy and keeps nothing.
pub trait ArenaExec {
    /// Runs one command on the Arena, as the Arena's user, and waits for
    /// it to end.
    fn run(&self, arena: &ArenaName, call: &Call) -> Result<Ran, ExecError>;
}

#[cfg(test)]
mod tests {
    use super::Call;

    #[test]
    fn a_call_shows_how_much_goes_in_and_not_what() {
        let call = Call::sh("cat > \"$1\"", &["/work/token"]).stdin("a-secret");
        let shown = format!("{call:?}");
        assert!(!shown.contains("a-secret"), "{shown}");
        assert!(shown.contains("/work/token") && shown.contains("8 bytes"));
    }
}
