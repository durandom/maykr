//! What a rule set must not say. A set that says it is refused as a whole.

use std::collections::BTreeSet;

use thiserror::Error;

use super::file::{Rule, Target};
use crate::{ActorKind, ChangeName, EndName, ReactionName, RuleId, Verdict};

/// Why a rule file was refused.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RuleError {
    /// Not TOML, a field or a value no rule file has, or a field missing.
    /// The message names the line.
    #[error("the rule file cannot be read: {message}")]
    Syntax { message: String },

    #[error("two rules have the id {rule}")]
    DuplicateId { rule: RuleId },

    #[error("rule {rule}: {problem}")]
    Invalid { rule: RuleId, problem: RuleProblem },
}

/// What is wrong with one rule.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RuleProblem {
    #[error("`by` names no kind of actor")]
    NoActorKind,

    /// Only an agent has a role.
    #[error("a rule with a `role` reacts to agents only: `by` must be [\"agent\"]")]
    RoleNeedsAgent,

    #[error("`{narrowing}` does not narrow the change {change}")]
    NarrowingMisfit {
        narrowing: &'static str,
        change: ChangeName,
    },

    #[error("a summon needs a target")]
    SummonWithoutTarget,

    #[error("a summon needs a reason")]
    SummonWithoutReason,

    /// Every chain is bounded.
    #[error("a summon needs a bound")]
    SummonWithoutBound,

    #[error("a bound allows at least one attempt")]
    ZeroBound,

    #[error("only a summon has a target; {reaction} has none")]
    TargetWithoutSummon { reaction: ReactionName },

    #[error("the change {change} names no addressee to summon")]
    NoAddressee { change: ChangeName },

    #[error("the change {change} is no session that ended: it names no seat to summon")]
    NoSessionSeat { change: ChangeName },

    /// The invariant: a change by an agent wakes its addressee and nobody
    /// else, and triggers nothing else.
    #[error("a change by an agent may only summon its addressee")]
    AgentWakesOnlyAddressee,

    #[error("the gate runs on a reported head: the change must be session_ended, end done")]
    RunGateNeedsReport,

    #[error("nothing lands without a green verdict: the change must be gate_verdict, green")]
    LandNeedsGreenVerdict,
}

/// Checks a list of rules. The first problem found is the one returned.
pub(super) fn check(rules: &[Rule]) -> Result<(), RuleError> {
    let mut seen = BTreeSet::new();
    for rule in rules {
        if !seen.insert(&rule.id) {
            return Err(RuleError::DuplicateId {
                rule: rule.id.clone(),
            });
        }
    }
    for rule in rules {
        check_rule(rule).map_err(|problem| RuleError::Invalid {
            rule: rule.id.clone(),
            problem,
        })?;
    }
    Ok(())
}

fn check_rule(rule: &Rule) -> Result<(), RuleProblem> {
    if rule.by.is_empty() {
        return Err(RuleProblem::NoActorKind);
    }
    let by_agent = rule.by.contains(&ActorKind::Agent);
    if rule.role.is_some() && rule.by.iter().any(|kind| *kind != ActorKind::Agent) {
        return Err(RuleProblem::RoleNeedsAgent);
    }
    check_narrowing(rule)?;

    if rule.reaction == ReactionName::Summon {
        if rule.target.is_none() {
            return Err(RuleProblem::SummonWithoutTarget);
        }
        if rule.reason.as_deref().is_none_or(|r| r.trim().is_empty()) {
            return Err(RuleProblem::SummonWithoutReason);
        }
        if rule.bound.is_none() {
            return Err(RuleProblem::SummonWithoutBound);
        }
    } else if rule.target.is_some() {
        return Err(RuleProblem::TargetWithoutSummon {
            reaction: rule.reaction,
        });
    }
    if rule.bound.as_ref().is_some_and(|bound| bound.max() == 0) {
        return Err(RuleProblem::ZeroBound);
    }

    // Every seat the rule can wake: at once, and after its bound.
    let after = rule.bound.as_ref().and_then(|bound| bound.target());
    let targets = || rule.target.iter().chain(after);
    if targets().any(|target| *target == Target::Addressee) && !names_addressee(rule) {
        return Err(RuleProblem::NoAddressee {
            change: rule.on.change,
        });
    }
    if targets().any(|target| *target == Target::Seat) && rule.on.change != ChangeName::SessionEnded
    {
        return Err(RuleProblem::NoSessionSeat {
            change: rule.on.change,
        });
    }
    if by_agent
        && (rule.reaction != ReactionName::Summon
            || targets().any(|target| *target != Target::Addressee))
    {
        return Err(RuleProblem::AgentWakesOnlyAddressee);
    }

    let on = &rule.on;
    match rule.reaction {
        ReactionName::RunGate
            if on.change != ChangeName::SessionEnded
                || on.end.is_some_and(|end| end != EndName::Done) =>
        {
            Err(RuleProblem::RunGateNeedsReport)
        }
        ReactionName::Land
            if on.change != ChangeName::GateVerdict || on.verdict != Some(Verdict::Green) =>
        {
            Err(RuleProblem::LandNeedsGreenVerdict)
        }
        _ => Ok(()),
    }
}

/// Each narrowing of a trigger goes with the kinds of change that carry it.
fn check_narrowing(rule: &Rule) -> Result<(), RuleProblem> {
    use ChangeName::{
        CommentAdded, FieldSet, GateVerdict, LabelAdded, LabelRemoved, LandingResult, SessionEnded,
    };
    let on = &rule.on;
    let given: [(&'static str, bool, &[ChangeName]); 7] = [
        ("label", on.label.is_some(), &[LabelAdded, LabelRemoved]),
        ("field", on.field.is_some(), &[FieldSet]),
        ("addressed", on.addressed.is_some(), &[CommentAdded]),
        ("end", on.end.is_some(), &[SessionEnded]),
        ("head", on.head.is_some(), &[SessionEnded]),
        ("verdict", on.verdict.is_some(), &[GateVerdict]),
        ("result", on.result.is_some(), &[LandingResult]),
    ];
    for (narrowing, is_given, fits) in given {
        if is_given && !fits.contains(&on.change) {
            return Err(RuleProblem::NarrowingMisfit {
                narrowing,
                change: on.change,
            });
        }
    }
    Ok(())
}

/// Whether the change a rule reacts to can name an addressee.
fn names_addressee(rule: &Rule) -> bool {
    match rule.on.change {
        ChangeName::Assigned => true,
        ChangeName::CommentAdded => rule.on.addressed != Some(false),
        _ => false,
    }
}
