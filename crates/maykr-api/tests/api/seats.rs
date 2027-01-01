//! A seat taken by hand: the Slayer opens a session himself, in a terminal
//! of his own, and makes it the session of the coordinating role. The
//! daemon points summons into that terminal and starts no second session;
//! the seat is given back by `seat_leave` or by closing the terminal.

use maykr_api::{
    Credentials, ErrorCode, Hint, Lookup, Reply, Request, SeatTakenView, SummonView, TerminalClaim,
    Tokens, Verb,
};
use maykr_core::{ProjectKey, Report, SeatAddress, SummonId, TerminalId, Terminals};
use maykr_engine::pointer;
use maykr_testkit::FakeProjects;
use maykr_testkit::mux_contract::Shown;

use super::{World, ganymede, parsed, sentinel, t, triton, uac, world};

/// The terminal the Slayer opened, and the process of the harness in it.
const NAME: &str = "terminal:1";
const PROGRAM: u32 = 4711;

/// A person opens a terminal on ganymede and starts a harness in it.
fn open(w: &World, name: &str, program: u32) {
    w.projects.terminals().open(&ganymede(), name, program);
}

/// What a command says that runs in a terminal, below a program: the name
/// its environment has for the terminal, and the processes above it.
fn from(name: &str, program: u32) -> Option<TerminalClaim> {
    Some(TerminalClaim {
        name: name.to_owned(),
        under: vec![program + 7, program, 1],
    })
}

fn take_from(w: &World, name: &str, program: u32) -> Result<SeatTakenView, maykr_api::ApiError> {
    let terminal = from(name, program);
    match w.call(&w.slayer(), Verb::SeatTake { terminal })? {
        Reply::SeatTaken(taken) => Ok(*taken),
        other => panic!("no seat: {other:?}"),
    }
}

/// The Slayer opens the terminal `NAME` and takes the seat from it. Gives
/// what he was answered and the credentials his session has from then on.
fn taken(w: &World) -> (SeatTakenView, Credentials) {
    open(w, NAME, PROGRAM);
    let taken = take_from(w, NAME, PROGRAM).expect("the seat is free");
    let session = Credentials::token(taken.token.clone());
    (taken, session)
}

fn mail(w: &World, text: &str) {
    let post = Verb::Post {
        to: uac(),
        about: None,
        text: text.to_owned(),
    };
    w.call(&w.slayer(), post).expect("post");
}

/// What was typed into a terminal on ganymede.
fn typed(w: &World, name: &str) -> Vec<String> {
    w.projects.terminals().sent(&ganymede(), name)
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

fn done() -> Verb {
    Verb::Report {
        report: Report::Done { head: None },
    }
}

// Taking.

#[test]
fn the_slayer_takes_the_seat_of_the_coordinating_role_from_his_terminal() {
    let w = world();

    let (taken, session) = taken(&w);

    assert_eq!(taken.seat, uac());
    assert_eq!(taken.arena, ganymede());
    assert_eq!(taken.terminal, NAME);
    assert_eq!(taken.tracker, w.tracker);
    // What the role is told at its start, as a session of the daemon is.
    assert_eq!(taken.prompt, FakeProjects::PROMPT);
    // The token is the token of a session in that seat.
    let Ok(Reply::Home(home)) = w.call(&session, Verb::Home {}) else {
        panic!("the token opens nothing");
    };
    let actor = maykr_core::Actor::Seat {
        seat: uac(),
        session: Some(taken.session.clone()),
    };
    assert_eq!(home.actor, actor);
    assert_eq!(home.summon, Some(taken.summon.clone()));
    // The ledger holds the seat, and the daemon started nothing.
    let state = w.projects.ledger(&w.project).state();
    let held = &state.seated[&uac()];
    assert_eq!(held.session, taken.session);
    let terminal = held.terminal.as_ref().expect("a terminal");
    assert_eq!(terminal.name, NAME);
    assert_eq!(terminal.program.pid, PROGRAM);
    assert_eq!(held.since, t(1));
    assert_eq!(w.projects.mux().started(), []);
}

#[test]
fn without_a_terminal_the_daemon_can_find_the_seat_is_not_taken() {
    let w = world();
    open(&w, NAME, PROGRAM);
    let slayer = w.slayer();
    let elsewhere = |terminal| w.refused(&slayer, Verb::SeatTake { terminal });

    // The command ran in no terminal of the mux.
    assert_eq!(elsewhere(None), ErrorCode::NoTerminal);
    // Its environment names a terminal the Arena does not have.
    assert_eq!(
        elsewhere(from("terminal:9", PROGRAM)),
        ErrorCode::NoTerminal
    );
    // It names a terminal, and does not run below the program in it: the
    // name alone proves nothing.
    assert_eq!(elsewhere(from(NAME, 99)), ErrorCode::NoTerminal);

    assert_eq!(seated(&w, &w.project), []);
    assert_eq!(w.tokens.sessions().unwrap(), []);
}

#[test]
fn while_the_arena_of_the_terminal_cannot_be_asked_the_seat_is_not_taken() {
    let w = world();
    open(&w, NAME, PROGRAM);
    w.projects.terminals().make_unreachable(&ganymede());

    let terminal = from(NAME, PROGRAM);
    let refused = w.refused(&w.slayer(), Verb::SeatTake { terminal });

    assert_eq!(refused, ErrorCode::Unavailable);
    assert_eq!(w.tokens.sessions().unwrap(), []);
}

#[test]
fn a_session_of_the_daemon_takes_no_seat() {
    let w = world();
    open(&w, NAME, PROGRAM);
    // The daemon's own coordinating session, and one that sits by hand.
    mail(&w, "A report is in.");
    w.beat(t(1));
    let own = w.session(&uac());

    let terminal = from(NAME, PROGRAM);
    let refused = w.refused(&own, Verb::SeatTake { terminal });

    assert_eq!(refused, ErrorCode::NotSlayer);
    assert_eq!(seated(&w, &w.project), []);
}

#[test]
fn a_seat_with_a_running_session_is_not_taken() {
    let w = world();
    open(&w, NAME, PROGRAM);
    mail(&w, "A report is in.");
    w.beat(t(1));
    let own = w.session(&uac());
    let live = w.tokens.sessions().unwrap();

    let refused = take_from(&w, NAME, PROGRAM).expect_err("in use");

    assert_eq!(refused.code, ErrorCode::InUse);
    assert_eq!(seated(&w, &w.project), []);
    // The token that was minted for the take is dead again, and the one
    // of the session that works is not.
    assert_eq!(w.tokens.sessions().unwrap(), live);
    assert!(w.call(&own, Verb::Home {}).is_ok());

    // Right after its report the seat is still not free: its program is
    // given a moment, and the daemon ends it.
    let Ok(Reply::Brief(brief)) = w.call(&own, Verb::Brief { summon: None }) else {
        panic!("no brief");
    };
    let handled = Verb::Ack {
        mail: brief.mail[0].id,
    };
    w.call(&own, handled).unwrap();
    w.call(&own, done()).unwrap();
    let refused = take_from(&w, NAME, PROGRAM).expect_err("in use");
    assert_eq!(refused.code, ErrorCode::InUse);
    w.beat(t(60));
    assert!(take_from(&w, NAME, PROGRAM).is_ok());
}

#[test]
fn a_take_whose_ledger_write_failed_leaves_no_token() {
    let w = world();
    open(&w, NAME, PROGRAM);
    w.projects.ledger(&w.project).fail_on_save(1);

    let refused = take_from(&w, NAME, PROGRAM).expect_err("not saved");

    assert_eq!(refused.code, ErrorCode::Unavailable);
    assert_eq!(seated(&w, &w.project), []);
    assert_eq!(w.tokens.sessions().unwrap(), []);
}

#[test]
fn a_second_take_from_the_same_terminal_gives_a_new_token_and_ends_the_old_one() {
    let w = world();
    let (first, old) = taken(&w);

    // The answer to the first take was lost, say.
    let second = take_from(&w, NAME, PROGRAM).expect("the same terminal");

    assert_ne!(second.token, first.token);
    assert_ne!(second.session, first.session);
    assert!(is_dead(&w, &old));
    let session = Credentials::token(second.token);
    assert!(w.call(&session, Verb::Home {}).is_ok());
    let state = w.projects.ledger(&w.project).state();
    assert_eq!(state.seated[&uac()].session, second.session);
}

#[test]
fn a_seat_another_terminal_holds_is_in_use() {
    let w = world();
    let (_, session) = taken(&w);
    open(&w, "terminal:2", 4800);

    let refused = take_from(&w, "terminal:2", 4800).expect_err("in use");

    assert_eq!(refused.code, ErrorCode::InUse);
    assert!(refused.message.contains(NAME), "{}", refused.message);
    assert!(w.call(&session, Verb::Home {}).is_ok());
}

#[test]
fn a_gone_terminal_is_replaced_and_its_token_is_dead() {
    let w = world();
    let (_, old) = taken(&w);
    w.projects.terminals().close(&ganymede(), NAME);
    open(&w, "terminal:2", 4800);

    let second = take_from(&w, "terminal:2", 4800).expect("the first is gone");

    assert!(is_dead(&w, &old));
    let state = w.projects.ledger(&w.project).state();
    let terminal = state.seated[&uac()].terminal.as_ref().expect("a terminal");
    assert_eq!(terminal.name, "terminal:2");
    assert_eq!(state.seated[&uac()].session, second.session);
}

#[test]
fn a_terminal_holds_one_seat_over_all_projects() {
    let w = world();
    let other: ProjectKey = parsed("other");
    let add = Verb::ProjectAdd {
        project: other.clone(),
    };
    w.call(&w.slayer(), add).expect("a second project");
    open(&w, NAME, PROGRAM);
    let take = |project: &ProjectKey| {
        let terminal = from(NAME, PROGRAM);
        let request = Request::new(Verb::SeatTake { terminal }).in_project(project.clone());
        (w.api().handle(&request, &w.slayer(), t(1))).into_result()
    };
    assert!(take(&w.project).is_ok());

    let refused = take(&other).expect_err("the terminal has a seat");

    assert_eq!(refused.code, ErrorCode::InUse);
    assert!(refused.message.contains("uac@maykr"), "{}", refused.message);
    assert_eq!(seated(&w, &other), []);
    // With two Projects the Slayer says which one.
    let terminal = from(NAME, PROGRAM);
    let unnamed = w.refused(&w.slayer(), Verb::SeatTake { terminal });
    assert_eq!(unnamed, ErrorCode::ProjectRequired);
}

/// The ledger of a Project whose files are wrong cannot be asked which
/// terminals hold its seats. That matters only where one does.
#[test]
fn a_project_that_cannot_be_opened_keeps_no_seat_of_another_from_being_taken() {
    let w = world();
    let other: ProjectKey = parsed("other");
    let add = Verb::ProjectAdd {
        project: other.clone(),
    };
    w.call(&w.slayer(), add).expect("a second project");
    let take = |project: &ProjectKey, name: &str, program: u32| {
        let terminal = from(name, program);
        let request = Request::new(Verb::SeatTake { terminal }).in_project(project.clone());
        (w.api().handle(&request, &w.slayer(), t(1))).into_result()
    };
    // A session runs for it, and in no terminal of the Slayer's.
    let post = Verb::Post {
        to: parsed("pm@other"),
        about: None,
        text: "Which way?".to_owned(),
    };
    let post = Request::new(post).in_project(other.clone());
    (w.api().handle(&post, &w.slayer(), t(0)).into_result()).expect("mail");
    w.beat(t(1));
    assert_eq!(w.tokens.sessions().unwrap().len(), 1);
    w.projects.make_unavailable(&other);
    open(&w, NAME, PROGRAM);

    assert!(take(&w.project, NAME, PROGRAM).is_ok());

    // Now one does, and nobody can say which: it may be this very one.
    let leave = Request::new(Verb::SeatLeave { seat: None }).in_project(w.project.clone());
    (w.api().handle(&leave, &w.slayer(), t(2)).into_result()).expect("left");
    w.projects.make_available(&other);
    open(&w, "terminal:2", 4800);
    take(&other, "terminal:2", 4800).expect("its seat is free");
    w.projects.make_unavailable(&other);
    let tokens = w.tokens.sessions().unwrap();

    let refused = take(&w.project, NAME, PROGRAM).expect_err("nobody can say");

    assert_eq!(refused.code, ErrorCode::Unavailable);
    for says in ["uac@other", "the project other is not available"] {
        assert!(refused.message.contains(says), "{refused}");
    }
    assert_eq!(w.tokens.sessions().unwrap(), tokens);
    assert_eq!(seated(&w, &w.project), []);
}

#[test]
fn a_terminal_that_is_gone_holds_no_seat_of_another_project() {
    let w = world();
    let other: ProjectKey = parsed("other");
    let add = Verb::ProjectAdd {
        project: other.clone(),
    };
    w.call(&w.slayer(), add).expect("a second project");
    open(&w, NAME, PROGRAM);
    let take = |project: &ProjectKey, program: u32| {
        let terminal = from(NAME, program);
        let request = Request::new(Verb::SeatTake { terminal }).in_project(project.clone());
        (w.api().handle(&request, &w.slayer(), t(1))).into_result()
    };
    assert!(take(&w.project, PROGRAM).is_ok());
    // The server of the Arena starts again and brings the terminal back
    // under its name: it is another one. The Slayer starts a harness in it.
    w.projects.terminals().restart(&ganymede());
    open(&w, NAME, 4800);

    // No beat has given the seat of the first Project back yet.
    assert_eq!(seated(&w, &w.project), [uac()]);
    let taken = take(&other, 4800);

    assert!(taken.is_ok(), "{taken:?}");
    assert_eq!(seated(&w, &other).len(), 1);
}

#[test]
fn a_terminal_of_the_same_name_in_another_arena_is_another_terminal() {
    let w = world();
    taken(&w);
    let other: ProjectKey = parsed("other");
    let add = Verb::ProjectAdd {
        project: other.clone(),
    };
    w.call(&w.slayer(), add).expect("a second project");
    // Its coordinating role lives on triton.
    w.projects.configure(&other, |config| {
        let uac = config.roles.get_mut(&uac().role).expect("the role");
        uac.arena = triton();
    });
    // The terminals of two Arenas may be called the same.
    w.projects.terminals().open(&triton(), NAME, 4800);

    let terminal = from(NAME, 4800);
    let request = Request::new(Verb::SeatTake { terminal }).in_project(other.clone());
    let taken = (w.api().handle(&request, &w.slayer(), t(1))).into_result();

    assert!(taken.is_ok(), "{taken:?}");
    assert_eq!(seated(&w, &w.project), [uac()]);
    assert_eq!(seated(&w, &other).len(), 1);
}

// Summons.

#[test]
fn mail_for_a_taken_seat_is_typed_into_its_terminal_and_starts_no_session() {
    let w = world();
    let (_, session) = taken(&w);
    mail(&w, "A report is in.");

    w.beat(t(2));

    let [id] = &waiting(&w)[..] else {
        panic!("one summon waits");
    };
    assert_eq!(typed(&w, NAME), [pointer(id)]);
    assert_eq!(w.projects.mux().started(), []);
    // The brief is fetched by its id: that is the receipt.
    let summon = Some(id.clone());
    let brief = w.call(&session, Verb::Brief { summon });
    assert!(matches!(brief, Ok(Reply::Brief(_))), "{brief:?}");
}

#[test]
fn without_an_empty_input_box_nothing_is_typed_even_when_nobody_looks() {
    let w = world();
    taken(&w);
    // The harness shows its answer: no input box is on the screen. The
    // mux says that no client shows the terminal.
    let terminals = w.projects.terminals();
    terminals.show(&ganymede(), NAME, Shown::Output);
    mail(&w, "A report is in.");

    w.beat(t(2));
    w.beat(t(3));

    assert_eq!(typed(&w, NAME), Vec::<String>::new());
    assert_eq!(w.projects.mux().started(), []);
    // The box is there again: the pointer follows.
    terminals.show(&ganymede(), NAME, Shown::EmptyInput);
    w.beat(t(4));
    assert_eq!(typed(&w, NAME).len(), 1);
}

#[test]
fn after_the_harness_quit_nothing_is_typed_into_the_shell_it_left() {
    let w = world();
    taken(&w);
    // Its last frame stands, with an empty input box in it.
    w.projects.terminals().quit(&ganymede(), NAME);
    mail(&w, "A report is in.");

    w.beat(t(2));
    w.beat(t(3));

    assert_eq!(typed(&w, NAME), Vec::<String>::new());
    // The terminal is there: the seat stays taken, and no session starts.
    assert_eq!(seated(&w, &w.project), [uac()]);
    assert_eq!(w.projects.mux().started(), []);
}

#[test]
fn a_taken_seat_whose_terminal_cannot_be_asked_gets_no_second_session() {
    let w = world();
    let (_, session) = taken(&w);
    w.projects.terminals().make_unreachable(&ganymede());
    mail(&w, "A report is in.");

    w.api().beat(t(2));
    w.api().beat(t(3));

    // Unknown stops: nothing is started, the seat stays, the token lives.
    assert_eq!(w.projects.mux().started(), []);
    assert_eq!(seated(&w, &w.project), [uac()]);
    assert!(w.call(&session, Verb::Home {}).is_ok());
    w.projects.terminals().make_reachable(&ganymede());
    w.beat(t(4));
    assert_eq!(typed(&w, NAME).len(), 1);
}

#[test]
fn brief_without_an_id_says_what_waits_for_a_taken_seat() {
    let w = world();
    let (_, session) = taken(&w);
    let asked = || match w.call(&session, Verb::Brief { summon: None }) {
        Ok(Reply::Summons { summons }) => summons,
        other => panic!("no list of summons: {other:?}"),
    };

    // Nothing waits. That is no error: the seat was woken for nothing.
    assert_eq!(asked(), []);

    mail(&w, "A report is in.");
    w.beat(t(2));
    let [id] = &waiting(&w)[..] else {
        panic!("one summon waits");
    };
    let open = SummonView {
        summon: id.clone(),
        bead: w.tracker.clone(),
        reason: asked()[0].reason.clone(),
        received: false,
    };
    assert_eq!(asked(), std::slice::from_ref(&open));
    assert!(!open.reason.is_empty());
    // Asking is no receipt. Fetching the brief is.
    assert!(
        w.projects.ledger(&w.project).state().intents[id]
            .receipt
            .is_none()
    );
    let summon = Some(id.clone());
    w.call(&session, Verb::Brief { summon }).unwrap();
    let received = SummonView {
        received: true,
        ..open
    };
    assert_eq!(asked(), [received]);
}

#[test]
fn brief_without_an_id_lists_the_summons_of_the_seat_and_of_no_other() {
    let w = world();
    let (_, session) = taken(&w);
    // A Sentinel works: the ledger holds its summon too.
    w.sentinel_at_work(&w.one);
    let state = w.projects.ledger(&w.project).state();
    let mut held = state.intents.keys();
    assert!(held.any(|id| *id.seat() == sentinel(&w.one)));
    mail(&w, "A report is in.");
    w.beat(t(2));

    let asked = w.call(&session, Verb::Brief { summon: None });

    let Ok(Reply::Summons { summons }) = asked else {
        panic!("no list of summons: {asked:?}");
    };
    let ids: Vec<SummonId> = summons.into_iter().map(|waits| waits.summon).collect();
    assert_eq!(ids, waiting(&w));
    assert_eq!(ids.len(), 1);
}

#[test]
fn a_taken_seat_without_a_summon_is_not_told_to_fetch_a_brief() {
    let w = world();
    let (_, session) = taken(&w);

    let show = Verb::Show {
        bead: w.one.clone(),
    };
    let answer = w.api().answer(&Request::new(show), &session, t(2));

    assert!(answer.response.into_result().is_ok());
    assert!(
        !answer.hints.contains(&Hint::NoBrief {}),
        "{:?}",
        answer.hints
    );
}

#[test]
fn a_taken_seat_without_a_summon_may_ask_for_a_landing() {
    let w = world();
    let (_, session) = taken(&w);
    let land = Verb::Land {
        bead: w.one.clone(),
        failed: None,
    };

    // It gets as far as the question itself: nothing was reported that
    // could be landed. A session of the daemon without its brief does not.
    assert_eq!(w.refused(&session, land), ErrorCode::NoGreenVerdict);

    // A report without a summon to finish stays refused.
    assert_eq!(w.refused(&session, done()), ErrorCode::NoSession);
    assert!(w.call(&session, Verb::Home {}).is_ok());
}

// A report, the beats, the end.

#[test]
fn a_report_from_a_taken_seat_ends_neither_terminal_nor_seat_nor_token() {
    let w = world();
    let (_, session) = taken(&w);
    mail(&w, "A report is in.");
    w.beat(t(2));
    let id = waiting(&w).remove(0);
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
    // Long after the time a session of the daemon is given.
    w.beat(t(600));
    assert!(w.call(&session, Verb::Home {}).is_ok());
    assert_eq!(seated(&w, &w.project), [uac()]);
    assert_eq!(w.projects.mux().stopped(), []);
    // The next mail is typed into the same terminal.
    mail(&w, "And another.");
    w.beat(t(601));
    assert_eq!(typed(&w, NAME).len(), 2);
    assert_eq!(w.projects.mux().started(), []);
}

#[test]
fn no_beat_stops_the_terminal_or_ends_the_token_of_a_taken_seat() {
    let w = world();
    let (_, session) = taken(&w);

    for second in [2, 3, 60, 3600, 86_400] {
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
}

#[test]
fn a_closed_terminal_gives_the_seat_back_and_its_token_dies() {
    let w = world();
    let (_, session) = taken(&w);
    w.projects.terminals().close(&ganymede(), NAME);

    let beat = w.api().beat(t(2));

    assert_eq!(beat.tokens_killed, 1);
    assert!(is_dead(&w, &session));
    assert_eq!(seated(&w, &w.project), []);
    // The next mail starts a session of the daemon.
    mail(&w, "A report is in.");
    w.beat(t(3));
    assert!(w.running(&uac()).is_some());
}

// Leaving.

fn left(w: &World, who: &Credentials, seat: Option<SeatAddress>) -> (SeatAddress, bool) {
    match w.call(who, Verb::SeatLeave { seat }) {
        Ok(Reply::SeatLeft {
            seat,
            was_taken,
            stops: false,
        }) => (seat, was_taken),
        other => panic!("not left: {other:?}"),
    }
}

#[test]
fn the_session_in_a_taken_seat_leaves_it_and_its_token_is_dead() {
    let w = world();
    let (_, session) = taken(&w);

    assert_eq!(left(&w, &session, None), (uac(), true));

    assert!(is_dead(&w, &session));
    assert_eq!(seated(&w, &w.project), []);
    // The terminal is the Slayer's: nothing stops it.
    assert_eq!(w.projects.mux().stopped(), []);
    assert!(
        w.projects
            .terminals()
            .view(&ganymede(), &found(&w))
            .seen
            .is_some()
    );
    // From here on the daemon fills the seat itself.
    mail(&w, "A report is in.");
    w.beat(t(3));
    assert!(w.running(&uac()).is_some());
    assert_eq!(typed(&w, NAME), Vec::<String>::new());
}

/// The terminal `NAME`, as the daemon finds it.
fn found(w: &World) -> TerminalId {
    let found = (w.projects.terminals()).find(&ganymede(), NAME, &[PROGRAM]);
    found.expect("the arena answers").expect("the terminal")
}

#[test]
fn the_slayer_gives_a_seat_back_from_elsewhere() {
    let w = world();
    let (_, session) = taken(&w);
    let slayer = w.slayer();

    // In a factory with one Project he need not say which seat.
    assert_eq!(left(&w, &slayer, None), (uac(), true));
    assert!(is_dead(&w, &session));

    // Again, as after an answer that was lost: it says that nothing was
    // there to give back.
    assert_eq!(left(&w, &slayer, Some(uac())), (uac(), false));
}

#[test]
fn a_session_gives_back_no_seat_but_its_own() {
    let w = world();
    let (_, by_hand) = taken(&w);
    let other = w.sentinel_at_work(&w.one);

    let seat = Some(uac());
    let refused = w.refused(&other, Verb::SeatLeave { seat });

    assert_eq!(refused, ErrorCode::NotSlayer);
    assert_eq!(seated(&w, &w.project), [uac()]);
    assert!(w.call(&by_hand, Verb::Home {}).is_ok());
    // And a session of the daemon has no seat taken by hand to leave: its
    // token stays what it was.
    assert_eq!(left(&w, &other, None), (sentinel(&w.one), false));
    assert!(w.call(&other, Verb::Home {}).is_ok());
}
