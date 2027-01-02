//! A seat the daemon opened: the Slayer asks for a session of a role, and
//! the daemon starts it through the mux, for him to sit at. It holds its
//! seat until he leaves it or it is gone. What can be opened, and on which
//! harness, the daemon's configuration says. The answer says where the
//! session is, how it was asked to start and whether an app shows it, and
//! holds no token: the session gets its own at its launch, as every session
//! does.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use maykr_api::wire::{answer_of, written};
use maykr_api::{
    ApiError, Credentials, ErrorCode, Hint, Lookup, MayOpen, OpeningView, Projects, Reply, Request,
    Response, SeatOpenedView, ShownView, TerminalClaim, Tokens, Verb, WhichSession,
};
use maykr_core::harness::Choice;
use maykr_core::steering::Action;
use maykr_core::{Actor, Mux, ProjectKey, Report, SeatAddress, SessionState, SummonId};
use maykr_engine::pointer;
use maykr_testkit::FakeProjects;

use super::{HIDDEN, World, ganymede, opening, parsed, t, triton, uac, world};

fn answered(w: &World, verb: Verb, second: u64) -> Result<SeatOpenedView, ApiError> {
    match w.call_at(&w.slayer(), verb, t(second))? {
        Reply::SeatOpened(opened) => Ok(*opened),
        other => panic!("no opened seat: {other:?}"),
    }
}

fn open_at(w: &World, second: u64) -> Result<SeatOpenedView, ApiError> {
    answered(w, opening("uac"), second)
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

fn choice(harness: &str, yolo: bool) -> Choice {
    let harness = harness.to_owned();
    Choice {
        harness,
        yolo,
        interactive: true,
    }
}

/// From now on the Slayer may open this role, on one of these harnesses:
/// its role file names the first.
fn lets_open(w: &World, role: &str, harnesses: &[&str], yolo: bool) {
    let may = MayOpen {
        interactive: true,
        harness: harnesses[0].to_owned(),
        harnesses: harnesses.iter().map(|&name| name.to_owned()).collect(),
        yolo,
        refused: BTreeMap::new(),
    };
    (w.projects).configure_openings(&w.project, |openings| {
        openings.insert(parsed(role), may);
    });
}

/// The credentials of the token that was minted last, before this look. The
/// fake numbers its tokens, and one more is minted to read the number.
fn minted_last(w: &World) -> Credentials {
    Credentials::token(format!("session-token-{:04}", minted(w) - 1))
}

/// How many tokens were minted so far. The fake counts them, and one more
/// is minted to read the number.
fn minted(w: &World) -> u64 {
    let mut tokens = w.tokens.clone();
    let summon = parsed("1:r1-mail:pm@maykr");
    let minted = tokens.mint_session(&parsed("pm@maykr"), &summon);
    let token = minted.expect("the token store").token;
    tokens.kill(&token).expect("the token store");
    let number = token.rsplit('-').next().and_then(|n| n.parse().ok());
    number.expect("the fake numbers its tokens")
}

// What can be opened.

fn openings(w: &World) -> Vec<OpeningView> {
    match w.call(&w.slayer(), Verb::Openings {}) {
        Ok(Reply::Openings { openings }) => openings,
        other => panic!("no openings: {other:?}"),
    }
}

#[test]
fn what_can_be_opened_is_told_with_its_harnesses_and_the_coordinating_role_first() {
    let w = world();
    lets_open(&w, "pm", &["beta"], false);
    lets_open(&w, "uac", &["alpha", "beta"], true);
    // A role the Project does not have is none to open, nor is one with a
    // seat per bead.
    lets_open(&w, "herald", &["alpha"], false);
    lets_open(&w, "sentinel", &["alpha"], false);

    let told = openings(&w);

    let view = |role: &str, harnesses: &[&str], yolo| OpeningView {
        interactive: true,
        role: parsed(role),
        seat: parsed(&format!("{role}@maykr")),
        arena: ganymede(),
        harness: harnesses[0].to_owned(),
        harnesses: harnesses.iter().map(|&name| name.to_owned()).collect(),
        yolo,
    };
    let wanted = [
        view("uac", &["alpha", "beta"], true),
        view("pm", &["beta"], false),
    ];
    assert_eq!(told, wanted);
    // Where no role file lets a role be opened there is none.
    (w.projects).configure_openings(&w.project, BTreeMap::clear);
    assert_eq!(openings(&w), []);
}

/// A surface asks for them before the Slayer has decided anything: that an
/// Arena is away is for the opening to say.
#[test]
fn openings_ask_no_mux() {
    let w = world();
    let mux = w.projects.mux();
    let there = openings(&w);
    assert_eq!(there.len(), 1);

    mux.make_unreachable(&ganymede());

    assert_eq!(openings(&w), there);
    assert_eq!(mux.looks(), []);
    assert_eq!(w.projects.asked_for_a_hand(), 0);
    // It changes nothing, so the daemon looks at nothing because of it.
    assert!(!Verb::Openings {}.writes());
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
    assert_eq!(launched.run.opened, opened.started);
    assert!(opened.started.is_some());
    assert_eq!(launched.bead, w.tracker);
    // It is his until he leaves it.
    assert!(opened.stays);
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

/// Which roles there are the daemon does not know by itself: it asks the
/// Project what its role files say.
#[test]
fn every_role_whose_file_lets_him_is_opened_by_the_slayer() {
    let w = world();
    lets_open(&w, "pm", &["beta"], true);
    let mux = w.projects.mux();

    for role in ["pm", "uac"] {
        let seat: SeatAddress = parsed(&format!("{role}@maykr"));

        let opened = answered(&w, opening(role), 1).expect("the seat is free");

        assert_eq!((&opened.seat, opened.stays), (&seat, true));
        assert_eq!(opened.summon.seat(), &seat);
        let launched = mux.launched(&ganymede(), &opened.summon).expect("launched");
        assert_eq!((&launched.seat, &launched.role), (&seat, &parsed(role)));
        assert_eq!(launched.run.opened, opened.started);
        // Its token is one of a session in that seat, and of no other.
        let session = launched_with(&w, &opened.summon);
        let Ok(Reply::Home(home)) = w.call(&session, Verb::Home {}) else {
            panic!("the token opens nothing");
        };
        assert!(matches!(&home.actor, Actor::Seat { seat: its, .. } if *its == seat));
        assert_eq!(live(&w, &seat), 1);
    }

    // Both stand side by side, each in its seat.
    let pm: SeatAddress = parsed("pm@maykr");
    assert_eq!(seated(&w, &w.project), [pm.clone(), uac()]);
    assert_eq!(mux.started().len(), 2);

    // And each is left by itself, the one by its name.
    let left = w.call_at(&w.slayer(), Verb::SeatLeave { seat: Some(pm) }, t(2));
    let ended = matches!(left, Ok(Reply::SeatLeft { stops: true, .. }));
    assert!(ended, "{left:?}");
    w.beat(t(60));
    assert_eq!(seated(&w, &w.project), [uac()]);
    assert_eq!(mux.stopped().len(), 1);
    assert!(w.running(&uac()).is_some());
}

/// What the session was started with that was opened by this verb, as the
/// answer says it and as whoever plans its program is told.
fn started(w: &World, verb: Verb) -> Choice {
    let opened = answered(w, verb, 1).expect("the seat is free");
    let mux = w.projects.mux();
    let launched = mux.launched(&ganymede(), &opened.summon).expect("launched");
    assert_eq!(launched.run.opened, opened.started);
    opened.started.expect("it was started just now")
}

#[test]
fn without_a_choice_the_role_file_decides() {
    let w = world();
    assert_eq!(
        started(&w, opening("uac")),
        choice(FakeProjects::HARNESS, false)
    );

    let w = world();
    w.projects.open_in_yolo(&w.project);
    assert_eq!(
        started(&w, opening("uac")),
        choice(FakeProjects::HARNESS, true)
    );

    let w = world();
    lets_open(&w, "uac", &["beta", "alpha"], true);
    assert_eq!(started(&w, opening("uac")), choice("beta", true));
}

#[test]
fn what_the_request_chooses_wins_over_the_role_file_each_by_itself() {
    for (harness, yolo, wanted) in [
        (Some("beta"), None, choice("beta", true)),
        (None, Some(false), choice("alpha", false)),
        (Some("beta"), Some(false), choice("beta", false)),
    ] {
        let w = world();
        lets_open(&w, "uac", &["alpha", "beta"], true);
        let verb = Verb::SeatOpen {
            interactive: None,
            role: parsed("uac"),
            harness: harness.map(str::to_owned),
            yolo,
            asked_from: None,
        };
        assert_eq!(started(&w, verb), wanted, "{harness:?} {yolo:?}");
    }
    // Whether they talk with it, too.
    for (interactive, wanted) in [(None, true), (Some(true), true), (Some(false), false)] {
        let w = world();
        let verb = Verb::SeatOpen {
            interactive,
            role: parsed("uac"),
            harness: None,
            yolo: None,
            asked_from: None,
        };
        assert_eq!(started(&w, verb).interactive, wanted, "{interactive:?}");
    }
    // It counts for that one session: what is proposed is as it was.
    let w = world();
    lets_open(&w, "uac", &["alpha", "beta"], true);
    let before = openings(&w);
    let verb = Verb::SeatOpen {
        interactive: Some(false),
        role: parsed("uac"),
        harness: Some("beta".to_owned()),
        yolo: Some(false),
        asked_from: None,
    };
    started(&w, verb);
    assert_eq!(openings(&w), before);
    // And the other way round: the file says no, and the request yes.
    let w = world();
    let verb = Verb::SeatOpen {
        interactive: None,
        role: parsed("uac"),
        harness: None,
        yolo: Some(true),
        asked_from: None,
    };
    assert_eq!(started(&w, verb), choice(FakeProjects::HARNESS, true));
}

#[test]
fn the_answer_to_an_opening_holds_no_token() {
    let w = world();

    let reply = w.call(&w.slayer(), opening("uac")).expect("opened");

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
fn only_the_slayer_opens_goes_to_a_session_and_sees_what_can_be_opened() {
    let w = world();
    let sentinel = w.sentinel_at_work(&w.one);
    let mux = w.projects.mux();
    let started = mux.started();
    let session = WhichSession::Seat(super::sentinel(&w.one));
    let of_the_slayer = [
        opening("uac"),
        Verb::Openings {},
        // Not even to where it runs itself.
        Verb::SessionSwitch {
            session,
            asked_from: None,
        },
    ];

    // A session of the daemon, and nobody.
    for verb in &of_the_slayer {
        assert_eq!(w.refused(&sentinel, verb.clone()), ErrorCode::NotSlayer);
        let nobody = Credentials::none();
        assert_eq!(w.refused(&nobody, verb.clone()), ErrorCode::NoToken);
    }
    assert_eq!(seated(&w, &w.project), []);
    assert_eq!((mux.started(), mux.switched()), (started.clone(), vec![]));

    // Nor may the opened session, though the Slayer sits at it.
    let (_, session) = opened(&w);
    let switched = mux.switched();
    for verb in of_the_slayer {
        assert_eq!(w.refused(&session, verb), ErrorCode::NotSlayer);
    }
    assert_eq!(mux.started().len(), started.len() + 1);
    assert_eq!(mux.switched(), switched);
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
    // It is the Slayer's all the same.
    assert_eq!((second.started, second.stays), (None, true));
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

    for verb in [opening("uac"), Verb::Openings {}] {
        let refused = w.refused(&w.slayer(), verb);
        assert_eq!(refused, ErrorCode::ProjectRequired);
    }
    let request = Request::new(opening("uac")).in_project(other.clone());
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

// Going there.

/// What the mux was asked to show, and from which terminal.
fn switched(w: &World) -> Vec<(SummonId, Option<String>)> {
    let switched = w.projects.mux().switched().into_iter();
    switched.map(|(_, id, from)| (id, from)).collect()
}

#[test]
fn an_opening_goes_there_and_says_so() {
    let w = world();
    w.projects.mux().shows(&ganymede(), &["laptop"]);

    let first = open(&w).expect("the seat is free");

    let apps = vec!["laptop".to_owned()];
    assert_eq!(first.shown, ShownView::Yes { apps });
    // One that is open already is gone to as well: whoever asks for it
    // wants to be there.
    let second = open_at(&w, 2).expect("it is open");
    assert_eq!((second.started, second.shown), (None, first.shown));
    let there = (first.summon, None);
    assert_eq!(switched(&w), [there.clone(), there]);
}

#[test]
fn a_session_that_is_open_is_gone_to_and_none_is_started() {
    let w = world();
    lets_open(&w, "pm", &["beta"], true);
    w.projects.mux().shows(&ganymede(), &["laptop"]);
    let first = answered(&w, opening("pm"), 1).expect("the seat is free");
    let tokens = w.tokens.sessions().unwrap();

    // He chooses something else this time. That counts for nothing: a
    // session is there, and he is brought to it.
    let verb = Verb::SeatOpen {
        interactive: None,
        role: parsed("pm"),
        harness: Some("beta".to_owned()),
        yolo: Some(false),
        asked_from: Some("terminal:2".to_owned()),
    };
    let second = answered(&w, verb, 2).expect("it is open");

    let wanted = SeatOpenedView {
        started: None,
        ..first.clone()
    };
    assert_eq!(second, wanted);
    assert!(matches!(second.shown, ShownView::Yes { .. }));
    let from = Some("terminal:2".to_owned());
    let there = [(first.summon.clone(), None), (first.summon, from)];
    assert_eq!(switched(&w), there);
    assert_eq!(w.projects.mux().started().len(), 1);
    assert_eq!(w.tokens.sessions().unwrap(), tokens);
}

/// The daemon woke the seat by itself, and the Slayer wants to be there.
#[test]
fn a_session_of_the_daemons_own_is_gone_to_and_said_to_end_with_its_report() {
    let w = world();
    let mux = w.projects.mux();
    mux.shows(&ganymede(), &["laptop"]);
    mail(&w, "A report is in.");
    w.beat(t(1));
    let own = w.running(&uac()).expect("a session of the daemon");
    let tokens = w.tokens.sessions().unwrap();
    let session = w.session(&uac());

    let there = open_at(&w, 2).expect("he is brought there");

    assert_eq!((&there.seat, &there.arena), (&uac(), &ganymede()));
    assert_eq!(there.summon, own);
    // Nothing was started, and it will not stay: it ends with its report.
    assert_eq!((there.started, there.stays), (None, false));
    let apps = vec!["laptop".to_owned()];
    assert_eq!(there.shown, ShownView::Yes { apps });
    assert_eq!(switched(&w), [(own.clone(), None)]);
    assert_eq!(mux.started().len(), 1);
    // Nor does a choice of his count for it.
    let chosen = Verb::SeatOpen {
        interactive: None,
        role: parsed("uac"),
        harness: None,
        yolo: Some(true),
        asked_from: None,
    };
    let again = answered(&w, chosen, 2).expect("he is brought there");
    assert_eq!((again.started, again.stays), (None, false));
    assert_eq!(mux.started().len(), 1);
    // It is not made one of his. Its token is the one it had, and it does
    // what it was woken for.
    assert_eq!(seated(&w, &w.project), []);
    assert_eq!(w.tokens.sessions().unwrap(), tokens);
    let Ok(Reply::Brief(brief)) = w.call(&session, Verb::Brief { summon: None }) else {
        panic!("no brief");
    };
    let handled = Verb::Ack {
        mail: brief.mail[0].id,
    };
    w.call(&session, handled).expect("handled");
    let reported = w.call(&session, done());
    let ends = matches!(reported, Ok(Reply::Reported { goes_on: false, .. }));
    assert!(ends, "{reported:?}");

    // While its program goes, nothing is opened. Then the seat is free.
    let refused = open_at(&w, 2).expect_err("it ends");
    assert_eq!(refused.code, ErrorCode::InUse);
    w.beat(t(60));
    assert_eq!(mux.stopped(), [(ganymede(), own)]);
    let opened = open_at(&w, 61).expect("the seat is free");
    assert!(opened.started.is_some() && opened.stays);
}

/// No app is there, or the one that is there does not do it. Where the
/// session is stands in the answer, whatever became of the opening.
#[test]
fn an_opening_nobody_could_be_shown_is_open_and_says_where() {
    let w = world();
    lets_open(&w, "pm", &["alpha"], false);
    mail(&w, "A report is in.");
    w.beat(t(1));
    let own = w.running(&uac()).expect("a session of the daemon");

    let new = answered(&w, opening("pm"), 2).expect("the seat is free");
    let open = answered(&w, opening("pm"), 3).expect("it is open");
    let runs = open_at(&w, 4).expect("one runs");

    let pm: SeatAddress = parsed("pm@maykr");
    for (view, seat, summon) in [
        (&new, &pm, &new.summon),
        (&open, &pm, &new.summon),
        (&runs, &uac(), &own),
    ] {
        let ShownView::No { why } = &view.shown else {
            panic!("nobody shows it: {view:?}");
        };
        assert!(why.contains("no app is connected"), "{why}");
        assert_eq!((&view.seat, &view.summon), (seat, summon));
        assert_eq!(view.arena, ganymede());
        assert_eq!(w.running(seat).as_ref(), Some(summon));
    }
    assert_eq!(w.projects.mux().switched().len(), 3);
}

/// Only an action of the Slayer brings a session before him.
#[test]
fn no_beat_shows_a_session_to_anybody() {
    let w = world();
    for arena in [ganymede(), triton()] {
        w.projects.mux().shows(&arena, &["laptop"]);
    }
    let (opened, session) = opened(&w);
    let asked = switched(&w);
    assert_eq!(asked, [(opened.summon.clone(), None)]);

    // A Sentinel starts, mail is typed, a report comes in, a session ends.
    let sentinel = w.sentinel_at_work(&w.one);
    mail(&w, "A report is in.");
    w.beat(t(2));
    let summon = Some(waiting(&w).remove(0));
    w.call(&session, Verb::Brief { summon }).expect("a brief");
    w.call(&sentinel, Verb::Brief { summon: None })
        .expect("a brief");
    w.call(&sentinel, done()).expect("reported");
    w.call(&session, done()).expect("reported");
    for second in 3..20 {
        w.beat(t(second));
    }
    w.projects.mux().end(&ganymede(), &opened.summon);
    w.beat(t(20));
    w.beat(t(21));

    assert!(!w.projects.mux().stopped().is_empty());
    assert_eq!(switched(&w), asked);
}

#[test]
fn the_terminal_the_slayer_asked_from_reaches_the_mux() {
    let w = world();
    let from = |name: &str| Some(name.to_owned());
    let verb = Verb::SeatOpen {
        interactive: None,
        role: parsed("uac"),
        harness: None,
        yolo: None,
        asked_from: from("terminal:1"),
    };
    let opened = answered(&w, verb, 1).expect("the seat is free");
    let switch = Verb::SessionSwitch {
        session: WhichSession::Seat(uac()),
        asked_from: from("terminal:2"),
    };
    w.call(&w.slayer(), switch).expect("an answer");

    let wanted = [
        (opened.summon.clone(), from("terminal:1")),
        (opened.summon, from("terminal:2")),
    ];
    assert_eq!(switched(&w), wanted);
}

/// It is a text the caller sends, and anybody who may ask can send any. The
/// mux gets it as it was sent. Nothing is decided by it, nothing keeps it,
/// and the answer does not repeat it.
#[test]
fn whatever_the_caller_says_of_his_terminal_is_a_hint_and_nothing_more() {
    const MARK: &str = "MARK-OF-THE-CALLER";
    let plain = open(&world()).expect("the seat is free");
    for from in [
        String::new(),
        format!("\u{1b}]0;{MARK}\u{7}\n$(reboot) `reboot` '\"\\\0"),
        format!("../../../{MARK}"),
        format!("{MARK}{}", "x".repeat(1 << 20)),
    ] {
        let w = world();
        let verb = Verb::SeatOpen {
            interactive: None,
            role: parsed("uac"),
            harness: None,
            yolo: None,
            asked_from: Some(from.clone()),
        };

        let opened = answered(&w, verb, 1).expect("the seat is free");

        assert_eq!(opened, plain);
        assert_eq!(switched(&w), [(opened.summon.clone(), Some(from))]);
        let launched = w.projects.mux().launched(&ganymede(), &opened.summon);
        let state = w.projects.ledger(&w.project).state();
        let kept = format!("{launched:?} {state:?} {:?}", w.changes());
        assert!(!kept.contains(MARK), "it was kept");
    }
}

#[test]
fn a_switch_that_fails_leaves_the_opening_open_and_says_why() {
    // No app is there, or the Arena is lost right after the start.
    for (lost, said) in [(false, "no app is connected"), (true, "cannot be reached")] {
        let w = world();
        w.projects.mux().switches_nothing(&ganymede(), lost);

        let (opened, session) = opened(&w);

        let ShownView::No { why } = &opened.shown else {
            panic!("nobody shows it: {opened:?}");
        };
        assert!(why.contains(said), "{why}");
        assert!(opened.started.is_some());
        // It runs, it holds the seat, and its token is good.
        assert_eq!(w.running(&uac()), Some(opened.summon));
        assert_eq!(seated(&w, &w.project), [uac()]);
        assert!(w.call(&session, Verb::Home {}).is_ok());
    }
}

// What does not open.

#[test]
fn a_role_that_is_not_opened_by_hand_is_refused_and_the_answer_names_those_that_are() {
    let w = world();
    let slayer = w.slayer();
    let before = minted(&w);
    // Nor is the ledger looked at: that it cannot be read is not said.
    w.projects.ledger(&w.project).fail_on_load();
    let refused = |role: &str, says: &[&str], not: &[&str]| {
        let refused = w.call(&slayer, opening(role)).expect_err(role);
        assert_eq!(refused.code, ErrorCode::NoSeat, "{role}");
        for word in says {
            assert!(refused.message.contains(word), "{word}: {refused}");
        }
        for word in not {
            assert!(!refused.message.contains(word), "{word}: {refused}");
        }
    };

    // Its role file does not say so: the answer names what is to stand
    // there, and which roles can be opened as it is.
    let file = ["roles/pm.toml", "[open]", "next start"];
    refused("pm", &file, &["no role"]);
    refused("pm", &["the role pm", "opened by hand there: uac"], &[]);
    // A role with one seat per bead: no table would change that. And one
    // the Project does not have. Neither is among those that can be opened,
    // whatever is said of it.
    lets_open(&w, "sentinel", &["alpha"], false);
    lets_open(&w, "herald", &["alpha"], false);
    let per_bead = ["the role sentinel", "one seat per bead", "there: uac"];
    refused("sentinel", &per_bead, &["[open]", "herald"]);
    refused("herald", &["no role herald", "there: uac"], &["[open]"]);

    // The coordinating role is one like the others.
    (w.projects).configure_openings(&w.project, BTreeMap::clear);
    lets_open(&w, "pm", &["alpha"], false);
    refused("uac", &["roles/uac.toml", "[open]", "there: pm"], &[]);
    (w.projects).configure_openings(&w.project, BTreeMap::clear);
    let none = "no role is opened by hand there";
    refused("uac", &["roles/uac.toml", none], &[]);

    assert_eq!(w.projects.mux().started(), []);
    assert_eq!(minted(&w), before + 1);
}

#[test]
fn a_harness_that_is_not_there_is_refused_before_a_token_is_minted() {
    let w = world();
    let slayer = w.slayer();
    lets_open(&w, "uac", &["alpha", "gamma"], false);
    let why = "beta may not run: harness/beta.toml is not there.";
    (w.projects).configure_openings(&w.project, |openings| {
        let uac = openings.get_mut(&parsed("uac")).expect("the opening");
        uac.refused.insert("beta".to_owned(), why.to_owned());
    });
    let before = minted(&w);
    // Nor is the ledger looked at: that it cannot be read is not said.
    w.projects.ledger(&w.project).fail_on_load();
    let refused = |harness: &str| {
        let verb = Verb::SeatOpen {
            interactive: None,
            role: parsed("uac"),
            harness: Some(harness.to_owned()),
            yolo: None,
            asked_from: None,
        };
        let refused = w.call(&slayer, verb).expect_err(harness);
        assert_eq!(refused.code, ErrorCode::NoHarness, "{harness}");
        assert!(refused.message.contains(harness), "{}", refused.message);
        refused.message
    };

    // It says why this one may not run, as far as the daemon knows it, and
    // which may.
    for (harness, says) in [("beta", why), ("delta", "no adapter")] {
        let message = refused(harness);
        assert!(message.contains(says), "{message}");
        assert!(message.contains("alpha, gamma"), "{message}");
    }

    // The role file names one that may not run, and nobody chose another.
    (w.projects).configure_openings(&w.project, |openings| {
        let uac = openings.get_mut(&parsed("uac")).expect("the opening");
        uac.harness = "beta".to_owned();
        uac.harnesses.clear();
    });
    let refused = w.call(&slayer, opening("uac")).expect_err("beta");
    assert_eq!(refused.code, ErrorCode::NoHarness);
    assert!(refused.message.contains(why), "{}", refused.message);

    assert_eq!(minted(&w), before + 1);
    assert_eq!(w.projects.mux().started(), []);
}

/// A token is minted before the engine is asked, for the session it may
/// start. When it starts none, nobody holds that token, and it is worth
/// nothing.
#[test]
fn a_token_minted_for_an_opening_that_starts_nothing_is_dead() {
    // One the Slayer had opened runs.
    let already = world();
    opened(&already);
    // One the daemon started by itself runs.
    let runs = world();
    mail(&runs, "A report is in.");
    runs.beat(t(1));

    for (w, stays) in [(already, true), (runs, false)] {
        let before = w.tokens.sessions().unwrap();
        let session = w.session(&uac());

        let there = open_at(&w, 2).expect("he is brought there");

        assert_eq!((there.started, there.stays), (None, stays));
        assert!(is_dead(&w, &minted_last(&w)), "stays: {stays}");
        // The token of the session that runs is as good as before.
        assert_eq!(w.tokens.sessions().unwrap(), before);
        assert!(w.call(&session, Verb::Home {}).is_ok());
    }
}

#[test]
fn a_refused_or_failed_opening_leaves_no_token_and_no_seat() {
    // A terminal of the Slayer's own holds the seat.
    let w = world();
    w.projects.terminals().open(&ganymede(), "terminal:1", 4711);
    let terminal = Some(TerminalClaim {
        name: "terminal:1".to_owned(),
        under: vec![4711],
    });
    let take = Verb::SeatTake { terminal };
    w.call(&w.slayer(), take).expect("the seat is free");
    let before = w.tokens.sessions().unwrap();
    let refused = open_at(&w, 2).expect_err("in use");
    assert_eq!(refused.code, ErrorCode::InUse);
    // The refusal names what fills the seat.
    assert!(refused.message.contains("terminal:1"), "{refused}");
    assert_eq!(w.tokens.sessions().unwrap(), before);
    assert!(is_dead(&w, &minted_last(&w)));
    assert_eq!(w.projects.mux().started(), []);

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

    // It refuses, and the Slayer reads why: what is missing is theirs to
    // mend.
    let w = world();
    let why = "no guard answers there: a command was not judged";
    w.projects.mux().refuses_to_start(&ganymede(), why);
    let refused = open(&w).expect_err("refused");
    assert!(refused.message.contains(why), "{refused}");
    assert_eq!(w.tokens.sessions().unwrap(), []);
    assert_eq!(w.projects.mux().started(), []);

    // The Arena cannot be asked.
    let w = world();
    w.projects.mux().make_unreachable(&ganymede());
    let refused = open(&w).expect_err("unknown");
    assert_eq!(refused.code, ErrorCode::Unavailable);
    assert_eq!(w.tokens.sessions().unwrap(), []);
    assert_eq!(seated(&w, &w.project), []);
}

/// Two things go wrong, one after the other: the session is not started, and
/// the ledger does not take back that it was to be. So the ledger says of a
/// seat that it is filled, and nothing runs there.
#[test]
fn an_opening_that_could_not_be_taken_back_leaves_no_token_and_the_next_beat_frees_the_seat() {
    let w = world();
    w.projects.mux().starts_nothing(&ganymede(), true);
    w.projects.ledger(&w.project).fail_on_save(2);

    let refused = open(&w).expect_err("neither started nor taken back");

    assert_eq!(refused.code, ErrorCode::Unavailable);
    assert_eq!(w.tokens.sessions().unwrap(), []);
    assert_eq!(seated(&w, &w.project), [uac()]);
    w.projects.mux().starts_nothing(&ganymede(), false);
    w.beat(t(3));
    assert_eq!(seated(&w, &w.project), []);
    assert!(open_at(&w, 4).is_ok());
    assert_eq!(live(&w, &uac()), 1);
}

/// The session would have no bead that says what the Project is about.
#[test]
fn a_project_without_a_tracker_bead_opens_nothing_and_no_token_is_minted() {
    let w = world();
    // It was not added by the API, which makes the bead.
    let bare: ProjectKey = parsed("bare");
    let mut projects = w.projects.clone();
    projects.add(&bare).expect("a second project");
    let slayer = w.slayer();
    let before = minted(&w);

    let request = Request::new(opening("uac")).in_project(bare.clone());
    let refused = w.api().handle(&request, &slayer, t(1)).into_result();

    let refused = refused.expect_err("no tracker bead");
    assert_eq!(refused.code, ErrorCode::NoTracker);
    assert!(refused.message.contains("bare"), "{}", refused.message);
    assert_eq!(minted(&w), before + 1);
    assert_eq!(seated(&w, &bare), []);
    assert_eq!(w.projects.mux().started(), []);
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
    // The Slayer quits its program, or its terminal was closed so long ago
    // that nothing keeps it any more.
    let quit: Gone = |w, id| w.projects.mux().end(&ganymede(), id);
    let closed: Gone = |w, id| {
        w.projects.mux().vanish(&ganymede(), id);
        w.beat(t(2));
    };
    for gone in [quit, closed] {
        let w = world();
        let (opened, session) = opened(&w);
        gone(&w, &opened.summon);

        let beat = w.api().beat(t(2 + HIDDEN));

        assert_eq!(beat.tokens_killed, 1);
        assert!(is_dead(&w, &session));
        assert_eq!(seated(&w, &w.project), []);
        // The next mail starts a session of the daemon, which is not one
        // the Slayer opened.
        mail(&w, "A report is in.");
        w.beat(t(3 + HIDDEN));
        let own = w.running(&uac()).expect("a session of the daemon");
        assert_ne!(own, opened.summon);
        let mux = w.projects.mux();
        let launched = mux.launched(&ganymede(), &own).expect("launched");
        assert_eq!(launched.run.opened, None);
    }
}

/// He closes the tab of the session in an app, which keeps it for a while,
/// with its agent at work. As long as that may be, its token lives and its
/// files stay: it may still report. Then the daemon forgets it.
#[test]
fn a_session_closed_in_the_app_takes_its_files_and_its_token_with_it() {
    let closed = || {
        let w = world();
        let (opened, session) = opened(&w);
        w.projects.mux().close_in_app(&ganymede(), &opened.summon);
        for second in [2, 2 + HIDDEN - 1] {
            assert_eq!(w.api().beat(t(second)).tokens_killed, 0, "at {second}");
        }
        assert!(w.call(&session, Verb::Home {}).is_ok());
        assert_eq!(w.projects.mux().forgotten(), []);
        assert_eq!(seated(&w, &w.project), [uac()]);
        w.projects.mux().vanish(&ganymede(), &opened.summon);
        (w, opened.summon, session)
    };
    let (w, summon, session) = closed();

    let beat = w.api().beat(t(2 + HIDDEN));

    assert_eq!(beat.tokens_killed, 1);
    assert!(is_dead(&w, &session));
    assert_eq!(w.projects.mux().forgotten(), [(ganymede(), summon)]);
    assert_eq!(seated(&w, &w.project), []);

    // What cannot be cleared away keeps no token alive.
    let (w, _, session) = closed();
    w.projects.mux().forgets_nothing(&ganymede(), true);
    assert_eq!(w.api().beat(t(2 + HIDDEN)).tokens_killed, 1);
    assert!(is_dead(&w, &session));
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
    assert!(second.started.is_some());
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
    // The brief of a mail it was pointed to has it too.
    let named = Verb::Brief {
        summon: summon.clone(),
    };
    assert_eq!(hints(&w, &session, named).first(), Some(&Hint::Limits {}));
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

/// The clock of the wall jumps: the host slept, or its time was put right.
/// The app counts on as before, so the person can still undo the close.
#[test]
fn a_clock_that_jumps_ahead_ends_no_session_that_may_run_on() {
    let w = world();
    let (opened, session) = opened(&w);
    let steady = Rc::new(Cell::new(Duration::ZERO));
    let reads = Rc::clone(&steady);
    let mut api = w.api().beside_a_steady_clock(move || reads.get());
    let mut at = |second: u64, passed: u64| {
        steady.set(Duration::from_secs(passed));
        api.beat(t(second)).tokens_killed
    };
    at(2, 2);
    w.projects.mux().close_in_app(&ganymede(), &opened.summon);
    at(4, 4);

    // An hour is gone on the wall, and two seconds have passed. A save that
    // fails right then loses nothing of it.
    const HOUR: u64 = 3600;
    w.projects.ledger(&w.project).fail_on_save(1);
    at(HOUR + 6, 6);
    for passed in [8, 60, 4 + HIDDEN - 1] {
        assert_eq!(at(HOUR + passed, passed), 0, "after {passed} seconds");
    }
    assert_eq!(w.projects.mux().told_to_stop(), []);
    assert_eq!(seated(&w, &w.project), [uac()]);
    assert!(w.call(&session, Verb::Home {}).is_ok());

    // It waits its time and no longer.
    w.projects.mux().vanish(&ganymede(), &opened.summon);
    assert_eq!(at(HOUR + 4 + HIDDEN + 1, 4 + HIDDEN + 1), 1);
    assert_eq!(seated(&w, &w.project), []);
}
