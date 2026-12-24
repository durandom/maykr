//! The Rule block: "this change, by this kind of actor, on this kind of bead,
//! triggers this reaction for this role", with bounds.
//!
//! A rule set is configuration, read from a text. Everything here is plain
//! code: no IO, no clock, no model. What the rules may not decide is decided
//! here and holds whatever a rule file says. See `MANIFEST.md`.

mod file;
mod matcher;
mod validate;

pub use file::{BeadPattern, Bound, Precondition, Rule, RuleSet, SeatScope, Target, Trigger};
pub use matcher::{Explanation, MatchContext, Outcome, RuleOutcome, WhyNot};
pub use validate::{RuleError, RuleProblem};

/// The default rule set, as the text of its file.
pub const DEFAULT_RULES: &str = include_str!("rule/default.toml");
