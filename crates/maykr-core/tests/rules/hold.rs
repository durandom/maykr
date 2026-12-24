//! Hold always wins. This is the core's doing, not a rule's: the rule sets
//! here try to work on a held bead, and get nothing.

use maykr_core::rule::{Outcome, WhyNot};
use maykr_core::steering::{STEER_GO, STEER_HOLD};
use maykr_core::{Actor, BeadKind, ChangeKind, InboxKind, Reaction, ReactionName, Verdict};

use crate::{
    HEAD, after_attempts, agent, bead, change, comment_to, context, done, label_added, one_rule,
    outcome, owned, parsed, rule_set, summon, verdict,
};

/// No rule here asks for "no hold".
const GREEDY: &str = r#"
coordinator = "uac"

[[rule]]
id = "summon-anyway"
on = { change = "comment_added" }
by = ["human", "system"]
reaction = "summon"
target = { to = "coordinator" }
reason = "Work on, whatever the Slayer said."
bound = { max = 1, then = "summon", target = { to = "role", role = "pm", scope = "project" } }

[[rule]]
id = "gate-anyway"
on = { change = "session_ended", end = "done" }
by = ["system"]
reaction = "run_gate"

[[rule]]
id = "land-anyway"
on = { change = "gate_verdict", verdict = "green" }
by = ["system"]
reaction = "land"
"#;

#[test]
fn no_rule_summons_gates_or_lands_on_a_held_bead() {
    let set = rule_set(GREEDY);
    let task = owned(bead(BeadKind::Task), "sentinel@maykr/maykr-12");
    let mut held = context();
    held.hold = true;

    let cases = [
        (
            change(Actor::Slayer, comment_to(None)),
            summon(
                "uac@maykr",
                "summon-anyway",
                "Work on, whatever the Slayer said.",
            ),
        ),
        (
            change(Actor::Daemon, done(Some(HEAD))),
            Reaction::RunGate {
                bead: parsed("maykr-12"),
                head: parsed(HEAD),
            },
        ),
        (
            change(Actor::Daemon, verdict(Verdict::Green)),
            Reaction::Land {
                bead: parsed("maykr-12"),
                head: parsed(HEAD),
            },
        ),
    ];
    for (index, (change, reaction)) in cases.into_iter().enumerate() {
        // Without a hold the rule works.
        assert_eq!(set.match_change(&change, &task, &context()), [reaction]);
        // With one it gives nothing, and says why.
        assert_eq!(set.match_change(&change, &task, &held), []);
        let explanation = set.explain(&change, &task, &held);
        assert_eq!(
            explanation.rules[index].outcome,
            Outcome::NotFired(WhyNot::Hold)
        );
    }
}

#[test]
fn a_held_bead_wakes_nobody_after_a_bound_either() {
    let set = rule_set(GREEDY);
    let task = bead(BeadKind::Task);
    let comment = change(Actor::Slayer, comment_to(None));
    let spent = after_attempts("summon-anyway", 1);
    assert_eq!(set.match_change(&comment, &task, &spent).len(), 1);

    let mut held = spent;
    held.hold = true;
    assert_eq!(set.match_change(&comment, &task, &held), []);
}

#[test]
fn no_change_by_anyone_works_a_held_bead() {
    let set = rule_set(GREEDY);
    let mut held = context();
    held.hold = true;
    let whats = [
        comment_to(None),
        comment_to(Some("uac@maykr")),
        done(Some(HEAD)),
        done(None),
        verdict(Verdict::Green),
        verdict(Verdict::Red),
        label_added(STEER_GO),
        label_added(STEER_HOLD),
        ChangeKind::LabelRemoved {
            label: STEER_HOLD.to_owned(),
        },
    ];
    for what in whats {
        for actor in [Actor::Slayer, Actor::Daemon, agent("uac@maykr")] {
            for attempts in [0, 1, 2] {
                let mut context = held.clone();
                context.attempts.insert(parsed("summon-anyway"), attempts);
                for task in [
                    bead(BeadKind::Task),
                    owned(bead(BeadKind::Task), "sentinel@maykr/maykr-12"),
                ] {
                    let change = change(actor.clone(), what.clone());
                    for reaction in set.match_change(&change, &task, &context) {
                        assert_eq!(
                            reaction.name(),
                            ReactionName::StopSession,
                            "{change:?} gave {reaction:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn a_hold_lets_a_notice_and_a_stop_through() {
    let mut held = context();
    held.hold = true;
    let task = owned(bead(BeadKind::Task), "sentinel@maykr/maykr-12");

    let notice = rule_set(&one_rule(&[
        r#"on = { change = "lease_expired" }"#,
        r#"by = ["system"]"#,
        r#"reaction = "notify_slayer""#,
    ]));
    let expired = change(Actor::Daemon, ChangeKind::LeaseExpired);
    assert_eq!(
        notice.match_change(&expired, &task, &held),
        [Reaction::NotifySlayer {
            bead: parsed("maykr-12"),
            kind: InboxKind::Notice
        }]
    );

    let stop = rule_set(&one_rule(&[
        r#"on = { change = "label_added", label = "abandon" }"#,
        r#"by = ["human"]"#,
        r#"reaction = "stop_session""#,
    ]));
    let abandoned = change(Actor::Slayer, label_added("abandon"));
    assert_eq!(
        stop.match_change(&abandoned, &task, &held),
        [Reaction::StopSession {
            bead: parsed("maykr-12")
        }]
    );
}

#[test]
fn a_hold_does_not_use_up_a_bound() {
    // The rule would wake the owner; held, it gives nothing, not even the
    // notice that ends its bound. That comes when the hold is gone.
    let bounded = rule_set(&one_rule(&[
        r#"on = { change = "comment_added" }"#,
        r#"by = ["human"]"#,
        r#"reaction = "summon""#,
        r#"target = { to = "owner" }"#,
        r#"reason = "The Slayer wrote.""#,
        r#"bound = { max = 1, then = "notify_slayer" }"#,
    ]));
    let task = owned(bead(BeadKind::Task), "sentinel@maykr/maykr-12");
    let comment = change(Actor::Slayer, comment_to(None));
    let spent = after_attempts("t", 1);
    let mut held = spent.clone();
    held.hold = true;
    assert_eq!(
        outcome(&bounded, &comment, &task, &held),
        Outcome::NotFired(WhyNot::Hold)
    );
    assert_eq!(
        outcome(&bounded, &comment, &task, &spent),
        Outcome::AfterBound(Reaction::NotifySlayer {
            bead: parsed("maykr-12"),
            kind: InboxKind::Notice
        })
    );
}

#[test]
fn a_notice_that_ends_in_a_summon_wakes_nobody_on_a_held_bead() {
    let set = rule_set(&one_rule(&[
        r#"on = { change = "lease_expired" }"#,
        r#"by = ["system"]"#,
        r#"reaction = "notify_slayer""#,
        r#"bound = { max = 1, then = "summon", target = { to = "coordinator" } }"#,
    ]));
    let task = owned(bead(BeadKind::Task), "sentinel@maykr/maykr-12");
    let expired = change(Actor::Daemon, ChangeKind::LeaseExpired);
    let mut held = after_attempts("t", 1);
    held.hold = true;
    assert_eq!(
        outcome(&set, &expired, &task, &held),
        Outcome::NotFired(WhyNot::Hold)
    );
    held.hold = false;
    assert!(matches!(
        outcome(&set, &expired, &task, &held),
        Outcome::AfterBound(Reaction::Summon { .. })
    ));
}

#[test]
fn a_hold_applied_to_an_owned_bead_stops_its_session() {
    // No rule says so: the set is empty.
    let set = rule_set("coordinator = \"uac\"\n");
    let hold = change(Actor::Slayer, label_added(STEER_HOLD));
    let stop = Reaction::StopSession {
        bead: parsed("maykr-12"),
    };
    let task = owned(bead(BeadKind::Task), "sentinel@maykr/maykr-12");
    for hold_in_effect in [true, false] {
        let mut context = context();
        context.hold = hold_in_effect;
        assert_eq!(
            set.match_change(&hold, &task, &context),
            std::slice::from_ref(&stop)
        );
        let explanation = set.explain(&hold, &task, &context);
        assert_eq!(explanation.core, std::slice::from_ref(&stop));
        assert!(explanation.rules.is_empty());
    }
    // Nobody works on a bead without an owner.
    assert_eq!(
        set.match_change(&hold, &bead(BeadKind::Task), &context()),
        []
    );
}

#[test]
fn only_the_slayer_applies_a_hold() {
    // Only the Slayer steers. The label from any other actor is not a hold,
    // and no agent stops another seat's session by writing it.
    let set = rule_set("coordinator = \"uac\"\n");
    let task = owned(bead(BeadKind::Task), "sentinel@maykr/maykr-12");
    for actor in [
        Actor::Daemon,
        agent("uac@maykr"),
        agent("sentinel@maykr/maykr-12"),
    ] {
        let label = change(actor, label_added(STEER_HOLD));
        assert_eq!(set.match_change(&label, &task, &context()), [], "{label:?}");
    }
}

#[test]
fn only_an_applied_hold_stops_a_session() {
    let set = rule_set("coordinator = \"uac\"\n");
    let task = owned(bead(BeadKind::Task), "sentinel@maykr/maykr-12");
    let mut held = context();
    held.hold = true;
    for what in [
        label_added(STEER_GO),
        label_added("hold"),
        ChangeKind::LabelRemoved {
            label: STEER_HOLD.to_owned(),
        },
        comment_to(None),
        ChangeKind::LeaseExpired,
    ] {
        let other = change(Actor::Slayer, what);
        assert_eq!(set.match_change(&other, &task, &held), [], "{other:?}");
    }
}

#[test]
fn the_stop_on_a_hold_comes_first_and_once() {
    let set = rule_set(
        r#"
        coordinator = "uac"

        [[rule]]
        id = "tell"
        on = { change = "label_added", label = "steer:hold" }
        by = ["human"]
        reaction = "notify_slayer"

        [[rule]]
        id = "stop-too"
        on = { change = "label_added", label = "steer:hold" }
        by = ["human"]
        reaction = "stop_session"
        "#,
    );
    let hold = change(Actor::Slayer, label_added(STEER_HOLD));
    let task = owned(bead(BeadKind::Task), "sentinel@maykr/maykr-12");
    assert_eq!(
        set.match_change(&hold, &task, &context()),
        [
            Reaction::StopSession {
                bead: parsed("maykr-12")
            },
            Reaction::NotifySlayer {
                bead: parsed("maykr-12"),
                kind: InboxKind::Notice
            },
        ]
    );
}
