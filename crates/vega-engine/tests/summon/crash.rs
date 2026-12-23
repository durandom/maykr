//! Scenario 5b at every point: the daemon dies after each single side effect
//! between the change and the receipt, and after any two of them. Whatever
//! the point, one session exists for the summon, the bead has one owner, and
//! the wake arrives.
//!
//! The crash is real for the engine: it is dropped in the middle of its step,
//! right after the side effect, and a new one is built over the same work
//! store, mux and ledger. The points are not written out by hand: a first
//! run without a crash counts the side effects, and the loop takes each.

use vega_core::{
    Actor, BeadStore, ChangeKind, ChangeSeq, ClaimNumber, Mux, SeatAddress, SessionId,
    SessionState, SummonId,
};
use vega_engine::{Brief, pointer};
use vega_testkit::Crash;

use super::{DEADLINE, World, ganymede, parsed, sentinel, t, triton, uac, world};

/// Who gets to act first when a daemon comes up.
#[derive(Debug, Clone, Copy)]
enum Order {
    /// The daemon pumps and ticks, then the session makes its first call.
    DaemonFirst,
    /// The session was up already and calls the moment the daemon answers.
    SessionFirst,
}

/// One way to run the scenario.
#[derive(Debug, Clone, Copy)]
struct Way {
    order: Order,
    /// The seconds between the death of a daemon and the next one coming up.
    downtime: u64,
}

/// Quick restarts, and restarts that take longer than the receipt deadline.
const WAYS: [Way; 4] = [
    Way {
        order: Order::DaemonFirst,
        downtime: 1,
    },
    Way {
        order: Order::SessionFirst,
        downtime: 1,
    },
    Way {
        order: Order::DaemonFirst,
        downtime: DEADLINE + 10,
    },
    Way {
        order: Order::SessionFirst,
        downtime: DEADLINE + 10,
    },
];

/// The most lives a daemon gets to bring one wake home. Two crashes need
/// three; the rest is slack that a lost wake would use up.
const LIVES: u64 = 6;

fn session() -> SessionId {
    parsed("s-1")
}

/// What a run left behind.
struct Ran {
    w: World,
    /// The brief as the session got it in the end.
    brief: Brief,
    /// How often the daemon died.
    crashes: usize,
    /// The side effects from the change to the receipt and the quiet after.
    effects: u64,
}

/// Runs a scenario until the session has the brief for `id`, killing the
/// daemon after the side effects counted in `crash_after`: the first number
/// counts from the start, each further one from the restart before it.
///
/// One life of the daemon: it pumps and ticks; the session that runs under
/// `carrier`, once it knows of the summon, fetches the brief for `id`; the
/// daemon pumps and ticks again. In which order, the way says.
fn run(w: World, id: &SummonId, carrier: &SummonId, way: Way, crash_after: &[u64]) -> Ran {
    let arena = w.config.roles[&id.seat().role].arena.clone();
    let before = w.crash.effects();
    let mut to_come = crash_after.iter();
    let mut arm = |crash: &Crash| {
        if let Some(n) = to_come.next() {
            crash.after(*n);
        }
    };
    arm(&w.crash);

    let mut brief = None;
    let mut crashes = 0;
    for life in 0..LIVES {
        let now = t(1 + life * way.downtime);
        let lived = Crash::catch(|| {
            let mut engine = w.engine();
            let mut got = None;
            let mut call = |engine: &mut super::TestEngine| {
                // A session knows the summon from its launch spec, or
                // from the pointer it was sent.
                let knows = carrier == id || w.mux.sent(&arena, carrier).contains(&pointer(id));
                if knows && w.mux.state(&arena, carrier) == SessionState::Running {
                    let fetched = engine.brief(id, &session(), now);
                    got = Some(fetched.expect("the session gets its brief"));
                }
            };
            if let Order::SessionFirst = way.order {
                call(&mut engine);
            }
            engine.pump(now).expect("pump");
            engine.tick(now).expect("tick");
            call(&mut engine);
            engine.pump(now).expect("pump");
            engine.tick(now).expect("tick");
            got
        });
        match lived {
            Ok(Some(got)) => {
                brief = Some(got);
                break;
            }
            // A life in which no session ran yet; the next one goes on.
            Ok(None) => {}
            Err(_) => {
                crashes += 1;
                arm(&w.crash);
            }
        }
    }
    w.crash.disarm();
    let brief = brief.unwrap_or_else(|| panic!("the wake was lost: {way:?}, {crash_after:?}"));

    // Long after, with everything quiet: nothing more happens.
    let late = t(LIVES * way.downtime + 10 * DEADLINE);
    let mut engine = w.engine();
    assert_eq!(engine.pump(late).expect("pump").summons, []);
    assert_eq!(engine.tick(late).expect("tick").summons, []);

    let effects = w.crash.effects() - before;
    Ran {
        w,
        brief,
        crashes,
        effects,
    }
}

/// The changes that made a seat the owner of a bead.
fn claims(w: &World) -> Vec<(SeatAddress, ClaimNumber)> {
    let changes = w.store.changes_since(ChangeSeq(0)).unwrap();
    let claimed = changes.into_iter().filter_map(|change| match change.what {
        ChangeKind::Claimed { owner, claim, .. } => Some((owner, claim)),
        _ => None,
    });
    claimed.collect()
}

// A change by the Slayer fires a summon; the session fetches its brief.

/// The Slayer assigns `one` to its Sentinel seat.
fn assigned() -> (World, SummonId) {
    let w = world();
    let id = w.assign(&w.one);
    (w, id)
}

/// What must hold however the daemon died on the way.
fn one_session_one_owner_and_the_wake_arrived(ran: &Ran, id: &SummonId, what: &str) {
    let Ran { w, brief, .. } = ran;
    let seat = sentinel(&w.one);

    // Exactly one session exists for the summon, and it was started once.
    assert_eq!(w.mux.started(), [(triton(), id.clone())], "{what}");
    assert_eq!(w.mux.running(), [(triton(), id.clone())], "{what}");
    assert_eq!(w.mux.sent(&triton(), id), Vec::<String>::new(), "{what}");

    // At most one owner: the bead was claimed once, for the seat.
    assert_eq!(claims(w), [(seat.clone(), ClaimNumber(1))], "{what}");
    let owner = w.store.show(&w.one).unwrap().owner.expect("an owner");
    assert_eq!((owner.seat, owner.claim), (seat.clone(), ClaimNumber(1)));

    // The wake is not lost: the session has its brief, the ledger its receipt.
    assert_eq!(brief.summon, *id, "{what}");
    assert_eq!(brief.seat, seat, "{what}");
    assert_eq!(brief.bead, w.one, "{what}");
    assert_eq!(brief.claim, Some(ClaimNumber(1)), "{what}");
    let state = w.ledger.state();
    assert_eq!(state.intents.len(), 1, "{what}");
    let intent = w.intent(id);
    assert_eq!(intent.receipt.map(|r| r.session), Some(session()), "{what}");
    // A start is counted before it is made: the count is never too low,
    // and one too high for each time the daemon died between the two.
    let most = 1 + u32::try_from(ran.crashes).unwrap();
    assert!((1..=most).contains(&intent.starts), "{what}");

    // Every change is dealt with, and the rule was counted once.
    assert_eq!(state.cursor, w.last_change(), "{what}");
    assert_eq!(state.attempts[&w.one][&parsed("r4-assign")], 1, "{what}");
}

#[test]
fn without_a_crash_the_scenario_has_the_side_effects_the_loops_go_through() {
    for way in WAYS {
        let (w, id) = assigned();
        let ran = run(w, &id, &id, way, &[]);

        assert_eq!(ran.crashes, 0);
        // The save of cursor and intent, the save of the count, the start,
        // the claim, the save of the receipt, the save of the cursor past
        // the claim. If this number falls, the loops below got shorter.
        assert_eq!(ran.effects, 6, "{way:?}");
        one_session_one_owner_and_the_wake_arrived(&ran, &id, "no crash");
    }
}

#[test]
fn a_crash_after_any_side_effect_leaves_one_session_one_owner_and_no_lost_wake() {
    for way in WAYS {
        let (w, id) = assigned();
        let points = run(w, &id, &id, way, &[]).effects;

        for point in 1..=points {
            let (w, id) = assigned();
            let ran = run(w, &id, &id, way, &[point]);

            let what = format!("{way:?}, crash after side effect {point}");
            assert_eq!(ran.crashes, 1, "{what}");
            one_session_one_owner_and_the_wake_arrived(&ran, &id, &what);
        }
    }
}

#[test]
fn two_crashes_at_any_two_points_change_nothing_about_it() {
    for way in WAYS {
        let (w, id) = assigned();
        let points = run(w, &id, &id, way, &[]).effects;

        let mut both = 0;
        for first in 1..=points {
            // The second crash comes after a side effect of the life that
            // follows the first; a life that has fewer is not killed again.
            for second in 1..=points {
                let (w, id) = assigned();
                let ran = run(w, &id, &id, way, &[first, second]);

                let what = format!("{way:?}, crashes after {first} and then {second}");
                assert!(ran.crashes >= 1, "{what}");
                both += usize::from(ran.crashes == 2);
                one_session_one_owner_and_the_wake_arrived(&ran, &id, &what);
            }
        }
        assert!(both >= 10, "{way:?}: only {both} runs died twice");
    }
}

// The same for a wake that reaches a seat whose session runs already.

/// The coordinating role runs and has its brief; then the Slayer says go on
/// another epic. Gives the id the session runs under and the new summon.
fn woken_again() -> (World, SummonId, SummonId) {
    let w = world();
    let running = w.go_on_a_new_epic("One more Mission");
    let mut engine = w.engine();
    engine.pump(t(0)).unwrap();
    engine.brief(&running, &session(), t(0)).unwrap();
    let id = w.go_on_a_new_epic("And another");
    (w, running, id)
}

#[test]
fn a_crash_at_any_point_of_a_pointer_starts_no_second_session_and_loses_no_wake() {
    for way in WAYS {
        let (w, running, id) = woken_again();
        let points = run(w, &id, &running, way, &[]).effects;
        // The save of cursor and intent, the pointer, the save of the mark,
        // the save of the receipt.
        assert_eq!(points, 4, "{way:?}");

        for point in 1..=points {
            let (w, running, id) = woken_again();
            let ran = run(w, &id, &running, way, &[point]);
            let what = format!("{way:?}, crash after side effect {point}");
            let w = &ran.w;

            // No second session for the seat, ever.
            assert_eq!(ran.crashes, 1, "{what}");
            assert_eq!(w.mux.started(), [(ganymede(), running.clone())], "{what}");
            // The pointer arrived: at least once, twice when the daemon
            // died between sending it and writing that down.
            let sent = w.mux.sent(&ganymede(), &running);
            assert!(matches!(sent.len(), 1 | 2), "{what}: {sent:?}");
            assert!(sent.iter().all(|text| *text == pointer(&id)), "{what}");
            // And the wake with it.
            assert_eq!(ran.brief.summon, id, "{what}");
            assert_eq!(ran.brief.seat, uac(), "{what}");
            assert!(w.intent(&id).is_settled(), "{what}");
            assert_eq!(w.intent(&id).starts, 0, "{what}");
            assert_eq!(w.ledger.state().cursor, w.last_change(), "{what}");
            assert_eq!(w.ledger.state().intents.len(), 2, "{what}");
        }
    }
}

#[test]
fn the_slayer_is_the_only_actor_besides_the_seat_in_the_scenario() {
    // The scenario is what it says: a change by the Slayer, then the claim
    // by the seat. Nothing in it is written by the daemon.
    let (w, id) = assigned();
    let assigned_at = id.seq();
    let ran = run(w, &id, &id, WAYS[0], &[]);
    let changes = ran.w.store.changes_since(ChangeSeq(assigned_at.0 - 1));
    let actors: Vec<Actor> = changes.unwrap().into_iter().map(|c| c.actor).collect();
    let seat = Actor::Seat {
        seat: sentinel(&ran.w.one),
        session: Some(session()),
    };
    assert_eq!(actors, [Actor::Slayer, seat]);
}
