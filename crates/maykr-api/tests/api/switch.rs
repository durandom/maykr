//! Going to a session: the Slayer names one, and the apps connected to the
//! mux of its Arena bring it before him. Whether one did is an answer and
//! no error, and nothing about the session is changed by it.

use maykr_api::{
    ApiError, ErrorCode, Reply, Request, ShownView, SwitchedView, TerminalClaim, Tokens, Verb,
    WhichSession,
};
use maykr_core::{ArenaName, LaunchSpec, Mux, SeatAddress, SummonId};

use super::{World, ganymede, opening, parsed, sentinel, t, triton, uac, world};

/// Starts a session under a summon, as the daemon does.
fn started(w: &World, arena: &ArenaName, id: &str) -> SummonId {
    let id: SummonId = parsed(id);
    let spec = LaunchSpec::for_summon(&id, &w.mission);
    let mut mux = w.projects.mux();
    mux.start(arena, &id, &spec).expect("it starts");
    id
}

fn to(session: WhichSession) -> Verb {
    Verb::SessionSwitch {
        session,
        asked_from: None,
    }
}

fn seat(seat: &SeatAddress) -> WhichSession {
    WhichSession::Seat(seat.clone())
}

fn go(w: &World, session: WhichSession) -> Result<SwitchedView, ApiError> {
    match w.call(&w.slayer(), to(session))? {
        Reply::SessionSwitched(switched) => Ok(*switched),
        other => panic!("nobody went anywhere: {other:?}"),
    }
}

/// Why no app shows the session.
fn why(shown: &ShownView) -> &str {
    match shown {
        ShownView::No { why } => why,
        ShownView::Yes { apps } => panic!("it is shown: {apps:?}"),
    }
}

/// Where the mux was asked to go, in order.
fn asked(w: &World) -> Vec<(ArenaName, SummonId)> {
    let switched = w.projects.mux().switched().into_iter();
    switched.map(|(arena, id, _)| (arena, id)).collect()
}

#[test]
fn the_slayer_is_taken_to_a_session_and_told_which_app_shows_it() {
    let w = world();
    w.sentinel_at_work(&w.one);
    let mux = w.projects.mux();
    let id = w.running(&sentinel(&w.one)).expect("it runs");
    mux.shows(&triton(), &["laptop", "desk"]);

    let went = go(&w, seat(&sentinel(&w.one))).expect("an answer");

    let wanted = SwitchedView {
        seat: sentinel(&w.one),
        summon: id.clone(),
        arena: triton(),
        shown: ShownView::Yes {
            apps: vec!["laptop".to_owned(), "desk".to_owned()],
        },
    };
    assert_eq!(went, wanted);
    assert_eq!(asked(&w), [(triton(), id.clone())]);

    // No app is there: that is an answer too, and it says why.
    mux.shows(&triton(), &[]);
    let went = go(&w, WhichSession::Summon(id.clone())).expect("an answer");
    assert_eq!((&went.summon, &went.arena), (&id, &triton()));
    let why = why(&went.shown);
    assert!(why.contains("no app is connected"), "{why}");
}

#[test]
fn a_switch_the_mux_fails_at_is_an_answer_with_the_reason() {
    let w = world();
    let mux = w.projects.mux();
    let id = started(&w, &ganymede(), "3:r3-post:uac@maykr");
    mux.shows(&ganymede(), &["laptop"]);
    mux.switches_nothing(&ganymede(), true);

    let went = go(&w, seat(&uac())).expect("an answer");

    let why = why(&went.shown);
    assert!(why.contains("cannot be reached"), "{why}");
    assert_eq!(asked(&w), [(ganymede(), id)]);
}

#[test]
fn one_goes_to_the_session_that_runs_and_else_to_the_newest_that_ended() {
    let w = world();
    let mux = w.projects.mux();
    mux.shows(&ganymede(), &["laptop"]);
    let of_uac = |seq: u64| started(&w, &ganymede(), &format!("{seq}:r3-post:uac@maykr"));
    let runs = of_uac(3);
    let (older, newer) = (of_uac(10), of_uac(20));
    mux.end(&ganymede(), &newer);
    mux.end(&ganymede(), &older);
    let there = |which: WhichSession| go(&w, which).expect("an answer").summon;

    assert_eq!(there(seat(&uac())), runs, "though it is the oldest");
    // One that ended by itself stands there until it is forgotten, and may
    // be looked at.
    mux.end(&ganymede(), &runs);
    assert_eq!(there(seat(&uac())), newer);
    // By its summon each of them is meant.
    assert_eq!(there(WhichSession::Summon(older.clone())), older);
    let wanted = [&runs, &newer, &older].map(|id| (ganymede(), id.clone()));
    assert_eq!(asked(&w), wanted);
}

/// Two seats of a Project share an Arena: the newer session is no reason.
#[test]
fn one_goes_to_the_seat_that_is_named_and_to_no_other() {
    let w = world();
    let ours = started(&w, &ganymede(), "3:r3-post:uac@maykr");
    let others = started(&w, &ganymede(), "9:r3-post:pm@maykr");

    for id in [&ours, &others] {
        let went = go(&w, seat(id.seat())).expect("an answer");
        assert_eq!((&went.summon, &went.seat), (id, id.seat()));
    }

    let wanted = [ours, others].map(|id| (ganymede(), id));
    assert_eq!(asked(&w), wanted);
}

#[test]
fn where_no_session_is_there_is_none_to_go_to() {
    let w = world();
    let mut mux = w.projects.mux();
    let code = |which: WhichSession| go(&w, which).expect_err("none is there").code;
    assert_eq!(code(seat(&uac())), ErrorCode::NoSuchSession);
    assert_eq!(code(seat(&sentinel(&w.one))), ErrorCode::NoSuchSession);
    let stopped = started(&w, &ganymede(), "3:r3-post:uac@maykr");
    mux.stop(&ganymede(), &stopped).unwrap();
    for which in [seat(&uac()), WhichSession::Summon(stopped)] {
        assert_eq!(code(which), ErrorCode::NoSuchSession);
    }

    // No session is not a seat nobody has, and not an Arena that is away.
    assert_eq!(code(seat(&parsed("herald@maykr"))), ErrorCode::NoSeat);
    let other = seat(&parsed("uac@other"));
    assert_eq!(code(other), ErrorCode::NoProject);
    started(&w, &ganymede(), "4:r3-post:uac@maykr");
    mux.make_unreachable(&ganymede());
    let away = go(&w, seat(&uac())).expect_err("nobody can ask");
    assert_eq!(away.code, ErrorCode::Unavailable);
    assert!(
        away.message.contains("cannot be reached"),
        "{}",
        away.message
    );
    // Whether the Slayer sits there himself is in the ledger: without it
    // nobody is brought anywhere.
    mux.make_reachable(&ganymede());
    w.projects.ledger(&w.project).fail_on_load();
    let unread = go(&w, seat(&uac())).expect_err("the ledger is not read");
    assert_eq!(unread.code, ErrorCode::Unavailable);

    assert_eq!(asked(&w), []);
}

/// Where the Slayer sits he knows himself: no app is asked to show him a
/// terminal that is his.
#[test]
fn a_seat_taken_by_hand_is_not_gone_to_and_the_answer_says_who_sits_there() {
    let w = world();
    let mux = w.projects.mux();
    mux.shows(&ganymede(), &["laptop"]);
    (w.projects.terminals()).open(&ganymede(), "terminal:1", 4711);
    let terminal = Some(TerminalClaim {
        name: "terminal:1".to_owned(),
        under: vec![4711],
    });
    let taken = match w.call(&w.slayer(), Verb::SeatTake { terminal }) {
        Ok(Reply::SeatTaken(taken)) => *taken,
        other => panic!("no seat: {other:?}"),
    };

    let went = go(&w, seat(&uac())).expect("an answer");

    assert_eq!((went.summon, went.arena), (taken.summon, ganymede()));
    assert_eq!(why(&went.shown), "the Slayer sits in that terminal");
    assert_eq!(asked(&w), []);
}

#[test]
fn the_seat_says_which_project_a_switch_is_about() {
    let w = world();
    let slayer = w.slayer();
    let project = parsed("other");
    w.call(&slayer, Verb::ProjectAdd { project }).expect("add");
    let ours = started(&w, &ganymede(), "3:r3-post:uac@maykr");
    let others = started(&w, &ganymede(), "9:r3-post:uac@other");

    for (id, named) in [(&ours, None), (&others, None), (&others, Some("maykr"))] {
        let mut request = Request::new(to(seat(id.seat())));
        request.project = named.map(parsed);
        let answer = w.api().handle(&request, &slayer, t(1)).into_result();
        let Ok(Reply::SessionSwitched(went)) = answer else {
            panic!("no answer: {answer:?}");
        };
        assert_eq!((&went.summon, &went.seat), (id, id.seat()));
    }
}

#[test]
fn going_there_changes_nothing() {
    let w = world();
    w.sentinel_at_work(&w.one);
    w.call(&w.slayer(), opening("uac")).expect("opened");
    let mux = w.projects.mux();
    mux.shows(&ganymede(), &["laptop"]);
    let sessions = || (mux.started(), mux.stopped(), mux.running());
    let held = || {
        let ledger = w.projects.ledger(&w.project).state();
        (w.changes(), ledger, w.tokens.sessions().unwrap())
    };
    let before = (sessions(), held());

    for which in [seat(&uac()), seat(&sentinel(&w.one))] {
        let verb = to(which.clone());
        assert!(!verb.writes(), "{verb:?}");
        go(&w, which).expect("an answer");
    }

    assert_eq!((sessions(), held()), before);
}
