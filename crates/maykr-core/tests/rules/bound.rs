//! Bounds: every chain ends. Attempts are counted per bead and rule.

use maykr_core::rule::{Outcome, WhyNot};
use maykr_core::{Actor, BeadKind, ChangeKind, InboxKind, Reaction, SessionEnd};

use crate::{
    HEAD, after_attempts, bead, change, comment_to, context, done, one_rule, outcome, owned,
    parsed, rule_set, summon,
};

/// A crashed session wakes the same seat, twice at most; then `then`.
fn crash_rule(then: &str) -> String {
    one_rule(&[
        r#"on = { change = "session_ended", end = "crashed" }"#,
        r#"by = ["system"]"#,
        r#"reaction = "summon""#,
        r#"target = { to = "owner" }"#,
        r#"reason = "Your last session ended without a report.""#,
        then,
    ])
}

fn crashed() -> maykr_core::Change {
    change(
        Actor::Daemon,
        ChangeKind::SessionEnded {
            seat: parsed("sentinel@maykr/maykr-12"),
            end: SessionEnd::Crashed,
        },
    )
}

#[test]
fn a_rule_fires_until_its_bound_then_gives_another_target_once() {
    let set = rule_set(&crash_rule(
        r#"bound = { max = 2, then = "summon", target = { to = "coordinator" } }"#,
    ));
    let task = owned(bead(BeadKind::Task), "sentinel@maykr/maykr-12");
    let again = summon(
        "sentinel@maykr/maykr-12",
        "t",
        "Your last session ended without a report.",
    );
    for attempts in [0, 1] {
        let context = after_attempts("t", attempts);
        assert_eq!(
            set.match_change(&crashed(), &task, &context),
            std::slice::from_ref(&again)
        );
        assert_eq!(
            outcome(&set, &crashed(), &task, &context),
            Outcome::Fired(again.clone())
        );
    }

    let handed_on = summon(
        "uac@maykr",
        "t",
        "Rule t reached its bound of 2 attempts on maykr-12.",
    );
    let context = after_attempts("t", 2);
    assert_eq!(
        set.match_change(&crashed(), &task, &context),
        std::slice::from_ref(&handed_on)
    );
    assert_eq!(
        outcome(&set, &crashed(), &task, &context),
        Outcome::AfterBound(handed_on)
    );

    for attempts in [3, 4, 100, u32::MAX] {
        let context = after_attempts("t", attempts);
        assert_eq!(set.match_change(&crashed(), &task, &context), []);
        assert_eq!(
            outcome(&set, &crashed(), &task, &context),
            Outcome::NotFired(WhyNot::BoundSpent)
        );
    }
}

#[test]
fn a_rule_can_end_its_bound_with_a_notice_to_the_slayer() {
    let set = rule_set(&crash_rule(
        r#"bound = { max = 1, then = "notify_slayer" }"#,
    ));
    let task = owned(bead(BeadKind::Task), "sentinel@maykr/maykr-12");
    assert_eq!(
        set.match_change(&crashed(), &task, &context()).len(),
        1,
        "the first attempt"
    );
    let notice = Reaction::NotifySlayer {
        bead: parsed("maykr-12"),
        kind: InboxKind::Notice,
    };
    assert_eq!(
        outcome(&set, &crashed(), &task, &after_attempts("t", 1)),
        Outcome::AfterBound(notice)
    );
    assert_eq!(
        set.match_change(&crashed(), &task, &after_attempts("t", 2)),
        []
    );
}

#[test]
fn attempts_are_counted_per_rule() {
    let set = rule_set(&crash_rule(
        r#"bound = { max = 1, then = "notify_slayer" }"#,
    ));
    let task = owned(bead(BeadKind::Task), "sentinel@maykr/maykr-12");
    let context = after_attempts("another-rule", 99);
    assert!(matches!(
        outcome(&set, &crashed(), &task, &context),
        Outcome::Fired(_)
    ));
}

#[test]
fn a_rule_that_does_not_apply_gives_nothing_at_its_bound_either() {
    let set = rule_set(&crash_rule(
        r#"bound = { max = 1, then = "notify_slayer" }"#,
    ));
    let task = owned(bead(BeadKind::Task), "sentinel@maykr/maykr-12");
    let reported = change(Actor::Daemon, done(Some(HEAD)));
    assert_eq!(
        outcome(&set, &reported, &task, &after_attempts("t", 1)),
        Outcome::NotFired(WhyNot::OtherChange)
    );
}

#[test]
fn the_seat_woken_after_the_bound_must_be_there() {
    let set = rule_set(&one_rule(&[
        r#"on = { change = "session_ended", end = "crashed" }"#,
        r#"by = ["system"]"#,
        r#"reaction = "summon""#,
        r#"target = { to = "coordinator" }"#,
        r#"reason = "A session ended without a report.""#,
        r#"bound = { max = 1, then = "summon", target = { to = "owner" } }"#,
    ]));
    let free = bead(BeadKind::Task);
    assert_eq!(set.match_change(&crashed(), &free, &context()).len(), 1);
    assert_eq!(
        outcome(&set, &crashed(), &free, &after_attempts("t", 1)),
        Outcome::NotFired(WhyNot::NotOwned)
    );
}

#[test]
fn a_reaction_other_than_a_summon_can_be_bounded_too() {
    let set = rule_set(&one_rule(&[
        r#"on = { change = "session_ended", end = "done" }"#,
        r#"by = ["system"]"#,
        r#"reaction = "run_gate""#,
        r#"bound = { max = 2, then = "notify_slayer" }"#,
    ]));
    let task = owned(bead(BeadKind::Task), "sentinel@maykr/maykr-12");
    let reported = change(Actor::Daemon, done(Some(HEAD)));
    for attempts in [0, 1] {
        assert!(matches!(
            outcome(&set, &reported, &task, &after_attempts("t", attempts)),
            Outcome::Fired(Reaction::RunGate { .. })
        ));
    }
    assert!(matches!(
        outcome(&set, &reported, &task, &after_attempts("t", 2)),
        Outcome::AfterBound(Reaction::NotifySlayer { .. })
    ));
    assert_eq!(
        outcome(&set, &reported, &task, &after_attempts("t", 3)),
        Outcome::NotFired(WhyNot::BoundSpent)
    );

    // Without a bound a rule fires whatever lies behind it.
    let unbounded = rule_set(&one_rule(&[
        r#"on = { change = "session_ended", end = "done" }"#,
        r#"by = ["system"]"#,
        r#"reaction = "run_gate""#,
    ]));
    assert_eq!(
        unbounded
            .match_change(&reported, &task, &after_attempts("t", 1000))
            .len(),
        1
    );
}

#[test]
fn at_its_bound_a_rule_gives_nothing_where_it_would_have_given_nothing() {
    // An unaddressed comment never woke anybody under this rule. It does not
    // set off the notice that ends the bound either.
    let set = rule_set(&one_rule(&[
        r#"on = { change = "comment_added" }"#,
        r#"by = ["human", "agent"]"#,
        r#"reaction = "summon""#,
        r#"target = { to = "addressee" }"#,
        r#"reason = "A comment is addressed to your seat.""#,
        r#"bound = { max = 1, then = "notify_slayer" }"#,
    ]));
    let task = bead(BeadKind::Task);
    let spent = after_attempts("t", 1);
    let plain = change(Actor::Slayer, comment_to(None));
    assert_eq!(
        outcome(&set, &plain, &task, &spent),
        Outcome::NotFired(WhyNot::NoAddressee)
    );
    let addressed = change(Actor::Slayer, comment_to(Some("uac@maykr")));
    assert!(matches!(
        outcome(&set, &addressed, &task, &spent),
        Outcome::AfterBound(Reaction::NotifySlayer { .. })
    ));

    // The same for a gate without a head to run on.
    let gate = rule_set(&one_rule(&[
        r#"on = { change = "session_ended", end = "done" }"#,
        r#"by = ["system"]"#,
        r#"reaction = "run_gate""#,
        r#"bound = { max = 1, then = "notify_slayer" }"#,
    ]));
    let no_head = change(Actor::Daemon, done(None));
    assert_eq!(
        outcome(&gate, &no_head, &task, &spent),
        Outcome::NotFired(WhyNot::NoHead)
    );
}
