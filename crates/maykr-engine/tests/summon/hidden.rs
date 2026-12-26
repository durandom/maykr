//! A session that is gone from its Arena and that the daemon did not stop.
//!
//! A person may have closed its terminal in an app. The app keeps it for a
//! while so that the close can be undone: its program works on, and no
//! request finds it. So "absent" is not "over" yet. The seat gets no second
//! session before that time has passed, and the first one is stopped once
//! more before it gets one.

use std::rc::Rc;
use std::time::Duration;

use maykr_core::{
    Actor, BeadStore, ChangeKind, LedgerState, Mux, Report, SeatAddress, SessionEnd, SessionState,
    Stall, SummonId, WaitingOn,
};
use maykr_engine::{HIDDEN_FOR, Pace, Pending, REPORT_GRACE, Step, Ticked};
use maykr_testkit::Crash;

use super::{DEADLINE, World, beat, parsed, sentinel, summon, t, triton, uac, world};

/// `HIDDEN_FOR` in seconds.
const HIDDEN: u64 = HIDDEN_FOR.as_secs();

/// `REPORT_GRACE` in seconds.
const GRACE: u64 = REPORT_GRACE.as_secs();

/// The Slayer assigns `one` and the pump starts its Sentinel, at second 1.
fn started(w: &World) -> SummonId {
    let id = w.assign(&w.one);
    w.engine().pump(t(1)).unwrap();
    id
}

fn tick(w: &World, second: u64) -> Ticked {
    w.engine().tick(t(second)).unwrap()
}

/// The one step of a tick, which left the summon alone because nobody can
/// tell whether its session is over. Gives what it says about it.
fn unknown(ticked: &Ticked, id: &SummonId) -> String {
    let [(found, Step::Unknown { reason })] = &ticked.summons[..] else {
        panic!("{id} is left alone, got: {:?}", ticked.summons);
    };
    assert_eq!(found, id);
    assert_eq!(ticked.stalled, []);
    // The Arena was asked, and it answered.
    assert_eq!(ticked.unreachable, []);
    reason.clone()
}

fn crashed(seat: &SeatAddress) -> ChangeKind {
    ChangeKind::SessionEnded {
        seat: seat.clone(),
        end: SessionEnd::Crashed,
    }
}

#[test]
fn a_session_closed_before_it_fetched_its_brief_is_not_started_again_while_it_may_run_on() {
    let w = world();
    let id = started(&w);
    w.mux.close_in_app(&triton(), &id);

    // From the first look that misses it, at second 2, and until the time is
    // over: nobody can tell, nothing is done, and the answer says why.
    for second in [2, 3, 2 + HIDDEN - 1] {
        let reason = unknown(&tick(&w, second), &id);
        for said in [&id.to_string(), "triton", "did not stop it", "undo"] {
            assert!(reason.contains(said), "no {said:?} in {reason:?}");
        }
    }
    // The pump starts no second one either, and it goes on under its id.
    w.engine().pump(t(2 + HIDDEN - 1)).unwrap();
    assert_eq!(w.mux.running(), [(triton(), id.clone())]);
    assert_eq!(w.mux.told_to_stop(), []);
    assert_eq!(w.intent(&id).starts, 1);

    // The app has let it go. It is stopped once more, for whatever may be
    // left of it, and only then started again.
    w.mux.vanish(&triton(), &id);
    let ticked = tick(&w, 2 + HIDDEN);

    assert_eq!(ticked.summons, [(id.clone(), Step::Started)]);
    assert_eq!(w.mux.told_to_stop(), [(triton(), id.clone())]);
    assert_eq!(w.mux.running(), [(triton(), id.clone())]);
    assert_eq!(w.intent(&id).starts, 2);
    // The new one is a session like every other.
    let ticked = tick(&w, 3 + HIDDEN);
    assert_eq!(ticked.summons, [(id, Step::Running)]);
    assert_eq!(w.mux.told_to_stop().len(), 1);
}

#[test]
fn a_session_closed_at_work_is_a_crash_only_when_it_can_run_no_longer() {
    let w = world();
    let id = w.at_work(&w.one, "s-1");
    let seat = sentinel(&w.one);
    w.mux.close_in_app(&triton(), &id);

    for second in [3, 4, 3 + HIDDEN - 1] {
        let ticked = tick(&w, second);
        assert_eq!((ticked.crashed, ticked.summons), (vec![], vec![]));
        assert_eq!(w.engine().pump(t(second)).unwrap().summons, []);
    }
    assert_eq!(w.facts(&w.one), []);
    assert_eq!(w.mux.running(), [(triton(), id.clone())]);

    w.mux.vanish(&triton(), &id);
    let ticked = tick(&w, 3 + HIDDEN);
    assert_eq!(ticked.crashed, std::slice::from_ref(&seat));
    assert_eq!(w.facts(&w.one), [crashed(&seat)]);
    assert_eq!(w.mux.told_to_stop(), [(triton(), id)]);
    // The rule for a crash brings the seat back, once.
    beat(&w, 4 + HIDDEN, 3);
    assert_eq!(w.mux.running().len(), 1);
    assert_eq!(w.mux.started().len(), 2);
}

#[test]
fn a_close_that_is_undone_leaves_the_session_at_its_work() {
    let w = world();
    let id = w.at_work(&w.one, "s-1");
    w.mux.close_in_app(&triton(), &id);
    beat(&w, 3, 3);

    w.mux.undo_close(&triton(), &id);
    // Long after, as if nothing had been.
    for second in [6, 3 + HIDDEN, 3 * HIDDEN] {
        assert_eq!(tick(&w, second).crashed, []);
    }
    assert_eq!(w.mux.state(&triton(), &id), SessionState::Running);
    assert_eq!(w.mux.told_to_stop(), []);

    // Closed another time it has the whole time again.
    w.mux.close_in_app(&triton(), &id);
    for second in [3 * HIDDEN + 1, 4 * HIDDEN] {
        assert_eq!(tick(&w, second).crashed, []);
    }
    w.mux.undo_close(&triton(), &id);
    let done = Report::Done { head: None };
    w.engine()
        .report(&parsed("s-1"), done, t(4 * HIDDEN + 1))
        .expect("the report of a session that was at work all along");
    assert_eq!(w.mux.started().len(), 1);
}

/// The Arena does not say which sessions it has, and meanwhile the person
/// undoes the close. By the clock the time is over, and a stop would go
/// through: it would end a session that is at work again.
#[test]
fn a_close_that_is_undone_while_the_arena_lists_nothing_costs_no_session() {
    for refuses in [true, false] {
        let w = world();
        let id = w.at_work(&w.one, "s-1");
        w.mux.close_in_app(&triton(), &id);
        tick(&w, 3);
        if refuses {
            let why = Some("a terminal stands in the way");
            w.mux.refuses_lists(&triton(), why);
        } else {
            w.mux.make_unreachable(&triton());
        }
        w.mux.undo_close(&triton(), &id);

        // One that was away is back right after the look at it.
        let mux = w.mux.clone();
        let back = move || {
            mux.make_reachable(&triton());
            Duration::ZERO
        };
        let pace = Pace {
            elapsed: Rc::new(back),
            changes: Duration::MAX,
            beat: Duration::MAX,
        };
        let ticked = (w.engine().paced(pace, None).tick(t(3 + HIDDEN))).unwrap();

        assert_eq!(ticked.refused.len(), usize::from(refuses));
        assert_eq!(ticked.unreachable.len(), usize::from(!refuses));
        assert_eq!(w.mux.told_to_stop(), []);
        w.mux.refuses_lists(&triton(), None);
        assert_eq!(tick(&w, 4 + HIDDEN).crashed, []);
        assert_eq!(w.mux.running(), [(triton(), id)]);
    }
}

#[test]
fn the_time_goes_on_while_the_arena_lists_nothing() {
    let w = world();
    let id = started(&w);
    w.mux.close_in_app(&triton(), &id);
    tick(&w, 2);
    let why = Some("a terminal stands in the way");
    w.mux.refuses_lists(&triton(), why);
    tick(&w, 2 + HIDDEN);
    assert_eq!(w.mux.told_to_stop(), []);
    w.mux.vanish(&triton(), &id);
    w.mux.refuses_lists(&triton(), None);

    // The first look that says it is still gone is enough.
    let ticked = tick(&w, 3 + HIDDEN);

    assert_eq!(w.mux.told_to_stop(), [(triton(), id.clone())]);
    assert_eq!(ticked.summons, [(id, Step::Started)]);
}

#[test]
fn the_time_begins_with_the_first_look_that_misses_the_session() {
    let w = world();
    let id = started(&w);
    // Its Arena is away when it is closed, and for long after.
    w.mux.close_in_app(&triton(), &id);
    w.mux.make_unreachable(&triton());
    for second in [2, 1000] {
        assert_eq!(tick(&w, second).unreachable, [triton()]);
    }
    w.mux.make_reachable(&triton());

    for second in [1001, 1001 + HIDDEN - 1] {
        unknown(&tick(&w, second), &id);
    }
    w.mux.vanish(&triton(), &id);

    let ticked = tick(&w, 1001 + HIDDEN);
    assert_eq!(ticked.summons, [(id, Step::Started)]);
}

#[test]
fn a_clock_that_was_set_back_makes_no_seat_wait_longer() {
    let w = world();
    let id = started(&w);
    w.mux.close_in_app(&triton(), &id);
    unknown(&tick(&w, 5000), &id);

    unknown(&tick(&w, 10), &id);
    unknown(&tick(&w, 10 + HIDDEN - 1), &id);
    w.mux.vanish(&triton(), &id);

    let ticked = tick(&w, 10 + HIDDEN);
    assert_eq!(ticked.summons, [(id, Step::Started)]);
}

/// Measured with the server in use: it keeps a terminal that was closed for
/// a minute, and the program ended 61 seconds after the close.
#[test]
fn a_seat_stays_empty_for_longer_than_a_closed_terminal_was_seen_to_run_on() {
    let w = world();
    let id = started(&w);
    w.mux.close_in_app(&triton(), &id);
    tick(&w, 2);

    unknown(&tick(&w, 2 + 61), &id);
}

#[test]
fn a_seat_waits_until_the_second_stop_has_gone_through() {
    let w = world();
    let id = started(&w);
    w.mux.close_in_app(&triton(), &id);
    tick(&w, 2);
    w.mux.stops_nothing(&triton(), true);

    for second in [2 + HIDDEN, 1000] {
        unknown(&tick(&w, second), &id);
    }
    assert_eq!(w.mux.started().len(), 1);

    w.mux.stops_nothing(&triton(), false);
    w.mux.vanish(&triton(), &id);
    assert_eq!(tick(&w, 1001).summons, [(id, Step::Started)]);
}

/// A home that was in use before the daemon kept which sessions ran, and a
/// daemon that died between a start and the save after it.
#[test]
fn a_session_the_ledger_does_not_know_to_run_is_noted_by_the_first_look() {
    let w = world();
    let id = started(&w);
    w.ledger.set(LedgerState {
        ran: Default::default(),
        ..w.ledger.state()
    });
    tick(&w, 2);

    w.mux.close_in_app(&triton(), &id);

    unknown(&tick(&w, 3), &id);
    assert_eq!(w.mux.started().len(), 1);
}

#[test]
fn a_session_that_ended_by_itself_or_was_never_there_is_not_waited_for() {
    let w = world();
    let id = started(&w);
    w.mux.end(&triton(), &id);
    assert_eq!(tick(&w, 2).summons, [(id.clone(), Step::Started)]);
    assert_eq!(w.mux.told_to_stop(), []);
    // Seen ended, and closed by a person then: that was a dead tab.
    w.mux.end(&triton(), &id);
    let before = w.ledger.state();
    w.ledger.set(LedgerState {
        intents: Default::default(),
        ..before.clone()
    });
    tick(&w, 3);
    w.mux.vanish(&triton(), &id);
    w.ledger.set(LedgerState {
        ran: w.ledger.state().ran,
        ..before
    });
    assert_eq!(tick(&w, 4).summons, [(id, Step::Started)]);
}

#[test]
fn a_hidden_session_keeps_its_place_under_the_cap() {
    let mut w = world();
    w.config.cap = 1;
    let id = w.at_work(&w.one, "s-1");
    w.mux.close_in_app(&triton(), &id);
    let second = w.assign(&w.two);

    let at_cap = Step::Pending(Pending::AtCap { running: 1, cap: 1 });
    let pumped = w.engine().pump(t(3)).unwrap();
    assert_eq!(pumped.summons, [(second.clone(), at_cap.clone())]);
    for at in [3, 3 + HIDDEN - 1] {
        assert_eq!(tick(&w, at).summons, [(second.clone(), at_cap.clone())]);
    }
    assert_eq!(w.mux.running(), [(triton(), id)]);
}

/// The Sentinel of the first task has reported at second 3 that it waits,
/// and a comment has woken its seat again. Gives the summon of the comment
/// and the one its program runs under.
fn reported_and_woken(w: &World) -> (SummonId, SummonId) {
    let carrier = w.at_work(&w.one, "s-1");
    let waits = Report::Waiting {
        on: WaitingOn::Seat { seat: uac() },
    };
    w.engine().report(&parsed("s-1"), waits, t(3)).unwrap();
    let seat = sentinel(&w.one);
    w.store()
        .comment(&Actor::Slayer, &w.one, Some(&seat), "The new one.", t(3))
        .unwrap();
    (summon(w.last_change(), "r4-comment", &seat), carrier)
}

#[test]
fn a_session_that_reported_and_was_closed_in_an_app_holds_its_seat_as_long() {
    let w = world();
    let (id, carrier) = reported_and_woken(&w);
    w.mux.close_in_app(&triton(), &carrier);

    let ending = Step::Pending(Pending::Ending);
    let pumped = w.engine().pump(t(4)).unwrap();
    assert!(
        matches!(&pumped.summons[..], [(found, Step::Unknown { .. })] if *found == id),
        "{:?}",
        pumped.summons
    );
    for second in [4, 4 + HIDDEN - 1] {
        let ticked = tick(&w, second);
        let [(_, step)] = &ticked.summons[..] else {
            panic!("one summon, got: {:?}", ticked.summons);
        };
        assert!(*step == ending || matches!(step, Step::Unknown { .. }));
    }
    assert_eq!(w.mux.running(), [(triton(), carrier.clone())]);
    w.mux.vanish(&triton(), &carrier);

    let ticked = tick(&w, 4 + HIDDEN);
    assert_eq!(ticked.summons, [(id.clone(), Step::Started)]);
    assert_eq!(w.mux.running(), [(triton(), id)]);
    assert!(w.ledger.state().ending.is_empty());
}

/// Its own stop is no riddle to the daemon, wherever it is killed around it:
/// the next session of the seat waits for nothing.
#[test]
fn a_session_the_daemon_stopped_is_over_at_once_also_after_a_kill() {
    let mut points = 0;
    for point in 1.. {
        let w = world();
        let (id, carrier) = reported_and_woken(&w);
        w.engine().pump(t(3)).unwrap();
        w.crash.after(point);
        let died = Crash::catch(|| tick(&w, 3 + GRACE)).is_err();
        w.crash.disarm();

        beat(&w, 4 + GRACE, 2);

        assert_eq!(w.mux.stopped(), [(triton(), carrier)], "point {point}");
        assert_eq!(w.mux.running(), [(triton(), id)], "point {point}");
        if !died {
            break;
        }
        points = point;
    }
    // That it stops it, the stop, that the seat is free, the count of the
    // start, the start, and that the new one runs.
    assert_eq!(points, 6);
}

/// Stopped without a note it would look like one a person closed, to a daemon
/// that begins anew.
#[test]
fn a_stop_that_cannot_be_written_down_is_not_made() {
    let w = world();
    let (id, carrier) = reported_and_woken(&w);
    w.engine().pump(t(3)).unwrap();
    w.ledger.fail_on_save(1);

    let ticked = tick(&w, 3 + GRACE);

    assert!(ticked.not_saved.is_some(), "{ticked:?}");
    assert_eq!(w.mux.told_to_stop(), []);
    beat(&w, 4 + GRACE, 2);
    assert_eq!(w.mux.told_to_stop(), [(triton(), carrier)]);
    assert_eq!(w.mux.running(), [(triton(), id)]);
}

/// What is over is forgotten: the ledger does not grow with every session.
#[test]
fn the_ledger_knows_the_sessions_that_run_and_no_others() {
    let w = world();
    let known = || -> Vec<SummonId> { w.ledger.state().ran.into_keys().collect() };
    let first = w.at_work(&w.one, "s-1");
    let second = w.assign(&w.two);
    beat(&w, 3, 2);
    assert_eq!(known(), [first.clone(), second.clone()]);
    let saved = w.ledger.saved();
    beat(&w, 5, 5);
    assert_eq!(w.ledger.saved(), saved, "nothing new is nothing to save");

    let waits = Report::Waiting {
        on: WaitingOn::Slayer,
    };
    w.engine().report(&parsed("s-1"), waits, t(10)).unwrap();
    tick(&w, 10 + GRACE);
    assert_eq!(known(), std::slice::from_ref(&second));
    w.mux.end(&triton(), &second);
    w.steer(maykr_core::steering::Action::Hold, &w.mission);
    tick(&w, 11 + GRACE);
    assert_eq!(known(), []);
}

/// The role was taken out of the configuration: nobody can ask for its
/// sessions any more, and nobody waits for them.
#[test]
fn a_session_of_a_role_that_is_gone_is_waited_for_by_nobody() {
    let mut w = world();
    let id = started(&w);
    w.config.roles.remove(&parsed("sentinel")).unwrap();

    let ticked = tick(&w, 1 + DEADLINE);

    assert_eq!(ticked.stalled, [(id, Stall::NoSeat)]);
    assert!(w.ledger.state().ran.is_empty());
}

/// Killed after any single step from the first look that misses the session
/// to the start of the next one, the daemon that comes up goes on. The seat
/// never has two sessions, the close can be undone for as long as the app
/// keeps it, and in the end the seat has one.
#[test]
fn a_daemon_killed_anywhere_while_a_session_may_run_on_starts_no_second_and_leaves_no_dead_seat() {
    // Undone within the time, or never.
    for undone in [true, false] {
        let mut points = 0;
        for point in 1.. {
            let w = world();
            let id = w.at_work(&w.one, "s-1");
            w.mux.close_in_app(&triton(), &id);
            w.crash.after(point);
            let mut died = false;
            for second in 3..=5 + HIDDEN {
                if second == 60 {
                    if undone {
                        w.mux.undo_close(&triton(), &id);
                    } else {
                        w.mux.vanish(&triton(), &id);
                    }
                }
                died |= Crash::catch(|| beat(&w, second, 1)).is_err();
                assert!(w.mux.running().len() <= 1, "point {point}: two at {second}");
            }
            w.crash.disarm();
            beat(&w, 6 + HIDDEN, 3);

            assert_eq!(w.mux.running().len(), 1, "point {point}: a dead seat");
            let sessions = if undone { 1 } else { 2 };
            assert_eq!(w.mux.started().len(), sessions, "point {point}");
            if undone {
                assert_eq!(w.mux.told_to_stop(), [], "point {point}");
            }
            if !died {
                break;
            }
            points = point;
        }
        // Undone: the look that misses it, and the look that finds it. Else
        // the end of the first and the start of the second as well.
        assert!(points >= if undone { 2 } else { 6 }, "only {points} points");
    }
}

/// Between the look of a tick and its stop lies whatever else the tick does.
/// A session that is back by then is at work.
#[test]
fn a_close_that_is_undone_right_after_the_look_costs_no_session() {
    let w = world();
    let id = w.at_work(&w.one, "s-1");
    w.mux.close_in_app(&triton(), &id);
    tick(&w, 3);
    let (mux, back) = (w.mux.clone(), id.clone());
    let undone = move || {
        mux.undo_close(&triton(), &back);
        Duration::ZERO
    };
    let pace = Pace {
        elapsed: Rc::new(undone),
        changes: Duration::MAX,
        beat: Duration::MAX,
    };

    (w.engine().paced(pace, None).tick(t(3 + HIDDEN))).unwrap();

    assert_eq!(w.mux.told_to_stop(), []);
    assert_eq!(tick(&w, 4 + HIDDEN).crashed, []);
    assert_eq!(w.mux.running(), [(triton(), id)]);
}

/// The ledger of another Project, copied or damaged: what it names is not
/// this Project's to stop, and its session may be at work.
#[test]
fn a_session_of_another_project_is_never_stopped_for_being_gone() {
    let w = world();
    let theirs: SummonId = parsed("7:r4-assign:sentinel@orrery/orrery-1");
    let spec = maykr_core::LaunchSpec::for_summon(&theirs, &parsed("orrery-1"));
    w.mux.clone().start(&triton(), &theirs, &spec).unwrap();
    let mut state = w.ledger.state();
    state.ran.insert(theirs.clone(), Some(t(1)));
    w.ledger.set(state);

    beat(&w, 2 + HIDDEN, 3);

    assert_eq!(w.mux.told_to_stop(), []);
    assert_eq!(w.mux.running(), [(triton(), theirs)]);
    assert!(w.ledger.state().ran.is_empty());
}
