//! The program of a session that reported: it stays until the answer to the
//! report has reached it, and is stopped then. Until it is gone its seat is
//! neither pointed to anything nor given a second session.

use maykr_core::{Actor, BeadStore, ChangeKind, Report, SeatAddress, SessionEnd, WaitingOn};
use maykr_engine::{HOLD_TEXT, Pending, REPORT_GRACE, Step};

use super::{World, parsed, sentinel, summon, t, triton, uac, world};

/// `REPORT_GRACE` in seconds.
const GRACE: u64 = REPORT_GRACE.as_secs();

fn waits() -> Report {
    Report::Waiting {
        on: WaitingOn::Seat { seat: uac() },
    }
}

/// The Sentinel of the first task has reported at second 3, and its program
/// still runs.
fn reported() -> (World, SeatAddress) {
    let w = world();
    w.at_work(&w.one, "s-1");
    w.engine().report(&parsed("s-1"), waits(), t(3)).unwrap();
    let seat = sentinel(&w.one);
    (w, seat)
}

#[test]
fn the_program_outlives_its_report_by_the_grace_and_no_longer() {
    let (w, seat) = reported();
    let (carrier, _) = w.session_of(&seat).expect("the answer is on its way");

    for second in 3..3 + GRACE {
        w.engine().pump(t(second)).unwrap();
        w.engine().tick(t(second)).unwrap();
        assert!(w.session_of(&seat).is_some(), "stopped at second {second}");
    }
    w.engine().tick(t(3 + GRACE)).unwrap();

    assert_eq!(w.session_of(&seat), None);
    assert_eq!(w.mux.stopped(), [(triton(), carrier)]);
    assert!(w.ledger.state().ending.is_empty());
    // It ended with its report: that is no crash, and nobody is stopped
    // again.
    w.engine().tick(t(4 + GRACE)).unwrap();
    let crashed = ChangeKind::SessionEnded {
        seat,
        end: SessionEnd::Crashed,
    };
    assert!(!w.facts(&w.one).contains(&crashed));
    assert_eq!(w.mux.stopped().len(), 1);
}

#[test]
fn a_program_that_ends_by_itself_is_not_stopped_and_not_waited_for() {
    let (w, seat) = reported();
    w.exit(&seat);

    w.engine().tick(t(4)).unwrap();

    assert_eq!(w.mux.stopped(), []);
    assert!(w.ledger.state().ending.is_empty());
}

#[test]
fn what_comes_for_the_seat_waits_for_the_program_and_then_starts_a_new_session() {
    let (w, seat) = reported();
    let (carrier, _) = w.session_of(&seat).unwrap();
    w.store()
        .comment(&Actor::Slayer, &w.one, Some(&seat), "The new one.", t(4))
        .unwrap();
    let id = summon(w.last_change(), "r4-comment", &seat);

    let pumped = w.engine().pump(t(4)).unwrap();
    assert_eq!(
        pumped.summons,
        [(id.clone(), Step::Pending(Pending::Ending))]
    );
    let ticked = w.engine().tick(t(5)).unwrap();
    assert_eq!(
        ticked.summons,
        [(id.clone(), Step::Pending(Pending::Ending))]
    );
    // Nothing was typed into the program that takes nothing more, and
    // there is one session.
    assert_eq!(w.mux.sent(&triton(), &carrier), Vec::<String>::new());
    assert_eq!(w.mux.running().len(), 1);

    // The tick that stops it starts the next one.
    let ticked = w.engine().tick(t(3 + GRACE)).unwrap();
    assert_eq!(ticked.summons, [(id.clone(), Step::Started)]);
    assert_eq!(w.session_of(&seat).unwrap().0, id);
    assert_eq!(w.mux.running().len(), 1);
}

#[test]
fn a_pump_after_the_grace_makes_way_as_well() {
    let (w, seat) = reported();
    w.store()
        .comment(&Actor::Slayer, &w.one, Some(&seat), "The new one.", t(20))
        .unwrap();
    let id = summon(w.last_change(), "r4-comment", &seat);

    let pumped = w.engine().pump(t(20)).unwrap();

    assert_eq!(pumped.summons, [(id, Step::Started)]);
    assert_eq!(w.mux.running().len(), 1);
}

#[test]
fn an_arena_that_cannot_be_asked_keeps_the_program_and_it_is_stopped_later() {
    let (w, seat) = reported();
    w.mux.make_unreachable(&triton());
    w.engine().tick(t(100)).unwrap();
    assert!(w.ledger.state().ending.contains_key(&seat));
    assert_eq!(w.mux.stopped(), []);

    w.mux.make_reachable(&triton());
    w.engine().tick(t(101)).unwrap();

    assert_eq!(w.mux.running(), []);
    assert!(w.ledger.state().ending.is_empty());
}

#[test]
fn a_program_that_could_not_be_stopped_is_stopped_by_a_later_tick() {
    let (w, seat) = reported();
    w.store()
        .comment(&Actor::Slayer, &w.one, Some(&seat), "The new one.", t(4))
        .unwrap();
    let id = summon(w.last_change(), "r4-comment", &seat);
    w.mux.stops_nothing(&triton(), true);
    w.engine().pump(t(20)).unwrap();
    let ticked = w.engine().tick(t(20)).unwrap();
    assert_eq!(
        ticked.summons,
        [(id.clone(), Step::Pending(Pending::Ending))]
    );
    assert_eq!(w.mux.running().len(), 1);

    w.mux.stops_nothing(&triton(), false);
    let ticked = w.engine().tick(t(21)).unwrap();

    assert_eq!(ticked.summons, [(id, Step::Started)]);
    assert_eq!(w.mux.running().len(), 1);
}

#[test]
fn a_hold_types_nothing_into_a_program_whose_session_reported() {
    let (w, seat) = reported();
    let (carrier, _) = w.session_of(&seat).unwrap();
    w.steer(maykr_core::steering::Action::Hold, &w.mission);

    w.engine().pump(t(4)).unwrap();
    w.engine().tick(t(4)).unwrap();

    let sent = w.mux.sent(&triton(), &carrier);
    assert!(!sent.iter().any(|text| text == HOLD_TEXT), "{sent:?}");
    assert_eq!(w.ledger.state().reactions, []);
    // A hold keeps no program alive either.
    w.engine().tick(t(3 + GRACE)).unwrap();
    assert_eq!(w.mux.running(), []);
}
