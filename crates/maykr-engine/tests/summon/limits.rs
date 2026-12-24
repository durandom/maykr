//! Limits: at the cap a new summon stays pending. It is not dropped, and it
//! starts when a session ends.

use maykr_core::steering::Action;
use maykr_core::{LaunchSpec, Mux, SessionId, SummonId};
use maykr_engine::{Pending, Step, pointer};

use super::{World, ganymede, parsed, t, triton, world};

fn session() -> SessionId {
    parsed("s-1")
}

fn at_cap(running: u32, cap: u32) -> Step {
    Step::Pending(Pending::AtCap { running, cap })
}

fn capped(cap: u32) -> World {
    let mut w = world();
    w.config.cap = cap;
    w
}

#[test]
fn at_the_cap_a_summon_is_kept_pending_and_starts_after_a_session_ends() {
    let w = capped(1);
    let first = w.assign(&w.one);
    let second = w.assign(&w.two);

    let pumped = w.engine().pump(t(1)).unwrap();

    assert_eq!(
        pumped.summons,
        [
            (first.clone(), Step::Started),
            (second.clone(), at_cap(1, 1))
        ]
    );
    assert_eq!(w.mux.started(), [(triton(), first.clone())]);
    // Kept, with the cursor past its change: it is in the ledger.
    assert_eq!(pumped.cursor, w.last_change());
    let pending = w.intent(&second);
    assert_eq!(pending.fired_at, None);
    assert_eq!(pending.starts, 0);
    assert!(!pending.is_settled());

    // While the first session runs, the second summon waits, over restarts.
    w.engine().brief(&first, &session(), t(2)).unwrap();
    for second_ in [3, 4, 5000] {
        let ticked = w.engine().tick(t(second_)).unwrap();
        assert_eq!(ticked.summons, [(second.clone(), at_cap(1, 1))]);
        assert_eq!(ticked.stalled, []);
    }
    assert_eq!(w.mux.started().len(), 1);

    // The first session ends: capacity is free, the tick starts the second.
    w.mux.end(&triton(), &first);
    let ticked = w.engine().tick(t(5001)).unwrap();

    assert_eq!(ticked.summons, [(second.clone(), Step::Started)]);
    assert_eq!(w.mux.running(), [(triton(), second.clone())]);
    assert_eq!(w.intent(&second).fired_at, Some(t(5001)));
}

#[test]
fn pending_summons_start_oldest_first_one_per_free_place() {
    let w = capped(1);
    let third_bead = w.add(maykr_core::BeadKind::Task, "Add CI", Some(&w.mission));
    let first = w.assign(&w.one);
    let second = w.assign(&w.two);
    let third = w.assign(&third_bead);
    w.engine().pump(t(1)).unwrap();
    w.engine().brief(&first, &session(), t(2)).unwrap();
    w.mux.end(&triton(), &first);

    let ticked = w.engine().tick(t(3)).unwrap();

    assert_eq!(
        ticked.summons,
        [
            (second.clone(), Step::Started),
            (third.clone(), at_cap(1, 1))
        ]
    );
    assert_eq!(w.mux.running(), [(triton(), second)]);
}

#[test]
fn the_cap_counts_the_running_sessions_of_the_project_over_all_its_arenas() {
    let w = capped(2);
    let coordinator = w.go_on_a_new_epic("One more Mission");
    let first = w.assign(&w.one);
    let second = w.assign(&w.two);

    let pumped = w.engine().pump(t(1)).unwrap();

    // One on ganymede and one on triton make two.
    assert_eq!(
        pumped.summons,
        [
            (coordinator.clone(), Step::Started),
            (first.clone(), Step::Started),
            (second.clone(), at_cap(2, 2)),
        ]
    );
    assert_eq!(
        w.mux.running(),
        [(ganymede(), coordinator), (triton(), first)]
    );
}

#[test]
fn a_pointer_to_a_running_session_needs_no_free_place() {
    let w = capped(1);
    let first = w.go_on_a_new_epic("One more Mission");
    w.engine().pump(t(1)).unwrap();

    let second = w.go_on_a_new_epic("And another");
    let pumped = w.engine().pump(t(2)).unwrap();

    assert_eq!(
        pumped.summons,
        [(second.clone(), Step::Delivered { to: first.clone() })]
    );
    assert_eq!(w.mux.sent(&ganymede(), &first), [pointer(&second)]);
}

#[test]
fn a_session_of_another_project_takes_no_place() {
    let w = capped(1);
    // Another Project runs a session in the same Arena.
    let theirs: SummonId = parsed("7:r3:uac@other");
    let spec = LaunchSpec::for_summon(&theirs, &parsed("other-1"));
    w.mux.clone().start(&triton(), &theirs, &spec).unwrap();

    let id = w.assign(&w.one);
    let pumped = w.engine().pump(t(1)).unwrap();

    assert_eq!(pumped.summons, [(id, Step::Started)]);
}

#[test]
fn an_arena_that_cannot_be_reached_does_not_stop_the_starts_in_another() {
    let w = capped(3);
    // The Sentinels' Arena is off the network. The coordinating role runs
    // on ganymede, which can be reached.
    w.mux.make_unreachable(&triton());
    let id = w.go_on_a_new_epic("One more Mission");

    let pumped = w.engine().pump(t(1)).unwrap();

    assert_eq!(pumped.summons, [(id.clone(), Step::Started)]);
    assert_eq!(w.mux.started(), [(ganymede(), id)]);
}

#[test]
fn the_sessions_of_an_arena_that_cannot_be_reached_count_as_the_ledger_knows_them() {
    let w = capped(2);
    let sentinel = w.assign(&w.one);
    w.engine().pump(t(1)).unwrap();
    // The Arena with the one running session drops off the network.
    w.mux.make_unreachable(&triton());
    let coordinator = w.go_on_a_new_epic("One more Mission");
    let idea = w.add(maykr_core::BeadKind::Idea, "A dark mode", None);
    w.steer(Action::Go, &idea);
    let planner = super::summon(w.last_change(), "r1", &parsed("pm@maykr"));

    let pumped = w.engine().pump(t(2)).unwrap();

    // The session nobody can ask about still takes its place: one start
    // fits under the cap of two, the next does not.
    assert_eq!(
        pumped.summons,
        [
            (coordinator.clone(), Step::Started),
            (planner.clone(), at_cap(2, 2)),
        ]
    );

    // The Arena comes back, the session was alive the whole time: the
    // count was right.
    w.mux.make_reachable(&triton());
    let ticked = w.engine().tick(t(3)).unwrap();
    assert!(ticked.summons.contains(&(planner, at_cap(2, 2))));
    assert_eq!(
        w.mux.running(),
        [(ganymede(), coordinator), (triton(), sentinel)]
    );
}

#[test]
fn a_seat_in_an_arena_that_cannot_be_reached_is_counted_once() {
    let w = capped(3);
    // Two summons for one seat: one session.
    let first = w.go_on_a_new_epic("One more Mission");
    let second = w.go_on_a_new_epic("And another");
    w.engine().pump(t(1)).unwrap();
    assert_eq!(w.mux.sent(&ganymede(), &first), [pointer(&second)]);
    w.mux.make_unreachable(&ganymede());
    let one = w.assign(&w.one);
    let two = w.assign(&w.two);
    let third = w.add(maykr_core::BeadKind::Task, "Add CI", Some(&w.mission));
    let three = w.assign(&third);

    let pumped = w.engine().pump(t(2)).unwrap();

    assert_eq!(
        pumped.summons,
        [
            (one, Step::Started),
            (two, Step::Started),
            (three, at_cap(3, 3)),
        ]
    );
}

#[test]
fn a_pending_summon_does_not_start_under_a_hold_that_came_meanwhile() {
    let w = capped(1);
    let first = w.go_on_a_new_epic("One more Mission");
    let second = w.assign(&w.two);
    w.engine().pump(t(1)).unwrap();
    w.engine().brief(&first, &session(), t(2)).unwrap();
    // The Slayer holds the Mission while the second summon waits for a place.
    w.steer(Action::Hold, &w.mission);
    w.engine().pump(t(3)).unwrap();
    let done = maykr_core::Report::Done { head: None };
    w.engine().report(&session(), done, t(3)).unwrap();
    w.mux.end(&ganymede(), &first);

    let ticked = w.engine().tick(t(4)).unwrap();

    // A place is free and the hold wins.
    let held = Step::Pending(Pending::Held {
        by: w.mission.clone(),
    });
    assert_eq!(ticked.summons, [(second.clone(), held)]);
    assert_eq!(w.mux.running(), []);

    w.steer(Action::ClearHold, &w.mission);
    w.engine().pump(t(5)).unwrap();
    let ticked = w.engine().tick(t(6)).unwrap();
    assert_eq!(ticked.summons, [(second.clone(), Step::Started)]);
}
