//! A hold on a Mission, seen per bead: the rule matcher looks at one bead at
//! a time, so the owned beads below a hold are listed here.

use maykr_core::rule::{DEFAULT_RULES, RuleSet};
use maykr_core::steering::{Action, STEER_HOLD, Steering};
use maykr_core::{Actor, BeadId, BeadKind, BeadStore, ChangeKind, Reaction, SeatAddress};

use super::{add_as, agent, all_changes, parsed, steer, t, world};

fn claim(store: &mut dyn BeadStore, bead: &BeadId) -> SeatAddress {
    let seat: SeatAddress = parsed(&format!("sentinel@maykr/{bead}"));
    store
        .claim(&Actor::Daemon, bead, &seat, t(600), t(0))
        .expect("claim");
    seat
}

fn stopped(store: &dyn BeadStore, hold_on: &BeadId) -> Vec<BeadId> {
    let beads = Steering::default()
        .stopped_by_hold(store, hold_on)
        .expect("stopped by hold");
    beads.into_iter().map(|bead| bead.id).collect()
}

#[test]
fn a_hold_on_a_mission_stops_every_owned_bead_below_it() {
    let mut w = world();
    steer(&mut w.store, Action::Go, &w.mission);
    let uac = agent("uac@maykr");
    let later = add_as(&mut w.store, &uac, BeadKind::Task, "Add CI", Some(&w.one));
    claim(&mut w.store, &w.one);
    claim(&mut w.store, &later);
    claim(&mut w.store, &w.outside);

    steer(&mut w.store, Action::Hold, &w.mission);
    // `two` has no owner, `outside` does not lie below the Mission.
    assert_eq!(stopped(&w.store, &w.mission), [w.one.clone(), later]);
}

#[test]
fn the_beads_come_with_their_owners() {
    let mut w = world();
    let seat = claim(&mut w.store, &w.one);
    steer(&mut w.store, Action::Hold, &w.mission);
    let beads = Steering::default()
        .stopped_by_hold(&w.store, &w.mission)
        .unwrap();
    assert_eq!(beads.len(), 1);
    assert_eq!(
        beads[0].owner.as_ref().map(|owner| &owner.seat),
        Some(&seat)
    );
}

#[test]
fn a_hold_on_an_owned_bead_stops_that_bead() {
    let mut w = world();
    claim(&mut w.store, &w.mission);
    claim(&mut w.store, &w.one);
    steer(&mut w.store, Action::Hold, &w.mission);
    assert_eq!(
        stopped(&w.store, &w.mission),
        [w.mission.clone(), w.one.clone()]
    );
}

#[test]
fn a_bead_that_carries_no_hold_stops_nothing() {
    let mut w = world();
    claim(&mut w.store, &w.one);
    assert_eq!(stopped(&w.store, &w.mission), Vec::<BeadId>::new());
    // Not when the hold lies elsewhere either: the question is what this
    // hold stops.
    steer(&mut w.store, Action::Hold, &w.one);
    assert_eq!(stopped(&w.store, &w.mission), Vec::<BeadId>::new());
    assert_eq!(stopped(&w.store, &w.one), [w.one.clone()]);
}

#[test]
fn a_bead_already_held_from_elsewhere_is_listed_again() {
    // Stopping twice does no harm; leaving a session running does.
    let mut w = world();
    claim(&mut w.store, &w.one);
    steer(&mut w.store, Action::Hold, &w.one);
    steer(&mut w.store, Action::Hold, &w.mission);
    assert_eq!(stopped(&w.store, &w.mission), [w.one.clone()]);
}

#[test]
fn a_cleared_hold_stops_nothing() {
    let mut w = world();
    claim(&mut w.store, &w.one);
    steer(&mut w.store, Action::Hold, &w.mission);
    steer(&mut w.store, Action::ClearHold, &w.mission);
    assert_eq!(stopped(&w.store, &w.mission), Vec::<BeadId>::new());
}

#[test]
fn it_closes_the_gap_the_rule_matcher_leaves() {
    let mut w = world();
    let rules = RuleSet::parse(DEFAULT_RULES).unwrap();
    let steering = Steering::default();
    steer(&mut w.store, Action::Go, &w.mission);
    claim(&mut w.store, &w.one);
    steer(&mut w.store, Action::Hold, &w.mission);

    let held = all_changes(&w.store).pop().unwrap();
    assert_eq!(
        held.what,
        ChangeKind::LabelAdded {
            label: STEER_HOLD.to_owned()
        }
    );
    // The matcher sees the Mission, which nobody owns: no stop.
    let context = steering
        .match_context(&w.store, parsed("maykr"), &w.mission)
        .unwrap();
    let mission = w.store.show(&w.mission).unwrap();
    let from_rules = rules.match_change(&held, &mission, &context);
    assert!(!from_rules.contains(&Reaction::StopSession {
        bead: w.one.clone()
    }));
    // The list names the bead whose session must stop.
    assert_eq!(stopped(&w.store, &held.bead), [w.one.clone()]);
}
