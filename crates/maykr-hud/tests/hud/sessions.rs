//! The view of all sessions: every one the daemon knows, of every Project,
//! and the way to each. It is asked for when somebody looks, never by the
//! clock, and says how old it is.

use std::time::Duration;

use maykr_api::{
    ArenaRow, Envelope, ErrorCode, ProjectProblem, Reply, Response, SessionRow, ToldView,
    Transport, TransportError, WhichSession,
};
use maykr_core::{ArenaName, BlockedOn, LaunchSpec, Mux, ProgramStatus, SeatAddress, SummonId};
use maykr_hud::ask::Sessions;
use maykr_hud::{Ask, Daemon, Source, Told};
use ratatui::crossterm::event::KeyCode;
use ratatui::style::Color;

use super::{Desk, Factory, Fault, Mission, at, boxed, flat, mission, parsed, uac};

fn ganymede() -> ArenaName {
    parsed("ganymede")
}

fn triton() -> ArenaName {
    parsed("triton")
}

/// Starts a session under this summon, as the daemon does.
fn starts(factory: &Factory, arena: &ArenaName, id: &str) -> SummonId {
    let id: SummonId = parsed(id);
    let bead = id.seat().bead.clone();
    let spec = LaunchSpec::for_summon(&id, &bead.unwrap_or_else(|| parsed("bead-1")));
    let mut mux = factory.projects.mux();
    mux.start(arena, &id, &spec).expect("it starts");
    id
}

/// The same, and its program has said this for so many seconds.
fn says(
    factory: &Factory,
    arena: &ArenaName,
    id: &str,
    status: ProgramStatus,
    seconds: u64,
) -> SummonId {
    let id = starts(factory, arena, id);
    let mux = factory.projects.mux();
    mux.report(arena, &id, status);
    mux.age(arena, &id, Duration::from_secs(seconds));
    id
}

/// Sessions of two Projects, in the order they are listed in.
pub(super) struct Board {
    asks: SummonId,
    wants: SummonId,
    works: SummonId,
    rests: SummonId,
    over: SummonId,
}

/// The Project `maykr` is open, and there is another one.
pub(super) fn board() -> (Mission, Board) {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    let token = m.desk.login.borrow().clone().unwrap();
    factory.add_project(&token, "other");
    let blocked = ProgramStatus::Blocked;
    let (near, far) = (ganymede(), triton());
    let rests = says(
        &factory,
        &near,
        "44:r2-comment:pm@maykr",
        ProgramStatus::Idle,
        3,
    );
    let works = says(
        &factory,
        &near,
        "45:r3-post:uac@maykr",
        ProgramStatus::Working,
        12,
    );
    let wants = "7:r4-assign:sentinel@other/bead-7";
    let wants = says(&factory, &far, wants, blocked(BlockedOn::Permission), 60);
    let asks = "42:r4-assign:sentinel@maykr/bead-4";
    let asks = says(&factory, &far, asks, blocked(BlockedOn::Question), 300);
    let over = starts(&factory, &far, "41:r4-assign:sentinel@maykr/bead-3");
    factory.projects.mux().end(&far, &over);
    m.desk.pass(1);
    let board = Board {
        asks,
        wants,
        works,
        rests,
        over,
    };
    (m, board)
}

/// How often the daemon was asked for the sessions.
fn asked(factory: &Factory) -> usize {
    let asked = factory.asked.borrow();
    asked.iter().filter(|verb| **verb == "sessions").count()
}

/// An app was to go to these sessions, in this order, and to no other.
#[track_caller]
fn went(factory: &Factory, to: &[&SummonId]) {
    let switched = factory.projects.mux().switched();
    let ids: Vec<&SummonId> = switched.iter().map(|(_, id, _)| id).collect();
    assert_eq!(ids, to);
}

/// A daemon that has one answer for everything.
struct Says(Reply);

impl Transport for Says {
    fn call(&mut self, _: &Envelope) -> Result<Response, TransportError> {
        Ok(Response::Done(self.0.clone()))
    }
}

/// The pane of the sessions, line by line.
fn pane(screen: &str) -> Vec<String> {
    boxed(screen, "Sessions").1
}

/// What stands above the keys, as one line.
fn foot(screen: &str) -> String {
    let lines: Vec<&str> = screen.lines().map(str::trim).collect();
    let end = lines
        .iter()
        .rposition(|line| line.starts_with('└'))
        .unwrap();
    lines[end + 1..lines.len() - 1].join(" ")
}

/// A session as the daemon lists it, that says nothing.
fn row(id: &str, arena: &str) -> SessionRow {
    let summon: SummonId = parsed(id);
    let unknown = || ToldView {
        what: "unknown".to_owned(),
        source: "nobody".to_owned(),
        age_ms: None,
    };
    SessionRow {
        seat: summon.seat().clone(),
        bead: parsed("bead-1"),
        arena: parsed(arena),
        state: "running".to_owned(),
        exit_code: None,
        waits: false,
        status: unknown(),
        dialog: unknown(),
        input: unknown(),
        attached: unknown(),
        problem: None,
        known: Default::default(),
        summon,
    }
}

/// The view, with what a daemon says that no fake can be brought to say.
fn told(sessions: Sessions, size: (u16, u16)) -> (Mission, String) {
    let mut m = mission();
    m.desk.size = size;
    m.desk.hud.key(KeyCode::Char('S'));
    assert_eq!(m.desk.hud.read(), Some(Ask::Sessions));
    m.desk.hud.told(Told::Sessions(Ok(Box::new(sessions))));
    let screen = m.desk.settle();
    (m, screen)
}

fn all(sessions: Vec<SessionRow>) -> Sessions {
    Sessions {
        arenas: Vec::new(),
        sessions,
        problems: Vec::new(),
    }
}

#[test]
fn the_sessions_of_all_projects_are_listed_what_waits_first() {
    let (mut m, _) = board();
    m.desk.size = (80, 24);
    m.desk.press("S");

    let screen = m.desk.pass(4);

    assert_eq!(
        pane(&screen).join("\n"),
        "\
┌ Sessions · as of 4 s ago, `r` asks again ────────────────────────────────────┐
│ maykr  sentinel bead-4  triton    asks a question      5 min                 │
│ other  sentinel bead-7  triton    wants a permission   1 min                 │
│ maykr  uac              ganymede  works                 12 s                 │
│ maykr  pm               ganymede  is idle                3 s                 │
│ Ended                                                                        │
│ maykr  sentinel bead-3  triton    exited with code 0                         │
│                                                                              │
│                                                                              │
│                                                                              │
│                                                                              │
│                                                                              │
│                                                                              │
│                                                                              │
│                                                                              │
│                                                                              │
│                                                                              │
│                                                                              │
│                                                                              │
└──────────────────────────────────────────────────────────────────────────────┘",
        "{screen}"
    );
    // The head says whose they are, and the foot which keys there are.
    let lines: Vec<&str> = screen.lines().collect();
    assert!(lines[0].ends_with(" S Sessions"), "{screen}");
    assert_eq!(lines[1], " all Projects");
    let keys = " enter go there  o open a session  x end onboarding  r read anew  q quit";
    assert_eq!(lines[23], keys);
    // What waits for somebody is seen from afar, and what is over is not.
    let color = |m: &mut Mission, text: &str| {
        let place = at(&m.desk.screen(), text);
        m.desk.drawn()[place].fg
    };
    let waits = color(&mut m, "wants a permission");
    let runs = color(&mut m, "works");
    let over = color(&mut m, "exited with");
    assert!(waits != runs && runs != over && waits != over);
    assert_eq!(waits, Color::Rgb(249, 226, 175));
}

/// One that is gone since the daemon listed it is over, too, and one that
/// has failed is not to be passed over.
#[test]
fn what_is_gone_is_over_and_what_has_failed_is_red() {
    let mut fails = row("41:r3-post:uac@maykr", "ganymede");
    "error".clone_into(&mut fails.status.what);
    fails.waits = true;
    let mut gone = row("42:r3-post:pm@maykr", "ganymede");
    "absent".clone_into(&mut gone.state);

    let (mut m, screen) = told(all(vec![fails, gone]), (80, 24));

    let lines = pane(&screen);
    assert!(lines[1].contains("has failed"), "{screen}");
    assert!(lines[2].starts_with("│ Ended "), "{screen}");
    assert!(lines[3].contains("gone since it was listed"), "{screen}");
    let place = at(&screen, "has failed");
    assert_eq!(m.desk.drawn()[place].fg, Color::Rgb(243, 139, 168));
}

#[test]
fn enter_goes_to_the_session_of_the_line() {
    let (mut m, board) = board();
    let factory = m.desk.factory.clone();
    factory.projects.mux().shows(&triton(), &["laptop"]);
    m.desk.press("S");
    m.desk.key(KeyCode::Down);

    let screen = m.desk.enter();

    went(&factory, &[&board.wants]);
    let says = "sentinel bead-7 of other · asked laptop to show it";
    assert_eq!(foot(&screen), says, "{screen}");
    // It is still the list: whoever comes back goes to the next one.
    pane(&screen);
    let screen = m.desk.key(KeyCode::Down);
    assert_eq!(foot(&screen), "", "{screen}");

    // No app is there to go to it: that is said, and why.
    let screen = m.desk.enter();
    went(&factory, &[&board.wants, &board.works]);
    let says = "uac of maykr · not shown: no app is connected to the mux of ganymede";
    assert_eq!(foot(&screen), says, "{screen}");

    // One that has ended is still there to look at.
    m.desk.key(KeyCode::End);
    let screen = m.desk.enter();
    went(&factory, &[&board.wants, &board.works, &board.over]);
    let says = "sentinel bead-3 of maykr · asked laptop to show it";
    assert_eq!(foot(&screen), says, "{screen}");

    // And one that is gone since it was listed is not.
    m.desk.key(KeyCode::Home);
    factory.projects.mux().vanish(&triton(), &board.asks);
    let screen = m.desk.enter();
    let says = "sentinel bead-4 of maykr · not shown: the arena triton has no session of \
                42:r4-assign:sentinel@maykr/bead-4: none runs, and none that ended by itself is \
                kept";
    assert_eq!(foot(&screen), says, "{screen}");
}

/// Two in one place, one after the other: a key never acts upon a session
/// that has come under it meanwhile.
#[test]
fn a_session_that_comes_or_goes_does_not_move_the_choice() {
    let (mut m, board) = board();
    let factory = m.desk.factory.clone();
    m.desk.press("S");
    m.desk.key(KeyCode::Down);
    m.desk.key(KeyCode::Down);
    // One more waits, the longest of all, and one that waited is gone.
    let new = "46:r4-assign:sentinel@maykr/bead-2";
    let fails = says(&factory, &triton(), new, ProgramStatus::Error, 900);
    factory.projects.mux().vanish(&triton(), &board.wants);
    let screen = m.desk.press("r");
    assert!(pane(&screen)[1].contains("sentinel bead-2"), "{screen}");
    m.desk.enter();
    went(&factory, &[&board.works]);
    // Also when it stands on the first line and another one takes that.
    m.desk.key(KeyCode::Home);
    let new = "47:r4-assign:sentinel@maykr/bead-1";
    says(&factory, &triton(), new, ProgramStatus::Error, 1900);
    m.desk.press("r");
    m.desk.enter();
    went(&factory, &[&board.works, &fails]);
    // The one it stands on is gone: it stands on none, and the next key
    // chooses the first.
    factory.projects.mux().vanish(&triton(), &fails);
    let screen = m.desk.press("r");
    assert!(pane(&screen)[1].contains("sentinel bead-1"), "{screen}");
    m.desk.key(KeyCode::Down);
    m.desk.key(KeyCode::Down);
    m.desk.enter();
    went(&factory, &[&board.works, &fails, &board.asks]);
}

/// No key has moved the choice yet. It stands on the first line, and it
/// stays with the session that was drawn there.
#[test]
fn what_is_drawn_as_chosen_stays_chosen() {
    let (mut m, board) = board();
    let factory = m.desk.factory.clone();
    m.desk.press("S");
    let new = "47:r4-assign:sentinel@maykr/bead-1";
    says(&factory, &triton(), new, ProgramStatus::Error, 1900);
    let screen = m.desk.press("r");
    assert!(pane(&screen)[1].contains("sentinel bead-1"), "{screen}");

    m.desk.enter();

    went(&factory, &[&board.asks]);
}

#[test]
fn an_arena_that_does_not_answer_is_a_line_of_its_own() {
    let (mut m, board) = board();
    let factory = m.desk.factory.clone();
    factory.projects.mux().make_unreachable(&triton());
    m.desk.size = (80, 24);

    let screen = m.desk.press("S");

    let lines = pane(&screen);
    assert!(lines[0].contains(" · without triton "), "{screen}");
    assert_eq!(
        lines[1..5].join("\n"),
        "\
│ maykr  uac  ganymede  works      12 s                                        │
│ maykr  pm   ganymede  is idle     3 s                                        │
│ triton does not answer: the arena triton cannot be reached: the test took it │
│ off the network                                                              │",
        "{screen}"
    );
    // It is no session: nothing goes there.
    m.desk.key(KeyCode::End);
    m.desk.enter();
    went(&factory, &[&board.rests]);
}

/// The same for a Project that cannot be read. No daemon says so yet: it
/// refuses the whole question then.
#[test]
fn a_project_that_cannot_be_read_is_a_line_of_its_own() {
    let mut sessions = all(vec![row("41:r3-post:uac@maykr", "ganymede")]);
    sessions.problems.push(ProjectProblem {
        project: parsed("broken"),
        problem: "its configuration\nhas a hole".to_owned(),
    });
    sessions.arenas.push(ArenaRow {
        arena: triton(),
        running: None,
        ended: None,
        problem: Some("it is away".to_owned()),
    });

    let (_, screen) = told(sessions, (120, 40));

    let lines = pane(&screen);
    assert!(
        lines[0].contains(" · without triton and broken "),
        "{screen}"
    );
    let says = flat(&lines[1..]);
    assert!(says.contains("runs, says nothing"), "{screen}");
    assert!(
        says.contains("triton does not answer: it is away"),
        "{screen}"
    );
    let broken = "the Project broken cannot be read: its configuration has a hole";
    assert!(says.contains(broken), "{screen}");
}

/// A look takes as long as it takes, and the daemon has only so much time.
/// Why nothing is known of a session stands beneath it.
/// All of the answer comes to the view.
#[test]
fn what_the_daemon_could_not_read_is_handed_on() {
    let broken = ProjectProblem {
        project: parsed("broken"),
        problem: "roles/uac.toml: line 3".to_owned(),
    };
    let away = ArenaRow {
        arena: triton(),
        running: None,
        ended: None,
        problem: Some("it is away".to_owned()),
    };
    let sessions = Sessions {
        arenas: vec![away],
        sessions: vec![row("41:r3-post:uac@maykr", "ganymede")],
        problems: vec![broken],
    };
    let reply = Reply::Sessions {
        arenas: sessions.arenas.clone(),
        sessions: sessions.sessions.clone(),
        problems: sessions.problems.clone(),
    };
    let mut daemon = Daemon::new(Says(reply), || Ok(None));

    let told = daemon.answer(Ask::Sessions);

    assert_eq!(told, Told::Sessions(Ok(Box::new(sessions))));
}

#[test]
fn a_session_nobody_had_time_for_says_so() {
    let why = "not looked at: the time for one request was over";
    let mut late = row("41:r3-post:uac@maykr", "ganymede");
    late.problem = Some(why.to_owned());
    let rows = vec![late, row("42:r3-post:pm@maykr", "ganymede")];

    let (_, screen) = told(all(rows), (80, 24));

    let lines = pane(&screen);
    assert!(lines[1].contains("uac"), "{screen}");
    assert!(lines[2].starts_with(&format!("│   {why} ")), "{screen}");
    assert!(lines[3].contains("pm"), "{screen}");
}

#[test]
fn without_a_session_the_view_says_so() {
    let mut m = mission();
    let screen = m.desk.press("S");
    assert!(pane(&screen)[1].contains("No session is open."), "{screen}");
    // Nothing to go to, and a key for a new one: of the open Project.
    let after = m.desk.enter();
    assert_eq!(after, screen);
    let screen = m.desk.press("o");
    boxed(&screen, "Open a session in maykr");
}

#[test]
fn sessions_are_asked_for_only_while_they_are_on_the_screen() {
    let (mut m, _) = board();
    let factory = m.desk.factory.clone();
    for view in ["p", "b", "w", "i", "v", "r"] {
        m.desk.press(view);
        m.desk.pass(20);
    }
    // An opening makes the list old, and nobody looks at it.
    m.desk.press("oy");
    m.desk.key(KeyCode::Esc);
    assert_eq!(asked(&factory), 0);

    m.desk.press("S");
    assert_eq!(asked(&factory), 1);

    m.desk.press("b");
    m.desk.press("oy");
    m.desk.key(KeyCode::Esc);
    m.desk.press("r");
    m.desk.pass(60);
    assert_eq!(asked(&factory), 1);
}

#[test]
fn sessions_are_asked_for_on_entry_after_an_opening_and_with_r_and_never_on_a_timer() {
    let (mut m, _) = board();
    let factory = m.desk.factory.clone();
    m.desk.press("S");
    assert_eq!(asked(&factory), 1);
    // A look costs every Arena its time, and nobody may be there to see.
    for _ in 0..60 {
        m.desk.pass(5);
    }
    assert_eq!(asked(&factory), 1);
    let screen = m.desk.screen();
    assert!(pane(&screen)[0].contains("as of 5 min ago"), "{screen}");

    let screen = m.desk.press("r");
    assert_eq!(asked(&factory), 2);
    assert!(pane(&screen)[0].contains("as of 0 s ago"), "{screen}");

    // The one that was opened is in the list.
    factory
        .projects
        .mux()
        .vanish(&ganymede(), &parsed("45:r3-post:uac@maykr"));
    m.desk.press("oy");
    let screen = m.desk.key(KeyCode::Esc);
    assert_eq!(asked(&factory), 3);
    assert_eq!(
        factory.projects.mux().started().last().unwrap().1.seat(),
        &uac()
    );
    assert!(flat(&pane(&screen)).contains("uac"), "{screen}");

    m.desk.enter();
    assert_eq!(asked(&factory), 4);

    m.desk.press("b");
    assert_eq!(asked(&factory), 4);
    m.desk.press("S");
    assert_eq!(asked(&factory), 5);
}

/// The view is of all Projects and needs none that is open: nothing the
/// browser hears of the Projects takes it off the screen.
#[test]
fn the_view_stays_though_no_project_is_open() {
    let (m, board) = board();
    let factory = m.desk.factory.clone();
    let token = m.desk.login.borrow().clone();
    // There are two Projects, and he named none. He is faster than the
    // daemon, too.
    let mut desk = Desk::over(factory.clone(), token, None);
    desk.hud.key(KeyCode::Char('S'));
    let screen = desk.settle();
    assert!(pane(&screen)[1].contains("sentinel bead-4"), "{screen}");

    let screen = desk.press("r");
    assert!(pane(&screen)[1].contains("sentinel bead-4"), "{screen}");

    factory.fault.set(Some(Fault::Gone));
    desk.press("r");
    factory.fault.set(None);
    let screen = desk.pass(5);
    assert!(pane(&screen)[1].contains("sentinel bead-4"), "{screen}");
    desk.enter();
    went(&factory, &[&board.asks]);

    // The one he named is not there: that is said, and the view stays.
    let token = m.desk.login.borrow().clone();
    let mut desk = Desk::over(factory, token, Some("nowhere"));
    desk.hud.key(KeyCode::Char('S'));
    let screen = desk.settle();
    assert_eq!(foot(&screen), "There is no Project nowhere.", "{screen}");
    assert!(pane(&screen)[1].contains("sentinel bead-4"), "{screen}");
}

/// Where there is one Project only, that one is open all the same.
#[test]
fn the_only_project_is_opened_beneath_the_view() {
    let m = mission();
    let token = m.desk.login.borrow().clone();
    let mut desk = Desk::over(m.desk.factory.clone(), token, None);
    desk.hud.key(KeyCode::Char('S'));
    let screen = desk.settle();
    assert_eq!(
        pane(&screen)[1].trim_matches(['│', ' ']),
        "No session is open."
    );

    let screen = desk.press("b");
    assert!(screen.contains("Ship the skeleton"), "{screen}");
}

/// The browser asks one thing at a time, and the look may take a while. An
/// opening goes past it.
#[test]
fn what_is_opened_while_the_sessions_are_asked_for_is_asked_for_again() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    m.desk.hud.key(KeyCode::Char('S'));
    let ask = m.desk.hud.read().expect("a question");
    assert_eq!(ask, Ask::Sessions);
    let old = m.desk.source.answer(ask);
    // Meanwhile: nothing else is read, and what is opened is opened.
    assert_eq!(m.desk.hud.read(), None);
    for key in ['o', 'y'] {
        m.desk.hud.key(KeyCode::Char(key));
        let ask = m.desk.hud.write().expect("something to send");
        let told = m.desk.source.answer(ask);
        m.desk.hud.told(told);
        assert_eq!(m.desk.hud.read(), None);
        m.desk.screen();
    }
    m.desk.hud.key(KeyCode::Esc);
    m.desk.hud.told(old);
    let screen = m.desk.screen();
    assert!(
        flat(&pane(&screen)).contains("No session is open."),
        "{screen}"
    );

    let screen = m.desk.settle();

    assert_eq!(asked(&factory), 2);
    assert!(
        pane(&screen)[1].contains("maykr  uac  ganymede"),
        "{screen}"
    );
}

/// So does a jump. The answer to it ends no question that is on its way.
#[test]
fn a_jump_goes_past_a_look_that_takes_long() {
    let (mut m, board) = board();
    let factory = m.desk.factory.clone();
    m.desk.press("S");
    m.desk.hud.key(KeyCode::Char('S'));
    let look = m.desk.hud.read().expect("a question");
    assert_eq!(look, Ask::Sessions);

    m.desk.hud.key(KeyCode::Enter);
    let jump = m.desk.hud.write().expect("something to send");
    let told = m.desk.source.answer(jump);
    m.desk.hud.told(told);

    went(&factory, &[&board.asks]);
    assert_eq!(m.desk.hud.read(), None);
    let told = m.desk.source.answer(look);
    m.desk.hud.told(told);
    // That look began before the jump: once more.
    assert_eq!(m.desk.hud.read(), Some(Ask::Sessions));
}

/// What is there stays there while it is asked for anew, and it is said
/// how old it is.
#[test]
fn while_they_are_asked_for_the_old_list_stays_and_says_so() {
    let (mut m, _) = board();
    m.desk.hud.key(KeyCode::Char('S'));
    for _ in 0..2 {
        let screen = m.desk.screen();
        assert!(flat(&pane(&screen)).contains("Asking which sessions there are"));
        // Asked now, and no answer yet.
        m.desk.hud.read();
    }
    let told = m.desk.source.answer(Ask::Sessions);
    m.desk.hud.told(told);
    m.desk.settle();
    m.desk.pass(7);
    m.desk.hud.key(KeyCode::Char('r'));

    let screen = m.desk.screen();

    assert!(
        pane(&screen)[0].contains("Sessions · as of 7 s ago, asking again… "),
        "{screen}"
    );
    assert!(pane(&screen)[1].contains("asks a question"), "{screen}");
}

/// A question that began at eight is as old as eight o'clock, whenever its
/// answer comes.
#[test]
fn a_list_is_as_old_as_the_question_for_it() {
    let (mut m, _) = board();
    m.desk.hud.key(KeyCode::Char('S'));
    let ask = m.desk.hud.read().expect("a question");
    let told = m.desk.source.answer(ask);
    m.desk.factory.clock.set(m.desk.factory.clock.get() + 9);
    m.desk.hud.tick(m.desk.factory.now());
    m.desk.hud.told(told);
    let screen = m.desk.screen();
    assert!(pane(&screen)[0].contains("as of 9 s ago"), "{screen}");
}

#[test]
fn a_list_that_is_refused_is_said_with_its_reason() {
    let (mut m, _) = board();
    let factory = m.desk.factory.clone();
    m.desk.press("S");
    factory.refuse("sessions", ErrorCode::Unavailable, "the store is away");

    let screen = m.desk.press("r");

    let says = flat(&pane(&screen)[1..]);
    assert!(
        says.contains("Which sessions there are is not known: "),
        "{screen}"
    );
    assert!(says.contains("the store is away"), "{screen}");
    // Not what was read before: nobody knows whether it still holds.
    assert!(!says.contains("asks a question"), "{screen}");
    // It is not asked again by itself.
    let before = asked(&factory);
    m.desk.pass(60);
    assert_eq!(asked(&factory), before);
    factory.refuse_nothing();
    let screen = m.desk.press("r");
    assert!(pane(&screen)[1].contains("asks a question"), "{screen}");
}

#[test]
fn when_the_daemon_is_away_no_session_is_shown() {
    let (mut m, board) = board();
    let factory = m.desk.factory.clone();
    m.desk.press("S");
    m.desk.key(KeyCode::Down);
    factory.fault.set(Some(Fault::Gone));
    let screen = m.desk.pass(5);
    assert!(screen.contains("The daemon cannot be reached"), "{screen}");
    assert!(!screen.contains("asks a question"), "{screen}");
    // It is back, and the sessions are not read yet: the old ones are not
    // shown in between.
    factory.fault.set(None);
    factory.clock.set(factory.clock.get() + 5);
    m.desk.hud.tick(factory.now());
    let ask = m.desk.hud.read().expect("a question");
    let told = m.desk.source.answer(ask);
    m.desk.hud.told(told);
    let screen = m.desk.screen();
    assert!(
        flat(&pane(&screen)).contains("Asking which sessions there are"),
        "{screen}"
    );
    // What is on the screen is asked for.
    let screen = m.desk.settle();
    assert!(pane(&screen)[0].contains("as of 0 s ago"), "{screen}");
    assert!(pane(&screen)[1].contains("asks a question"), "{screen}");
    // Where he was in the list, he is again.
    m.desk.enter();
    went(&factory, &[&board.wants]);
}

/// The daemon does one thing at a time. While it looks at the sessions
/// nothing else is heard of it: here that is no alarm, elsewhere it is said.
#[test]
fn a_look_that_takes_long_is_no_alarm() {
    let (mut m, _) = board();
    m.desk.press("S");
    m.desk.hud.key(KeyCode::Char('r'));
    // The Projects first, then the sessions.
    let ask = m.desk.hud.read().expect("a question");
    let told = m.desk.source.answer(ask);
    m.desk.hud.told(told);
    assert_eq!(m.desk.hud.read(), Some(Ask::Sessions));
    m.desk.factory.clock.set(m.desk.factory.clock.get() + 15);
    m.desk.hud.tick(m.desk.factory.now());
    let alarm = "not heard from the daemon for 15 s";

    let screen = m.desk.screen();

    assert!(!screen.contains(alarm), "{screen}");
    assert!(
        pane(&screen)[0].contains("as of 15 s ago, asking again…"),
        "{screen}"
    );
    m.desk.hud.key(KeyCode::Char('b'));
    let screen = m.desk.screen();
    assert!(screen.contains(alarm), "{screen}");
}

#[test]
fn o_in_the_sessions_view_is_about_the_project_of_the_line() {
    let (mut m, _) = board();
    let factory = m.desk.factory.clone();
    m.desk.press("S");
    let screen = m.desk.press("o");
    boxed(&screen, "Open a session in maykr");
    m.desk.key(KeyCode::Esc);
    m.desk.key(KeyCode::Down);

    let screen = m.desk.press("o");
    boxed(&screen, "Open a session in other");
    m.desk.press("y");

    let (_, id) = factory.projects.mux().started().pop().expect("it starts");
    assert_eq!(*id.seat(), parsed::<SeatAddress>("uac@other"));
}

/// The daemon may take its time, and a second Enter must not make the app
/// go twice. What comes of it is said when it comes.
#[test]
fn while_a_switch_is_on_its_way_the_foot_says_so_and_enter_sends_nothing() {
    let (mut m, board) = board();
    let factory = m.desk.factory.clone();
    factory.projects.mux().shows(&triton(), &["laptop"]);
    m.desk.press("S");
    m.desk.hud.key(KeyCode::Enter);
    let ask = m.desk.hud.write().expect("something to send");
    assert_eq!(ask, Ask::Switch(WhichSession::Summon(board.asks.clone())));
    let says = "sentinel bead-4 of maykr · asking an app to show it…";
    assert_eq!(foot(&m.desk.screen()), says);
    m.desk.hud.key(KeyCode::Enter);
    assert_eq!(m.desk.hud.write(), None);
    assert_eq!(foot(&m.desk.screen()), says);
    // Another one may be chosen meanwhile. What came of the first is not
    // said then: it is not where he wants to go.
    m.desk.hud.key(KeyCode::Down);
    m.desk.screen();
    m.desk.hud.key(KeyCode::Enter);
    let next = m.desk.hud.write().expect("something to send");
    assert_eq!(next, Ask::Switch(WhichSession::Summon(board.wants.clone())));
    let told = m.desk.source.answer(ask);
    m.desk.hud.told(told);
    let says = "sentinel bead-7 of other · asking an app to show it…";
    assert_eq!(foot(&m.desk.screen()), says);
    let told = m.desk.source.answer(next);
    m.desk.hud.told(told);
    let screen = m.desk.settle();
    let says = "sentinel bead-7 of other · asked laptop to show it";
    assert_eq!(foot(&screen), says);
    // And the first can be chosen again.
    m.desk.key(KeyCode::Home);
    m.desk.enter();
    went(&factory, &[&board.asks, &board.wants, &board.asks]);
}

#[test]
fn a_switch_without_an_answer_says_that_nobody_knows() {
    let (mut m, board) = board();
    let factory = m.desk.factory.clone();
    m.desk.press("S");
    factory.fault.set(Some(Fault::AnswerLost));
    let screen = m.desk.enter();
    let says = "sentinel bead-4 of maykr · whether an app was asked to show it is not known";
    assert_eq!(foot(&screen), says, "{screen}");
    assert!(screen.contains("The daemon cannot be reached"), "{screen}");
    factory.fault.set(None);
    m.desk.pass(5);
    m.desk.enter();
    went(&factory, &[&board.asks, &board.asks]);
}

#[test]
fn the_view_and_its_lines_can_be_clicked() {
    let (mut m, board) = board();
    let factory = m.desk.factory.clone();
    let click = |m: &mut Mission, text: &str| {
        let (x, y) = at(&m.desk.screen(), text);
        m.desk.hud.click(x, y);
        m.desk.settle()
    };
    let screen = click(&mut m, "S Sessions");
    pane(&screen);
    // One click selects, one on the selected line goes there.
    click(&mut m, "works");
    went(&factory, &[]);
    click(&mut m, "works");
    went(&factory, &[&board.works]);
    // What is no session is no line to click.
    click(&mut m, "Ended");
    click(&mut m, "Ended");
    went(&factory, &[&board.works]);
    click(&mut m, "enter go there");
    went(&factory, &[&board.works, &board.works]);
}

/// Names that are longer than there is room for are cut, and it is seen
/// that they were. The number of a bead stands at its end, and stays.
#[test]
fn long_names_in_the_list_are_cut_cleanly() {
    let long = "a-project-with-a-very-long-name-indeed";
    let id = format!("41:r4-assign:sentinel@{long}/{long}-1234");
    let mut asks = row(&id, "ganymede");
    asks.waits = true;
    asks.status = ToldView {
        what: "blocked_on_permission".to_owned(),
        source: "tool".to_owned(),
        age_ms: Some(61_000),
    };
    let rows = vec![asks, row("42:r3-post:uac@maykr", "triton")];

    let (mut m, screen) = told(all(rows), (80, 24));

    assert_eq!(
        pane(&screen)[1..3].join("\n"),
        "\
│ a-project-with-a-…  sentinel …eed-1234  ganymede  wants a permission   1 min │
│ maykr               uac                 triton    runs, says nothing         │",
        "{screen}"
    );
    // With room for them they are whole.
    m.desk.size = (160, 24);
    let screen = m.desk.screen();
    assert!(
        pane(&screen)[1].contains(&format!("sentinel {long}-1234")),
        "{screen}"
    );
    assert!(
        pane(&screen)[1].contains(&format!("{long}  sentinel")),
        "{screen}"
    );
    // On a narrow one the names go first, then what is said of it. No line
    // is broken.
    m.desk.size = (50, 24);
    let screen = m.desk.screen();
    assert_eq!(
        pane(&screen)[1..3].join("\n"),
        "\
│ a-proje…  sent…234  ganymede  wants a…   1 min │
│ maykr     uac       triton    runs, s…         │",
        "{screen}"
    );
}

/// No size of the terminal breaks the drawing of it.
#[test]
fn any_size_can_be_drawn() {
    let (mut m, _) = board();
    let every = |desk: &mut Desk| {
        for width in [1, 2, 7, 30, 69, 100, 300] {
            for height in [1, 2, 3, 5, 14, 90] {
                desk.size = (width, height);
                desk.screen();
            }
        }
    };
    m.desk.hud.key(KeyCode::Char('S'));
    every(&mut m.desk);
    m.desk.settle();
    every(&mut m.desk);
    m.desk.factory.projects.mux().make_unreachable(&triton());
    m.desk.press("r");
    every(&mut m.desk);
    m.desk.enter();
    every(&mut m.desk);
}

/// The one it stands on is gone, and nobody chose another: Enter goes to
/// none, for the one that stands first now is not the one he read.
#[test]
fn a_choice_that_is_gone_is_no_other_one() {
    let (mut m, board) = board();
    let factory = m.desk.factory.clone();
    m.desk.press("S");
    m.desk.key(KeyCode::Down);
    factory.projects.mux().vanish(&triton(), &board.wants);
    m.desk.press("r");

    let screen = m.desk.enter();

    went(&factory, &[]);
    let says = "The session that was chosen is not listed any more: choose one with ↑↓.";
    assert_eq!(foot(&screen), says, "{screen}");
    // The next key chooses the first, and does no more than that.
    m.desk.key(KeyCode::Down);
    went(&factory, &[]);
    m.desk.enter();
    went(&factory, &[&board.asks]);
    // Whoever has left meanwhile and comes back begins at the first, too.
    factory.projects.mux().vanish(&triton(), &board.asks);
    m.desk.press("rbS");
    m.desk.enter();
    went(&factory, &[&board.asks, &board.works]);
}

/// The id of a bead is any text without a blank: it may be of characters
/// that take two columns, or take them only together with the next.
#[test]
fn names_of_wide_characters_break_no_line() {
    for bead in ["作業の番号が長い".repeat(4), "❤\u{fe0f}".repeat(30)] {
        let id = format!("41:r4-assign:sentinel@maykr/{bead}");
        let rows = vec![row(&id, "ganymede"), row("42:r3-post:uac@maykr", "triton")];
        for width in 20..=90 {
            let (mut m, _) = told(all(rows.clone()), (width, 24));
            let buffer = m.desk.drawn();
            // Where the second name of each line ends, the third begins.
            let begins = |text: &str| {
                let rows = buffer.content.chunks(usize::from(width));
                rows.into_iter().find_map(|cells| {
                    (0..cells.len()).find(|&x| {
                        let rest: String = cells[x..].iter().map(|cell| cell.symbol()).collect();
                        rest.starts_with(text)
                    })
                })
            };
            if width >= 60 {
                assert_eq!(begins("ganymede"), begins("triton"), "{width}: {bead}");
            }
        }
    }
}

/// Hundreds of them: the choice is always on the screen, and Enter goes to
/// the one that is marked.
#[test]
fn of_hundreds_of_sessions_the_chosen_one_is_on_the_screen() {
    let rows: Vec<SessionRow> = (0..500)
        .map(|n| {
            row(
                &format!("{}:r4-assign:sentinel@maykr/b-{n:03}", n + 1),
                "triton",
            )
        })
        .collect();
    let (mut m, _) = told(all(rows), (80, 24));
    for (key, bead) in [
        (KeyCode::End, "b-499"),
        (KeyCode::Up, "b-498"),
        (KeyCode::Home, "b-000"),
        (KeyCode::Down, "b-001"),
    ] {
        m.desk.hud.key(key);
        let screen = m.desk.screen();
        assert!(screen.contains(&format!("sentinel {bead}")), "{screen}");
    }
}
