use std::collections::BTreeMap;

use maykr_core::rule::{DEFAULT_RULES, MatchContext, RuleSet};
use maykr_core::steering::{Action, Effective, Explanation, Go, Steering, Void};
use maykr_core::{
    Actor, BeadId, BeadKind, BeadState, BeadStore, BeadUpdate, ChangeSeq, ClaimNumber, Owner,
    Reaction, SeatAddress,
};

use super::{add_as, agent, go_from, parsed, steer, t, world};

fn explain(store: &dyn BeadStore, bead: &BeadId) -> Explanation {
    Steering::default().explain(store, bead).expect("explain")
}

#[test]
fn a_bead_with_go_and_nothing_in_its_way_would_run() {
    let mut w = world();
    steer(&mut w.store, Action::Go, &w.mission);
    let found = explain(&w.store, &w.one);
    assert_eq!(
        found,
        Explanation {
            bead: w.one.clone(),
            state: BeadState::Open,
            steering: Effective {
                go: go_from(&w.mission),
                hold: None,
            },
            blocked_by: Vec::new(),
            owner: None,
        }
    );
    assert!(found.ready());
    assert!(found.would_run());
}

#[test]
fn without_a_go_it_would_not_run() {
    let w = world();
    let found = explain(&w.store, &w.one);
    assert_eq!(found.steering.go, Go::Missing);
    assert!(found.ready());
    assert!(!found.would_run());
}

#[test]
fn a_void_go_is_explained_with_its_source() {
    let mut w = world();
    steer(&mut w.store, Action::Go, &w.mission);
    let update = BeadUpdate::new().description("Another aim.");
    w.store
        .update(&Actor::Slayer, &w.mission, update, t(2))
        .unwrap();
    let found = explain(&w.store, &w.one);
    assert_eq!(
        found.steering.go,
        Go::Void {
            source: w.mission.clone(),
            why: Void::ContentChanged {
                fields: vec!["description"]
            },
        }
    );
    assert!(!found.would_run());
}

#[test]
fn a_hold_is_explained_with_its_source_and_stops_it() {
    let mut w = world();
    steer(&mut w.store, Action::Go, &w.mission);
    steer(&mut w.store, Action::Hold, &w.mission);
    let found = explain(&w.store, &w.one);
    assert_eq!(found.steering.go, go_from(&w.mission));
    assert_eq!(found.steering.hold, Some(w.mission.clone()));
    assert!(!found.would_run());
}

#[test]
fn a_dependency_that_is_not_closed_blocks_it_and_is_named() {
    let mut w = world();
    steer(&mut w.store, Action::Go, &w.mission);
    w.store
        .add_dependency(&Actor::Slayer, &w.two, &w.one, t(2))
        .unwrap();
    w.store
        .add_dependency(&Actor::Slayer, &w.two, &w.outside, t(2))
        .unwrap();
    let found = explain(&w.store, &w.two);
    assert_eq!(found.blocked_by, vec![w.one.clone(), w.outside.clone()]);
    assert!(!found.ready());
    assert!(!found.would_run());

    w.store.close(&Actor::Daemon, &w.one, t(3)).unwrap();
    assert_eq!(
        explain(&w.store, &w.two).blocked_by,
        vec![w.outside.clone()]
    );
    w.store.close(&Actor::Daemon, &w.outside, t(4)).unwrap();
    let found = explain(&w.store, &w.two);
    assert!(found.ready());
    assert!(found.would_run());
}

#[test]
fn the_owner_is_named() {
    let mut w = world();
    steer(&mut w.store, Action::Go, &w.mission);
    let seat: SeatAddress = parsed("sentinel@maykr/one");
    w.store
        .claim(&Actor::Daemon, &w.one, &seat, t(600), t(2))
        .unwrap();
    let found = explain(&w.store, &w.one);
    assert_eq!(
        found.owner,
        Some(Owner {
            seat,
            claim: ClaimNumber(1),
            lease_until: t(600),
        })
    );
    assert_eq!(found.state, BeadState::InProgress);
    // It runs: the owner is who runs it.
    assert!(found.would_run());
}

#[test]
fn a_closed_bead_would_not_run() {
    let mut w = world();
    steer(&mut w.store, Action::Go, &w.mission);
    w.store.close(&Actor::Daemon, &w.one, t(2)).unwrap();
    let found = explain(&w.store, &w.one);
    assert_eq!(found.state, BeadState::Closed);
    assert!(!found.would_run());
}

#[test]
fn the_four_facts_are_told_apart() {
    // No go, a hold, a blocker and an owner at once: each is said.
    let mut w = world();
    steer(&mut w.store, Action::Hold, &w.mission);
    w.store
        .add_dependency(&Actor::Slayer, &w.two, &w.one, t(2))
        .unwrap();
    let seat: SeatAddress = parsed("sentinel@maykr/two");
    w.store
        .claim(&Actor::Daemon, &w.two, &seat, t(600), t(2))
        .unwrap();
    let found = explain(&w.store, &w.two);
    assert_eq!(found.steering.go, Go::Missing);
    assert_eq!(found.steering.hold, Some(w.mission.clone()));
    assert_eq!(found.blocked_by, vec![w.one.clone()]);
    assert_eq!(found.owner.map(|owner| owner.seat), Some(seat));
}

#[test]
fn the_context_of_the_rule_matcher_comes_from_the_store() {
    let mut w = world();
    let steering = Steering::default();
    let context = |store: &dyn BeadStore, bead: &BeadId| {
        steering
            .match_context(store, parsed("maykr"), bead)
            .expect("context")
    };
    assert_eq!(
        context(&w.store, &w.two),
        MatchContext {
            project: parsed("maykr"),
            go: false,
            hold: false,
            ready: true,
            attempts: BTreeMap::new(),
        }
    );

    steer(&mut w.store, Action::Go, &w.mission);
    w.store
        .add_dependency(&Actor::Slayer, &w.two, &w.one, t(2))
        .unwrap();
    let found = context(&w.store, &w.two);
    assert!(found.go && !found.hold && !found.ready);

    steer(&mut w.store, Action::Hold, &w.mission);
    w.store.close(&Actor::Daemon, &w.one, t(3)).unwrap();
    let found = context(&w.store, &w.two);
    assert!(found.go && found.hold && found.ready);
}

#[test]
fn a_bead_an_agent_adds_below_an_approved_mission_may_run_until_a_hold_above_stops_it() {
    let mut w = world();
    let rules = RuleSet::parse(DEFAULT_RULES).unwrap();
    let steering = Steering::default();
    steer(&mut w.store, Action::Go, &w.mission);

    // The coordinating role adds a task and hands it to a Sentinel.
    let uac = agent("uac@maykr");
    let later = add_as(
        &mut w.store,
        &uac,
        BeadKind::Task,
        "Add CI",
        Some(&w.mission),
    );
    let seat: SeatAddress = parsed(&format!("sentinel@maykr/{later}"));
    let seen = w.store.changes_since(ChangeSeq(0)).unwrap().len() as u64;
    w.store.assign(&uac, &later, &seat, t(2)).unwrap();
    let assigned = w.store.changes_since(ChangeSeq(seen)).unwrap().remove(0);

    let reactions = |store: &dyn BeadStore| {
        let context = steering
            .match_context(store, parsed("maykr"), &later)
            .unwrap();
        rules.match_change(&assigned, &store.show(&later).unwrap(), &context)
    };
    let woken = reactions(&w.store);
    assert!(
        matches!(&woken[..], [Reaction::Summon { seat: woken, .. }] if *woken == seat),
        "{woken:?}"
    );

    steer(&mut w.store, Action::Hold, &w.mission);
    assert_eq!(reactions(&w.store), Vec::new());

    steer(&mut w.store, Action::ClearHold, &w.mission);
    assert_eq!(reactions(&w.store).len(), 1);
}

#[test]
fn a_bead_an_agent_adds_outside_an_approved_mission_waits_for_the_slayer() {
    let mut w = world();
    let rules = RuleSet::parse(DEFAULT_RULES).unwrap();
    let steering = Steering::default();
    steer(&mut w.store, Action::Go, &w.mission);

    let uac = agent("uac@maykr");
    let stray = add_as(&mut w.store, &uac, BeadKind::Task, "Something else", None);
    let seat: SeatAddress = parsed(&format!("sentinel@maykr/{stray}"));
    let seen = w.store.changes_since(ChangeSeq(0)).unwrap().len() as u64;
    w.store.assign(&uac, &stray, &seat, t(2)).unwrap();
    let assigned = w.store.changes_since(ChangeSeq(seen)).unwrap().remove(0);

    let context = steering
        .match_context(&w.store, parsed("maykr"), &stray)
        .unwrap();
    let bead = w.store.show(&stray).unwrap();
    assert_eq!(rules.match_change(&assigned, &bead, &context), Vec::new());
    assert!(!explain(&w.store, &stray).would_run());

    // The Slayer says go: now the same assignment wakes the seat.
    steer(&mut w.store, Action::Go, &stray);
    let context = steering
        .match_context(&w.store, parsed("maykr"), &stray)
        .unwrap();
    assert_eq!(rules.match_change(&assigned, &bead, &context).len(), 1);
}
