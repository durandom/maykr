//! A seat the daemon opened: the Slayer asks for a session of the
//! coordinating role, and the daemon starts it through the mux, for him to
//! sit at. It holds its seat until he leaves it or it is gone. The answer
//! says where it is and in which mode it was asked to start, and holds no
//! token: the session gets its own at its launch, as every session does.

use maykr_api::wire::{answer_of, written};
use maykr_api::{
    ApiError, Credentials, ErrorCode, Hint, Lookup, OpenedAs, Reply, Request, Response,
    SeatOpenedView, TerminalClaim, Tokens, Verb,
};
use maykr_core::steering::Action;
use maykr_core::{Actor, Mux, ProjectKey, Report, SeatAddress, SessionState, SummonId};
use maykr_engine::pointer;

use super::{World, ganymede, parsed, t, uac, world};

fn open_at(w: &World, second: u64) -> Result<SeatOpenedView, ApiError> {
    match w.call_at(&w.slayer(), Verb::SeatOpen {}, t(second))? {
        Reply::SeatOpened(opened) => Ok(*opened),
        other => panic!("no opened seat: {other:?}"),
    }
}

fn open(w: &World) -> Result<SeatOpenedView, ApiError> {
    open_at(w, 1)
}

/// The token a session was handed at its launch, as the mux got it.
fn launched_with(w: &World, summon: &SummonId) -> Credentials {
    let mux = w.projects.mux();
    let launched = mux.launched(&ganymede(), summon).expect("launched");
    let token = launched.run.token.expect("a token");
    Credentials::token(token.expose())
}

/// The Slayer has a session opened. Gives what he was answered and the
/// credentials the session has from its launch.
fn opened(w: &World) -> (SeatOpenedView, Credentials) {
    let opened = open(w).expect("the seat is free");
    let session = launched_with(w, &opened.summon);
    (opened, session)
}

fn mail(w: &World, text: &str) {
    let post = Verb::Post {
        to: uac(),
        about: None,
        text: text.to_owned(),
    };
    w.call(&w.slayer(), post).expect("post");
}

/// The summons the ledger holds for the seat, oldest first.
fn waiting(w: &World) -> Vec<SummonId> {
    let state = w.projects.ledger(&w.project).state();
    let ids = state.intents.keys().filter(|id| *id.seat() == uac());
    ids.cloned().collect()
}

fn seated(w: &World, project: &ProjectKey) -> Vec<SeatAddress> {
    let state = w.projects.ledger(project).state();
    state.seated.keys().cloned().collect()
}

fn is_dead(w: &World, who: &Credentials) -> bool {
    let token = who.token.as_ref().expect("a token");
    w.tokens.lookup(token) == Ok(Lookup::Dead)
}

/// The sessions whose token lives, by the seat they fill.
fn live(w: &World, seat: &SeatAddress) -> usize {
    let sessions = w.tokens.sessions().expect("the token store");
    sessions.iter().filter(|grant| grant.seat == *seat).count()
}

fn done() -> Verb {
    Verb::Report {
        report: Report::Done { head: None },
    }
}

/// What was typed into the session that runs under an id.
fn typed(w: &World, summon: &SummonId) -> Vec<String> {
    w.projects.mux().sent(&ganymede(), summon)
}

// Opening.

#[test]
fn the_slayer_has_a_session_of_the_coordinating_role_opened() {
    let w = world();

    let (opened, session) = opened(&w);

    assert_eq!(opened.seat, uac());
    assert_eq!(opened.arena, ganymede());
    assert_eq!(opened.summon.rule().as_str(), "opened");
    assert_eq!(*opened.summon.seat(), uac());
    // The daemon started it, as one the Slayer opened.
    let mux = w.projects.mux();
    assert_eq!(mux.started(), [(ganymede(), opened.summon.clone())]);
    let launched = mux.launched(&ganymede(), &opened.summon).expect("launched");
    assert!(launched.run.opened.is_some());
    assert_eq!(launched.bead, w.tracker);
    // Its token is the token of a session in that seat, under that id.
    let Ok(Reply::Home(home)) = w.call(&session, Verb::Home {}) else {
        panic!("the token opens nothing");
    };
    assert!(matches!(&home.actor, Actor::Seat { seat, .. } if *seat == uac()));
    assert_eq!(home.summon, Some(opened.summon.clone()));
    assert_eq!(live(&w, &uac()), 1);
    // The ledger holds the seat as filled, by no terminal of the Slayer's.
    let state = w.projects.ledger(&w.project).state();
    let held = &state.seated[&uac()];
    assert_eq!(held.id, opened.summon);
    assert_eq!(held.terminal, None);
    assert_eq!(held.tracker, w.tracker);
    assert_eq!(held.since, t(1));
    // Nothing waits for the seat, and the session is told so.
    let asked = w.call(&session, Verb::Brief { summon: None });
    assert_eq!(asked, Ok(Reply::Summons { summons: vec![] }));
}

#[test]
fn the_answer_says_in_which_mode_the_session_was_asked_to_start() {
    // Without a word of the role file the session asks.
    let w = world();
    assert_eq!(open(&w).unwrap().started, Some(OpenedAs::Asking));

    // With it the checks of its harness are off.
    let w = world();
    w.projects.open_in_yolo(&w.project);
    assert_eq!(open(&w).unwrap().started, Some(OpenedAs::Yolo));
}

#[test]
fn the_answer_to_an_opening_holds_no_token() {
    let w = world();

    let reply = w.call(&w.slayer(), Verb::SeatOpen {}).expect("opened");

    let Reply::SeatOpened(opened) = &reply else {
        panic!("no opened seat: {reply:?}");
    };
    let session = launched_with(&w, &opened.summon);
    let token = session.token.expect("a token");
    // The whole line the daemon answers with.
    let line = written(&Response::Done(reply.clone()).into());
    assert!(!line.contains(&token), "{line}");
    assert!(!line.contains("token"), "{line}");
    assert!(!line.contains("session"), "{line}");
    // And a client reads from it what the daemon said.
    let read = answer_of(&line).expect("an answer");
    assert_eq!(read.response, Response::Done(reply));
}

#[test]
fn only_the_slayer_opens_a_seat() {
    let w = world();
    let sentinel = w.sentinel_at_work(&w.one);
    let started = w.projects.mux().started();

    // A session of the daemon, and nobody.
    assert_eq!(
        w.refused(&sentinel, Verb::SeatOpen {}),
        ErrorCode::NotSlayer
    );
    let nobody = Credentials::none();
    assert_eq!(w.refused(&nobody, Verb::SeatOpen {}), ErrorCode::NoToken);
    assert_eq!(seated(&w, &w.project), []);
    assert_eq!(w.projects.mux().started(), started);

    // Nor does the opened session open another.
    let (_, session) = opened(&w);
    assert_eq!(w.refused(&session, Verb::SeatOpen {}), ErrorCode::NotSlayer);
    assert_eq!(w.projects.mux().started().len(), started.len() + 1);
}

#[test]
fn a_seat_opened_twice_has_one_session_and_the_answer_says_so() {
    let w = world();
    let (first, session) = opened(&w);
    // The work goes on in between: the daemon has read more by then.
    mail(&w, "A report is in.");
    w.beat(t(2));

    // The answer to the first opening was lost, say.
    let second = open_at(&w, 3).expect("it is open");

    assert_eq!(second.summon, first.summon);
    assert_eq!(second.arena, first.arena);
    // Nothing was started: the answer does not say how the session runs.
    assert_eq!(second.started, None);
    assert_eq!(w.projects.mux().started().len(), 1);
    // One token lives for the seat, and it is the one the session has.
    assert_eq!(live(&w, &uac()), 1);
    assert!(w.call(&session, Verb::Home {}).is_ok());
    let state = w.projects.ledger(&w.project).state();
    assert_eq!(state.seated[&uac()].id, first.summon);
}

#[test]
fn a_hold_does_not_refuse_an_opening() {
    let w = world();
    w.steer(&w.slayer(), Action::Hold, &w.mission);

    assert!(open(&w).is_ok());
}

#[test]
fn with_two_projects_the_slayer_says_which_one() {
    let w = world();
    let other: ProjectKey = parsed("other");
    let add = Verb::ProjectAdd {
        project: other.clone(),
    };
    w.call(&w.slayer(), add).expect("a second project");

    assert_eq!(
        w.refused(&w.slayer(), Verb::SeatOpen {}),
        ErrorCode::ProjectRequired
    );
    let request = Request::new(Verb::SeatOpen {}).in_project(other.clone());
    let opened = (w.api().handle(&request, &w.slayer(), t(1))).into_result();

    let Ok(Reply::SeatOpened(opened)) = opened else {
        panic!("no opened seat: {opened:?}");
    };
    assert_eq!(opened.seat, parsed("uac@other"));
    assert_eq!(seated(&w, &other).len(), 1);
    assert_eq!(seated(&w, &w.project), []);
}

#[test]
fn an_opened_seat_needs_no_hand_on_foreign_terminals() {
    let w = world();
    // This daemon has no hand on a terminal it did not start.
    w.projects.without_a_hand();

    let (opened, session) = opened(&w);

    // The Arena still says what runs: another seat there gets its session,
    // and the opened one is typed into.
    let pm: SeatAddress = parsed("pm@maykr");
    let post = Verb::Post {
        to: pm.clone(),
        about: None,
        text: "Plan the next step.".to_owned(),
    };
    w.call(&w.slayer(), post).expect("post");
    mail(&w, "A report is in.");
    w.beat(t(2));
    assert!(w.running(&pm).is_some());
    assert_eq!(w.running(&uac()), Some(opened.summon.clone()));
    assert_eq!(typed(&w, &opened.summon).len(), 1);
    assert!(w.call(&session, Verb::Home {}).is_ok());
    // And it is left without one.
    let left = w.call(&w.slayer(), Verb::SeatLeave { seat: None });
    assert!(left.is_ok(), "{left:?}");
    // In all of this nobody asked for a hand on terminals.
    assert_eq!(w.projects.asked_for_a_hand(), 0);
}

// What does not open.

#[test]
fn a_refused_or_failed_opening_leaves_no_token_and_no_seat() {
    // The session the daemon started by itself is at work.
    let w = world();
    mail(&w, "A report is in.");
    w.beat(t(1));
    let own = w.running(&uac()).expect("a session of the daemon");
    let before = w.tokens.sessions().unwrap();
    let refused = open_at(&w, 2).expect_err("in use");
    assert_eq!(refused.code, ErrorCode::InUse);
    // The refusal names the session that fills the seat.
    let id = own.to_string();
    assert!(refused.message.contains(&id), "{}", refused.message);
    assert_eq!(w.tokens.sessions().unwrap(), before);
    assert_eq!(seated(&w, &w.project), []);

    // The ledger does not take it.
    let w = world();
    w.projects.ledger(&w.project).fail_on_save(1);
    let refused = open(&w).expect_err("not saved");
    assert_eq!(refused.code, ErrorCode::Unavailable);
    assert_eq!(w.tokens.sessions().unwrap(), []);
    assert_eq!(seated(&w, &w.project), []);
    assert_eq!(w.projects.mux().started(), []);

    // The mux starts nothing.
    let w = world();
    w.projects.mux().starts_nothing(&ganymede(), true);
    let refused = open(&w).expect_err("not started");
    assert_eq!(refused.code, ErrorCode::Unavailable);
    assert_eq!(w.tokens.sessions().unwrap(), []);
    assert_eq!(seated(&w, &w.project), []);
    // The seat is free again once a beat has seen that nothing runs.
    w.projects.mux().starts_nothing(&ganymede(), false);
    assert_eq!(open_at(&w, 2).expect_err("not yet").code, ErrorCode::InUse);
    assert_eq!(w.tokens.sessions().unwrap(), []);
    w.beat(t(3));
    assert!(open_at(&w, 4).is_ok());
    assert_eq!(live(&w, &uac()), 1);

    // The Arena cannot be asked.
    let w = world();
    w.projects.mux().make_unreachable(&ganymede());
    let refused = open(&w).expect_err("unknown");
    assert_eq!(refused.code, ErrorCode::Unavailable);
    assert_eq!(w.tokens.sessions().unwrap(), []);
    assert_eq!(seated(&w, &w.project), []);
}

#[test]
fn a_seat_the_daemon_opened_is_not_taken_by_hand() {
    let w = world();
    let (opened, session) = opened(&w);
    w.projects.terminals().open(&ganymede(), "terminal:1", 4711);
    let claim = || {
        Some(TerminalClaim {
            name: "terminal:1".to_owned(),
            under: vec![4718, 4711, 1],
        })
    };

    let take = Verb::SeatTake { terminal: claim() };
    let refused = w.call(&w.slayer(), take).expect_err("in use");

    assert_eq!(refused.code, ErrorCode::InUse);
    let id = opened.summon.to_string();
    assert!(refused.message.contains(&id), "{}", refused.message);
    assert_eq!(live(&w, &uac()), 1);
    assert!(w.call(&session, Verb::Home {}).is_ok());

    // It holds no terminal: the one that asked takes the seat of another
    // Project.
    let other: ProjectKey = parsed("other");
    let add = Verb::ProjectAdd {
        project: other.clone(),
    };
    w.call(&w.slayer(), add).expect("a second project");
    let take = Verb::SeatTake { terminal: claim() };
    let request = Request::new(take).in_project(other.clone());
    let taken = (w.api().handle(&request, &w.slayer(), t(2))).into_result();
    assert!(taken.is_ok(), "{taken:?}");
    assert_eq!(seated(&w, &other).len(), 1);
}

// Summons, a report, the beats.

#[test]
fn no_beat_stops_an_opened_session_after_its_report_or_ends_its_token() {
    let w = world();
    let (opened, session) = opened(&w);
    mail(&w, "A report is in.");
    w.beat(t(2));
    // The pointer went into the session the Slayer sits at.
    let id = waiting(&w).remove(0);
    assert_eq!(typed(&w, &opened.summon), [pointer(&id)]);
    let summon = Some(id.clone());
    let Ok(Reply::Brief(brief)) = w.call(&session, Verb::Brief { summon }) else {
        panic!("no brief");
    };
    let handled = Verb::Ack {
        mail: brief.mail[0].id,
    };
    w.call(&session, handled).unwrap();

    let reported = w.call(&session, done());

    // The answer says that this session goes on.
    let goes_on = matches!(reported, Ok(Reply::Reported { goes_on: true, .. }));
    assert!(goes_on, "{reported:?}");
    assert_eq!(waiting(&w), []);
    for second in [3, 60, 3600, 86_400] {
        let beat = w.api().beat(t(second));
        assert_eq!(beat.tokens_killed, 0, "at {second}");
    }
    assert!(w.call(&session, Verb::Home {}).is_ok());
    assert_eq!(seated(&w, &w.project), [uac()]);
    assert_eq!(w.projects.mux().stopped(), []);
    // Nor does a beat that cannot read the ledger.
    w.projects.ledger(&w.project).fail_on_load();
    assert_eq!(w.api().beat(t(86_401)).tokens_killed, 0);
    assert!(!is_dead(&w, &session));
    assert_eq!(w.projects.mux().stopped(), []);
}

#[test]
fn the_next_mail_goes_into_the_same_session_after_its_report() {
    let w = world();
    let (opened, session) = opened(&w);
    mail(&w, "A report is in.");
    w.beat(t(2));
    let id = waiting(&w).remove(0);
    let summon = Some(id);
    let Ok(Reply::Brief(brief)) = w.call(&session, Verb::Brief { summon }) else {
        panic!("no brief");
    };
    let handled = Verb::Ack {
        mail: brief.mail[0].id,
    };
    w.call(&session, handled).unwrap();
    w.call(&session, done()).unwrap();

    mail(&w, "And another.");
    w.beat(t(600));

    assert_eq!(typed(&w, &opened.summon).len(), 2);
    assert_eq!(w.projects.mux().started().len(), 1);
}

#[test]
fn the_token_of_an_opened_session_dies_with_its_terminal() {
    type Gone = fn(&World, &SummonId);
    // The Slayer quits its program, or its terminal is closed.
    let quit: Gone = |w, id| w.projects.mux().end(&ganymede(), id);
    let closed: Gone = |w, id| w.projects.mux().vanish(&ganymede(), id);
    for gone in [quit, closed] {
        let w = world();
        let (opened, session) = opened(&w);
        gone(&w, &opened.summon);

        let beat = w.api().beat(t(2));

        assert_eq!(beat.tokens_killed, 1);
        assert!(is_dead(&w, &session));
        assert_eq!(seated(&w, &w.project), []);
        // The next mail starts a session of the daemon, which is not one
        // the Slayer opened.
        mail(&w, "A report is in.");
        w.beat(t(3));
        let own = w.running(&uac()).expect("a session of the daemon");
        assert_ne!(own, opened.summon);
        let mux = w.projects.mux();
        let launched = mux.launched(&ganymede(), &own).expect("launched");
        assert_eq!(launched.run.opened, None);
    }
}

#[test]
fn an_older_token_under_the_same_id_dies_and_the_session_runs_on() {
    let w = world();
    let (opened, session) = opened(&w);
    // A token of an opening before, under the same id: the daemon has read
    // nothing since, and what was to end the token did not get to it.
    let older = (w.tokens.clone())
        .mint_session(&uac(), &opened.summon)
        .expect("minted");
    let older = Credentials::token(older.token);
    assert_eq!(live(&w, &uac()), 2);

    let beat = w.api().beat(t(2));

    assert_eq!(beat.tokens_killed, 1);
    assert!(is_dead(&w, &older));
    // The session that runs under the id is the one the ledger holds: it
    // is not stopped for the token of another.
    assert!(w.call(&session, Verb::Home {}).is_ok());
    assert_eq!(w.projects.mux().stopped(), []);
    let state = w.projects.mux().state(&ganymede(), &opened.summon);
    assert_eq!(state, SessionState::Running);
    assert_eq!(seated(&w, &w.project), [uac()]);
}

#[test]
fn a_seat_whose_session_was_quit_is_opened_again_at_once_and_the_token_before_is_dead() {
    let w = world();
    let (first, before) = opened(&w);
    // The Slayer quits its program. No beat has looked, and the daemon has
    // read nothing since: the id is the one of the session before.
    w.projects.mux().end(&ganymede(), &first.summon);

    let second = open_at(&w, 2).expect("the seat is opened again");

    // The mux starts a new session in the place of the one that ended.
    assert_eq!(second.summon, first.summon);
    assert_eq!(second.started, Some(OpenedAs::Asking));
    assert_eq!(w.projects.mux().started().len(), 2);
    // A seat has one session: the token before is dead with the new start,
    // and no beat is needed for that.
    assert!(is_dead(&w, &before));
    assert_eq!(live(&w, &uac()), 1);
    let session = launched_with(&w, &second.summon);
    assert!(w.call(&session, Verb::Home {}).is_ok());
    // The beats leave the new one alone.
    assert_eq!(w.api().beat(t(3)).tokens_killed, 0);
    assert!(w.call(&session, Verb::Home {}).is_ok());
    assert_eq!(w.projects.mux().stopped(), []);
    assert_eq!(seated(&w, &w.project), [uac()]);
}

// Leaving.

fn left(w: &World, who: &Credentials, at: u64) -> (bool, bool) {
    match w.call_at(who, Verb::SeatLeave { seat: None }, t(at)) {
        Ok(Reply::SeatLeft {
            seat,
            was_taken,
            stops,
        }) => {
            assert_eq!(seat, uac());
            (was_taken, stops)
        }
        other => panic!("not left: {other:?}"),
    }
}

#[test]
fn leaving_an_opened_seat_stops_its_session_and_leaving_a_taken_one_stops_nothing() {
    let w = world();
    let (opened, session) = opened(&w);

    // The answer says that the daemon ends the session.
    assert_eq!(left(&w, &w.slayer(), 10), (true, true));

    // Its token is dead at once, and its program has a moment.
    assert!(is_dead(&w, &session));
    assert_eq!(seated(&w, &w.project), []);
    w.beat(t(11));
    assert_eq!(w.projects.mux().stopped(), []);
    w.beat(t(15));
    let stopped = [(ganymede(), opened.summon.clone())];
    assert_eq!(w.projects.mux().stopped(), stopped);
    // Again, as after an answer that was lost: nothing was there to leave.
    assert_eq!(left(&w, &w.slayer(), 16), (false, false));

    // A seat taken by hand: the terminal is the Slayer's.
    w.projects.terminals().open(&ganymede(), "terminal:1", 4711);
    let terminal = Some(TerminalClaim {
        name: "terminal:1".to_owned(),
        under: vec![4711],
    });
    let take = Verb::SeatTake { terminal };
    w.call_at(&w.slayer(), take, t(20))
        .expect("the seat is free");
    assert_eq!(left(&w, &w.slayer(), 21), (true, false));
    w.beat(t(60));
    assert_eq!(w.projects.mux().stopped(), stopped);
    let terminals = w.projects.terminals();
    assert_eq!(
        terminals.sent(&ganymede(), "terminal:1"),
        Vec::<String>::new()
    );
}

#[test]
fn an_opened_session_leaves_its_own_seat() {
    let w = world();
    let (opened, session) = opened(&w);

    assert_eq!(left(&w, &session, 10), (true, true));

    assert!(is_dead(&w, &session));
    w.beat(t(15));
    assert_eq!(
        w.projects.mux().stopped(),
        [(ganymede(), opened.summon.clone())]
    );
    // From here on the daemon fills the seat itself.
    mail(&w, "A report is in.");
    w.beat(t(16));
    let own = w.running(&uac()).expect("a session of the daemon");
    assert_ne!(own, opened.summon);
}

// The reminder.

fn hints(w: &World, who: &Credentials, verb: Verb) -> Vec<Hint> {
    w.api().answer(&Request::new(verb), who, t(5)).hints
}

#[test]
fn every_brief_reminds_a_session_the_slayer_filled_a_seat_with() {
    let w = world();
    let brief = || Verb::Brief { summon: None };
    // A session the daemon started by itself has its fence in what it may
    // do, and gets none.
    let own = w.sentinel_at_work(&w.two);
    assert_eq!(hints(&w, &own, brief()), []);
    let (_, session) = opened(&w);

    assert_eq!(hints(&w, &session, brief()), [Hint::Limits {}]);
    // It comes with a brief, and with nothing else the session asks.
    let look = Verb::Show {
        bead: w.one.clone(),
    };
    assert_eq!(hints(&w, &session, look), []);

    // With a stop and mail at once it is there, and it is the first.
    let post = Verb::Post {
        to: uac(),
        about: Some(w.one.clone()),
        text: "Look at this one.".to_owned(),
    };
    w.call(&w.slayer(), post).expect("post");
    w.beat(t(2));
    let summon = Some(waiting(&w).remove(0));
    let fetched = w.call(&session, Verb::Brief { summon });
    assert!(matches!(fetched, Ok(Reply::Brief(_))), "{fetched:?}");
    w.steer(&w.slayer(), Action::Hold, &w.mission);
    let said = hints(&w, &session, brief());
    let [Hint::Limits {}, Hint::Stopped { why }] = &said[..] else {
        panic!("the reminder, then the stop: {said:?}");
    };
    assert_eq!(why.code, ErrorCode::Held);
}

#[test]
fn a_seat_taken_by_hand_is_reminded_with_every_brief_too() {
    let w = world();
    w.projects.terminals().open(&ganymede(), "terminal:1", 4711);
    let terminal = Some(TerminalClaim {
        name: "terminal:1".to_owned(),
        under: vec![4711],
    });
    let taken = w.call(&w.slayer(), Verb::SeatTake { terminal });
    let Ok(Reply::SeatTaken(taken)) = taken else {
        panic!("no seat: {taken:?}");
    };
    let session = Credentials::token(taken.token.clone());

    let said = hints(&w, &session, Verb::Brief { summon: None });

    assert_eq!(said, [Hint::Limits {}]);
}
