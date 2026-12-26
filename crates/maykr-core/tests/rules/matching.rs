//! `match`: which rules a change fires, and what they give.

use maykr_core::rule::{Outcome, WhyNot};
use maykr_core::{
    Actor, ActorKind, BeadKind, ChangeKind, InboxKind, LandingResult, Reaction, Report, SessionEnd,
    Verdict, WaitingOn,
};

use crate::{
    HEAD, SUMMON, agent, bead, change, comment_to, context, done, label_added, labelled, one_rule,
    outcome, owned, parsed, rule_set, summon, summon_with, verdict,
};

const GO: &str = "steer:go";

#[test]
fn a_change_that_meets_a_rule_gives_its_reaction() {
    let set = rule_set(&one_rule(&SUMMON));
    let go = change(Actor::Slayer, label_added(GO));
    let woken = summon("pm@maykr", "t", "The Slayer said go.");
    assert_eq!(
        set.match_change(&go, &bead(BeadKind::Idea), &context()),
        std::slice::from_ref(&woken)
    );
    assert_eq!(
        outcome(&set, &go, &bead(BeadKind::Idea), &context()),
        Outcome::Fired(woken)
    );
}

#[test]
fn a_set_without_rules_gives_no_reaction() {
    let set = rule_set("coordinator = \"uac\"\n");
    let go = change(Actor::Slayer, label_added(GO));
    assert_eq!(set.match_change(&go, &bead(BeadKind::Idea), &context()), []);
}

#[test]
fn the_same_input_gives_the_same_reactions() {
    let set = rule_set(&one_rule(&SUMMON));
    let go = change(Actor::Slayer, label_added(GO));
    let first = set.explain(&go, &bead(BeadKind::Idea), &context());
    for _ in 0..3 {
        assert_eq!(set.explain(&go, &bead(BeadKind::Idea), &context()), first);
    }
}

#[test]
fn a_rule_reacts_to_its_change_only() {
    let set = rule_set(&one_rule(&SUMMON));
    for what in [
        label_added("steer:hold"),
        label_added("urgent"),
        ChangeKind::LabelRemoved {
            label: GO.to_owned(),
        },
        ChangeKind::Created {
            kind: BeadKind::Idea,
        },
    ] {
        let other = change(Actor::Slayer, what);
        assert_eq!(
            outcome(&set, &other, &bead(BeadKind::Idea), &context()),
            Outcome::NotFired(WhyNot::OtherChange),
            "{other:?}"
        );
        assert_eq!(
            set.match_change(&other, &bead(BeadKind::Idea), &context()),
            []
        );
    }
}

/// Whether a rule with the trigger `on` reacts to a change by the daemon.
fn reacts(on: &str, what: ChangeKind) -> bool {
    let set = rule_set(&one_rule(&[
        on,
        r#"by = ["system"]"#,
        r#"reaction = "notify_slayer""#,
    ]));
    let fact = change(Actor::Daemon, what);
    !set.match_change(&fact, &bead(BeadKind::Task), &context())
        .is_empty()
}

#[test]
fn a_trigger_without_narrowing_takes_every_change_of_its_name() {
    assert!(reacts(
        r#"on = { change = "label_added" }"#,
        label_added("urgent")
    ));
    assert!(reacts(
        r#"on = { change = "comment_added" }"#,
        comment_to(None)
    ));
    assert!(reacts(
        r#"on = { change = "comment_added" }"#,
        comment_to(Some("uac@maykr"))
    ));
    assert!(reacts(r#"on = { change = "session_ended" }"#, done(None)));
    assert!(reacts(
        r#"on = { change = "gate_verdict" }"#,
        verdict(Verdict::Red)
    ));
    assert!(reacts(
        r#"on = { change = "lease_expired" }"#,
        ChangeKind::LeaseExpired
    ));
    assert!(!reacts(
        r#"on = { change = "lease_expired" }"#,
        ChangeKind::TimerFired
    ));
}

#[test]
fn a_trigger_narrows_by_field() {
    let on = r#"on = { change = "field_set", field = "metadata.answer" }"#;
    let set_field = |field: &str| ChangeKind::FieldSet {
        field: field.to_owned(),
        before: None,
        after: Some("approve".to_owned()),
    };
    assert!(reacts(on, set_field("metadata.answer")));
    assert!(!reacts(on, set_field("title")));
    assert!(!reacts(on, set_field("answer")));
}

#[test]
fn a_trigger_narrows_by_addressee() {
    let addressed = r#"on = { change = "comment_added", addressed = true }"#;
    assert!(reacts(addressed, comment_to(Some("uac@maykr"))));
    assert!(!reacts(addressed, comment_to(None)));
    let plain = r#"on = { change = "comment_added", addressed = false }"#;
    assert!(reacts(plain, comment_to(None)));
    assert!(!reacts(plain, comment_to(Some("uac@maykr"))));
}

#[test]
fn a_trigger_narrows_by_how_a_session_ended() {
    let crashed = ChangeKind::SessionEnded {
        seat: parsed("sentinel@maykr/maykr-12"),
        end: SessionEnd::Crashed,
    };
    let waiting = ChangeKind::SessionEnded {
        seat: parsed("sentinel@maykr/maykr-12"),
        end: SessionEnd::Reported {
            report: Report::Waiting {
                on: WaitingOn::Slayer,
            },
        },
    };
    let gave_up = ChangeKind::SessionEnded {
        seat: parsed("sentinel@maykr/maykr-12"),
        end: SessionEnd::Reported {
            report: Report::GaveUp {
                reason: "no way".to_owned(),
            },
        },
    };
    let ends = [
        ("crashed", crashed),
        ("done", done(Some(HEAD))),
        ("waiting", waiting),
        ("gave_up", gave_up),
    ];
    for (wanted, _) in &ends {
        let on = format!(r#"on = {{ change = "session_ended", end = "{wanted}" }}"#);
        for (name, what) in &ends {
            assert_eq!(reacts(&on, what.clone()), wanted == name, "{wanted} {name}");
        }
    }
}

#[test]
fn a_trigger_narrows_by_whether_a_session_reported_a_head() {
    let on = |head| format!(r#"on = {{ change = "session_ended", end = "done", head = {head} }}"#);
    assert!(reacts(&on(true), done(Some(HEAD))));
    assert!(!reacts(&on(true), done(None)));
    assert!(reacts(&on(false), done(None)));
    assert!(!reacts(&on(false), done(Some(HEAD))));
}

#[test]
fn a_trigger_narrows_by_verdict_and_by_landing_result() {
    let red = r#"on = { change = "gate_verdict", verdict = "red" }"#;
    assert!(reacts(red, verdict(Verdict::Red)));
    assert!(!reacts(red, verdict(Verdict::Green)));

    let result = |result| ChangeKind::LandingResult { result };
    let landed = LandingResult::Landed {
        commit: parsed(HEAD),
    };
    let conflict = r#"on = { change = "landing_result", result = "conflict" }"#;
    assert!(reacts(conflict, result(LandingResult::Conflict)));
    assert!(!reacts(conflict, result(LandingResult::Refused)));
    assert!(!reacts(conflict, result(landed.clone())));
    let on_landed = r#"on = { change = "landing_result", result = "landed" }"#;
    assert!(reacts(on_landed, result(landed)));
}

#[test]
fn a_rule_reacts_to_its_kinds_of_actor_only() {
    let set = rule_set(&one_rule(&SUMMON));
    let idea = bead(BeadKind::Idea);
    for (actor, kind) in [
        (Actor::Daemon, ActorKind::System),
        (agent("uac@maykr"), ActorKind::Agent),
    ] {
        let go = change(actor, label_added(GO));
        assert_eq!(
            outcome(&set, &go, &idea, &context()),
            Outcome::NotFired(WhyNot::ActorKind { actor: kind })
        );
    }

    let both = rule_set(&summon_with(&["by"], &[r#"by = ["human", "system"]"#]));
    for actor in [Actor::Slayer, Actor::Daemon] {
        let go = change(actor, label_added(GO));
        assert_eq!(both.match_change(&go, &idea, &context()).len(), 1);
    }
}

#[test]
fn a_rule_can_ask_for_the_role_of_the_agent() {
    let set = rule_set(&one_rule(&[
        r#"on = { change = "assigned" }"#,
        r#"by = ["agent"]"#,
        r#"role = "uac""#,
        r#"reaction = "summon""#,
        r#"target = { to = "addressee" }"#,
        r#"reason = "This bead was handed to your seat.""#,
        r#"bound = { max = 3, then = "notify_slayer" }"#,
    ]));
    let assigned = ChangeKind::Assigned {
        seat: parsed("sentinel@maykr/maykr-12"),
    };
    let task = bead(BeadKind::Task);
    let by_uac = change(agent("uac@maykr"), assigned.clone());
    assert_eq!(
        set.match_change(&by_uac, &task, &context()),
        [summon(
            "sentinel@maykr/maykr-12",
            "t",
            "This bead was handed to your seat."
        )]
    );
    let by_pm = change(agent("pm@maykr"), assigned);
    assert_eq!(
        outcome(&set, &by_pm, &task, &context()),
        Outcome::NotFired(WhyNot::ActorRole)
    );
}

#[test]
fn a_rule_applies_to_its_kinds_of_bead_only() {
    let set = rule_set(&summon_with(
        &[],
        &[r#"bead = { kinds = ["epic", "task"] }"#],
    ));
    let go = change(Actor::Slayer, label_added(GO));
    for kind in [BeadKind::Epic, BeadKind::Task] {
        assert_eq!(set.match_change(&go, &bead(kind), &context()).len(), 1);
    }
    for kind in [
        BeadKind::Idea,
        BeadKind::Bug,
        BeadKind::Decision,
        BeadKind::Tracker,
    ] {
        assert_eq!(
            outcome(&set, &go, &bead(kind), &context()),
            Outcome::NotFired(WhyNot::BeadKind { kind })
        );
    }
}

#[test]
fn a_rule_can_ask_for_labels_present_and_absent() {
    let set = rule_set(&summon_with(
        &[],
        &[r#"bead = { labels = ["planned", "small"], without_labels = ["draft"] }"#],
    ));
    let go = change(Actor::Slayer, label_added(GO));
    let fits = labelled(labelled(bead(BeadKind::Task), "planned"), "small");
    assert_eq!(set.match_change(&go, &fits, &context()).len(), 1);
    assert_eq!(
        outcome(
            &set,
            &go,
            &labelled(bead(BeadKind::Task), "planned"),
            &context()
        ),
        Outcome::NotFired(WhyNot::LabelMissing {
            label: "small".to_owned()
        })
    );
    assert_eq!(
        outcome(&set, &go, &labelled(fits, "draft"), &context()),
        Outcome::NotFired(WhyNot::LabelPresent {
            label: "draft".to_owned()
        })
    );
}

#[test]
fn a_rule_can_ask_for_an_owner_or_for_none() {
    let go = change(Actor::Slayer, label_added(GO));
    let free = bead(BeadKind::Task);
    let taken = owned(bead(BeadKind::Task), "sentinel@maykr/maykr-12");

    let wants_owner = rule_set(&summon_with(&[], &["bead = { owned = true }"]));
    assert_eq!(wants_owner.match_change(&go, &taken, &context()).len(), 1);
    assert_eq!(
        outcome(&wants_owner, &go, &free, &context()),
        Outcome::NotFired(WhyNot::NotOwned)
    );

    let wants_none = rule_set(&summon_with(&[], &["bead = { owned = false }"]));
    assert_eq!(wants_none.match_change(&go, &free, &context()).len(), 1);
    assert_eq!(
        outcome(&wants_none, &go, &taken, &context()),
        Outcome::NotFired(WhyNot::Owned)
    );
}

#[test]
fn the_preconditions_are_checked_against_the_context() {
    let go = change(Actor::Slayer, label_added(GO));
    let task = bead(BeadKind::Task);
    let set = rule_set(&summon_with(
        &[],
        &[r#"require = ["go", "no_hold", "ready", "not_owned"]"#],
    ));
    assert_eq!(set.match_change(&go, &task, &context()).len(), 1);

    let mut no_go = context();
    no_go.go = false;
    assert_eq!(
        outcome(&set, &go, &task, &no_go),
        Outcome::NotFired(WhyNot::NoGo)
    );
    let mut held = context();
    held.hold = true;
    assert_eq!(
        outcome(&set, &go, &task, &held),
        Outcome::NotFired(WhyNot::Hold)
    );
    let mut blocked = context();
    blocked.ready = false;
    assert_eq!(
        outcome(&set, &go, &task, &blocked),
        Outcome::NotFired(WhyNot::NotReady)
    );
    assert_eq!(
        outcome(
            &set,
            &go,
            &owned(task.clone(), "sentinel@maykr/maykr-12"),
            &context()
        ),
        Outcome::NotFired(WhyNot::Owned)
    );

    // A rule that requires nothing does not look at go or at readiness.
    let free = rule_set(&one_rule(&SUMMON));
    blocked.go = false;
    assert_eq!(free.match_change(&go, &task, &blocked).len(), 1);
}

#[test]
fn a_named_role_is_woken_in_its_seat_for_the_project_or_for_the_bead() {
    let go = change(Actor::Slayer, label_added(GO));
    let per_bead = rule_set(&summon_with(
        &["target"],
        &[r#"target = { to = "role", role = "sentinel", scope = "bead" }"#],
    ));
    assert_eq!(
        per_bead.match_change(&go, &bead(BeadKind::Task), &context()),
        [summon(
            "sentinel@maykr/maykr-12",
            "t",
            "The Slayer said go."
        )]
    );

    let per_project = rule_set(&one_rule(&SUMMON));
    let mut other = context();
    other.project = parsed("orrery");
    assert_eq!(
        per_project.match_change(&go, &bead(BeadKind::Task), &other),
        [summon("pm@orrery", "t", "The Slayer said go.")]
    );
}

#[test]
fn the_coordinating_role_is_the_one_the_file_names() {
    let text = summon_with(&["target"], &[r#"target = { to = "coordinator" }"#]);
    let go = change(Actor::Slayer, label_added(GO));
    assert_eq!(
        rule_set(&text).match_change(&go, &bead(BeadKind::Epic), &context()),
        [summon("uac@maykr", "t", "The Slayer said go.")]
    );
    let renamed = text.replace("coordinator = \"uac\"", "coordinator = \"marshal\"");
    assert_eq!(
        rule_set(&renamed).match_change(&go, &bead(BeadKind::Epic), &context()),
        [summon("marshal@maykr", "t", "The Slayer said go.")]
    );
}

#[test]
fn the_owner_is_woken_in_the_seat_that_owns_the_bead() {
    let set = rule_set(&summon_with(&["target"], &[r#"target = { to = "owner" }"#]));
    let go = change(Actor::Slayer, label_added(GO));
    assert_eq!(
        set.match_change(&go, &owned(bead(BeadKind::Idea), "pm@maykr"), &context()),
        [summon("pm@maykr", "t", "The Slayer said go.")]
    );
    assert_eq!(
        outcome(&set, &go, &bead(BeadKind::Idea), &context()),
        Outcome::NotFired(WhyNot::NotOwned)
    );
}

#[test]
fn the_addressee_is_the_seat_a_comment_or_an_assignment_names() {
    let post = [
        r#"on = { change = "comment_added" }"#,
        r#"by = ["human", "agent"]"#,
        r#"reaction = "summon""#,
        r#"target = { to = "addressee" }"#,
        r#"reason = "A comment is addressed to your seat.""#,
        r#"bound = { max = 3, then = "notify_slayer" }"#,
    ];
    let set = rule_set(&one_rule(&post));
    let task = bead(BeadKind::Task);
    for actor in [Actor::Slayer, agent("sentinel@maykr/maykr-12")] {
        let addressed = change(actor.clone(), comment_to(Some("uac@maykr")));
        assert_eq!(
            set.match_change(&addressed, &task, &context()),
            [summon(
                "uac@maykr",
                "t",
                "A comment is addressed to your seat."
            )]
        );
        let plain = change(actor, comment_to(None));
        assert_eq!(
            outcome(&set, &plain, &task, &context()),
            Outcome::NotFired(WhyNot::NoAddressee)
        );
    }

    let mut assign = post;
    assign[0] = r#"on = { change = "assigned" }"#;
    let set = rule_set(&one_rule(&assign));
    let assigned = change(
        agent("uac@maykr"),
        ChangeKind::Assigned {
            seat: parsed("sentinel@maykr/maykr-12"),
        },
    );
    assert_eq!(
        set.match_change(&assigned, &task, &context()),
        [summon(
            "sentinel@maykr/maykr-12",
            "t",
            "A comment is addressed to your seat."
        )]
    );
}

#[test]
fn a_seat_can_be_read_from_the_metadata_of_the_bead() {
    let set = rule_set(&summon_with(
        &["target"],
        &[r#"target = { to = "metadata", key = "reply-to" }"#],
    ));
    let go = change(Actor::Slayer, label_added(GO));
    let mut decision = bead(BeadKind::Decision);
    let no_seat = Outcome::NotFired(WhyNot::NoSeat {
        key: "reply-to".to_owned(),
    });
    assert_eq!(outcome(&set, &go, &decision, &context()), no_seat);

    decision
        .metadata
        .insert("reply-to".to_owned(), "the uac".to_owned());
    assert_eq!(outcome(&set, &go, &decision, &context()), no_seat);

    decision
        .metadata
        .insert("reply-to".to_owned(), "uac@maykr".to_owned());
    assert_eq!(
        set.match_change(&go, &decision, &context()),
        [summon("uac@maykr", "t", "The Slayer said go.")]
    );
}

#[test]
fn the_gate_runs_for_the_head_a_session_reported() {
    let set = rule_set(&one_rule(&[
        r#"on = { change = "session_ended", end = "done" }"#,
        r#"by = ["system"]"#,
        r#"reaction = "run_gate""#,
    ]));
    let task = owned(bead(BeadKind::Task), "sentinel@maykr/maykr-12");
    let reported = change(Actor::Daemon, done(Some(HEAD)));
    assert_eq!(
        set.match_change(&reported, &task, &context()),
        [Reaction::RunGate {
            bead: parsed("maykr-12"),
            head: parsed(HEAD)
        }]
    );
    // Done without a head: there is nothing to gate.
    let no_head = change(Actor::Daemon, done(None));
    assert_eq!(
        outcome(&set, &no_head, &task, &context()),
        Outcome::NotFired(WhyNot::NoHead)
    );
}

#[test]
fn the_head_of_a_green_verdict_lands() {
    let set = rule_set(&one_rule(&[
        r#"on = { change = "gate_verdict", verdict = "green" }"#,
        r#"by = ["system"]"#,
        r#"reaction = "land""#,
    ]));
    let task = owned(bead(BeadKind::Task), "sentinel@maykr/maykr-12");
    let green = change(Actor::Daemon, verdict(Verdict::Green));
    assert_eq!(
        set.match_change(&green, &task, &context()),
        [Reaction::Land {
            bead: parsed("maykr-12"),
            head: parsed(HEAD)
        }]
    );
    let red = change(Actor::Daemon, verdict(Verdict::Red));
    assert_eq!(set.match_change(&red, &task, &context()), []);
}

#[test]
fn a_rule_can_stop_the_session_or_notify_the_slayer() {
    let stop = rule_set(&one_rule(&[
        r#"on = { change = "label_added", label = "abandon" }"#,
        r#"by = ["human"]"#,
        r#"reaction = "stop_session""#,
    ]));
    let abandoned = change(Actor::Slayer, label_added("abandon"));
    assert_eq!(
        stop.match_change(&abandoned, &bead(BeadKind::Task), &context()),
        [Reaction::StopSession {
            bead: parsed("maykr-12")
        }]
    );

    let notice = rule_set(&one_rule(&[
        r#"on = { change = "lease_expired" }"#,
        r#"by = ["system"]"#,
        r#"reaction = "notify_slayer""#,
    ]));
    let expired = change(Actor::Daemon, ChangeKind::LeaseExpired);
    assert_eq!(
        notice.match_change(&expired, &bead(BeadKind::Task), &context()),
        [Reaction::NotifySlayer {
            bead: parsed("maykr-12"),
            kind: InboxKind::Notice
        }]
    );
}

const TWO_RULES: &str = r#"
coordinator = "uac"

[[rule]]
id = "second-in-the-alphabet"
on = { change = "label_added", label = "steer:go" }
by = ["human"]
reaction = "summon"
target = { to = "coordinator" }
reason = "Go was said."
bound = { max = 3, then = "notify_slayer" }

[[rule]]
id = "first-in-the-alphabet"
on = { change = "label_added" }
by = ["human"]
bead = { kinds = ["idea"] }
reaction = "summon"
target = { to = "role", role = "pm", scope = "project" }
reason = "A label was added."
bound = { max = 3, then = "notify_slayer" }
"#;

#[test]
fn the_reactions_come_in_the_order_of_the_rule_file() {
    let set = rule_set(TWO_RULES);
    let go = change(Actor::Slayer, label_added(GO));
    assert_eq!(
        set.match_change(&go, &bead(BeadKind::Idea), &context()),
        [
            summon("uac@maykr", "second-in-the-alphabet", "Go was said."),
            summon("pm@maykr", "first-in-the-alphabet", "A label was added."),
        ]
    );
    // Each rule is judged by itself.
    assert_eq!(
        set.match_change(&go, &bead(BeadKind::Epic), &context()),
        [summon(
            "uac@maykr",
            "second-in-the-alphabet",
            "Go was said."
        )]
    );
}

#[test]
fn two_rules_that_ask_for_the_very_same_thing_give_it_once() {
    let notice = [
        r#"on = { change = "lease_expired" }"#,
        r#"by = ["system"]"#,
        r#"reaction = "notify_slayer""#,
    ];
    let mut text = one_rule(&notice);
    text.push_str("\n[[rule]]\nid = \"again\"\n");
    text.push_str(&notice.join("\n"));
    let set = rule_set(&text);
    let expired = change(Actor::Daemon, ChangeKind::LeaseExpired);
    let explanation = set.explain(&expired, &bead(BeadKind::Task), &context());
    assert!(
        explanation
            .rules
            .iter()
            .all(|rule| matches!(rule.outcome, Outcome::Fired(_)))
    );
    assert_eq!(
        explanation.reactions(),
        [Reaction::NotifySlayer {
            bead: parsed("maykr-12"),
            kind: InboxKind::Notice
        }]
    );
}
