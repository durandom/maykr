//! `explain`: which rules a change fired, and for each of the others the
//! first reason why not.

use maykr_core::rule::{Explanation, Outcome, RuleOutcome, WhyNot};
use maykr_core::{Actor, ActorKind, BeadKind, Reaction};

use crate::{
    after_attempts, agent, bead, change, comment_to, context, label_added, owned, parsed, rule_set,
    summon,
};

const RULES: &str = r#"
coordinator = "uac"

[[rule]]
id = "plan"
on = { change = "label_added", label = "steer:go" }
by = ["human"]
bead = { kinds = ["idea"] }
require = ["go"]
reaction = "summon"
target = { to = "role", role = "pm", scope = "project" }
reason = "The Slayer said go on this idea."
bound = { max = 3, then = "notify_slayer" }

[[rule]]
id = "build"
on = { change = "label_added", label = "steer:go" }
by = ["human"]
bead = { kinds = ["epic", "task", "bug"] }
require = ["go"]
reaction = "summon"
target = { to = "coordinator" }
reason = "The Slayer said go on this work."
bound = { max = 3, then = "notify_slayer" }

[[rule]]
id = "post"
on = { change = "comment_added" }
by = ["human", "agent"]
reaction = "summon"
target = { to = "addressee" }
reason = "A comment is addressed to your seat."
bound = { max = 3, then = "notify_slayer" }

[[rule]]
id = "resume"
on = { change = "label_added", label = "steer:go" }
by = ["system"]
bead = { kinds = ["task"], owned = true }
require = ["ready"]
reaction = "summon"
target = { to = "owner" }
reason = "Go on."
bound = { max = 1, then = "notify_slayer" }
"#;

fn not_fired(rule: &str, why: WhyNot) -> RuleOutcome {
    RuleOutcome {
        rule: parsed(rule),
        outcome: Outcome::NotFired(why),
    }
}

#[test]
fn an_explanation_lists_every_rule_in_the_order_of_the_file() {
    let set = rule_set(RULES);
    let go = change(Actor::Slayer, label_added("steer:go"));
    let woken = summon("pm@maykr", "plan", "The Slayer said go on this idea.");
    let explanation = set.explain(&go, &bead(BeadKind::Idea), &context());
    assert_eq!(
        explanation,
        Explanation {
            core: vec![],
            rules: vec![
                RuleOutcome {
                    rule: parsed("plan"),
                    outcome: Outcome::Fired(woken.clone()),
                },
                not_fired(
                    "build",
                    WhyNot::BeadKind {
                        kind: BeadKind::Idea
                    }
                ),
                not_fired("post", WhyNot::OtherChange),
                not_fired(
                    "resume",
                    WhyNot::ActorKind {
                        actor: ActorKind::Human
                    }
                ),
            ],
        }
    );
    assert_eq!(explanation.reactions(), [woken]);
}

#[test]
fn the_reactions_of_an_explanation_are_those_of_the_match() {
    let set = rule_set(RULES);
    let changes = [
        change(Actor::Slayer, label_added("steer:go")),
        change(Actor::Slayer, label_added("steer:hold")),
        change(agent("pm@maykr"), comment_to(Some("uac@maykr"))),
        change(agent("pm@maykr"), comment_to(None)),
        change(Actor::Daemon, label_added("steer:go")),
    ];
    let beads = [
        bead(BeadKind::Idea),
        bead(BeadKind::Epic),
        owned(bead(BeadKind::Task), "sentinel@maykr/maykr-12"),
    ];
    let mut held = context();
    held.hold = true;
    for change in &changes {
        for bead in &beads {
            for context in [context(), held.clone(), after_attempts("plan", 3)] {
                let explanation = set.explain(change, bead, &context);
                assert_eq!(explanation.rules.len(), 4);
                assert_eq!(
                    explanation.reactions(),
                    set.match_change(change, bead, &context)
                );
            }
        }
    }
}

#[test]
fn the_reason_given_is_the_first_that_stands_in_the_way() {
    let set = rule_set(RULES);
    let resume = |change, bead, context| {
        let explanation: Explanation = set.explain(&change, &bead, &context);
        explanation.rules[3].outcome.clone()
    };
    let task = || owned(bead(BeadKind::Task), "sentinel@maykr/maykr-12");
    let mut nothing_fits = context();
    nothing_fits.ready = false;
    nothing_fits.hold = true;
    nothing_fits.attempts.insert(parsed("resume"), 2);

    // The change, before the actor.
    assert_eq!(
        resume(
            change(Actor::Slayer, comment_to(None)),
            bead(BeadKind::Idea),
            nothing_fits.clone()
        ),
        Outcome::NotFired(WhyNot::OtherChange)
    );
    // The actor, before the bead.
    assert_eq!(
        resume(
            change(Actor::Slayer, label_added("steer:go")),
            bead(BeadKind::Idea),
            nothing_fits.clone()
        ),
        Outcome::NotFired(WhyNot::ActorKind {
            actor: ActorKind::Human
        })
    );
    // The kind of the bead, before its owner.
    let go = || change(Actor::Daemon, label_added("steer:go"));
    assert_eq!(
        resume(go(), bead(BeadKind::Idea), nothing_fits.clone()),
        Outcome::NotFired(WhyNot::BeadKind {
            kind: BeadKind::Idea
        })
    );
    // The bead, before what the rule requires.
    assert_eq!(
        resume(go(), bead(BeadKind::Task), nothing_fits.clone()),
        Outcome::NotFired(WhyNot::NotOwned)
    );
    // What the rule requires, before its bound.
    assert_eq!(
        resume(go(), task(), nothing_fits.clone()),
        Outcome::NotFired(WhyNot::NotReady)
    );
    // The bound, before the hold.
    nothing_fits.ready = true;
    assert_eq!(
        resume(go(), task(), nothing_fits.clone()),
        Outcome::NotFired(WhyNot::BoundSpent)
    );
    // The hold.
    nothing_fits.attempts.clear();
    assert_eq!(
        resume(go(), task(), nothing_fits.clone()),
        Outcome::NotFired(WhyNot::Hold)
    );
    nothing_fits.hold = false;
    assert_eq!(
        resume(go(), task(), nothing_fits),
        Outcome::Fired(summon("sentinel@maykr/maykr-12", "resume", "Go on."))
    );
}

#[test]
fn an_explanation_shows_what_the_core_did_by_itself() {
    let set = rule_set(RULES);
    let hold = change(Actor::Slayer, label_added("steer:hold"));
    let task = owned(bead(BeadKind::Task), "sentinel@maykr/maykr-12");
    let explanation = set.explain(&hold, &task, &context());
    assert_eq!(
        explanation.core,
        [Reaction::StopSession {
            bead: parsed("maykr-12")
        }]
    );
    assert!(
        explanation
            .rules
            .iter()
            .all(|rule| rule.outcome == Outcome::NotFired(WhyNot::OtherChange))
    );
}

#[test]
fn every_reason_reads_as_a_plain_sentence() {
    let reasons = [
        (WhyNot::OtherChange, "it reacts to another change"),
        (
            WhyNot::ActorKind {
                actor: ActorKind::Agent,
            },
            "it does not react to a change by an actor of kind agent",
        ),
        (
            WhyNot::ActorRole,
            "the agent that made the change has another role",
        ),
        (
            WhyNot::BeadKind {
                kind: BeadKind::Idea,
            },
            "it does not apply to a bead of kind idea",
        ),
        (
            WhyNot::LabelMissing {
                label: "planned".to_owned(),
            },
            "the bead lacks the label planned",
        ),
        (
            WhyNot::LabelPresent {
                label: "draft".to_owned(),
            },
            "the bead carries the label draft",
        ),
        (WhyNot::NotOwned, "the bead has no owner"),
        (WhyNot::Owned, "the bead has an owner"),
        (WhyNot::NoGo, "go is not in effect"),
        (WhyNot::Hold, "a hold is in effect"),
        (WhyNot::NotReady, "the bead is not ready"),
        (WhyNot::BoundSpent, "its bound is spent"),
        (WhyNot::NoAddressee, "the change names no addressee"),
        (
            WhyNot::NoSeat {
                key: "reply-to".to_owned(),
            },
            "the metadata entry reply-to names no seat",
        ),
        (WhyNot::NoHead, "the change carries no head"),
    ];
    for (why, text) in reasons {
        assert_eq!(why.to_string(), text);
    }
}
