//! What closes without a landing, and what becomes ready when a bead
//! closes: the daemon closes on a "done" that has nothing to land, and
//! records on every bead that waited that it waits no longer.

use vega_core::steering::Action;
use vega_core::{Actor, BeadId, BeadKind, BeadStore, ChangeKind, Report, SeatAddress, SessionEnd};
use vega_engine::Step;

use super::{World, commit, parsed, sentinel, summon, t, uac, world};

fn done() -> Report {
    Report::Done { head: None }
}

fn reported_done(seat: &SeatAddress) -> ChangeKind {
    ChangeKind::SessionEnded {
        seat: seat.clone(),
        end: SessionEnd::Reported { report: done() },
    }
}

/// What the daemon did to a bead, without the claim and the lease.
fn by_daemon(w: &World, bead: &BeadId) -> Vec<ChangeKind> {
    let changes = w.changes_to(bead).into_iter();
    let daemon = changes.filter(|(actor, _)| *actor == Actor::Daemon);
    daemon.map(|(_, what)| what).collect()
}

/// The Slayer writes to the coordinating role about a bead; its session
/// starts at second 20 and fetches the brief as `session` at second 21.
fn coordinating_about(w: &World, bead: &BeadId, session: &str) {
    w.store()
        .comment(&Actor::Slayer, bead, Some(&uac()), "Wrap it up.", t(19))
        .unwrap();
    let id = summon(w.last_change(), "r4-comment", &uac());
    let mut engine = w.engine();
    engine.pump(t(20)).unwrap();
    engine.brief(&id, &parsed(session), t(21)).unwrap();
}

// Done, and nothing to land.

#[test]
fn done_without_a_head_closes_the_bead_of_the_owner() {
    let w = world();
    w.at_work(&w.one, "s-1");

    w.engine().report(&parsed("s-1"), done(), t(3)).unwrap();

    // The report first, then the end of the ownership and the close.
    assert_eq!(
        by_daemon(&w, &w.one),
        [
            reported_done(&sentinel(&w.one)),
            ChangeKind::Released,
            ChangeKind::Closed
        ]
    );
    assert!(w.is_closed(&w.one));
    assert_eq!(w.owner(&w.one), None);
    assert_eq!(w.ledger.state().closing, []);
    // Nothing was gated and nothing landed.
    w.engine().pump(t(4)).unwrap();
    assert_eq!(w.gate.started(), []);
    assert_eq!(w.forge.landings(), []);
}

#[test]
fn the_owner_does_not_close_a_bead_with_open_beads_below() {
    let w = world();
    // A Sentinel takes the Mission itself; its tasks are open.
    w.at_work(&w.mission, "s-1");

    w.engine().report(&parsed("s-1"), done(), t(3)).unwrap();

    assert!(!w.is_closed(&w.mission));
    assert_eq!(w.owner(&w.mission).unwrap().seat, sentinel(&w.mission));
    assert_eq!(w.ledger.state().closing, []);
}

#[test]
fn nothing_is_closed_under_a_hold_or_without_go() {
    for action in [Action::Hold, Action::ClearGo] {
        let w = world();
        w.at_work(&w.one, "s-1");
        w.steer(action, &w.mission);

        w.engine().report(&parsed("s-1"), done(), t(3)).unwrap();
        w.engine().tick(t(4)).unwrap();

        assert!(!w.is_closed(&w.one), "{action:?}");
        assert!(w.owner(&w.one).is_some(), "{action:?}");
    }
}

#[test]
fn done_with_a_head_closes_nothing_before_it_has_landed() {
    let w = world();
    w.judged(&w.one, "s-1", &commit('1'));
    w.engine().pump(t(6)).unwrap();
    assert!(!w.is_closed(&w.one));
    assert!(w.owner(&w.one).is_some());
}

#[test]
fn the_coordinating_role_reporting_done_closes_a_mission_whose_beads_are_all_closed() {
    let w = world();
    for task in [&w.one, &w.two] {
        w.store().close(&Actor::Slayer, task, t(10)).unwrap();
    }
    w.engine().pump(t(11)).unwrap();
    coordinating_about(&w, &w.two, "s-1");

    w.engine().report(&parsed("s-1"), done(), t(22)).unwrap();

    // The summon was about a task of the Mission: the Mission above it
    // has nothing open below and nothing to land.
    assert!(w.is_closed(&w.mission));
    assert_eq!(by_daemon(&w, &w.mission), [ChangeKind::Closed]);
}

#[test]
fn the_coordinating_role_closes_no_mission_with_an_open_bead_below() {
    let w = world();
    w.store().close(&Actor::Slayer, &w.one, t(10)).unwrap();
    w.engine().pump(t(11)).unwrap();
    coordinating_about(&w, &w.one, "s-1");

    w.engine().report(&parsed("s-1"), done(), t(22)).unwrap();

    assert!(!w.is_closed(&w.mission));
    assert_eq!(w.ledger.state().closing, []);
}

#[test]
fn the_coordinating_role_closes_neither_a_bead_without_beads_below_nor_one_with_an_owner() {
    let w = world();
    // A task has nothing below it: its Sentinel says when it is done.
    coordinating_about(&w, &w.one, "s-1");
    w.engine().report(&parsed("s-1"), done(), t(22)).unwrap();
    assert!(!w.is_closed(&w.one));

    // A Mission somebody owns is that seat's to finish.
    let w = world();
    for task in [&w.one, &w.two] {
        w.store().close(&Actor::Slayer, task, t(10)).unwrap();
    }
    w.at_work(&w.mission, "s-1");
    coordinating_about(&w, &w.mission, "s-2");
    w.engine().report(&parsed("s-2"), done(), t(22)).unwrap();
    assert!(!w.is_closed(&w.mission));
}

#[test]
fn a_seat_that_neither_owns_nor_coordinates_closes_nothing() {
    let w = world();
    for task in [&w.one, &w.two] {
        w.store().close(&Actor::Slayer, task, t(10)).unwrap();
    }
    let planner: SeatAddress = parsed("pm@vega");
    w.store()
        .comment(&Actor::Slayer, &w.two, Some(&planner), "A word.", t(19))
        .unwrap();
    let id = summon(w.last_change(), "r4-comment", &planner);
    let mut engine = w.engine();
    engine.pump(t(20)).unwrap();
    engine.brief(&id, &parsed("s-1"), t(21)).unwrap();

    engine.report(&parsed("s-1"), done(), t(22)).unwrap();

    assert!(!w.is_closed(&w.mission));
}

#[test]
fn a_close_the_daemon_died_before_is_made_by_the_next_tick() {
    let w = world();
    w.at_work(&w.one, "s-1");
    // The daemon dies right after it took the report: the fact and the
    // close are in the ledger only.
    let saves = w.ledger.saved();
    w.crash.after(1);
    let died = vega_testkit::Crash::catch(|| w.engine().report(&parsed("s-1"), done(), t(3)));
    assert!(died.is_err());
    assert_eq!(w.ledger.saved(), saves + 1);
    assert_eq!(w.ledger.state().closing, std::slice::from_ref(&w.one));
    assert!(!w.is_closed(&w.one));

    w.engine().tick(t(4)).unwrap();

    assert!(w.is_closed(&w.one));
    assert_eq!(
        by_daemon(&w, &w.one),
        [
            reported_done(&sentinel(&w.one)),
            ChangeKind::Released,
            ChangeKind::Closed
        ]
    );
}

// Readiness.

/// The second task waits for the first.
fn two_after_one() -> World {
    let w = world();
    w.store()
        .add_dependency(&Actor::Slayer, &w.two, &w.one, t(0))
        .unwrap();
    w.catch_up();
    w
}

fn became_ready(w: &World, bead: &BeadId) -> usize {
    let facts = w.facts(bead).into_iter();
    facts
        .filter(|what| *what == ChangeKind::BecameReady)
        .count()
}

#[test]
fn a_bead_that_became_ready_starts_the_seat_it_is_assigned_to() {
    let w = two_after_one();
    // Assigned while it waits: nothing starts.
    let early = w.assign(&w.two);
    let pumped = w.engine().pump(t(1)).unwrap();
    assert_eq!(pumped.summons, []);
    assert!(!w.ledger.state().intents.contains_key(&early));

    w.at_work(&w.one, "s-1");
    w.engine().report(&parsed("s-1"), done(), t(3)).unwrap();
    w.exit(&sentinel(&w.one));
    // The close is read: the fact goes on the bead that waited.
    let pumped = w.engine().pump(t(4)).unwrap();
    assert_eq!(pumped.summons, []);
    assert_eq!(became_ready(&w, &w.two), 1);
    assert_eq!(became_ready(&w, &w.one), 0);

    // And the default rule starts the seat it is assigned to.
    let wake = summon(w.last_change(), "ready-assigned", &sentinel(&w.two));
    let pumped = w.engine().pump(t(5)).unwrap();
    assert_eq!(pumped.summons, [(wake.clone(), Step::Started)]);
    let brief = w.engine().brief(&wake, &parsed("s-2"), t(6)).unwrap();
    assert_eq!(brief.bead, w.two);
    assert_eq!(w.owner(&w.two).unwrap().seat, sentinel(&w.two));
    // Once.
    for second in 7..10 {
        w.engine().pump(t(second)).unwrap();
        w.engine().tick(t(second)).unwrap();
    }
    assert_eq!(became_ready(&w, &w.two), 1);
}

#[test]
fn a_bead_that_became_ready_and_is_assigned_to_nobody_wakes_the_coordinating_role() {
    let w = two_after_one();
    w.store().close(&Actor::Slayer, &w.one, t(1)).unwrap();

    w.engine().pump(t(2)).unwrap();
    let wake = summon(w.last_change(), "ready-unassigned", &uac());
    let pumped = w.engine().pump(t(3)).unwrap();

    assert_eq!(pumped.summons, [(wake.clone(), Step::Started)]);
    let brief = w.engine().brief(&wake, &parsed("s-1"), t(4)).unwrap();
    assert_eq!(brief.bead, w.two);
}

#[test]
fn a_bead_that_still_waits_for_another_did_not_become_ready() {
    let w = two_after_one();
    let third = w.add(BeadKind::Task, "Add the docs", Some(&w.mission));
    w.store()
        .add_dependency(&Actor::Slayer, &w.two, &third, t(0))
        .unwrap();
    w.catch_up();

    w.store().close(&Actor::Slayer, &w.one, t(1)).unwrap();
    w.engine().pump(t(2)).unwrap();
    assert_eq!(became_ready(&w, &w.two), 0);

    w.store().close(&Actor::Slayer, &third, t(3)).unwrap();
    w.engine().pump(t(4)).unwrap();
    assert_eq!(became_ready(&w, &w.two), 1);
}

#[test]
fn two_beads_closed_at_once_make_the_one_that_waited_for_both_ready_once() {
    let w = two_after_one();
    let third = w.add(BeadKind::Task, "Add the docs", Some(&w.mission));
    w.store()
        .add_dependency(&Actor::Slayer, &w.two, &third, t(0))
        .unwrap();
    w.catch_up();
    w.store().close(&Actor::Slayer, &w.one, t(1)).unwrap();
    w.store().close(&Actor::Slayer, &third, t(1)).unwrap();

    w.engine().pump(t(2)).unwrap();
    w.engine().pump(t(3)).unwrap();

    assert_eq!(became_ready(&w, &w.two), 1);
}

#[test]
fn a_closed_bead_that_waited_gets_no_fact() {
    let w = two_after_one();
    w.store().close(&Actor::Slayer, &w.two, t(1)).unwrap();
    w.store().close(&Actor::Slayer, &w.one, t(1)).unwrap();

    w.engine().pump(t(2)).unwrap();

    assert_eq!(became_ready(&w, &w.two), 0);
}

#[test]
fn without_go_a_bead_that_became_ready_starts_nobody() {
    let w = two_after_one();
    w.assign(&w.two);
    w.steer(Action::ClearGo, &w.mission);
    w.store().close(&Actor::Slayer, &w.one, t(1)).unwrap();

    w.engine().pump(t(2)).unwrap();
    let pumped = w.engine().pump(t(3)).unwrap();

    assert_eq!(became_ready(&w, &w.two), 1);
    assert_eq!(pumped.summons, []);
    assert_eq!(w.mux.started(), []);
}
