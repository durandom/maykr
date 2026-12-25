//! The Guard facade on `dcg`, a program that knows the commands which
//! destroy something and the many ways to write them.
//!
//! The tool is asked in its test mode: the command goes in as text on its
//! standard input, and one answer comes out. It runs nothing. It is not the
//! hook of a harness itself, for four reasons: a broken tool would block
//! `maykr` too, it would read the environment and the lists of whoever
//! started the Session, it would tell an agent how to get past it, and it
//! misreads some commands (`reading`).
//!
//! # What counts and what does not
//!
//! - The rules are the file `rules_file` writes, one for each Session. A
//!   file in the home, one of vega 1.0 among them, and one in a repository
//!   open nothing.
//! - The home of the user is given to the tool, and nothing else of the
//!   environment is. The tool looks whether a file of the home is there
//!   before it says that a command writes over it: with another home it
//!   would be wrong in both directions.
//!
//! # No answer is a no
//!
//! Only an answer in the one form this adapter knows, of the one version it
//! was tried with, about this very command, with the exit code that goes with
//! it, is an answer. A program that is not there, one that hangs, one that is
//! ended and one that says anything else gives `NoAnswer`.

mod apart;
mod checkout;
mod instead;
pub mod provision;
mod reading;
mod rules;
mod there;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use maykr_bounded::{Failure, Limit};
use maykr_core::Guard;
use maykr_core::guard::{NoAnswer, Question, Verdict};
use serde_json::Value;

use provision::VERSION;
use rules::LONGEST;
pub use rules::{RULES_FILE, SHIPPED, rules_file, shipped};
pub use there::{Run, TRIAL, judges, unknown};

/// How long the program may take. It gives up by itself before that.
const PATIENCE: Duration = Duration::from_secs(5);

/// The form of the tool's answer this adapter reads.
const SCHEMA: u64 = 1;

/// The exit code of the tool where it judged nothing, because its rules are
/// not there or are none.
const NO_RULES: i32 = 3;

/// The guard on this host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DcgGuard {
    tool: PathBuf,
    dir: PathBuf,
    home: Option<PathBuf>,
    patience: Duration,
}

impl DcgGuard {
    /// `tool` is the program. `dir` is the directory that holds the rules
    /// (`RULES_FILE`, as `rules_file` writes it) and nothing else: the tool
    /// takes it for the place of its configuration. Both are whole paths.
    /// `home` is the home of the user the commands run as. Without it the
    /// tool asks the system for the home of this user.
    pub fn new(tool: impl Into<PathBuf>, dir: impl Into<PathBuf>, home: Option<PathBuf>) -> Self {
        Self {
            tool: tool.into(),
            dir: dir.into(),
            home,
            patience: PATIENCE,
        }
    }

    /// The same, with another limit for one answer.
    #[must_use]
    pub fn within(mut self, patience: Duration) -> Self {
        self.patience = patience;
        self
    }
}

impl Guard for DcgGuard {
    fn ask(&self, question: &Question) -> Result<Verdict, NoAnswer> {
        if question.command.len() > LONGEST {
            return Err(no_answer(format!(
                "the command is longer than the {LONGEST} bytes it reads"
            )));
        }
        // A short path in a command is judged from where the command runs.
        // Where that is gone, it cannot run there either.
        let dir = if question.dir.is_absolute() && question.dir.is_dir() {
            &question.dir
        } else {
            Path::new("/")
        };
        let begun = Instant::now();
        let mut verdict = Verdict::Go;
        for text in reading::texts(&question.command, dir, self.home.as_deref()) {
            verdict = self.judge(&text, dir, begun)?;
            if verdict != Verdict::Go {
                break;
            }
        }
        Ok(verdict)
    }
}

impl DcgGuard {
    /// Asks the tool about one text, in what is left of the time since
    /// `begun`.
    fn judge(&self, text: &str, dir: &Path, begun: Instant) -> Result<Verdict, NoAnswer> {
        let rules = self.dir.join(RULES_FILE);
        if !self.tool.is_absolute() || !rules.is_absolute() {
            return Err(no_answer("it was called with a path that is not whole"));
        }
        let mut command = Command::new(&self.tool);
        command
            .args(["--robot", "test", "--dialect", "posix", "--config"])
            .arg(&rules)
            .arg("--stdin")
            .current_dir(dir)
            .env_clear()
            // The lists of the user and of this machine open nothing.
            .env("XDG_CONFIG_HOME", &self.dir)
            .env("DCG_ALLOWLIST_SYSTEM_PATH", "");
        if let Some(home) = &self.home {
            command.env("HOME", home);
        }
        // It takes one line end off what it reads.
        let input = format!("{text}\n").into_bytes();
        let left = self.patience.saturating_sub(begun.elapsed());
        let ran = maykr_bounded::run(&mut command, Some(input), Limit::Own(left));
        let ran = ran.map_err(|failure| {
            no_answer(match failure {
                Failure::NotRun(error) => format!("its program cannot be started: {error}"),
                Failure::GaveUp(_) => {
                    format!("its program did not end within {:.1?}", self.patience)
                }
                Failure::Lost(error) => format!("its program could not be waited for: {error}"),
            })
        })?;
        read(text, &rules, ran.code, &ran.stdout)
    }
}

fn no_answer(reason: impl Into<String>) -> NoAnswer {
    NoAnswer {
        reason: reason.into(),
    }
}

/// What the tool said about a command: the exit code it ended with, none
/// when a signal ended it, and what it printed. `rules` is the rules file it
/// was given.
fn read(command: &str, rules: &Path, code: Option<i32>, stdout: &str) -> Result<Verdict, NoAnswer> {
    let Some(code) = code else {
        return Err(no_answer("its program was ended by a signal"));
    };
    let said: Value = serde_json::from_str(stdout).unwrap_or(Value::Null);
    let text = |key: &str| said.get(key).and_then(Value::as_str);
    match code {
        0 | 1 => {}
        NO_RULES => {
            let message = said.pointer("/error/message").and_then(Value::as_str);
            return Err(no_answer(broken(message.unwrap_or_default(), rules)));
        }
        _ => {
            let reason = format!("its program ended with exit code {code}");
            return Err(no_answer(reason));
        }
    }

    let unreadable = || no_answer("its program said something nobody can read");
    let version = text("dcg_version").ok_or_else(unreadable)?;
    if version != VERSION {
        let reason = format!("its program is not of version {VERSION}");
        return Err(no_answer(reason));
    }
    let form = said.get("schema_version").and_then(Value::as_u64);
    if form != Some(SCHEMA) || text("command") != Some(command) {
        return Err(unreadable());
    }
    match (code, text("decision")) {
        // A rule that only warns, and one the configuration lets go, are a
        // go. One that a list let go is not: maykr writes no list.
        (0, Some("allow" | "warn" | "log")) if said.get("allowlist").is_none() => Ok(Verdict::Go),
        (1, Some("deny" | "ask")) => {
            let rule = text("rule_id").ok_or_else(unreadable)?;
            let reason = text("reason").ok_or_else(unreadable)?;
            let words = instead::said(rule, reason);
            Ok(Verdict::No {
                rule: rule.to_owned(),
                why: words.why,
                instead: words.instead,
            })
        }
        (1, Some("indeterminate")) => Err(no_answer("it could not judge this command")),
        _ => Err(unreadable()),
    }
}

/// What is wrong with the rules, in the words of the tool, without where
/// they lie and without what it would have a person do.
fn broken(message: &str, rules: &Path) -> String {
    let place = rules.display().to_string();
    let behind = message.split_once(&place).map_or("", |(_, behind)| behind);
    let detail = behind.split(". ").next().unwrap_or_default();
    match detail.trim_matches(['\'', ':', '.', ' ', '\n']) {
        "" => "its rules cannot be read".to_owned(),
        detail => format!("its rules cannot be read: {detail}"),
    }
}
