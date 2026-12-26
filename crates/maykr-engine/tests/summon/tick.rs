//! `tick`: what became of the summons that are not settled. Running: wait.
//! Certainly absent: start again. Unknown: stop and say why.

use std::collections::BTreeMap;

use maykr_core::steering::Action;
use maykr_core::{Actor, BeadStore, Mux, SessionId, SessionState, Stall, Stalled, SummonId};
use maykr_engine::{BriefError, HIDDEN_FOR, Pending, Step, pointer};
use maykr_testkit::Crash;

use super::{DEADLINE, World, ganymede, parsed, t, triton, world};

fn session() -> SessionId {
    parsed("s-1")
}

/// The Slayer assigns `one` and the pump starts its Sentinel, at second 1.
fn started(w: &World) -> SummonId {
    let id = w.assign(&w.one);
    w.engine().pump(t(1)).unwrap();
    id
}

#[test]
fn a_running_session_without_a_receipt_is_waited_for() {
    let w = world();
    let id = started(&w);
    let saved = w.ledger.saved();

    for second in [1, 2, 1 + DEADLINE] {
        let ticked = w.engine().tick(t(second)).unwrap();
        assert_eq!(ticked.summons, [(id.clone(), Step::Running)]);
        assert_eq!(ticked.stalled, []);
        assert_eq!(ticked.not_saved, None);
    }
    assert_eq!(w.mux.started().len(), 1);
    assert_eq!(w.ledger.saved(), saved, "waiting writes nothing");
}

#[test]
fn past_the_receipt_deadline_it_is_notice_worthy_and_no_second_session_starts() {
    let w = world();
    let id = started(&w);
    let late = t(1 + DEADLINE + 1);

    let ticked = w.engine().tick(late).unwrap();

    assert_eq!(ticked.summons, [(id.clone(), Step::Overdue)]);
    assert_eq!(ticked.stalled, [(id.clone(), Stall::ReceiptOverdue)]);
    let recorded = Stalled {
        why: Stall::ReceiptOverdue,
        since: late,
    };
    assert_eq!(w.intent(&id).stalled, Some(recorded.clone()));
    assert_eq!(w.mux.started().len(), 1);
    assert_eq!(w.mux.running().len(), 1);

    // The state stays, the notice is given once, by a new engine too.
    w.engine().tick(t(99)).unwrap();
    let saved = w.ledger.saved();
    for second in [100, 1000, 100_000] {
        let ticked = w.engine().tick(t(second)).unwrap();
        assert_eq!(ticked.summons, [(id.clone(), Step::Overdue)]);
        assert_eq!(ticked.stalled, []);
    }
    assert_eq!(w.intent(&id).stalled, Some(recorded));
    assert_eq!(w.ledger.saved(), saved);
    assert_eq!(w.mux.started().len(), 1);

    // A late receipt is a receipt.
    w.engine().brief(&id, &session(), t(100_001)).unwrap();
    assert_eq!(w.engine().tick(t(100_002)).unwrap().summons, []);
}

/// It is certain when the session can have been hidden no longer (`hidden`).
#[test]
fn a_session_that_is_certainly_absent_is_started_again_under_the_same_id() {
    let w = world();
    let id = started(&w);
    // The Arena came back from a reboot without it.
    w.mux.vanish(&triton(), &id);
    assert_eq!(w.mux.state(&triton(), &id), SessionState::Absent);
    w.engine().tick(t(2)).unwrap();
    let certain = 2 + HIDDEN_FOR.as_secs();

    let ticked = w.engine().tick(t(certain)).unwrap();

    assert_eq!(ticked.summons, [(id.clone(), Step::Started)]);
    assert_eq!(
        w.mux.started(),
        [(triton(), id.clone()), (triton(), id.clone())]
    );
    assert_eq!(w.mux.running(), [(triton(), id.clone())]);
    // The attempt is counted and the deadline runs anew.
    let intent = w.intent(&id);
    assert_eq!(intent.starts, 2);
    assert_eq!(intent.fired_at, Some(t(certain)));
    assert_eq!(
        w.engine().tick(t(certain + DEADLINE)).unwrap().summons,
        [(id, Step::Running)]
    );
}

#[test]
fn a_session_that_ended_before_it_fetched_its_brief_is_started_again() {
    let w = world();
    let id = started(&w);
    w.mux.end(&triton(), &id);

    let ticked = w.engine().tick(t(9)).unwrap();

    assert_eq!(ticked.summons, [(id.clone(), Step::Started)]);
    assert_eq!(w.mux.running(), [(triton(), id.clone())]);
    assert_eq!(w.intent(&id).starts, 2);
}

#[test]
fn starts_for_one_summon_are_bounded() {
    let w = world();
    let id = started(&w);
    assert_eq!(w.config.max_starts, 3);
    for second in [2, 3] {
        w.mux.end(&triton(), &id);
        let ticked = w.engine().tick(t(second)).unwrap();
        assert_eq!(ticked.summons, [(id.clone(), Step::Started)]);
    }
    assert_eq!(w.intent(&id).starts, 3);

    // The third session is over too. That was the last.
    w.mux.end(&triton(), &id);
    let ticked = w.engine().tick(t(4)).unwrap();

    let spent = Step::Pending(Pending::StartsSpent { starts: 3 });
    assert_eq!(ticked.summons, [(id.clone(), spent.clone())]);
    assert_eq!(ticked.stalled, [(id.clone(), Stall::StartsSpent)]);
    assert_eq!(w.mux.started().len(), 3);
    assert_eq!(w.mux.running(), []);

    // Said once; the intent is kept.
    let again = w.engine().tick(t(5)).unwrap();
    assert_eq!(again.summons, [(id.clone(), spent)]);
    assert_eq!(again.stalled, []);
    assert!(!w.intent(&id).is_settled());
}

#[test]
fn an_arena_that_cannot_be_reached_is_unknown_and_nothing_is_started_twice() {
    let w = world();
    let id = started(&w);
    w.mux.make_unreachable(&triton());

    // Within the deadline and long past it: nothing is known, nothing is
    // done, and the answer says why.
    for second in [2, 1 + DEADLINE + 1, 100_000] {
        let ticked = w.engine().tick(t(second)).unwrap();
        assert_eq!(ticked.summons.len(), 1);
        match &ticked.summons[0] {
            (found, Step::Unknown { reason }) => {
                assert_eq!(found, &id);
                assert!(reason.contains("triton"), "{reason}");
            }
            other => panic!("the state must be unknown, got: {other:?}"),
        }
        assert_eq!(ticked.stalled, [], "unknown is not overdue");
    }
    assert_eq!(w.mux.started(), [(triton(), id.clone())]);
    assert_eq!(w.intent(&id).starts, 1);
    assert_eq!(w.intent(&id).stalled, None);

    // The Arena returns; the session was alive the whole time.
    w.mux.make_reachable(&triton());
    let ticked = w.engine().tick(t(100_001)).unwrap();
    assert_eq!(ticked.summons, [(id.clone(), Step::Overdue)]);
    assert_eq!(w.mux.started().len(), 1);
}

/// What a mux says of a terminal that stands in its way.
const STRAY: &str = "the terminal labelled \"notes\" is none of this mux: close it";

/// Two reasons for one silence. An Arena that is away comes back by itself;
/// one that refuses to say what runs there needs somebody to look.
#[test]
fn an_arena_that_refuses_to_list_its_sessions_is_not_away_and_says_why() {
    let w = world();
    let id = started(&w);
    let refused = BTreeMap::from([(triton(), STRAY.to_owned())]);
    w.mux.refuses_lists(&triton(), Some(STRAY));

    // Nothing is started and nothing is stopped there, as with every unknown.
    for second in [2, 1 + DEADLINE + 1] {
        let ticked = w.engine().tick(t(second)).unwrap();
        assert_eq!(
            (&ticked.unreachable[..], &ticked.refused),
            (&[][..], &refused)
        );
        let [(found, Step::Unknown { reason })] = &ticked.summons[..] else {
            panic!("the state must be unknown, got: {:?}", ticked.summons);
        };
        assert!(*found == id && reason.contains(STRAY), "{reason}");
        assert_eq!(ticked.stalled, []);
    }
    let state = w.ledger.state();
    assert!(state.unreachable.is_empty());
    assert_eq!(state.refused, refused);
    let saved = w.ledger.saved();
    w.engine().tick(t(100)).unwrap();
    assert_eq!(w.ledger.saved(), saved, "nothing new is nothing to save");

    // Then it is away: what it would refuse, nobody knows.
    w.mux.make_unreachable(&triton());
    let ticked = w.engine().tick(t(101)).unwrap();
    assert_eq!(
        (ticked.unreachable, ticked.refused.len()),
        (vec![triton()], 0)
    );
    // And then the terminal in the way is closed.
    w.mux.make_reachable(&triton());
    w.mux.refuses_lists(&triton(), None);
    let ticked = w.engine().tick(t(102)).unwrap();
    assert_eq!((ticked.unreachable.len(), ticked.refused.len()), (0, 0));
    assert!(w.ledger.state().refused.is_empty());
    assert_eq!(w.mux.started(), [(triton(), id)]);
}

#[test]
fn a_summon_for_an_arena_that_cannot_be_reached_is_kept_and_started_once_it_can() {
    let w = world();
    w.mux.make_unreachable(&triton());
    let id = w.assign(&w.one);

    let pumped = w.engine().pump(t(1)).unwrap();

    assert!(matches!(&pumped.summons[..], [(_, Step::Unknown { .. })]));
    assert_eq!(pumped.cursor, w.last_change());
    assert_eq!(w.intent(&id).fired_at, None);
    assert!(matches!(
        &w.engine().tick(t(2)).unwrap().summons[..],
        [(_, Step::Unknown { .. })]
    ));
    assert_eq!(w.mux.started(), []);

    w.mux.make_reachable(&triton());
    assert_eq!(
        w.engine().tick(t(3)).unwrap().summons,
        [(id.clone(), Step::Started)]
    );
    assert_eq!(
        w.engine().tick(t(4)).unwrap().summons,
        [(id.clone(), Step::Running)]
    );
    assert_eq!(w.mux.started(), [(triton(), id)]);
}

#[test]
fn an_intent_saved_but_never_started_is_started_by_the_tick() {
    let w = world();
    let id = w.assign(&w.one);
    // The daemon dies right after the save of cursor and intent.
    w.crash.after(1);
    let crashed = Crash::catch(|| w.engine().pump(t(1)));
    assert!(crashed.is_err());
    assert_eq!(w.ledger.state().cursor, w.last_change());
    assert_eq!(w.intent(&id).fired_at, None);
    assert_eq!(w.mux.started(), []);

    // The restarted daemon has nothing to pump: the cursor is past the
    // change. The tick finds the intent.
    assert_eq!(w.engine().pump(t(2)).unwrap().summons, []);
    let ticked = w.engine().tick(t(2)).unwrap();

    assert_eq!(ticked.summons, [(id.clone(), Step::Started)]);
    assert_eq!(w.mux.started(), [(triton(), id)]);
}

#[test]
fn a_start_is_counted_before_it_is_made() {
    let w = world();
    let id = w.assign(&w.one);
    // The daemon dies right after it saved the count, before the start.
    w.crash.after(2);
    assert!(Crash::catch(|| w.engine().pump(t(1))).is_err());
    assert_eq!(w.mux.started(), []);
    assert_eq!(w.intent(&id).starts, 1);
    assert_eq!(w.intent(&id).fired_at, Some(t(1)));

    // The Arena has no session for the seat, for certain: the tick starts
    // one, and counts again. The count is one too high, never too low.
    let ticked = w.engine().tick(t(2)).unwrap();

    assert_eq!(ticked.summons, [(id.clone(), Step::Started)]);
    assert_eq!(w.mux.started(), [(triton(), id.clone())]);
    assert_eq!(w.intent(&id).starts, 2);
}

#[test]
fn a_session_started_right_before_a_crash_is_found_and_was_counted() {
    let w = world();
    let id = w.assign(&w.one);
    // The daemon dies right after the start.
    w.crash.after(3);
    assert!(Crash::catch(|| w.engine().pump(t(1))).is_err());
    assert_eq!(w.mux.started().len(), 1);

    let ticked = w.engine().tick(t(2)).unwrap();

    assert_eq!(ticked.summons, [(id.clone(), Step::Running)]);
    assert_eq!(w.mux.started(), [(triton(), id.clone())]);
    assert_eq!(w.intent(&id).starts, 1, "the start is in the count");
}

#[test]
fn no_crash_makes_a_session_start_more_often_than_allowed() {
    // The daemon dies after every single side effect of every tick, the
    // session is over each time, and still the summon gets at most
    // `max_starts` sessions.
    let w = world();
    let id = w.assign(&w.one);
    for round in 0..40 {
        let second = 2 + round;
        w.mux.end(&triton(), &id);
        w.crash.after(1 + round % 3);
        let _ = Crash::catch(|| {
            let mut engine = w.engine();
            engine.pump(t(second)).unwrap();
            engine.tick(t(second)).unwrap();
        });
        w.crash.disarm();
    }
    assert_eq!(w.config.max_starts, 3);
    assert!(w.mux.started().len() <= 3, "{:?}", w.mux.started());
    assert_eq!(w.intent(&id).starts, 3);
}

#[test]
fn a_settled_summon_is_left_alone() {
    let w = world();
    let id = started(&w);
    w.engine().brief(&id, &session(), t(2)).unwrap();
    let saved = w.ledger.saved();

    assert_eq!(w.engine().tick(t(3)).unwrap().summons, []);
    assert_eq!(w.ledger.saved(), saved);
    // The session did its work, reported and ended. The summon is
    // finished: nothing starts again for it.
    let done = maykr_core::Report::Done { head: None };
    w.engine().report(&session(), done, t(4)).unwrap();
    w.mux.end(&triton(), &id);
    let ticked = w.engine().tick(t(1000)).unwrap();
    assert_eq!(ticked.summons, []);
    assert_eq!(ticked.crashed, []);
    assert_eq!(w.mux.started().len(), 1);
    assert!(w.ledger.state().intents.is_empty());
}

#[test]
fn a_summon_whose_brief_was_refused_for_good_is_not_started_again() {
    let w = world();
    let id = started(&w);
    let other = parsed("sentinel@maykr/bead-3");
    w.store()
        .claim(&Actor::Daemon, &w.one, &other, t(600), t(2))
        .unwrap();
    let refused = w.engine().brief(&id, &session(), t(3)).unwrap_err();
    assert!(refused.must_end());
    w.mux.end(&triton(), &id);

    assert_eq!(w.engine().tick(t(4)).unwrap().summons, []);
    assert_eq!(w.mux.started().len(), 1);
}

#[test]
fn a_pointer_that_was_never_followed_becomes_a_session_when_its_carrier_ends() {
    let w = world();
    let first = w.go_on_a_new_epic("One more Mission");
    let second = w.go_on_a_new_epic("And another");
    w.engine().pump(t(1)).unwrap();
    assert_eq!(w.mux.sent(&ganymede(), &first), [pointer(&second)]);
    // The running session fetches its own brief, never the second, and ends.
    w.engine().brief(&first, &session(), t(2)).unwrap();
    assert_eq!(
        w.engine().tick(t(3)).unwrap().summons,
        [(second.clone(), Step::Running)]
    );
    w.mux.end(&ganymede(), &first);

    let ticked = w.engine().tick(t(4)).unwrap();

    // The wake is not lost with the session it was sent to.
    assert_eq!(ticked.summons, [(second.clone(), Step::Started)]);
    assert_eq!(w.mux.running(), [(ganymede(), second.clone())]);
    assert_eq!(w.intent(&second).starts, 1);
}

#[test]
fn a_pointer_is_sent_once_while_its_session_runs() {
    let w = world();
    let first = w.go_on_a_new_epic("One more Mission");
    let second = w.go_on_a_new_epic("And another");
    w.engine().pump(t(1)).unwrap();

    for tick in 2..6 {
        w.engine().tick(t(tick)).unwrap();
    }

    assert_eq!(w.mux.sent(&ganymede(), &first), [pointer(&second)]);
}

#[test]
fn a_hold_keeps_a_summon_from_being_started_again_until_it_is_cleared() {
    let w = world();
    let id = started(&w);
    w.steer(Action::Hold, &w.mission);
    // The session comes up under the hold, is told to end and ends.
    let refused = w.engine().brief(&id, &session(), t(2)).unwrap_err();
    assert!(matches!(refused, BriefError::Held { .. }));
    w.mux.end(&triton(), &id);

    let held = Step::Pending(Pending::Held {
        by: w.mission.clone(),
    });
    for second in [3, 1000] {
        let ticked = w.engine().tick(t(second)).unwrap();
        assert_eq!(ticked.summons, [(id.clone(), held.clone())]);
        assert_eq!(ticked.stalled, []);
    }
    assert_eq!(w.mux.started().len(), 1);

    // Cleared: the wake was kept, the session starts and gets its brief.
    w.steer(Action::ClearHold, &w.mission);
    let ticked = w.engine().tick(t(1001)).unwrap();
    assert_eq!(ticked.summons, [(id.clone(), Step::Started)]);
    w.engine().brief(&id, &session(), t(1002)).unwrap();
    assert_eq!(
        w.store.show(&w.one).unwrap().owner.unwrap().seat,
        super::sentinel(&w.one)
    );
}

#[test]
fn a_tick_goes_through_the_open_summons_in_the_order_of_their_changes() {
    let w = world();
    let first = w.assign(&w.two);
    let second = w.go_on_a_new_epic("One more Mission");
    let third = w.assign(&w.one);
    w.engine().pump(t(1)).unwrap();

    let ticked = w.engine().tick(t(2)).unwrap();

    let ids: Vec<&SummonId> = ticked.summons.iter().map(|(id, _)| id).collect();
    assert_eq!(ids, [&first, &second, &third]);
    assert!(first.seq() < second.seq() && second.seq() < third.seq());
}

#[test]
fn a_tick_that_cannot_save_stops_and_the_next_one_goes_on() {
    let w = world();
    let first = w.assign(&w.one);
    let second = w.assign(&w.two);
    w.engine().pump(t(1)).unwrap();
    w.mux.end(&triton(), &first);
    w.mux.end(&triton(), &second);
    // The first save notes that both are over.
    w.ledger.fail_on_save(2);

    let ticked = w.engine().tick(t(2)).unwrap();

    // The count of the first could not be saved, so nothing was started,
    // and the tick did not go on to the second.
    assert!(ticked.not_saved.is_some());
    assert_eq!(ticked.summons, []);
    assert_eq!(w.mux.running(), []);
    assert_eq!(w.intent(&first).starts, 1);

    let ticked = w.engine().tick(t(3)).unwrap();
    assert_eq!(
        ticked.summons,
        [
            (first.clone(), Step::Started),
            (second.clone(), Step::Started)
        ]
    );
    assert_eq!(w.mux.started().len(), 4, "each started twice, none thrice");
}

#[test]
fn a_tick_with_nothing_open_does_nothing() {
    let w = world();
    let saved = w.ledger.saved();
    let ticked = w.engine().tick(t(1)).unwrap();
    assert_eq!(ticked.summons, []);
    assert_eq!(ticked.stalled, []);
    assert_eq!(w.ledger.saved(), saved);
}
