//! What closes without a landing, and what becomes ready when a bead
//! closes: the daemon closes on a "done" that has nothing to land, and
//! records on every bead that waited that it waits no longer.

use maykr_core::steering::Action;
use maykr_core::{Actor, BeadId, BeadKind, BeadStore, ChangeKind, Report, SeatAddress, SessionEnd};
use maykr_engine::{EngineError, Step};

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
    let planner: SeatAddress = parsed("pm@maykr");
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
    let died = maykr_testkit::Crash::catch(|| w.engine().report(&parsed("s-1"), done(), t(3)));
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

// Work reported with a head waits for its landing.

fn offers(head: char) -> Report {
    Report::Done {
        head: Some(commit(head)),
    }
}

/// Late mail wakes the Sentinel of a bead once more: its session starts at
/// `at`, fetches the brief as `session` and reports a second later.
pub fn woken_again(w: &World, bead: &BeadId, session: &str, report: Report, at: u64) {
    let seat = sentinel(bead);
    w.store()
        .comment(&Actor::Slayer, bead, Some(&seat), "Thank you.", t(at))
        .unwrap();
    let id = summon(w.last_change(), "r4-comment", &seat);
    let mut engine = w.engine();
    engine.pump(t(at)).unwrap();
    engine.brief(&id, &parsed(session), t(at)).unwrap();
    engine.report(&parsed(session), report, t(at + 1)).unwrap();
    w.exit(&seat);
}

#[test]
fn a_plain_done_after_a_head_leaves_the_bead_open_until_that_head_has_landed() {
    let w = world();
    w.judged(&w.one, "s-1", &commit('1'));

    woken_again(&w, &w.one, "s-2", done(), 10);
    w.engine().tick(t(12)).unwrap();

    assert!(!w.is_closed(&w.one), "its head has not landed");
    assert_eq!(w.owner(&w.one).unwrap().seat, sentinel(&w.one));
    // The landing is not refused, and closes the bead.
    w.engine()
        .request_landing(&Actor::Slayer, &w.one, t(13))
        .unwrap();
    assert_eq!(w.forge.landings().len(), 1);
    assert!(w.is_closed(&w.one));
    assert!(w.ledger.state().offered.is_empty());
}

#[test]
fn a_plain_done_says_which_bead_stays_open_for_a_head_that_has_not_landed() {
    let w = world();
    let seat = sentinel(&w.one);
    let again = |session: &str, report: Report, at: u64| {
        w.store()
            .comment(&Actor::Slayer, &w.one, Some(&seat), "Once more.", t(at))
            .unwrap();
        let id = summon(w.last_change(), "r4-comment", &seat);
        let mut engine = w.engine();
        engine.pump(t(at)).unwrap();
        engine.brief(&id, &parsed(session), t(at)).unwrap();
        let reported = engine.report(&parsed(session), report, t(at + 1)).unwrap();
        w.exit(&seat);
        reported.not_landed
    };
    w.judged(&w.one, "s-1", &commit('1'));

    let told = again("s-2", done(), 10);
    assert_eq!(told, Some((w.one.clone(), commit('1'))));
    assert!(!w.is_closed(&w.one));

    // A new head is no plain done: nothing is odd about its bead.
    assert_eq!(again("s-3", offers('2'), 20), None);
    // Nor is there a head to wait for after giving up.
    let gave_up = Report::GaveUp {
        reason: "It cannot be done.".to_owned(),
    };
    assert_eq!(again("s-4", gave_up, 30), None);
    assert_eq!(again("s-5", done(), 40), None);
    assert!(w.is_closed(&w.one));
}

#[test]
fn a_plain_done_after_a_red_verdict_does_not_close_the_bead_either() {
    let w = world();
    w.gate.fail(&commit('1'), super::EVIDENCE);
    w.judged(&w.one, "s-1", &commit('1'));

    woken_again(&w, &w.one, "s-2", done(), 10);
    w.engine().tick(t(12)).unwrap();

    assert!(!w.is_closed(&w.one));
}

#[test]
fn work_that_was_given_up_waits_for_no_landing() {
    let w = world();
    w.judged(&w.one, "s-1", &commit('1'));
    let gave_up = Report::GaveUp {
        reason: "It cannot be done.".to_owned(),
    };
    woken_again(&w, &w.one, "s-2", gave_up, 10);
    assert!(!w.is_closed(&w.one), "giving up closes nothing");

    woken_again(&w, &w.one, "s-3", done(), 20);

    assert!(w.is_closed(&w.one));
}

#[test]
fn a_waiting_report_does_not_take_the_offered_head_back() {
    let w = world();
    w.judged(&w.one, "s-1", &commit('1'));
    let waits = Report::Waiting {
        on: maykr_core::WaitingOn::Slayer,
    };
    woken_again(&w, &w.one, "s-2", waits, 10);

    woken_again(&w, &w.one, "s-3", done(), 20);

    assert!(!w.is_closed(&w.one));
}

#[test]
fn a_head_reported_over_a_close_that_still_waits_takes_the_close_back() {
    let w = world();
    w.at_work(&w.one, "s-1");
    // The daemon is to close the bead and could not yet: a bead was made
    // below it in the meantime.
    w.add(BeadKind::Task, "One more", Some(&w.one));
    let mut state = w.ledger.state();
    state.closing.push(w.one.clone());
    w.ledger.set(state);

    w.engine()
        .report(&parsed("s-1"), offers('1'), t(3))
        .unwrap();

    assert_eq!(w.ledger.state().closing, []);
}

#[test]
fn a_head_that_landed_is_waited_for_no_longer_even_when_the_close_must_wait() {
    let w = world();
    w.judged(&w.one, "s-1", &commit('1'));
    let below = w.add(BeadKind::Task, "One more", Some(&w.one));

    w.engine()
        .request_landing(&Actor::Slayer, &w.one, t(6))
        .unwrap();

    assert_eq!(w.forge.landings().len(), 1);
    assert!(!w.is_closed(&w.one), "a bead below it is open");
    let state = w.ledger.state();
    assert!(state.offered.is_empty());
    assert_eq!(state.closing, std::slice::from_ref(&w.one));
    w.store().close(&Actor::Slayer, &below, t(7)).unwrap();
    w.engine().tick(t(8)).unwrap();
    assert!(w.is_closed(&w.one));
}

#[test]
fn an_older_head_does_not_land_once_a_newer_one_was_reported() {
    let w = world();
    w.judged(&w.one, "s-1", &commit('1'));
    woken_again(&w, &w.one, "s-2", offers('2'), 10);
    // The daemon has not read the new report yet: no gate runs for it. The
    // latest verdict is still green for the old head.
    let asked = w.engine().request_landing(&Actor::Slayer, &w.one, t(12));

    let bead = w.one.clone();
    assert_eq!(asked, Err(EngineError::NoGreenVerdict { bead }));
    assert_eq!(w.forge.landings(), []);
    assert!(!w.is_closed(&w.one));
}

#[test]
fn a_landing_that_waits_is_dropped_when_a_newer_head_is_reported() {
    let w = world();
    w.judged(&w.one, "s-1", &commit('1'));
    w.forge.make_unavailable();
    let mut engine = w.engine();
    engine
        .request_landing(&Actor::Slayer, &w.one, t(6))
        .unwrap();
    woken_again(&w, &w.one, "s-2", offers('2'), 10);
    w.forge.make_available();

    // A tick before the pump has read the new report.
    w.engine().tick(t(12)).unwrap();

    assert_eq!(w.forge.landings(), []);
    assert_eq!(w.ledger.state().reactions, []);
}

#[test]
fn a_landing_under_way_for_an_older_head_does_not_close_the_bead_under_the_newer_one() {
    let w = world();
    w.judged(&w.one, "s-1", &commit('1'));
    // The landing is begun and the daemon dies before the forge is asked.
    let base = w.forge.tip();
    let mut state = w.ledger.state();
    let mut landing = maykr_core::ReactionIntent::new(
        w.last_change(),
        maykr_core::Reaction::Land {
            bead: w.one.clone(),
            head: commit('1'),
        },
        "Asked.",
        t(6),
    );
    landing.base = Some(base);
    state.reactions.push(landing);
    state.offered.insert(w.one.clone(), commit('2'));
    w.ledger.set(state);

    w.engine().tick(t(7)).unwrap();

    assert_eq!(w.forge.landings().len(), 1);
    assert!(!w.is_closed(&w.one), "the newer head has not landed");
    assert_eq!(w.ledger.state().offered[&w.one], commit('2'));
}

#[test]
fn a_bead_the_slayer_closed_is_not_remembered_as_waiting_for_its_landing() {
    let w = world();
    w.judged(&w.one, "s-1", &commit('1'));
    assert_eq!(w.ledger.state().offered.len(), 1);
    w.store().close(&Actor::Slayer, &w.one, t(6)).unwrap();

    w.engine().tick(t(7)).unwrap();

    assert!(w.ledger.state().offered.is_empty());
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
    // The close is read: the fact goes on the bead that waited. Nobody is
    // woken but the coordinating role, for the work that is done.
    let pumped = w.engine().pump(t(4)).unwrap();
    let woken: Vec<_> = pumped.summons.iter().map(|(id, _)| id.seat()).collect();
    assert_eq!(woken, [&uac()]);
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
