//! Ended sessions do not pile up: a mux holds only so many sessions, and
//! one that ended takes a place until it is forgotten. It is a dead tab
//! among those the Slayer works in, too. The tick keeps the newest of them
//! for a look and forgets the rest.

use maykr_core::{LaunchSpec, Mux, Report, Session, SummonId};
use maykr_engine::ENDED_KEPT;

use super::{World, ganymede, parsed, t, triton, world};

/// The coordinating role is woken, fetches its brief, reports done and its
/// process exits, `rounds` times over, a second apart; the daemon ticks
/// after each. Gives the ids the sessions ran under, oldest first.
fn sessions_that_came_and_went(w: &World, rounds: u64) -> Vec<SummonId> {
    let mut ids = Vec::new();
    for round in 1..=rounds {
        let id = w.go_on_a_new_epic(&format!("Mission {round}"));
        let session = parsed(&format!("s-{round}"));
        let mut engine = w.engine();
        engine.pump(t(round * 10)).expect("pump");
        engine
            .brief(&id, &session, t(round * 10 + 1))
            .expect("brief");
        let done = Report::Done { head: None };
        engine
            .report(&session, done, t(round * 10 + 2))
            .expect("report");
        w.mux.end(&ganymede(), &id);
        engine.tick(t(round * 10 + 3)).expect("tick");
        ids.push(id);
    }
    ids
}

/// The sessions an Arena lists, by id.
fn listed(w: &World) -> Vec<Session> {
    let mut sessions = w.mux.list(&ganymede()).expect("list");
    sessions.sort_by_key(|session| session.id.seq());
    sessions
}

fn ids(sessions: &[Session]) -> Vec<SummonId> {
    sessions.iter().map(|session| session.id.clone()).collect()
}

#[test]
fn a_tick_keeps_the_newest_ended_sessions_of_the_project_and_forgets_the_rest() {
    let w = world();

    let came = sessions_that_came_and_went(&w, 7);

    // However many came and went, no more than three take a place.
    assert_eq!(ids(&listed(&w)), came[4..]);
    assert_eq!(ENDED_KEPT, 3);
    assert!(listed(&w).iter().all(|session| !session.running));
    // Every one of them was started; forgetting is not ending.
    assert_eq!(w.mux.started().len(), came.len());
}

#[test]
fn a_session_that_runs_is_never_forgotten_however_old_it_is() {
    let w = world();
    // The Sentinel of a bead is at work, before everything else.
    let old = w.at_work(&w.one, "s-0");
    // Others in its Arena came and went since.
    let mut came = Vec::new();
    for n in 0..ENDED_KEPT + 3 {
        let id: SummonId = parsed(&format!("{}:r4-assign:sentinel@maykr/maykr-9{n}", 900 + n));
        let spec = LaunchSpec::for_summon(&id, &w.one);
        let mut mux = w.mux.clone();
        mux.start(&triton(), &id, &spec).expect("start");
        w.mux.end(&triton(), &id);
        came.push(id);
    }

    w.engine().tick(t(50)).expect("tick");

    let mut left = w.mux.list(&triton()).expect("list");
    left.sort_by_key(|session| session.id.seq());
    let mut expected = vec![old.clone()];
    expected.extend_from_slice(&came[3..]);
    assert_eq!(ids(&left), expected);
    assert!(left[0].running);
}

#[test]
fn the_ended_sessions_of_another_project_are_not_this_daemons_to_forget() {
    let w = world();
    let mut theirs = Vec::new();
    for n in 0..ENDED_KEPT + 3 {
        let id: SummonId = parsed(&format!("{}:r3:uac@orrery", 700 + n));
        let spec = LaunchSpec::for_summon(&id, &parsed("orr-1"));
        let mut mux = w.mux.clone();
        mux.start(&ganymede(), &id, &spec).expect("start");
        w.mux.end(&ganymede(), &id);
        theirs.push(id);
    }

    w.engine().tick(t(50)).expect("tick");

    assert_eq!(ids(&listed(&w)), theirs);
}

#[test]
fn an_arena_that_cannot_be_asked_is_left_as_it_is_and_tidied_when_it_can() {
    let w = world();
    let kept = u64::try_from(ENDED_KEPT).unwrap();
    let came = sessions_that_came_and_went(&w, kept);
    // One more comes and goes while the Arena is cut off for the daemon's
    // tick.
    let id = w.go_on_a_new_epic("One too many");
    let session = parsed(&format!("s-{}", kept + 1));
    let mut engine = w.engine();
    engine.pump(t(500)).expect("pump");
    engine.brief(&id, &session, t(501)).expect("brief");
    let done = Report::Done { head: None };
    engine.report(&session, done, t(502)).expect("report");
    w.mux.end(&ganymede(), &id);
    w.mux.make_unreachable(&ganymede());

    let ticked = engine.tick(t(503)).expect("tick");

    assert_eq!(ticked.unreachable, [ganymede()]);
    w.mux.make_reachable(&ganymede());
    assert_eq!(listed(&w).len(), ENDED_KEPT + 1);

    engine.tick(t(504)).expect("tick");

    let mut expected = came[1..].to_vec();
    expected.push(id);
    assert_eq!(ids(&listed(&w)), expected);
}
