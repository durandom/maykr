use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use maykr_core::guard::{NoAnswer, Question, Stance, Verdict};
use maykr_core::{Guard, GuardRules};

use crate::guard_contract::GuardBench;

/// The rules the fake knows: the name of each, the words a part of a command
/// begins with that it stops, what that does, and what to run in its place.
const RULES: &[(&str, &str, &str, &str)] = &[
    (
        "git:reset-hard",
        "git reset --hard",
        "it throws away what is not committed",
        "git stash push -u",
    ),
    (
        "git:clean-force",
        "git clean -f",
        "it deletes the files git does not know",
        "git clean -n",
    ),
];

/// A guard in memory. It passes the contract in `guard_contract`.
///
/// It knows two rules (`git:reset-hard`, `git:clean-force`) and holds them
/// against the first words of each part of a command. That is enough for a
/// test, and nothing to rely on.
///
/// A clone is a second handle to the same guard: a test keeps one and gives
/// the other to whoever asks.
#[derive(Debug, Clone, Default)]
pub struct FakeGuard {
    inner: Arc<Mutex<Inner>>,
}

#[derive(Debug, Default)]
struct Inner {
    rules: GuardRules,
    /// Why there is no answer, when there is none.
    silent: Option<String>,
    asked: Vec<Question>,
}

impl FakeGuard {
    /// A guard whose configuration says nothing.
    pub fn new() -> Self {
        Self::default()
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// From now on these rules count.
    pub fn set_rules(&self, rules: GuardRules) {
        self.inner().rules = rules;
    }

    /// From now on there is no answer, for this reason; `None` ends it.
    pub fn fail_with(&self, reason: Option<&str>) {
        self.inner().silent = reason.map(str::to_owned);
    }

    /// Everything the guard was asked, in order.
    pub fn asked(&self) -> Vec<Question> {
        self.inner().asked.clone()
    }
}

impl Guard for FakeGuard {
    fn ask(&self, question: &Question) -> Result<Verdict, NoAnswer> {
        let mut inner = self.inner();
        inner.asked.push(question.clone());
        if let Some(reason) = &inner.silent {
            return Err(NoAnswer {
                reason: reason.clone(),
            });
        }
        let parts = question.command.split(['&', '|', ';', '\n']);
        for part in parts.map(str::trim) {
            for (rule, words, why, instead) in RULES {
                let let_go = inner.rules.rules.get(*rule) == Some(&Stance::Let);
                if part.starts_with(words) && !let_go {
                    return Ok(Verdict::No {
                        rule: (*rule).to_owned(),
                        why: (*why).to_owned(),
                        instead: vec![(*instead).to_owned()],
                    });
                }
            }
        }
        Ok(Verdict::Go)
    }
}

/// The fake on the bench of the Guard contract.
#[derive(Debug, Default)]
pub struct FakeGuardBench {
    guard: FakeGuard,
}

impl FakeGuardBench {
    pub fn new() -> Self {
        Self::default()
    }
}

impl GuardBench for FakeGuardBench {
    fn guard(&mut self, rules: &GuardRules) -> &dyn Guard {
        self.guard.set_rules(rules.clone());
        &self.guard
    }

    fn dir(&self) -> PathBuf {
        // The fake reads no disk: a directory that is not there is empty.
        PathBuf::from("/nowhere")
    }

    fn break_off(&mut self) {
        self.guard.fail_with(Some("the test took its rules away"));
    }
}
