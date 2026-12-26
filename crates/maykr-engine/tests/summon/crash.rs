//! Scenario 5b at every point: the daemon dies after each single side effect
//! between the change and the receipt, and after any two of them. Whatever
//! the point, one session exists for the summon, the bead has one owner, and
//! the wake arrives.
//!
//! The crash is real for the engine: it is dropped in the middle of its step,
//! right after the side effect, and a new one is built over the same work
//! store, mux and ledger. The points are not written out by hand: a first
//! run without a crash counts the side effects, and the loop takes each.

use maykr_core::{
    Actor, BeadStore, ChangeKind, ChangeSeq, ClaimNumber, Mux, SeatAddress, SessionId,
    SessionState, SummonId,
};
use maykr_engine::{Brief, pointer};
use maykr_testkit::Crash;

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
    /// The second at which the session got it.
    fetched_at: u64,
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
    run_on(w, id, carrier, way, crash_after, 0)
}

/// As `run`, and when the lives are over and the session has no brief, the
/// daemon lives on, for `patient` more lives that are a little more than a
/// receipt deadline apart: a pointer that was counted and never typed is
/// typed when it went unanswered, and no sooner.
fn run_on(
    w: World,
    id: &SummonId,
    carrier: &SummonId,
    way: Way,
    crash_after: &[u64],
    patient: u64,
) -> Ran {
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
    for life in 0..LIVES + patient {
        let waited = life.saturating_sub(LIVES - 1) * (DEADLINE + 1);
        let second = 1 + life.min(LIVES - 1) * way.downtime + waited;
        let now = t(second);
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
                brief = Some((got, second));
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
    let (brief, fetched_at) =
        brief.unwrap_or_else(|| panic!("the wake was lost: {way:?}, {crash_after:?}"));

    // Long after, with everything quiet: nothing more happens.
    let late = t(LIVES * way.downtime + (10 + patient) * DEADLINE);
    let mut engine = w.engine();
    assert_eq!(engine.pump(late).expect("pump").summons, []);
    assert_eq!(engine.tick(late).expect("tick").summons, []);

    let effects = w.crash.effects() - before;
    Ran {
        w,
        brief,
        fetched_at,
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
        // the save that it runs, the claim, the save of the receipt, the
        // save of the cursor past the claim. If this number falls, the loops
        // below got shorter.
        assert_eq!(ran.effects, 7, "{way:?}");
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

/// As many more lives as a pointer may be typed: each of them can make up
/// for one typing that was counted and not made.
const PATIENT: u64 = 3;

/// What must hold for a pointer however the daemon died on the way.
fn one_session_and_the_pointer_arrived(ran: &Ran, running: &SummonId, id: &SummonId, what: &str) {
    let w = &ran.w;
    // No second session for the seat, ever.
    assert_eq!(w.mux.started(), [(ganymede(), running.clone())], "{what}");
    // The pointer arrived, and nothing else was typed.
    let sent = w.mux.sent(&ganymede(), running);
    assert!(sent.iter().all(|text| *text == pointer(id)), "{what}");
    if ran.fetched_at <= 1 + DEADLINE {
        // Within the time a pointer stands it is never typed a second
        // time, however often the daemon died: it knows what it set out to
        // do.
        assert_eq!(sent.len(), 1, "{what}: {sent:?}");
    } else {
        // A daemon that was away for longer finds a pointer that went
        // unanswered for its time, and types it again before the session
        // calls: once more for each time it died.
        assert!((1..=1 + ran.crashes).contains(&sent.len()), "{what}");
    }
    // A typing is counted before it is made: the count is never too low,
    // and one too high for each time the daemon died between the two.
    let intent = w.intent(id);
    let counted = intent.pointer.as_ref().expect("a pointer").typed;
    let made = u32::try_from(sent.len()).unwrap();
    let most = made + u32::try_from(ran.crashes).unwrap();
    assert!((made..=most).contains(&counted), "{what}: {counted}");
    assert!(counted <= w.config.max_starts, "{what}: {counted}");
    // And the wake with it.
    assert_eq!(ran.brief.summon, *id, "{what}");
    assert_eq!(ran.brief.seat, uac(), "{what}");
    assert!(intent.is_settled(), "{what}");
    assert_eq!(intent.starts, 0, "{what}");
    assert_eq!(intent.stalled, None, "{what}");
    assert_eq!(w.ledger.state().cursor, w.last_change(), "{what}");
    assert_eq!(w.ledger.state().intents.len(), 2, "{what}");
    assert_eq!(w.engine().inbox_slayer().unwrap(), [], "{what}");
}

#[test]
fn a_crash_at_any_point_of_a_pointer_starts_no_second_session_and_loses_no_wake() {
    for way in WAYS {
        let (w, running, id) = woken_again();
        let points = run(w, &id, &running, way, &[]).effects;
        // The save of cursor and intent, the save of the count, the
        // pointer, the save of the receipt.
        assert_eq!(points, 4, "{way:?}");

        for point in 1..=points {
            let (w, running, id) = woken_again();
            let ran = run_on(w, &id, &running, way, &[point], PATIENT);
            let what = format!("{way:?}, crash after side effect {point}");

            assert_eq!(ran.crashes, 1, "{what}");
            one_session_and_the_pointer_arrived(&ran, &running, &id, &what);
        }
    }
}

#[test]
fn a_pointer_that_was_counted_and_not_typed_is_typed_when_its_time_is_over() {
    // The one point at which a pointer could be lost: the daemon wrote
    // down that it types, and died before it did.
    let way = WAYS[0];
    let (w, running, id) = woken_again();

    let ran = run_on(w, &id, &running, way, &[2], PATIENT);

    let pointed = ran.w.intent(&id).pointer.expect("a pointer");
    assert_eq!(ran.w.mux.sent(&ganymede(), &running), [pointer(&id)]);
    // Counted twice, typed once: not in any of the lives right after the
    // crash, in a hurry, but in the first one after the time it would have
    // stood had it been typed.
    assert_eq!(pointed.typed, 2);
    assert_eq!(pointed.since, t(1));
    assert_eq!(pointed.last, Some(t(LIVES + DEADLINE + 1)));
    assert_eq!(ran.fetched_at, LIVES + DEADLINE + 1);
}

#[test]
fn two_crashes_at_any_two_points_of_a_pointer_change_nothing_about_it() {
    for way in WAYS {
        let mut both = 0;
        for first in 1..=4 {
            for second in 1..=4 {
                let (w, running, id) = woken_again();
                let ran = run_on(w, &id, &running, way, &[first, second], PATIENT);
                let what = format!("{way:?}, crashes after {first} and then {second}");

                assert!(ran.crashes >= 1, "{what}");
                both += usize::from(ran.crashes == 2);
                one_session_and_the_pointer_arrived(&ran, &running, &id, &what);
            }
        }
        assert!(both >= 4, "{way:?}: only {both} runs died twice");
    }
}

// A session that never fetches: the pointer is typed again on its rhythm,
// up to its bound, and then the Slayer is told. The daemon dies on the way.

/// The seconds between two ticks of the daemon in the long run.
const BEAT: u64 = 20;

/// What the long run left behind.
struct Repeated {
    w: World,
    /// When a pointer was typed.
    typings: Vec<u64>,
    crashes: usize,
    effects: u64,
}

/// The daemon ticks every `BEAT` seconds for ten deadlines, and the session
/// of the seat never fetches its brief. The daemon dies after the side
/// effects counted in `crash_after`, as in `run`, and comes up for the next
/// tick.
fn never_fetched(crash_after: &[u64]) -> Repeated {
    let (w, running, id) = woken_again();
    let before = w.crash.effects();
    let mut to_come = crash_after.iter();
    let mut arm = |crash: &Crash| {
        if let Some(n) = to_come.next() {
            crash.after(*n);
        }
    };
    arm(&w.crash);

    let (mut typings, mut crashes) = (Vec::new(), 0);
    for beat in 0..=10 * DEADLINE / BEAT {
        let at = 1 + beat * BEAT;
        let lived = Crash::catch(|| {
            let mut engine = w.engine();
            engine.pump(t(at)).expect("pump");
            engine.tick(t(at)).expect("tick");
        });
        if lived.is_err() {
            crashes += 1;
            arm(&w.crash);
        }
        let typed = w.mux.sent(&ganymede(), &running).len();
        assert!(typed <= typings.len() + 1, "two pointers in one tick");
        if typed > typings.len() {
            typings.push(at);
        }
    }
    w.crash.disarm();
    let sent = w.mux.sent(&ganymede(), &running);
    assert!(sent.iter().all(|text| *text == pointer(&id)));
    assert_eq!(w.mux.started(), [(ganymede(), running)]);
    let effects = w.crash.effects() - before;
    Repeated {
        w,
        typings,
        crashes,
        effects,
    }
}

/// The notices in the Slayer's inbox.
fn notices(w: &World) -> usize {
    w.engine().inbox_slayer().unwrap().len()
}

#[test]
fn a_pointer_nobody_answers_is_typed_on_its_rhythm_up_to_its_bound_whenever_the_daemon_dies() {
    let quiet = never_fetched(&[]);
    assert_eq!(quiet.crashes, 0);
    // Three pointers, each when the one before stood for its time at the
    // tick before, and then one notice.
    assert_eq!(quiet.typings, [1, 81, 161]);
    assert_eq!(notices(&quiet.w), 1);
    // The save of cursor and intent; a save and a typing for each pointer;
    // the save of the notice-worthy state with the notice, the note in the
    // inbox, the save of the ledger without the notice.
    assert!(quiet.effects >= 9, "{}", quiet.effects);

    for point in 1..=quiet.effects {
        let ran = never_fetched(&[point]);
        let what = format!("crash after side effect {point}: {:?}", ran.typings);
        assert_eq!(ran.crashes, 1, "{what}");

        // Never more than the bound, and at most one typing less: the one
        // the daemon had counted when it died.
        assert!(matches!(ran.typings.len(), 2 | 3), "{what}");
        // Never twice in a row: a pointer stands for its deadline, whether
        // the daemon typed it, or only knows that it set out to.
        for pair in ran.typings.windows(2) {
            assert!(pair[1] - pair[0] > DEADLINE, "{what}");
        }
        // The Slayer is told, once.
        assert_eq!(notices(&ran.w), 1, "{what}");
        let state = ran.w.ledger.state();
        assert!(state.reactions.is_empty(), "{what}");
        let counted = state.intents.values().filter_map(|i| i.pointer.clone());
        assert_eq!(counted.map(|p| p.typed).collect::<Vec<_>>(), [3], "{what}");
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
