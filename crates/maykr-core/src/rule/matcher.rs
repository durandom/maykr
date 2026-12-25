//! The matcher: a change, the bead it changed and a context go in; reactions
//! come out. Plain code, and the same answer for the same input.

use std::collections::BTreeMap;
use std::fmt;

use super::file::{Bound, Precondition, Rule, RuleSet, SeatScope, Target, Trigger};
use crate::steering::STEER_HOLD;
use crate::{
    Actor, ActorKind, Bead, BeadKind, Change, ChangeKind, CommitId, InboxKind, ProjectKey,
    Reaction, ReactionName, Report, RuleId, SeatAddress, SessionEnd, Verdict,
};

/// What the matcher cannot know by itself, as plain data. Whoever calls it
/// has worked these out for the bead of the change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchContext {
    /// The Project the bead belongs to: the `<project>` of every seat woken.
    pub project: ProjectKey,
    /// Go is in effect for the bead.
    pub go: bool,
    /// A hold is in effect for the bead, its own or one from above.
    pub hold: bool,
    /// The bead waits for no other bead.
    pub ready: bool,
    /// How often each rule has fired for this bead so far. A rule not listed
    /// has not fired.
    pub attempts: BTreeMap<RuleId, u32>,
}

impl MatchContext {
    /// A context in which nothing is in effect: no go, no hold, not ready, no
    /// attempts.
    pub fn new(project: ProjectKey) -> Self {
        Self {
            project,
            go: false,
            hold: false,
            ready: false,
            attempts: BTreeMap::new(),
        }
    }
}

/// What a change led to, and why: plain data for a person to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Explanation {
    /// What the core decided by itself, whatever the rules say.
    pub core: Vec<Reaction>,
    /// Every rule of the set, in the order of the file.
    pub rules: Vec<RuleOutcome>,
}

impl Explanation {
    /// The reactions: the core's first, then those of the rules in the order
    /// of the file. A reaction equal to an earlier one is left out.
    pub fn reactions(&self) -> Vec<Reaction> {
        let fired = self.rules.iter().filter_map(|rule| match &rule.outcome {
            Outcome::Fired(reaction) | Outcome::AfterBound(reaction) => Some(reaction),
            Outcome::NotFired(_) => None,
        });
        let mut reactions: Vec<Reaction> = Vec::new();
        for reaction in self.core.iter().chain(fired) {
            if !reactions.contains(reaction) {
                reactions.push(reaction.clone());
            }
        }
        reactions
    }
}

/// What one rule made of a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleOutcome {
    pub rule: RuleId,
    pub outcome: Outcome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The rule fired and gave its reaction.
    Fired(Reaction),
    /// The rule had reached its bound and gave what follows the last attempt.
    AfterBound(Reaction),
    /// The rule gave nothing. The reason is the first that stood in the way.
    NotFired(WhyNot),
}

/// Why a rule did not fire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WhyNot {
    OtherChange,
    ActorKind {
        actor: ActorKind,
    },
    ActorRole,
    BeadKind {
        kind: BeadKind,
    },
    LabelMissing {
        label: String,
    },
    LabelPresent {
        label: String,
    },
    /// The rule wants an owner, or wakes the owner, and the bead has none.
    NotOwned,
    Owned,
    /// The rule wants an assigned bead, or wakes the seat a bead is
    /// assigned to, and the bead is assigned to none.
    NotAssigned,
    Assigned,
    NoGo,
    /// The rule requires "no hold", or the core refused: hold always wins.
    Hold,
    NotReady,
    /// The rule fired as often as its bound allows and has given what follows.
    BoundSpent,
    NoAddressee,
    /// The metadata entry is missing, or its text is not a seat address.
    NoSeat {
        key: String,
    },
    NoHead,
}

impl fmt::Display for WhyNot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OtherChange => f.write_str("it reacts to another change"),
            Self::ActorKind { actor } => {
                write!(
                    f,
                    "it does not react to a change by an actor of kind {actor}"
                )
            }
            Self::ActorRole => f.write_str("the agent that made the change has another role"),
            Self::BeadKind { kind } => write!(f, "it does not apply to a bead of kind {kind}"),
            Self::LabelMissing { label } => write!(f, "the bead lacks the label {label}"),
            Self::LabelPresent { label } => write!(f, "the bead carries the label {label}"),
            Self::NotOwned => f.write_str("the bead has no owner"),
            Self::Owned => f.write_str("the bead has an owner"),
            Self::NotAssigned => f.write_str("the bead is assigned to no seat"),
            Self::Assigned => f.write_str("the bead is assigned to a seat"),
            Self::NoGo => f.write_str("go is not in effect"),
            Self::Hold => f.write_str("a hold is in effect"),
            Self::NotReady => f.write_str("the bead is not ready"),
            Self::BoundSpent => f.write_str("its bound is spent"),
            Self::NoAddressee => f.write_str("the change names no addressee"),
            Self::NoSeat { key } => write!(f, "the metadata entry {key} names no seat"),
            Self::NoHead => f.write_str("the change carries no head"),
        }
    }
}

impl RuleSet {
    /// The reactions to a change, in the order of the rule file.
    ///
    /// `bead` is the bead of the change as it is after the change. This is
    /// the manifest's `match`; the word is taken in Rust.
    pub fn match_change(
        &self,
        change: &Change,
        bead: &Bead,
        context: &MatchContext,
    ) -> Vec<Reaction> {
        self.explain(change, bead, context).reactions()
    }

    /// What `match_change` gives, with what every rule made of the change.
    pub fn explain(&self, change: &Change, bead: &Bead, context: &MatchContext) -> Explanation {
        debug_assert_eq!(change.bead, bead.id, "the bead must be the changed one");
        let mut core = Vec::new();
        // Hold always wins, and it stops running work. No rule is asked.
        // Only the Slayer steers: the label from any other actor is no hold.
        let hold_applied = change.actor == Actor::Slayer
            && matches!(&change.what, ChangeKind::LabelAdded { label } if label == STEER_HOLD);
        if hold_applied && bead.owner.is_some() {
            core.push(Reaction::StopSession {
                bead: bead.id.clone(),
            });
        }
        let rules = self
            .rules()
            .iter()
            .map(|rule| RuleOutcome {
                rule: rule.id.clone(),
                outcome: self
                    .fire(rule, change, bead, context)
                    .unwrap_or_else(Outcome::NotFired),
            })
            .collect();
        Explanation { core, rules }
    }

    fn fire(
        &self,
        rule: &Rule,
        change: &Change,
        bead: &Bead,
        context: &MatchContext,
    ) -> Result<Outcome, WhyNot> {
        applies(rule, change, bead, context)?;

        let attempts = context.attempts.get(&rule.id).copied().unwrap_or(0);
        let at_bound = match &rule.bound {
            Some(bound) if attempts > bound.max() => return Err(WhyNot::BoundSpent),
            Some(bound) if attempts == bound.max() => Some(bound),
            _ => None,
        };

        // What the rule gives while its bound lasts. At the bound it must
        // still be able to give it: what follows the last attempt takes the
        // place of a reaction, it is not set off by a change the rule would
        // have let pass.
        let scene = Scene {
            rule: &rule.id,
            change,
            bead,
            context,
        };
        let reason = rule.reason.clone().unwrap_or_default();
        let usual = self.react(&scene, rule.reaction, rule.target.as_ref(), reason)?;
        let Some(bound) = at_bound else {
            return Ok(Outcome::Fired(usual));
        };
        let after = match bound {
            Bound::Summon { max, target } => {
                let reason = format!(
                    "Rule {} reached its bound of {max} attempts on {}.",
                    rule.id, bead.id
                );
                self.react(&scene, ReactionName::Summon, Some(target), reason)?
            }
            Bound::NotifySlayer { .. } => {
                self.react(&scene, ReactionName::NotifySlayer, None, String::new())?
            }
        };
        Ok(Outcome::AfterBound(after))
    }

    /// Builds one reaction, or says what stands in its way.
    fn react(
        &self,
        scene: &Scene,
        reaction: ReactionName,
        target: Option<&Target>,
        reason: String,
    ) -> Result<Reaction, WhyNot> {
        // Hold always wins: nobody is woken, nothing is gated, nothing lands.
        // It holds for every rule, whether the rule requires "no hold" or not.
        let works = matches!(
            reaction,
            ReactionName::Summon | ReactionName::RunGate | ReactionName::Land
        );
        if scene.context.hold && works {
            return Err(WhyNot::Hold);
        }

        let bead = || scene.bead.id.clone();
        let what = &scene.change.what;
        Ok(match reaction {
            ReactionName::Summon => Reaction::Summon {
                // Validation has seen to it that a summon has a target.
                seat: self.seat(scene, target.ok_or(WhyNot::NoAddressee)?)?,
                rule: scene.rule.clone(),
                reason,
            },
            ReactionName::RunGate => Reaction::RunGate {
                bead: bead(),
                head: reported_head(what).ok_or(WhyNot::NoHead)?,
            },
            ReactionName::Land => Reaction::Land {
                bead: bead(),
                head: green_head(what).ok_or(WhyNot::NoHead)?,
            },
            ReactionName::StopSession => Reaction::StopSession { bead: bead() },
            ReactionName::NotifySlayer => Reaction::NotifySlayer {
                bead: bead(),
                kind: InboxKind::Notice,
            },
        })
    }

    /// The seat a target stands for, for this change on this bead.
    fn seat(&self, scene: &Scene, target: &Target) -> Result<SeatAddress, WhyNot> {
        let Scene {
            change,
            bead,
            context,
            ..
        } = scene;
        let project = || context.project.clone();
        match target {
            Target::Role { role, scope } => Ok(SeatAddress {
                role: role.clone(),
                project: project(),
                bead: match scope {
                    SeatScope::Project => None,
                    SeatScope::Bead => Some(bead.id.clone()),
                },
            }),
            Target::Owner => match &bead.owner {
                Some(owner) => Ok(owner.seat.clone()),
                None => Err(WhyNot::NotOwned),
            },
            Target::Addressee => addressee(&change.what).cloned().ok_or(WhyNot::NoAddressee),
            Target::Metadata { key } => bead
                .metadata
                .get(key)
                .and_then(|text| text.parse().ok())
                .ok_or_else(|| WhyNot::NoSeat { key: key.clone() }),
            Target::Coordinator => Ok(SeatAddress {
                role: self.coordinator().clone(),
                project: project(),
                bead: None,
            }),
            // Validation has seen to it that the change is a session that
            // ended.
            Target::Seat => match &change.what {
                ChangeKind::SessionEnded { seat, .. } => Ok(seat.clone()),
                _ => Err(WhyNot::NoAddressee),
            },
            Target::Assigned => bead.assigned.clone().ok_or(WhyNot::NotAssigned),
        }
    }
}

/// One rule looking at one change.
struct Scene<'a> {
    rule: &'a RuleId,
    change: &'a Change,
    bead: &'a Bead,
    context: &'a MatchContext,
}

/// Whether a rule applies to a change at all: its change, its actor, its
/// bead, and what it requires. The first thing that does not fit is returned.
fn applies(
    rule: &Rule,
    change: &Change,
    bead: &Bead,
    context: &MatchContext,
) -> Result<(), WhyNot> {
    if !triggers(&rule.on, &change.what) {
        return Err(WhyNot::OtherChange);
    }

    let actor = change.actor.kind();
    if !rule.by.contains(&actor) {
        return Err(WhyNot::ActorKind { actor });
    }
    if let Some(role) = &rule.role {
        let acting = match &change.actor {
            Actor::Seat { seat, .. } => Some(&seat.role),
            Actor::Slayer | Actor::Daemon => None,
        };
        if acting != Some(role) {
            return Err(WhyNot::ActorRole);
        }
    }

    let pattern = &rule.bead;
    if !pattern.kinds.is_empty() && !pattern.kinds.contains(&bead.kind) {
        return Err(WhyNot::BeadKind { kind: bead.kind });
    }
    if let Some(label) = pattern.labels.iter().find(|l| !bead.labels.contains(*l)) {
        return Err(WhyNot::LabelMissing {
            label: label.clone(),
        });
    }
    let unwanted = |label: &&String| bead.labels.contains(*label);
    if let Some(label) = pattern.without_labels.iter().find(unwanted) {
        return Err(WhyNot::LabelPresent {
            label: label.clone(),
        });
    }
    let is_owned = bead.owner.is_some();
    match pattern.owned {
        Some(true) if !is_owned => return Err(WhyNot::NotOwned),
        Some(false) if is_owned => return Err(WhyNot::Owned),
        _ => {}
    }
    match pattern.assigned {
        Some(true) if bead.assigned.is_none() => return Err(WhyNot::NotAssigned),
        Some(false) if bead.assigned.is_some() => return Err(WhyNot::Assigned),
        _ => {}
    }

    for precondition in &rule.require {
        match precondition {
            Precondition::Go if !context.go => return Err(WhyNot::NoGo),
            Precondition::NoHold if context.hold => return Err(WhyNot::Hold),
            Precondition::Ready if !context.ready => return Err(WhyNot::NotReady),
            Precondition::NotOwned if is_owned => return Err(WhyNot::Owned),
            _ => {}
        }
    }
    Ok(())
}

/// Whether a change is the one a trigger names, narrowing included.
fn triggers(on: &Trigger, what: &ChangeKind) -> bool {
    if on.change != what.name() {
        return false;
    }
    match what {
        ChangeKind::LabelAdded { label } | ChangeKind::LabelRemoved { label } => {
            on.label.as_ref().is_none_or(|wanted| wanted == label)
        }
        ChangeKind::FieldSet { field, .. } => {
            on.field.as_ref().is_none_or(|wanted| wanted == field)
        }
        ChangeKind::CommentAdded { to } => on.addressed.is_none_or(|wanted| wanted == to.is_some()),
        ChangeKind::SessionEnded { end, .. } => {
            on.end.is_none_or(|wanted| wanted == end.name())
                && on
                    .head
                    .is_none_or(|wanted| wanted == reported_head(what).is_some())
        }
        ChangeKind::GateVerdict { verdict, .. } => {
            on.verdict.is_none_or(|wanted| wanted == *verdict)
        }
        ChangeKind::LandingResult { result } => {
            on.result.is_none_or(|wanted| wanted == result.name())
        }
        _ => true,
    }
}

/// The seat a change is addressed to: the addressee of a comment, or the seat
/// a bead was assigned to. No other change names one.
fn addressee(what: &ChangeKind) -> Option<&SeatAddress> {
    match what {
        ChangeKind::CommentAdded { to } => to.as_ref(),
        ChangeKind::Assigned { seat } => Some(seat),
        _ => None,
    }
}

/// The head a session offered for landing when it reported "done".
fn reported_head(what: &ChangeKind) -> Option<CommitId> {
    match what {
        ChangeKind::SessionEnded {
            end: SessionEnd::Reported {
                report: Report::Done { head },
            },
            ..
        } => head.clone(),
        _ => None,
    }
}

/// The head a green verdict is for. A red one gives none: it does not land.
fn green_head(what: &ChangeKind) -> Option<CommitId> {
    match what {
        ChangeKind::GateVerdict {
            head,
            verdict: Verdict::Green,
            ..
        } => Some(head.clone()),
        _ => None,
    }
}
