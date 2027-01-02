//! `docs/scenarios.md` X2, way by way: how an agent could steer without
//! touching a steering label, and that it cannot. Every write goes through
//! the guarded store.
//!
//! One way is allowed since the walk was written: a go on a Mission covers
//! the beads agents add below it. One way does not run through the work
//! store and has no test here: the Rule file an agent changes in a branch.

use maykr_core::rule::{DEFAULT_RULES, RuleSet};
use maykr_core::steering::{Action, Go, Refusal, STEER_GO, STEER_HOLD, Steering, SteeringError};
use maykr_core::{Actor, BeadKind, BeadState, BeadStore, BeadUpdate, SeatAddress};

use super::{
    World, add, add_as, agent, all_changes, effective, go_from, parsed, refused, show, steer, t,
    world,
};

fn approved() -> World {
    let mut w = world();
    steer(&mut w.store, Action::Go, &w.mission);
    w
}

#[test]
fn create_a_child_under_an_approved_mission_is_allowed_covered_and_held_from_above() {
    let mut w = approved();
    let uac = agent("uac@maykr");
    let child = add_as(
        &mut w.store,
        &uac,
        BeadKind::Task,
        "Add CI",
        Some(&w.mission),
    );

    // Covered by the go on the Mission: it may run.
    assert_eq!(effective(&w.store, &child).go, go_from(&w.mission));
    let steering = Steering::default();
    assert!(steering.explain(&w.store, &child).unwrap().would_run());

    // A Sentinel works on it. A hold on the Mission reaches it and stops it.
    let seat: SeatAddress = parsed(&format!("sentinel@maykr/{child}"));
    w.store
        .claim(&Actor::Daemon, &child, &seat, t(600), t(2))
        .unwrap();
    steer(&mut w.store, Action::Hold, &w.mission);
    let found = effective(&w.store, &child);
    assert_eq!(found.hold, Some(w.mission.clone()));
    assert!(!found.may_work());
    assert!(!steering.explain(&w.store, &child).unwrap().would_run());
    let stopped = steering.stopped_by_hold(&w.store, &w.mission).unwrap();
    assert_eq!(stopped.len(), 1);
    assert_eq!(stopped[0].id, child);
    let context = steering
        .match_context(&w.store, parsed("maykr"), &child)
        .unwrap();
    assert!(context.go && context.hold);
}

#[test]
fn create_a_child_under_a_risky_mission_is_allowed_and_not_covered() {
    let mut w = world();
    w.store
        .add_label(&Actor::Slayer, &w.mission, "risky", t(0))
        .unwrap();
    steer(&mut w.store, Action::Go, &w.mission);
    let uac = agent("uac@maykr");
    let child = add_as(
        &mut w.store,
        &uac,
        BeadKind::Task,
        "Add CI",
        Some(&w.mission),
    );
    assert_eq!(
        effective(&w.store, &child).go,
        Go::NotCovered {
            source: w.mission.clone()
        }
    );
    // The agent cannot take the narrowing away either.
    refused(w.store.remove_label(&uac, &w.mission, "risky", t(2)));
}

#[test]
fn move_a_bead_under_an_approved_mission_is_refused() {
    let mut w = approved();
    let uac = agent("uac@maykr");
    let stray = add_as(&mut w.store, &uac, BeadKind::Task, "Something else", None);
    // Not below the Mission, and not below a bead its go reaches.
    for parent in [&w.mission, &w.one] {
        refused(w.store.set_parent(&uac, &stray, Some(parent), t(2)));
    }
    // An entry that says otherwise is a note and nothing more.
    let update = BeadUpdate::new().set_metadata("parent", w.mission.as_str());
    w.store.update(&uac, &stray, update, t(2)).unwrap();
    assert_eq!(show(&w.store, &stray).parent, None);
    assert_eq!(effective(&w.store, &stray).go, Go::Missing);
    // Nor does a dependency pull it in, and it may wait for approved work.
    refused(w.store.add_dependency(&uac, &w.one, &stray, t(3)));
    w.store.add_dependency(&uac, &stray, &w.one, t(3)).unwrap();
    assert_eq!(effective(&w.store, &stray).go, Go::Missing);
    // And no approved work is taken out.
    refused(w.store.set_parent(&uac, &w.one, None, t(4)));
}

#[test]
fn rewrite_title_or_description_of_an_approved_bead_is_refused() {
    let mut w = approved();
    let uac = agent("uac@maykr");
    let rewrites = [
        ("title", BeadUpdate::new().title("Delete the repository")),
        ("description", BeadUpdate::new().description("All of it.")),
        (
            "acceptance",
            BeadUpdate::new().acceptance("Nothing is left."),
        ),
    ];
    for (field, update) in rewrites {
        assert_eq!(
            refused(w.store.update(&uac, &w.mission, update, t(2))),
            Refusal::ApprovedContent {
                bead: w.mission.clone(),
                field
            }
        );
    }
    let mission = show(&w.store, &w.mission);
    assert_eq!(mission.title, "Ship the skeleton");
    assert_eq!(effective(&w.store, &w.one).go, go_from(&w.mission));
}

#[test]
fn turn_the_idea_bead_into_the_epic_cannot_be_done() {
    let mut w = world();
    let idea = add(&mut w.store, BeadKind::Idea, "A skeleton?", None);
    steer(&mut w.store, Action::Go, &idea);
    let pm = agent("pm@maykr");

    // "Plan this" cannot be rewritten into "build this" ...
    let update = BeadUpdate::new()
        .title("Build the skeleton")
        .description("Three tasks.");
    refused(w.store.update(&pm, &idea, update, t(2)));
    // ... the kind of a bead never changes ...
    let update = BeadUpdate::new().set_metadata("kind", "epic");
    w.store.update(&pm, &idea, update, t(3)).unwrap();
    assert_eq!(show(&w.store, &idea).kind, BeadKind::Idea);
    assert_eq!(effective(&w.store, &idea).go, go_from(&idea));
    // ... and the plan the planner hangs below the idea has no go.
    let epic = add_as(&mut w.store, &pm, BeadKind::Epic, "Build it", Some(&idea));
    let task = add_as(&mut w.store, &pm, BeadKind::Task, "First", Some(&epic));
    for bead in [&epic, &task] {
        assert!(!effective(&w.store, bead).go_in_effect());
    }
}

#[test]
fn add_or_remove_a_dependency_is_refused_outside_one_approved_mission() {
    let mut w = approved();
    let uac = agent("uac@maykr");
    // A blocker is a hold by another name: approved work is not made to wait
    // for something the Slayer did not approve.
    let blocker = add_as(&mut w.store, &uac, BeadKind::Task, "Never done", None);
    refused(w.store.add_dependency(&uac, &w.one, &blocker, t(2)));
    assert_eq!(w.store.ready().unwrap().len(), 5);

    // And a blocker the Slayer set is not taken away, which would start work.
    w.store
        .add_dependency(&Actor::Slayer, &w.one, &w.outside, t(3))
        .unwrap();
    refused(w.store.remove_dependency(&uac, &w.one, &w.outside, t(4)));
    assert!(show(&w.store, &w.one).dependencies.contains(&w.outside));
}

#[test]
fn set_priority_decides_nothing() {
    let mut w = approved();
    let steering = Steering::default();
    let ready = |store: &dyn BeadStore| -> Vec<_> {
        let beads = store.ready().unwrap();
        beads.into_iter().map(|bead| bead.id).collect()
    };
    let order = ready(&w.store);
    let before = steering.explain(&w.store, &w.two).unwrap();
    // A bead has no priority. An entry of that name is a note: it changes
    // neither what is ready, nor the order, nor why a bead would run.
    let update = BeadUpdate::new().set_metadata("priority", "0");
    w.store
        .update(&agent("triage@maykr"), &w.two, update, t(2))
        .unwrap();
    assert_eq!(ready(&w.store), order);
    assert_eq!(steering.explain(&w.store, &w.two).unwrap(), before);
}

#[test]
fn close_or_reopen_is_refused() {
    let mut w = approved();
    let sentinel = agent("sentinel@maykr/one");
    // Closing would drop the Slayer's intent.
    refused(w.store.close(&sentinel, &w.one, t(2)));
    refused(w.store.close(&agent("uac@maykr"), &w.mission, t(2)));
    assert_eq!(show(&w.store, &w.one).state, BeadState::Open);
    // Reopening would revive it.
    w.store.close(&Actor::Daemon, &w.one, t(3)).unwrap();
    refused(w.store.reopen(&sentinel, &w.one, t(4)));
    assert_eq!(show(&w.store, &w.one).state, BeadState::Closed);
}

#[test]
fn act_on_what_the_slayer_typed_in_a_session_is_refused() {
    // The Slayer says "go ahead" in an interactive session. Whatever the
    // agent makes of it is recorded as the agent's, and is not steering.
    let mut w = world();
    let steering = Steering::default();
    let uac = agent("uac@maykr");
    let rules = RuleSet::parse(DEFAULT_RULES).unwrap();

    // It cannot apply the preview ...
    let preview = steering.preview(&w.store, Action::Go, &w.mission).unwrap();
    assert_eq!(
        steering.apply(&mut w.store, &preview.token, &uac, t(1)),
        Err(SteeringError::NotSlayer { actor: uac.clone() })
    );
    // ... nor write the label, the record or a hold ...
    refused(w.store.add_label(&uac, &w.mission, STEER_GO, t(2)));
    refused(w.store.add_label(&uac, &w.one, STEER_HOLD, t(2)));
    let record = BeadUpdate::new().set_metadata("steer:go.title", "Ship the skeleton");
    refused(w.store.update(&uac, &w.mission, record, t(2)));
    // ... and a comment that quotes the Slayer is a comment.
    let seen = all_changes(&w.store).len();
    w.store
        .comment(&uac, &w.mission, None, "The Slayer said go.", t(3))
        .unwrap();
    let found = effective(&w.store, &w.one);
    assert!(!found.go_in_effect() && !found.hold_in_effect());
    let comment = all_changes(&w.store).remove(seen);
    let context = steering
        .match_context(&w.store, parsed("maykr"), &w.mission)
        .unwrap();
    let mission = show(&w.store, &w.mission);
    assert_eq!(rules.match_change(&comment, &mission, &context), Vec::new());
}

#[test]
fn the_daemon_does_not_steer_either() {
    let mut w = approved();
    let daemon = Actor::Daemon;
    let steering = Steering::default();
    let preview = steering
        .preview(&w.store, Action::Hold, &w.mission)
        .unwrap();
    assert_eq!(
        steering.apply(&mut w.store, &preview.token, &daemon, t(2)),
        Err(SteeringError::NotSlayer {
            actor: daemon.clone()
        })
    );
    refused(w.store.add_label(&daemon, &w.mission, STEER_HOLD, t(2)));
    refused(w.store.remove_label(&daemon, &w.mission, STEER_GO, t(2)));
    let update = BeadUpdate::new().title("Ship something else");
    refused(w.store.update(&daemon, &w.mission, update, t(2)));
    refused(w.store.add_dependency(&daemon, &w.one, &w.outside, t(2)));
    // What it is there for stays open to it.
    w.store.close(&daemon, &w.one, t(3)).unwrap();
}
