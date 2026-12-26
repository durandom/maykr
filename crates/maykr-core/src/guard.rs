//! The Guard facade: the one thing that is asked before a harness runs a
//! command, whether it destroys what nothing brings back.
//!
//! The answer is given on the Arena the Session runs on, without the
//! daemon, so that no command waits for it. It is a rail and no wall: it
//! judges the words of a command, and it does not look into a script on the
//! disk.
//!
//! - No answer is a no. A guard that is not there, that hangs or that says
//!   what nobody can read never lets a command run (`NoAnswer`).
//! - Every Session is asked for, whatever its Role, in yolo too.
//! - There is no way past it inside a Session, and no answer names one. The
//!   Slayer runs the command himself, or changes what the configuration
//!   says (`GuardRules`), which counts for the Sessions that start then.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::Deserialize;
use thiserror::Error;

/// A command a harness is about to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    /// The command, as a POSIX shell will read it.
    pub command: String,
    /// The directory it will run in.
    pub dir: PathBuf,
}

/// What the guard says about a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// It may run.
    Go,
    /// It may not.
    No {
        /// The name of the rule that stops it, as `GuardRules::rules` names
        /// one.
        rule: String,
        /// What the command would do, as a sentence without its full stop.
        why: String,
        /// The commands that get there without the loss, each as it is
        /// typed. A word in `<…>` is for the caller to fill in. There may
        /// be none.
        instead: Vec<String>,
    },
}

/// The guard did not judge the command. Nobody may read this as a yes.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("the guard did not answer: {reason}")]
pub struct NoAnswer {
    /// Why, in words the agent that asked may read: they name no file of
    /// the guard and no way past it.
    pub reason: String,
}

/// Judges whether a command may run. It runs nothing.
pub trait Guard {
    fn ask(&self, question: &Question) -> Result<Verdict, NoAnswer>;
}

text_enum!(
    /// What the configuration says about one rule of the guard.
    Stance, "stance on a rule of the guard" {
        /// The command may run although the rule fits it.
        Let => "let",
        /// It may not, although the guard would only warn.
        Stop => "stop",
    }
);

/// What the configuration says about the guard. An adapter turns it into
/// the file its tool reads.
///
/// An exception goes by the name of a rule or by the name of a directory.
/// None goes by the text of a command: a text that fits one part of a
/// command would open all of it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GuardRules {
    /// The groups of rules that are on, beside those that always are.
    pub packs: BTreeSet<String>,
    /// The names of the directories an agent may delete whole, because a
    /// build makes them again.
    pub clean: BTreeSet<String>,
    /// What is said about single rules, by their names.
    pub rules: BTreeMap<String, Stance>,
}

impl GuardRules {
    /// Reads the rules out of a file of the configuration. An error says
    /// where in the text it is.
    pub fn parse(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|error| error.to_string())
    }
}

/// What a harness runs before every command of a Session: the words of a
/// program, started without a shell.
///
/// The program reads the question on its standard input. Exit code 0 says
/// that the command may run. Everything else says that it may not, and the
/// standard error says why, for the agent to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardCall {
    pub command: Vec<String>,
}

impl GuardCall {
    /// The program and its words. An error when no program is named by its
    /// whole path: a Session with such a guard is not planned, since it would
    /// run whatever its `PATH` finds under that name, or nothing.
    pub fn words(&self) -> Result<(&str, &[String]), String> {
        match self.command.split_first() {
            Some((program, words)) if program.starts_with('/') => Ok((program, words)),
            Some((program, _)) => Err(format!(
                "the guard of the session is {program:?}, which is no whole path of a program"
            )),
            None => Err("the session has no guard: nothing would be asked".to_owned()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn a_file_names_groups_clean_directories_and_single_rules() {
        let rules = GuardRules::parse(
            r#"
            packs = ["containers", "database"]
            clean = ["target", ".venv"]
            [rules]
            "git:branch-delete" = "let"
            "git:stash-drop" = "stop"
            "#,
        );

        let said = [
            ("git:branch-delete".to_owned(), Stance::Let),
            ("git:stash-drop".to_owned(), Stance::Stop),
        ];
        let expected = GuardRules {
            packs: names(&["database", "containers"]),
            clean: names(&[".venv", "target"]),
            rules: BTreeMap::from(said),
        };
        assert_eq!(rules, Ok(expected));

        // What a file does not name it says nothing about.
        assert_eq!(GuardRules::parse(""), Ok(GuardRules::default()));
    }

    #[test]
    fn no_exception_goes_by_the_text_of_a_command_and_a_slip_is_refused() {
        for (slip, named) in [
            // There is no key for a text, whatever it is called.
            ("allow = [\"rm -rf build\"]", "allow"),
            ("[overrides]\nallow = [\"rm -rf build\"]", "overrides"),
            ("pack = [\"containers\"]", "pack"),
            ("[rules]\n\"git:reset-hard\" = \"warn\"", "warn"),
            ("[rules]\n\"git:reset-hard\" = true", "string"),
            ("clean = \"target\"", "sequence"),
            ("packs = [", "line 1"),
        ] {
            let refused = GuardRules::parse(slip).expect_err(slip);
            assert!(refused.contains(named), "{slip:?}: {refused}");
        }
    }

    #[test]
    fn the_words_of_a_guard_begin_with_the_whole_path_of_its_program() {
        let call = |words: &[&str]| GuardCall {
            command: words.iter().map(|word| (*word).to_owned()).collect(),
        };
        let guard = call(&["/bin/guard", "a b", "c"]);
        let rest = ["a b".to_owned(), "c".to_owned()];
        assert_eq!(guard.words(), Ok(("/bin/guard", &rest[..])));
        for (none, says) in [
            (call(&[]), "has no guard"),
            (call(&["guard"]), "\"guard\", which is no whole path"),
            (call(&[""]), "\"\", which is no whole path"),
        ] {
            let refused = none.words().unwrap_err();
            assert!(refused.contains(says), "{refused}");
        }
    }

    #[test]
    fn a_guard_without_an_answer_says_that_it_did_not_answer() {
        let nothing = NoAnswer {
            reason: "its program cannot be started".to_owned(),
        };
        assert_eq!(
            nothing.to_string(),
            "the guard did not answer: its program cannot be started"
        );
    }
}
