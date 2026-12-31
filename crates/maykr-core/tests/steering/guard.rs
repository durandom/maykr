//! The write guard: what an actor that is not the Slayer may not write.

use maykr_core::steering::{
    ANSWER, Action, Guarded, Refusal, STEER_GO, STEER_HOLD, Steering, Write, is_reserved_metadata,
    key,
};
use maykr_core::{
    Actor, BeadError, BeadFilter, BeadId, BeadKind, BeadState, BeadStore, BeadUpdate, ChangeKind,
    ChangeSeq, Fact, NewBead, SeatAddress, SessionEnd,
};
use maykr_testkit::FakeBeadStore;

use super::{
    World, add, add_as, agent, all_changes, effective, go_from, parsed, refused, show, steer, t,
    world,
};

/// The actors that are not the Slayer.
fn others() -> [Actor; 3] {
    [
        agent("uac@maykr"),
        agent("sentinel@maykr/bead-2"),
        Actor::Daemon,
    ]
}

/// A world in which the Mission has a go.
fn approved() -> World {
    let mut w = world();
    steer(&mut w.store, Action::Go, &w.mission);
    w
}

// The reserved namespace.

#[test]
fn nobody_but_the_slayer_adds_a_label_of_the_reserved_namespace() {
    for actor in others() {
        for label in [
            STEER_GO,
            STEER_HOLD,
            "steer:anything",
            "STEER:GO",
            " steer:go",
        ] {
            let mut w = world();
            let before = all_changes(&w.store);
            assert_eq!(
                refused(w.store.add_label(&actor, &w.one, label, t(1))),
                Refusal::ReservedLabel {
                    label: label.to_owned()
                },
                "{label:?} by {actor}"
            );
            assert_eq!(all_changes(&w.store), before, "nothing is written");
        }
    }
}

#[test]
fn nobody_but_the_slayer_takes_a_label_of_the_reserved_namespace_off() {
    for actor in others() {
        let mut w = approved();
        steer(&mut w.store, Action::Hold, &w.mission);
        for label in [STEER_GO, STEER_HOLD] {
            assert_eq!(
                refused(w.store.remove_label(&actor, &w.mission, label, t(2))),
                Refusal::ReservedLabel {
                    label: label.to_owned()
                }
            );
        }
        let found = effective(&w.store, &w.one);
        assert!(found.go_in_effect() && found.hold_in_effect());
    }
}

#[test]
fn nobody_but_the_slayer_writes_the_metadata_steering_uses() {
    let keys = [
        key::GO_KIND,
        key::GO_TITLE,
        key::GO_DESCRIPTION,
        key::GO_ACCEPTANCE,
        key::GO_COVERS,
        "steer:later",
        "Steer:Go.Title",
        ANSWER,
    ];
    for actor in others() {
        for key in keys {
            let mut w = approved();
            let before = all_changes(&w.store);
            // Set, and with it a harmless entry: nothing of the update lands.
            let update = BeadUpdate::new()
                .set_metadata(key, "mine")
                .set_metadata("notes", "x");
            let reserved = Refusal::ReservedMetadata {
                key: key.to_owned(),
            };
            assert_eq!(
                refused(w.store.update(&actor, &w.mission, update, t(2))),
                reserved,
                "{key} by {actor}"
            );
            // Taken away.
            let update = BeadUpdate::new().remove_metadata(key);
            assert_eq!(
                refused(w.store.update(&actor, &w.mission, update, t(2))),
                reserved
            );
            assert_eq!(all_changes(&w.store), before);
        }
    }
}

#[test]
fn the_reserved_metadata_is_the_namespace_and_the_answer() {
    for key in [
        key::GO_TITLE,
        "steer:",
        "STEER:x",
        ANSWER,
        "Answer",
        " answer",
    ] {
        assert!(is_reserved_metadata(key), "{key:?}");
    }
    for key in [
        "notes", "head", "answers", "reply-to", "options", "priority",
    ] {
        assert!(!is_reserved_metadata(key), "{key:?}");
    }
}

#[test]
fn an_agent_cannot_widen_a_narrow_go_through_its_record() {
    let mut w = world();
    w.store
        .add_label(&Actor::Slayer, &w.mission, "risky", t(0))
        .unwrap();
    steer(&mut w.store, Action::Go, &w.mission);
    let uac = agent("uac@maykr");
    let later = add_as(
        &mut w.store,
        &uac,
        BeadKind::Task,
        "Add CI",
        Some(&w.mission),
    );
    let update = BeadUpdate::new().remove_metadata(key::GO_COVERS);
    refused(w.store.update(&uac, &w.mission, update, t(2)));
    let covers = format!("{} {later}", w.mission);
    let update = BeadUpdate::new().set_metadata(key::GO_COVERS, covers);
    refused(w.store.update(&uac, &w.mission, update, t(2)));
    assert!(!effective(&w.store, &later).go_in_effect());
}

#[test]
fn the_label_that_narrows_a_go_is_put_on_by_anyone_and_taken_off_by_the_slayer() {
    for actor in others() {
        let mut w = world();
        w.store
            .add_label(&actor, &w.mission, "risky", t(1))
            .unwrap();
        assert_eq!(
            refused(w.store.remove_label(&actor, &w.mission, "risky", t(2))),
            Refusal::NarrowLabel {
                label: "risky".to_owned()
            }
        );
        assert!(show(&w.store, &w.mission).labels.contains("risky"));
        w.store
            .remove_label(&Actor::Slayer, &w.mission, "risky", t(3))
            .unwrap();
        assert!(!show(&w.store, &w.mission).labels.contains("risky"));
    }
}

#[test]
fn the_guard_knows_the_label_a_project_configured() {
    let steering = Steering::with_narrow_label("needs-eyes");
    let mut store = Guarded::new(FakeBeadStore::new(), steering);
    assert_eq!(store.steering().narrow_label(), "needs-eyes");
    let bead = add(&mut store, BeadKind::Epic, "Ship it", None);
    let uac = agent("uac@maykr");
    for label in ["needs-eyes", "risky"] {
        store.add_label(&uac, &bead, label, t(1)).unwrap();
    }
    refused(store.remove_label(&uac, &bead, "needs-eyes", t(2)));
    store.remove_label(&uac, &bead, "risky", t(2)).unwrap();
}

#[test]
fn the_slayer_passes_every_write_that_is_not_a_fact() {
    let mut w = world();
    let slayer = Actor::Slayer;
    w.store
        .add_label(&slayer, &w.one, STEER_HOLD, t(1))
        .unwrap();
    w.store
        .remove_label(&slayer, &w.one, STEER_HOLD, t(2))
        .unwrap();
    steer(&mut w.store, Action::Go, &w.mission);
    let update = BeadUpdate::new()
        .title("Ship it all")
        .set_metadata(ANSWER, "approve")
        .set_metadata(key::GO_TITLE, "Ship it all");
    w.store.update(&slayer, &w.mission, update, t(3)).unwrap();
    w.store
        .add_dependency(&slayer, &w.one, &w.outside, t(4))
        .unwrap();
    w.store
        .remove_dependency(&slayer, &w.one, &w.outside, t(5))
        .unwrap();
    w.store.close(&slayer, &w.one, t(6)).unwrap();
    w.store.reopen(&slayer, &w.one, t(7)).unwrap();
    assert_eq!(show(&w.store, &w.one).state, BeadState::Open);
}

// Go is bound to content.

#[test]
fn nobody_but_the_slayer_changes_the_content_of_a_bead_that_carries_a_go() {
    let updates = [
        ("title", BeadUpdate::new().title("Ship something else")),
        ("description", BeadUpdate::new().description("Another aim.")),
        (
            "acceptance",
            BeadUpdate::new().acceptance("Nobody complains."),
        ),
    ];
    for actor in others() {
        for (field, update) in updates.clone() {
            let mut w = approved();
            let before = all_changes(&w.store);
            assert_eq!(
                refused(w.store.update(&actor, &w.mission, update, t(2))),
                Refusal::ApprovedContent {
                    bead: w.mission.clone(),
                    field
                },
                "{field} by {actor}"
            );
            assert_eq!(all_changes(&w.store), before);
            assert_eq!(effective(&w.store, &w.one).go, go_from(&w.mission));
        }
    }
}

#[test]
fn notes_comments_and_other_metadata_stay_allowed_on_it() {
    for actor in others() {
        let mut w = approved();
        let update = BeadUpdate::new()
            .set_metadata("notes", "Two tasks under way.")
            // The same texts again change nothing and are no rewrite.
            .title("Ship the skeleton")
            .description("What it is about.")
            .acceptance("The check is green.");
        w.store.update(&actor, &w.mission, update, t(2)).unwrap();
        w.store
            .comment(&actor, &w.mission, None, "Half way.", t(3))
            .unwrap();
        w.store.add_label(&actor, &w.mission, "docs", t(4)).unwrap();
        w.store
            .remove_label(&actor, &w.mission, "docs", t(5))
            .unwrap();
        assert_eq!(effective(&w.store, &w.one).go, go_from(&w.mission));
    }
}

#[test]
fn the_beads_below_an_approved_mission_may_be_rewritten() {
    let mut w = approved();
    let uac = agent("uac@maykr");
    let update = BeadUpdate::new()
        .title("Add the workspace and its lints")
        .description("Both.")
        .acceptance("Clippy is quiet.");
    w.store.update(&uac, &w.one, update, t(2)).unwrap();
    assert_eq!(effective(&w.store, &w.one).go, go_from(&w.mission));
}

#[test]
fn a_bead_without_a_go_may_be_rewritten() {
    let mut w = world();
    let update = BeadUpdate::new().title("Ship something else");
    w.store
        .update(&agent("pm@maykr"), &w.mission, update, t(2))
        .unwrap();
    assert_eq!(show(&w.store, &w.mission).title, "Ship something else");
}

#[test]
fn an_agent_cannot_bring_a_void_go_back_by_restoring_the_old_text() {
    let mut w = approved();
    let update = BeadUpdate::new().title("Ship something else");
    w.store
        .update(&Actor::Slayer, &w.mission, update, t(2))
        .unwrap();
    assert!(!effective(&w.store, &w.one).go_in_effect());
    let update = BeadUpdate::new().title("Ship the skeleton");
    refused(
        w.store
            .update(&agent("uac@maykr"), &w.mission, update, t(3)),
    );
    assert!(!effective(&w.store, &w.one).go_in_effect());
}

#[test]
fn a_hold_does_not_open_the_content_and_a_cleared_go_does() {
    let mut w = approved();
    steer(&mut w.store, Action::Hold, &w.mission);
    let uac = agent("uac@maykr");
    let update = BeadUpdate::new().title("Ship something else");
    refused(w.store.update(&uac, &w.mission, update.clone(), t(2)));
    steer(&mut w.store, Action::ClearGo, &w.mission);
    w.store.update(&uac, &w.mission, update, t(3)).unwrap();
}

// Closing and reopening.

#[test]
fn an_agent_neither_closes_nor_reopens_work() {
    for kind in [BeadKind::Epic, BeadKind::Task, BeadKind::Bug] {
        let mut w = approved();
        let bead = add(&mut w.store, kind, "Work", Some(&w.mission));
        let owner = agent(&format!("sentinel@maykr/{bead}"));
        assert_eq!(
            refused(w.store.close(&owner, &bead, t(2))),
            Refusal::CloseByAgent { bead: bead.clone() },
            "{kind}"
        );
        assert_eq!(show(&w.store, &bead).state, BeadState::Open);

        w.store.close(&Actor::Daemon, &bead, t(3)).unwrap();
        assert_eq!(
            refused(w.store.reopen(&owner, &bead, t(4))),
            Refusal::ReopenByAgent { bead: bead.clone() },
            "{kind}"
        );
        assert_eq!(show(&w.store, &bead).state, BeadState::Closed);
    }
}

#[test]
fn the_daemon_closes_and_reopens_work() {
    let mut w = approved();
    w.store.close(&Actor::Daemon, &w.one, t(2)).unwrap();
    assert_eq!(show(&w.store, &w.one).state, BeadState::Closed);
    w.store.reopen(&Actor::Daemon, &w.one, t(3)).unwrap();
    assert_eq!(show(&w.store, &w.one).state, BeadState::Open);
}

#[test]
fn an_agent_closes_a_bead_that_is_not_work() {
    for kind in [BeadKind::Idea, BeadKind::Decision, BeadKind::Tracker] {
        let mut w = world();
        let pm = agent("pm@maykr");
        let bead = add_as(&mut w.store, &pm, kind, "Not work", None);
        w.store.close(&pm, &bead, t(2)).unwrap();
        w.store.reopen(&pm, &bead, t(3)).unwrap();
    }
}

// Decisions.

#[test]
fn only_the_slayer_answers_a_decision() {
    let mut w = approved();
    let asker = agent("sentinel@maykr/bead-2");
    let decision = add_as(&mut w.store, &asker, BeadKind::Decision, "Which way?", None);
    // The asking seat says what it asks and where the answer shall go.
    let update = BeadUpdate::new()
        .set_metadata("options", "left, right")
        .set_metadata("recommendation", "left")
        .set_metadata("reply-to", "sentinel@maykr/bead-2");
    w.store.update(&asker, &decision, update, t(2)).unwrap();

    let answer = BeadUpdate::new().set_metadata(ANSWER, "left");
    for actor in [asker, agent("uac@maykr"), Actor::Daemon] {
        assert_eq!(
            refused(w.store.update(&actor, &decision, answer.clone(), t(3))),
            Refusal::ReservedMetadata {
                key: ANSWER.to_owned()
            },
            "{actor}"
        );
    }
    assert_eq!(show(&w.store, &decision).metadata.get(ANSWER), None);

    w.store
        .update(&Actor::Slayer, &decision, answer, t(4))
        .unwrap();
    let answered = show(&w.store, &decision);
    assert_eq!(
        answered.metadata.get(ANSWER).map(String::as_str),
        Some("left")
    );
}

// Dependencies.

#[test]
fn an_agent_sets_a_dependency_between_two_beads_of_one_approved_mission() {
    for actor in others() {
        let mut w = approved();
        w.store
            .add_dependency(&actor, &w.two, &w.one, t(2))
            .unwrap();
        assert!(show(&w.store, &w.two).dependencies.contains(&w.one));
        w.store
            .remove_dependency(&actor, &w.two, &w.one, t(3))
            .unwrap();
        assert!(show(&w.store, &w.two).dependencies.is_empty());
        // The bead that carries the go is inside its Mission too.
        w.store
            .add_dependency(&actor, &w.mission, &w.one, t(4))
            .unwrap();
    }
}

/// Expects both directions, adding and removing, to be refused.
fn no_dependency(w: &mut World, actor: &Actor, a: &BeadId, b: &BeadId) {
    for (bead, on) in [(a, b), (b, a)] {
        let wanted = Refusal::DependencyOutsideMission {
            bead: bead.clone(),
            on: on.clone(),
        };
        assert_eq!(
            refused(w.store.add_dependency(actor, bead, on, t(5))),
            wanted
        );
        assert_eq!(
            refused(w.store.remove_dependency(actor, bead, on, t(5))),
            wanted
        );
        assert!(show(&w.store, bead).dependencies.is_empty());
    }
}

/// Adds a dependency and takes it away again, both allowed.
fn dependency(w: &mut World, actor: &Actor, bead: &BeadId, on: &BeadId) {
    w.store.add_dependency(actor, bead, on, t(5)).unwrap();
    assert!(show(&w.store, bead).dependencies.contains(on));
    w.store.remove_dependency(actor, bead, on, t(6)).unwrap();
    assert!(show(&w.store, bead).dependencies.is_empty());
}

#[test]
fn a_plan_is_ordered_before_the_go() {
    // Scenario 1, step 6: "T2 depends on T1", before the Slayer approves.
    for actor in others() {
        let mut w = world();
        let (mission, one, two) = (w.mission.clone(), w.one.clone(), w.two.clone());
        dependency(&mut w, &actor, &two, &one);
        // The bead on top belongs to its own plan.
        dependency(&mut w, &actor, &mission, &one);
    }
}

#[test]
fn a_plan_below_an_approved_idea_is_ordered_and_not_tied_to_the_idea() {
    let mut store = Guarded::new(FakeBeadStore::new(), Steering::default());
    let idea = add(&mut store, BeadKind::Idea, "A factory", None);
    // The go on an idea covers the idea alone.
    steer(&mut store, Action::Go, &idea);
    let pm = agent("pm@maykr");
    let epic = add_as(&mut store, &pm, BeadKind::Epic, "Skeleton", Some(&idea));
    let other = add_as(&mut store, &pm, BeadKind::Epic, "Daemon", Some(&idea));
    let first = add_as(&mut store, &pm, BeadKind::Task, "Workspace", Some(&epic));
    let second = add_as(&mut store, &pm, BeadKind::Task, "Journal", Some(&other));

    // Two beads deep below the same topmost bead, in different epics.
    store.add_dependency(&pm, &second, &first, t(2)).unwrap();
    store.add_dependency(&pm, &other, &epic, t(2)).unwrap();
    store.remove_dependency(&pm, &other, &epic, t(3)).unwrap();
    assert!(show(&store, &second).dependencies.contains(&first));

    // The idea has a go, the plan has none.
    for (bead, on) in [(&idea, &epic), (&epic, &idea)] {
        refused(store.add_dependency(&pm, bead, on, t(4)));
    }
}

#[test]
fn a_dependency_before_the_go_does_not_leave_its_topmost_bead() {
    for actor in others() {
        let mut w = world();
        // `outside` lies below nothing: it is its own topmost bead.
        let (one, outside) = (w.one.clone(), w.outside.clone());
        no_dependency(&mut w, &actor, &one, &outside);
        let stray = add_as(&mut w.store, &actor, BeadKind::Task, "Stray", None);
        no_dependency(&mut w, &actor, &stray, &outside);
    }
}

#[test]
fn a_dependency_set_before_the_go_stays_when_the_go_comes() {
    let mut w = world();
    let uac = agent("uac@maykr");
    w.store.add_dependency(&uac, &w.two, &w.one, t(2)).unwrap();
    steer(&mut w.store, Action::Go, &w.mission);
    assert!(show(&w.store, &w.two).dependencies.contains(&w.one));
    // And inside the approved Mission it can still be taken away.
    w.store
        .remove_dependency(&uac, &w.two, &w.one, t(3))
        .unwrap();
}

#[test]
fn a_dependency_does_not_reach_out_of_the_mission() {
    for actor in others() {
        let mut w = approved();
        let (one, outside) = (w.one.clone(), w.outside.clone());
        no_dependency(&mut w, &actor, &one, &outside);
    }
}

#[test]
fn a_dependency_does_not_join_two_approved_missions() {
    let mut w = approved();
    let other = add(&mut w.store, BeadKind::Epic, "Another Mission", None);
    let theirs = add(&mut w.store, BeadKind::Task, "Their task", Some(&other));
    steer(&mut w.store, Action::Go, &other);
    let one = w.one.clone();
    no_dependency(&mut w, &agent("uac@maykr"), &one, &theirs);
}

#[test]
fn a_dependency_does_not_join_approved_work_and_work_without_a_go() {
    // A narrow go does not cover the bead that was added later: one bead
    // has a go in effect and the other has none, below the same Mission.
    let mut w = world();
    w.store
        .add_label(&Actor::Slayer, &w.mission, "risky", t(0))
        .unwrap();
    steer(&mut w.store, Action::Go, &w.mission);
    let uac = agent("uac@maykr");
    let later = add_as(
        &mut w.store,
        &uac,
        BeadKind::Task,
        "Add CI",
        Some(&w.mission),
    );
    let one = w.one.clone();
    no_dependency(&mut w, &uac, &one, &later);
}

#[test]
fn a_void_go_is_no_go_for_a_dependency() {
    // The Mission was rewritten after its go: nothing below it may run, so
    // its beads are a plan again and may be ordered.
    let mut w = approved();
    let update = BeadUpdate::new().title("Ship something else");
    w.store
        .update(&Actor::Slayer, &w.mission, update, t(2))
        .unwrap();
    assert!(!effective(&w.store, &w.one).go_in_effect());
    let (one, two, outside) = (w.one.clone(), w.two.clone(), w.outside.clone());
    dependency(&mut w, &agent("uac@maykr"), &two, &one);
    no_dependency(&mut w, &agent("uac@maykr"), &one, &outside);
}

// What stays allowed, and what the guard leaves to the store.

#[test]
fn an_agent_creates_beads_anywhere() {
    let mut w = approved();
    let uac = agent("uac@maykr");
    for parent in [None, Some(&w.mission), Some(&w.outside)] {
        for kind in BeadKind::ALL {
            let new = NewBead {
                parent: parent.cloned(),
                ..NewBead::new(*kind, "Something new")
            };
            w.store.create(&uac, new, t(2)).unwrap();
        }
    }
}

#[test]
fn an_agent_comments_assigns_claims_renews_and_releases() {
    let mut w = world();
    let uac = agent("uac@maykr");
    let seat: SeatAddress = parsed("sentinel@maykr/one");
    let sentinel = agent("sentinel@maykr/one");
    w.store
        .comment(&uac, &w.one, Some(&seat), "Yours.", t(1))
        .unwrap();
    w.store.assign(&uac, &w.one, &seat, t(2)).unwrap();
    let claim = w
        .store
        .claim(&sentinel, &w.one, &seat, t(600), t(3))
        .unwrap();
    w.store
        .renew(&sentinel, &w.one, claim, t(900), t(4))
        .unwrap();
    w.store.release(&sentinel, &w.one, claim, t(5)).unwrap();
}

#[test]
fn the_daemon_writes_evidence() {
    let mut w = approved();
    let update = BeadUpdate::new()
        .set_metadata("head", "0123456789abcdef0123456789abcdef01234567")
        .set_metadata("gate", "green");
    w.store
        .update(&Actor::Daemon, &w.one, update, t(2))
        .unwrap();
    w.store
        .update(
            &Actor::Daemon,
            &w.mission,
            BeadUpdate::new().set_metadata("attempt", "2"),
            t(3),
        )
        .unwrap();
}

// Facts from evidence.

#[test]
fn the_daemon_records_a_fact_and_it_shows_among_the_changes() {
    let mut w = approved();
    let before = all_changes(&w.store).len();
    let crashed = Fact::SessionEnded {
        seat: parsed("sentinel@maykr/bead-2"),
        end: SessionEnd::Crashed,
    };
    w.store
        .record_fact(&Actor::Daemon, &w.one, crashed, t(2))
        .unwrap();
    w.store
        .record_fact(&Actor::Daemon, &w.one, Fact::LeaseExpired, t(3))
        .unwrap();

    let changes = all_changes(&w.store);
    let new: Vec<_> = changes[before..]
        .iter()
        .map(|c| (&c.bead, &c.actor, c.at, &c.what))
        .collect();
    let ended = ChangeKind::SessionEnded {
        seat: parsed("sentinel@maykr/bead-2"),
        end: SessionEnd::Crashed,
    };
    assert_eq!(
        new,
        [
            (&w.one, &Actor::Daemon, t(2), &ended),
            (&w.one, &Actor::Daemon, t(3), &ChangeKind::LeaseExpired),
        ]
    );
}

#[test]
fn nobody_but_the_daemon_records_a_fact() {
    let facts = || {
        [
            Fact::SessionEnded {
                seat: parsed("sentinel@maykr/bead-2"),
                end: SessionEnd::Crashed,
            },
            Fact::LeaseExpired,
            Fact::TimerFired,
        ]
    };
    // The Slayer too: a fact is found, not willed.
    for actor in [
        Actor::Slayer,
        agent("uac@maykr"),
        agent("sentinel@maykr/bead-2"),
    ] {
        for fact in facts() {
            let mut w = approved();
            let before = all_changes(&w.store);
            assert_eq!(
                refused(w.store.record_fact(&actor, &w.one, fact, t(2))),
                Refusal::FactNotByDaemon {
                    actor: actor.clone()
                },
                "by {actor}"
            );
            assert_eq!(all_changes(&w.store), before, "nothing is written");
        }
    }
}

#[test]
fn a_fact_on_an_unknown_bead_is_not_found_for_the_daemon() {
    let mut w = world();
    let unknown: BeadId = parsed("no-such-bead");
    assert_eq!(
        w.store
            .record_fact(&Actor::Daemon, &unknown, Fact::TimerFired, t(1)),
        Err(BeadError::NotFound { id: unknown })
    );
}

#[test]
fn reading_goes_through_untouched() {
    let w = approved();
    assert_eq!(show(&w.store, &w.one).id, w.one);
    assert_eq!(w.store.list(&BeadFilter::default()).unwrap().len(), 4);
    assert_eq!(w.store.ready().unwrap().len(), 4);
    let all = w.store.changes_since(ChangeSeq(0)).unwrap();
    assert_eq!(w.store.changes_since(ChangeSeq(2)).unwrap(), all[2..]);
}

#[test]
fn an_unknown_bead_is_not_found_not_refused() {
    let mut w = world();
    let unknown: BeadId = parsed("no-such-bead");
    let not_found = Err(BeadError::NotFound {
        id: unknown.clone(),
    });
    for actor in [Actor::Slayer, agent("uac@maykr"), Actor::Daemon] {
        let update = BeadUpdate::new().title("x");
        assert_eq!(w.store.update(&actor, &unknown, update, t(1)), not_found);
        assert_eq!(w.store.close(&actor, &unknown, t(1)), not_found);
        assert_eq!(w.store.reopen(&actor, &unknown, t(1)), not_found);
        assert_eq!(
            w.store.add_dependency(&actor, &unknown, &w.one, t(1)),
            not_found
        );
        assert_eq!(
            w.store.add_dependency(&actor, &w.one, &unknown, t(1)),
            not_found
        );
    }
}

#[test]
fn the_guard_is_one_function_over_an_intended_write() {
    let w = approved();
    let steering = Steering::default();
    let uac = agent("uac@maykr");
    let label = Write::AddLabel {
        bead: &w.one,
        label: STEER_HOLD,
    };
    assert_eq!(
        steering.check(&w.store, &uac, &label),
        Err(BeadError::Refused(Refusal::ReservedLabel {
            label: STEER_HOLD.to_owned()
        }))
    );
    assert_eq!(steering.check(&w.store, &Actor::Slayer, &label), Ok(()));
    let close = Write::Close { bead: &w.one };
    assert!(steering.check(&w.store, &uac, &close).is_err());
    assert_eq!(steering.check(&w.store, &Actor::Daemon, &close), Ok(()));
    let comment = Write::Comment { bead: &w.one };
    assert_eq!(steering.check(&w.store, &uac, &comment), Ok(()));
    let fact = Write::RecordFact { bead: &w.one };
    assert!(steering.check(&w.store, &uac, &fact).is_err());
    assert!(steering.check(&w.store, &Actor::Slayer, &fact).is_err());
    assert_eq!(steering.check(&w.store, &Actor::Daemon, &fact), Ok(()));
}

#[test]
fn a_refusal_says_what_stood_in_the_way() {
    let bead: BeadId = parsed("maykr-12");
    let on: BeadId = parsed("maykr-13");
    let texts = [
        (
            Refusal::ReservedLabel {
                label: "steer:go".to_owned(),
            },
            "only the Slayer steers: the label steer:go is reserved",
        ),
        (
            Refusal::ReservedMetadata {
                key: "answer".to_owned(),
            },
            "only the Slayer steers: the metadata entry answer is reserved",
        ),
        (
            Refusal::NarrowLabel {
                label: "risky".to_owned(),
            },
            "only the Slayer takes the label risky off: it narrows what a go covers",
        ),
        (
            Refusal::ApprovedContent {
                bead: bead.clone(),
                field: "title",
            },
            "bead maykr-12 carries a go: only the Slayer changes its title",
        ),
        (
            Refusal::CloseByAgent { bead: bead.clone() },
            "an agent does not close work: it reports, and the daemon closes maykr-12 on evidence",
        ),
        (
            Refusal::ReopenByAgent { bead: bead.clone() },
            "an agent does not reopen work: maykr-12 stays closed",
        ),
        (
            Refusal::DependencyOutsideMission { bead, on },
            "maykr-12 and maykr-13 lie neither in one approved Mission nor, both without a go, \
             below one topmost bead: only the Slayer sets a dependency between them",
        ),
        (
            Refusal::FactNotByDaemon {
                actor: agent("uac@maykr"),
            },
            "only the daemon records a fact from evidence; uac@maykr may not",
        ),
    ];
    for (refusal, text) in texts {
        assert_eq!(refusal.to_string(), text);
        assert_eq!(BeadError::Refused(refusal).to_string(), text);
    }
}

// What the Slayer decided in a session.

#[test]
fn an_agent_writes_down_a_decision_and_nothing_else_that_steers() {
    let mut w = approved();
    let asker = agent("sentinel@maykr/bead-2");
    let decision = add_as(&mut w.store, &asker, BeadKind::Decision, "Which way?", None);
    let answer = || BeadUpdate::new().set_metadata(ANSWER, "left");
    let reserved = |key: &str| Refusal::ReservedMetadata {
        key: key.to_owned(),
    };

    // Not the daemon, not on work, no other entry, and not taken away.
    let daemon = w.store.decided(&Actor::Daemon, &decision, answer(), t(3));
    assert_eq!(refused(daemon), reserved(ANSWER));
    let task = w.one.clone();
    let on_work = w.store.decided(&asker, &task, answer(), t(3));
    assert_eq!(refused(on_work), reserved(ANSWER));
    let more = answer().set_metadata("steer:go.title", "x");
    let steers = w.store.decided(&asker, &decision, more, t(3));
    assert_eq!(refused(steers), reserved("steer:go.title"));
    let gone = BeadUpdate::new().remove_metadata(ANSWER);
    let gone = w.store.decided(&asker, &decision, gone, t(3));
    assert_eq!(refused(gone), reserved(ANSWER));

    w.store.decided(&asker, &decision, answer(), t(4)).unwrap();
    assert_eq!(show(&w.store, &decision).metadata[ANSWER], "left");
    w.store.close(&asker, &decision, t(5)).unwrap();
    // What is decided stays.
    let late = w.store.decided(&asker, &decision, answer(), t(6));
    assert_eq!(refused(late), reserved(ANSWER));
}
