//! The Slayer has a session opened from the browser: `o` asks what can be
//! opened and shows what would be, `y` asks the daemon for it, once, and the
//! browser says what came of it.

use std::collections::BTreeMap;

use maykr_api::{ErrorCode, MayOpen, SeatOpenedView, ShownView, TerminalClaim, Verb, WhichSession};
use maykr_core::harness::Choice;
use maykr_core::{Mux, ProjectKey, SeatAddress};
use maykr_hud::{Ask, Daemon, Source, Told};
use ratatui::crossterm::event::KeyCode;
use ratatui::style::{Color, Modifier};

use super::{Desk, Factory, Fault, at, boxed, flat, mission, parsed, uac};

/// How often the daemon was asked to open a session.
fn asked(factory: &Factory) -> usize {
    let asked = factory.asked.borrow();
    asked.iter().filter(|verb| **verb == "seat_open").count()
}

/// The id of the session that runs for a seat, if one runs.
fn running(factory: &Factory, seat: &SeatAddress) -> Option<String> {
    let sessions = factory.projects.mux().list(&parsed("ganymede")).ok()?;
    let mut sessions = sessions.into_iter();
    let fills = |s: &maykr_core::Session| s.running && s.spec.seat == *seat;
    Some(sessions.find(fills)?.id.to_string())
}

/// What a session was started as, when the Slayer had it opened.
fn started_as(factory: &Factory, seat: &SeatAddress) -> Option<Choice> {
    let id = running(factory, seat)?;
    let mux = factory.projects.mux();
    mux.launched(&parsed("ganymede"), &parsed(&id))?.run.opened
}

fn choice(harness: &str, yolo: bool) -> Option<Choice> {
    let harness = harness.to_owned();
    Some(Choice {
        harness,
        yolo,
        interactive: true,
    })
}

/// From now on the Slayer may open this role of `maykr`. `harness` is the
/// one its role file names, `harnesses` those that may run it.
fn lets_open(factory: &Factory, role: &str, harness: &str, harnesses: &[&str], yolo: bool) {
    let may = MayOpen {
        interactive: true,
        harness: harness.to_owned(),
        harnesses: harnesses.iter().map(|&name| name.to_owned()).collect(),
        yolo,
        refused: BTreeMap::new(),
    };
    let project = parsed("maykr");
    (factory.projects).configure_openings(&project, |openings| {
        openings.insert(parsed(role), may);
    });
}

/// Two roles can be opened, each on two harnesses and with defaults of its
/// own.
fn several(factory: &Factory) {
    lets_open(factory, "uac", "alpha", &["alpha", "beta"], true);
    lets_open(factory, "pm", "beta", &["alpha", "beta"], false);
}

/// The apps connected to the mux of the coordinating role's Arena.
fn apps(factory: &Factory, apps: &[&str]) {
    factory.projects.mux().shows(&parsed("ganymede"), apps);
}

fn open(role: &str, harness: &str, yolo: bool) -> Ask {
    Ask::Open {
        interactive: true,
        project: parsed("maykr"),
        role: parsed(role),
        harness: harness.to_owned(),
        yolo,
    }
}

/// The line of a screen that begins with this name, in the box.
fn line<'a>(screen: &'a str, name: &str) -> &'a str {
    let mut lines = screen.lines();
    let found = lines.find(|line| line.contains(&format!("│ {name} ")));
    found.unwrap_or_else(|| panic!("no line {name:?}:\n{screen}"))
}

/// The foot of the screen: what came of the last key.
fn foot(screen: &str) -> &str {
    let lines: Vec<&str> = screen.lines().collect();
    lines[lines.len() - 2].trim()
}

#[test]
fn o_asks_what_can_be_opened_and_only_y_opens_one() {
    let mut m = mission();
    let factory = m.desk.factory.clone();

    let screen = m.desk.press("o");

    let (_, lines) = boxed(&screen, "Open a session in maykr");
    assert!(factory.asked.borrow().contains(&"openings"));
    let says = flat(&lines);
    for part in [
        "It gets the tab `uac` in the session `maykr` of the mux on ganymede.",
        "It stays until you leave it, also after a report, and mail for the seat goes to it.",
        "it asks you before what its role may not do",
        "Shall it be opened?",
        "y open and go there",
        "esc leave",
    ] {
        assert!(says.contains(part), "no {part:?}:\n{screen}");
    }
    // Nothing was asked for yet, and no other key asks.
    m.desk.enter();
    m.desk.press("oub Y");
    assert_eq!(asked(&factory), 0);
    // Esc leaves, and `y` is an ordinary key again.
    let left = m.desk.key(KeyCode::Esc);
    assert!(!left.contains("Open a session in"), "{left}");
    m.desk.press("y");
    assert_eq!(asked(&factory), 0);
    assert_eq!(running(&factory, &uac()), None);

    m.desk.press("o");
    m.desk.press("y");

    assert_eq!(asked(&factory), 1);
    assert!(running(&factory, &uac()).is_some());
    // Once: a second yes sends nothing.
    m.desk.press("yy");
    assert_eq!(asked(&factory), 1);
    assert_eq!(factory.projects.mux().started().len(), 1);
}

/// Two keys: whoever wants what is always wanted chooses nothing.
#[test]
fn o_and_y_open_the_coordinating_role_with_its_defaults() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    several(&factory);

    let screen = m.desk.press("o");
    assert!(line(&screen, "role").contains("‹ uac ›"), "{screen}");
    assert!(line(&screen, "harness").contains("‹ alpha ›"), "{screen}");
    assert!(line(&screen, "yolo").contains("‹ on ›"), "{screen}");
    m.desk.press("y");

    assert_eq!(started_as(&factory, &uac()), choice("alpha", true));
}

/// With the checks off the session can do whatever its account can. That is
/// said where it is chosen, and only there.
#[test]
fn yolo_is_said_in_plain_words_before_the_yes() {
    let mut m = mission();
    let off = m.desk.press("o");
    let warns = |screen: &str| {
        let (_, lines) = boxed(screen, "Open a session");
        let warning = "With yolo on it can do whatever the account it runs under can, also while \
                       nobody looks.";
        flat(&lines).contains(warning)
    };
    assert!(!warns(&off), "{off}");
    assert!(!off.contains("checks nothing"), "{off}");
    m.desk.key(KeyCode::Down);
    m.desk.key(KeyCode::Down);

    let on = m.desk.key(KeyCode::Right);

    assert!(line(&on, "yolo").contains("its harness checks nothing"));
    assert!(warns(&on), "{on}");
}

#[test]
fn another_role_brings_its_own_defaults() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    several(&factory);
    m.desk.press("o");
    // What is chosen for one role is not taken along to the next.
    m.desk.key(KeyCode::Down);
    let screen = m.desk.key(KeyCode::Right);
    assert!(line(&screen, "harness").contains("‹ beta ›"), "{screen}");
    m.desk.key(KeyCode::Up);

    let screen = m.desk.key(KeyCode::Right);
    assert!(line(&screen, "role").contains("‹ pm ›"), "{screen}");
    assert!(line(&screen, "harness").contains("‹ beta ›"), "{screen}");
    assert!(line(&screen, "yolo").contains("‹ off ›"), "{screen}");
    let (_, lines) = boxed(&screen, "Open a session");
    assert!(flat(&lines).contains("the tab `pm`"), "{screen}");

    // Back again, in either direction.
    for key in [KeyCode::Left, KeyCode::Right] {
        let screen = m.desk.key(key);
        assert!(line(&screen, "role").contains("‹ uac ›"), "{screen}");
        assert!(line(&screen, "harness").contains("‹ alpha ›"), "{screen}");
        assert!(line(&screen, "yolo").contains("‹ on ›"), "{screen}");
        let screen = m.desk.key(key);
        assert!(line(&screen, "role").contains("‹ pm ›"), "{screen}");
    }
}

/// Behind the last choice comes the first, and before the first the last.
#[test]
fn left_goes_back_where_right_goes_on() {
    let mut m = mission();
    let three = ["alpha", "beta", "gamma"];
    lets_open(&m.desk.factory, "uac", "alpha", &three, false);
    m.desk.press("o");
    m.desk.key(KeyCode::Down);
    let keys = [KeyCode::Right, KeyCode::Right, KeyCode::Right];
    let keys = keys.into_iter().chain([KeyCode::Left; 3]);
    let come = ["beta", "gamma", "alpha", "gamma", "beta", "alpha"];
    for (key, harness) in keys.zip(come) {
        let screen = m.desk.key(key);
        let says = format!("‹ {harness} ›");
        assert!(line(&screen, "harness").contains(&says), "{screen}");
    }
}

#[test]
fn harness_and_yolo_are_sent_as_chosen() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    several(&factory);
    m.desk.press("o");
    // The same as what the role file says is sent, too: it is what the
    // screen shows.
    m.desk.hud.key(KeyCode::Char('y'));
    assert_eq!(m.desk.hud.write(), Some(open("uac", "alpha", true)));

    let mut desk = m.desk.another();
    desk.press("o");
    desk.key(KeyCode::Down);
    desk.key(KeyCode::Right);
    desk.key(KeyCode::Down);
    let screen = desk.key(KeyCode::Right);
    assert!(line(&screen, "harness").contains("‹ beta ›"), "{screen}");
    assert!(line(&screen, "yolo").contains("‹ off ›"), "{screen}");
    // On the last line the way down ends.
    desk.key(KeyCode::Down);
    desk.key(KeyCode::Left);
    let screen = desk.key(KeyCode::Left);
    assert!(line(&screen, "yolo").contains("‹ off ›"), "{screen}");
    desk.press("y");

    assert_eq!(started_as(&factory, &uac()), choice("beta", false));
}

/// One role and one harness, as it is with the first install: it is said,
/// and no key pretends to change it.
#[test]
fn what_is_the_only_one_is_said_to_be_so() {
    let mut m = mission();
    let screen = m.desk.press("o");
    let role = line(&screen, "role");
    let harness = line(&screen, "harness");
    assert!(role.contains("the only one that is opened by hand here"));
    assert!(harness.contains("alpha") && harness.contains("the only one that may run it"));
    assert!(!role.contains('‹') && !harness.contains('‹'), "{screen}");
    // The choice of yolo stays when the role is "changed" to itself.
    m.desk.key(KeyCode::Down);
    m.desk.key(KeyCode::Right);
    m.desk.key(KeyCode::Down);
    m.desk.key(KeyCode::Right);
    m.desk.key(KeyCode::Up);
    m.desk.key(KeyCode::Up);
    let screen = m.desk.key(KeyCode::Right);
    assert!(line(&screen, "yolo").contains("‹ on ›"), "{screen}");
    assert!(line(&screen, "harness").contains("alpha"), "{screen}");
}

/// The role file names one that may not run here: one that may is proposed,
/// and the browser says why it is not the one he expects.
#[test]
fn a_harness_that_may_not_run_is_not_proposed() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    lets_open(&factory, "uac", "gamma", &["alpha", "beta"], false);
    let screen = m.desk.press("o");
    let harness = line(&screen, "harness");
    assert!(harness.contains("‹ alpha ›"), "{screen}");
    assert!(
        harness.contains("its role file names gamma, which may not run here"),
        "{screen}"
    );
    m.desk.key(KeyCode::Esc);

    // And when none may: the daemon says why.
    lets_open(&factory, "uac", "gamma", &[], false);
    let screen = m.desk.press("o");
    let harness = line(&screen, "harness");
    assert!(harness.contains("gamma"), "{screen}");
    assert!(harness.contains("none may run it here"), "{screen}");
    m.desk.key(KeyCode::Down);
    m.desk.key(KeyCode::Right);
    let screen = m.desk.press("y");
    let (_, lines) = boxed(&screen, "Open a session");
    let why = "Not opened: gamma may not run: this maykrd has no adapter for it. No other may run \
               the role uac either.";
    assert!(flat(&lines).contains(why), "{screen}");
}

#[test]
fn the_box_closes_when_it_is_shown_and_else_says_where_it_is() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    several(&factory);
    apps(&factory, &["laptop"]);
    m.desk.press("o");

    let screen = m.desk.press("y");

    assert!(!screen.contains("Open a session in"), "{screen}");
    let says = "uac of maykr is open (alpha, yolo on) · asked laptop to show it";
    assert_eq!(foot(&screen), says, "{screen}");

    // No app is there: the box stays, for the way to the session is in it.
    let mut m = mission();
    let factory = m.desk.factory.clone();
    several(&factory);
    m.desk.press("o");

    let screen = m.desk.press("y");

    let id = running(&factory, &uac()).expect("a session");
    let (_, lines) = boxed(&screen, "Open a session in maykr");
    let says = flat(&lines);
    for part in [
        "uac of maykr is open.",
        "not shown  no app is connected to the mux of ganymede",
        "where      the tab `uac` in the session `maykr` of the mux on ganymede",
        &format!("session    uac@maykr  ({id})"),
        "mode       started with yolo, on the harness alpha",
        "stays      until you quit it, or run `maykr seat leave uac@maykr`",
        "esc leave",
    ] {
        assert!(says.contains(part), "no {part:?}:\n{screen}");
    }
    // The token of the session is its own: it is nowhere on the screen.
    let token = factory.session(&uac()).expect("a token");
    assert!(!screen.contains(&token), "{screen}");
    // It stays while the browser reads on, and no key but Esc takes it away.
    let later = m.desk.pass(30);
    boxed(&later, "Open a session in maykr");
    let still = m.desk.press("bwiqoy");
    boxed(&still, "Open a session in maykr");
    assert!(!m.desk.hud.over());
    m.desk.enter();

    let left = m.desk.key(KeyCode::Esc);

    assert!(!left.contains("Open a session in"), "{left}");
    assert_eq!(asked(&factory), 1);
    // What came of it is still said, until the next key.
    let says = "uac of maykr is open (alpha, yolo on) · not shown: no app is connected to the mux \
                of ganymede";
    assert_eq!(foot(&left), says, "{left}");
    let next = m.desk.key(KeyCode::Down);
    assert!(!next.contains("not shown"), "{next}");
}

#[test]
fn the_answer_names_the_app_that_went_there() {
    for (labels, says) in [
        (&["laptop"][..], "asked laptop to show it"),
        (&["laptop", "tablet"], "asked laptop and tablet to show it"),
        (
            &["desk", "laptop", "tablet"],
            "asked desk, laptop and tablet to show it",
        ),
    ] {
        let mut m = mission();
        apps(&m.desk.factory, labels);
        let screen = m.desk.press("oy");
        assert!(foot(&screen).ends_with(says), "{screen}");
    }
}

/// Why it is not shown may be long, and it is all a person has to find the
/// tab: it is there to its last word, in the box and after it.
#[test]
fn why_it_is_not_shown_is_read_to_its_last_word() {
    let why = "a session of an earlier maykr is still open, close it: the terminal labelled \
               \"maykr 0123456789abcdef0123456789abcdef\" (block:17) in the session \"scratch pad \
               of last week\" (session:4); tablet did not answer in time";
    for width in [80, 120] {
        let mut m = mission();
        m.desk.size = (width, 24);
        m.desk.press("o");
        m.desk.hud.key(KeyCode::Char('y'));
        m.desk.hud.write().expect("something to send");
        let shown = ShownView::No {
            why: why.to_owned(),
        };
        m.desk.hud.told(opened(Some(("alpha", false)), true, shown));

        let screen = m.desk.settle();
        let (_, lines) = boxed(&screen, "Open a session");
        assert!(flat(&lines).contains(why), "{screen}");

        let screen = m.desk.key(KeyCode::Esc);
        let rows: Vec<&str> = screen.lines().map(str::trim).collect();
        assert!(rows.join(" ").contains(why), "{screen}");
        // The line of keys is still there, beneath it.
        assert!(rows.last().unwrap().contains("enter open"), "{screen}");
    }
}

/// What a daemon says of an opening of the UAC of `maykr`.
fn opened(started: Option<(&str, bool)>, stays: bool, shown: ShownView) -> Told {
    let started = started.and_then(|(harness, yolo)| choice(harness, yolo));
    Told::Opened {
        project: parsed("maykr"),
        role: parsed("uac"),
        opened: Ok(Box::new(SeatOpenedView {
            seat: uac(),
            summon: parsed("41:r2-comment:uac@maykr"),
            arena: parsed("ganymede"),
            started,
            stays,
            shown,
        })),
    }
}

#[test]
fn without_yolo_the_screen_says_that_the_session_asks() {
    let mut m = mission();
    m.desk.press("o");

    let screen = m.desk.press("y");

    let (_, lines) = boxed(&screen, "Open a session");
    let mode = "mode       started without yolo, on the harness alpha: it asks you before what \
                its role may not do";
    assert!(flat(&lines).contains(mode), "{screen}");
    let left = m.desk.key(KeyCode::Esc);
    assert!(foot(&left).starts_with("uac of maykr is open (alpha, yolo off) · "));
}

/// A session was open already: what was chosen here counted for nothing,
/// and nobody can say how that one runs.
#[test]
fn a_choice_that_did_not_count_is_not_shown_as_taken() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    several(&factory);
    m.desk.press("oy");
    m.desk.key(KeyCode::Esc);
    let id = running(&factory, &uac()).expect("a session");
    // He chooses otherwise this time.
    m.desk.press("o");
    m.desk.key(KeyCode::Down);
    m.desk.key(KeyCode::Right);

    let screen = m.desk.press("y");

    let (_, lines) = boxed(&screen, "Open a session");
    let says = flat(&lines);
    let already = "uac of maykr was open already: nothing was started, and what you chose here \
                   did not count.";
    assert!(says.contains(already), "{screen}");
    assert!(says.contains(&format!("uac@maykr  ({id})")), "{screen}");
    for part in ["mode ", "alpha", "beta"] {
        assert!(!says.contains(part), "{part:?} is there:\n{screen}");
    }
    assert_eq!(factory.projects.mux().started().len(), 1);
    // The same in the foot, and when an app went there.
    let left = m.desk.key(KeyCode::Esc);
    let says = "uac of maykr was open already · not shown: ";
    assert!(foot(&left).starts_with(says), "{left}");
    apps(&factory, &["laptop"]);
    let screen = m.desk.press("oy");
    let says = "uac of maykr was open already · asked laptop to show it";
    assert_eq!(foot(&screen), says, "{screen}");
}

/// One the daemon started by itself does not stay as an opened one does.
#[test]
fn a_session_of_the_daemons_own_is_said_to_end_with_its_report() {
    let mut m = mission();
    let answer = |m: &mut super::Mission, shown| {
        m.desk.press("o");
        m.desk.hud.key(KeyCode::Char('y'));
        m.desk.hud.write().expect("something to send");
        m.desk.hud.told(opened(None, false, shown));
        m.desk.settle()
    };
    let why = "no app is connected".to_owned();
    let screen = answer(&mut m, ShownView::No { why });
    let (_, lines) = boxed(&screen, "Open a session");
    let says = flat(&lines);
    let ends = "stays      until it reports: the daemon started it by itself";
    assert!(says.contains(ends), "{screen}");
    assert!(!says.contains("seat leave"), "{screen}");
    let screen = m.desk.key(KeyCode::Esc);
    let says = "uac of maykr was open already, and ends with its report · not shown";
    assert!(foot(&screen).starts_with(says), "{screen}");

    let apps = vec!["laptop".to_owned()];
    let screen = answer(&mut m, ShownView::Yes { apps });
    let says = "uac of maykr was open already, and ends with its report · asked laptop to show it";
    assert_eq!(foot(&screen), says, "{screen}");
}

/// The mux asks the app of that terminal, where it knows one, to show the
/// session. Outside of a terminal nothing is said of one.
#[test]
fn an_opening_and_a_switch_carry_the_terminal_the_hud_runs_in() {
    for terminal in [None, Some("terminal:1".to_owned())] {
        let m = mission();
        let factory = m.desk.factory.clone();
        let login = m.desk.login.borrow().clone();
        let mut source = Daemon::new(factory.clone(), move || Ok(login.clone()));
        source = source.asked_from(terminal.clone());

        source.answer(open("uac", "alpha", false));

        let id = running(&factory, &uac()).expect("a session");
        source.answer(Ask::Switch(WhichSession::Summon(parsed(&id))));
        let once = (parsed("ganymede"), parsed(&id), terminal);
        let switched = factory.projects.mux().switched();
        assert_eq!(switched, [once.clone(), once]);
    }
}

#[test]
fn an_opening_without_an_answer_may_be_asked_again() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    m.desk.press("o");
    factory.fault.set(Some(Fault::AnswerLost));

    let screen = m.desk.press("y");

    let (_, lines) = boxed(&screen, "Open a session");
    let unknown = "Whether it was opened is not known. Press `o` and open it again: one that is \
                   open is not opened twice.";
    assert!(flat(&lines).contains(unknown), "{screen}");
    assert!(flat(&lines).contains("nobody listens"), "{screen}");
    // It was done, and nobody told the browser.
    let id = running(&factory, &uac()).expect("a session");
    factory.fault.set(None);
    // A yes alone does not send it again.
    m.desk.press("y");
    assert_eq!(asked(&factory), 1);
    m.desk.pass(5);

    let review = m.desk.press("o");
    assert!(review.contains("y open"), "{review}");
    let screen = m.desk.press("y");

    // The one that is open is not opened twice, and the browser says where
    // it is.
    assert!(screen.contains("uac of maykr was open already"), "{screen}");
    assert!(screen.contains(&format!("uac@maykr  ({id})")), "{screen}");
    assert_eq!(asked(&factory), 2);
    assert_eq!(factory.projects.mux().started().len(), 1);
}

#[test]
fn while_an_opening_is_on_its_way_no_key_leaves_it_or_sends_it_again() {
    let mut m = mission();
    m.desk.press("o");
    // The yes, and the daemon takes its time.
    m.desk.hud.key(KeyCode::Char('y'));
    let ask = m.desk.hud.write().expect("something to send");
    assert_eq!(ask, open("uac", "alpha", false));
    let before = m.desk.screen();
    assert!(before.contains("On its way to the daemon"), "{before}");
    // What was chosen is still there, and does not look as if it could be
    // changed.
    assert!(line(&before, "yolo").contains("off"), "{before}");
    assert!(!before.contains('‹'), "{before}");

    for key in [
        KeyCode::Esc,
        KeyCode::Char('y'),
        KeyCode::Char('o'),
        KeyCode::Right,
        KeyCode::Down,
    ] {
        m.desk.hud.key(key);
    }

    assert_eq!(m.desk.hud.write(), None);
    assert_eq!(m.desk.screen(), before);
    // Whoever had left would not hear where the session is.
    let told = m.desk.source.answer(ask);
    m.desk.hud.told(told);
    let screen = m.desk.settle();
    assert!(screen.contains("uac of maykr is open."), "{screen}");
    assert_eq!(asked(&m.desk.factory), 1);
}

#[test]
fn a_seat_in_use_is_not_opened_and_the_screen_says_what_fills_it() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    let token = m.desk.login.borrow().clone().unwrap();
    // He took the seat by hand, in a terminal of his own.
    let (name, program) = ("terminal:1".to_owned(), 4711);
    (factory.projects.terminals()).open(&parsed("ganymede"), &name, program);
    let terminal = Some(TerminalClaim {
        name,
        under: vec![program],
    });
    let take = Verb::SeatTake { terminal };
    (factory.call_as(Some(&token), Some("maykr"), take)).expect("the seat is free");
    m.desk.press("o");

    let screen = m.desk.press("y");

    let (_, lines) = boxed(&screen, "Open a session");
    let says = flat(&lines);
    assert!(says.contains("Not opened: the seat is in use"), "{screen}");
    assert!(says.contains("terminal:1"), "{screen}");
    assert!(factory.projects.mux().started().is_empty());
    // Asked again from that screen, when the seat may be free.
    let review = m.desk.press("o");
    assert!(review.contains("y open"), "{review}");
}

/// How a daemon refuses every role but the coordinating one, though the
/// file of the role has the table. One that opens them all says it no more.
const NOT_YET: &str = "the role pm is not one the Slayer has a session opened for: in the \
                       project maykr that is uac alone";

#[test]
fn a_role_the_daemon_does_not_open_yet_is_refused_in_its_words() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    several(&factory);
    factory.refuse("seat_open", ErrorCode::NoSeat, NOT_YET);
    m.desk.press("o");
    m.desk.key(KeyCode::Right);

    let screen = m.desk.press("y");

    let (_, lines) = boxed(&screen, "Open a session in maykr");
    let why = format!("Not opened: {NOT_YET}");
    assert!(flat(&lines).contains(&why), "{screen}");
    assert!(line(&screen, "role").contains("pm"), "{screen}");
    assert!(factory.projects.mux().started().is_empty());
}

#[test]
fn a_harness_that_is_refused_leaves_the_choice_on_the_screen() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    several(&factory);
    m.desk.press("o");
    m.desk.key(KeyCode::Down);
    m.desk.key(KeyCode::Right);
    // It may no longer run, and the browser does not know yet.
    let project = parsed("maykr");
    let why = "beta may not run on ganymede: no program is named for it.";
    (factory.projects).configure_openings(&project, |openings| {
        for may in openings.values_mut() {
            may.harnesses = vec!["alpha".to_owned()];
            may.refused = BTreeMap::from([("beta".to_owned(), why.to_owned())]);
        }
    });

    let screen = m.desk.press("y");

    let (_, lines) = boxed(&screen, "Open a session in maykr");
    let says = flat(&lines);
    assert!(says.contains(&format!("Not opened: {why}")), "{screen}");
    assert!(says.contains("can be opened on alpha."), "{screen}");
    for (name, chosen) in [("role", "uac"), ("harness", "beta"), ("yolo", "on")] {
        let line = line(&screen, name);
        assert!(line.contains(chosen) && !line.contains('‹'), "{screen}");
    }
    assert_eq!(running(&factory, &uac()), None);
    assert!(!screen.contains("y open"), "{screen}");

    // Back at the choice, where it stood.
    let screen = m.desk.press("o");
    assert!(line(&screen, "harness").contains("‹ beta ›"), "{screen}");
    let screen = m.desk.key(KeyCode::Left);
    assert!(line(&screen, "harness").contains("‹ alpha ›"), "{screen}");
    m.desk.press("y");
    assert_eq!(started_as(&factory, &uac()), choice("alpha", true));
}

/// A no is said as a yes is, also when the box is left: until the next key,
/// and whatever the browser reads meanwhile.
#[test]
fn what_was_not_opened_is_still_said_when_the_box_is_left() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    several(&factory);
    factory.refuse("seat_open", ErrorCode::NoSeat, NOT_YET);
    m.desk.press("o");
    m.desk.key(KeyCode::Right);
    m.desk.press("y");
    let screen = m.desk.key(KeyCode::Esc);
    let rows: Vec<&str> = screen.lines().map(str::trim).collect();
    let says = format!("pm of maykr is not open: {NOT_YET}");
    assert!(rows.join(" ").contains(&says), "{screen}");

    // Nobody knows.
    factory.refuse_nothing();
    m.desk.press("o");
    factory.fault.set(Some(Fault::AnswerLost));
    m.desk.press("y");
    m.desk.key(KeyCode::Esc);
    for _ in 0..3 {
        let screen = m.desk.pass(5);
        let says = "Whether uac of maykr was opened is not known.";
        assert_eq!(foot(&screen), says, "{screen}");
        assert!(screen.contains("The daemon cannot be reached"), "{screen}");
    }
    factory.fault.set(None);
    m.desk.pass(5);
    let next = m.desk.key(KeyCode::Down);
    assert!(!next.contains("is not known"), "{next}");
}

/// What can be opened is not known, or it is nothing: the box says so.
#[test]
fn when_there_is_nothing_to_choose_the_browser_says_why() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    let project: ProjectKey = parsed("maykr");
    (factory.projects).configure_openings(&project, BTreeMap::clear);
    let screen = m.desk.press("o");
    let (_, lines) = boxed(&screen, "Open a session in maykr");
    let none = "No role of maykr is opened by hand. One whose role file has a table [open] is, \
                from the next start of the daemon.";
    assert!(flat(&lines).contains(none), "{screen}");
    assert!(!screen.contains("y open"), "{screen}");
    m.desk.press("y");
    m.desk.key(KeyCode::Esc);
    assert_eq!(asked(&factory), 0);

    // The daemon does not say what can be.
    factory.projects.make_unavailable(&project);
    let screen = m.desk.press("o");
    let (_, lines) = boxed(&screen, "Open a session in maykr");
    let says = flat(&lines);
    assert!(
        says.contains("What can be opened is not known: "),
        "{screen}"
    );
    assert!(says.contains("the test took it away"), "{screen}");
    factory.projects.make_available(&project);
    lets_open(&factory, "uac", "alpha", &["alpha"], false);
    let screen = m.desk.press("o");
    assert!(screen.contains("y open"), "{screen}");
}

/// A key that can do nothing says so.
#[test]
fn without_an_open_project_the_key_says_what_is_missing() {
    let m = mission();
    let token = m.desk.login.borrow().clone();
    m.desk
        .factory
        .add_project(token.as_deref().unwrap(), "other");
    let mut desk = Desk::over(m.desk.factory.clone(), token, None);
    desk.settle();
    let screen = desk.press("bo");
    assert!(!screen.contains("Open a session in"), "{screen}");
    let says = "No Project is open: choose one with `p`, then open a session of it.";
    assert_eq!(foot(&screen), says, "{screen}");
}

#[test]
fn in_the_projects_the_key_is_about_the_line_it_stands_on() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    let token = m.desk.login.borrow().clone().unwrap();
    factory.add_project(&token, "other");
    let screen = m.desk.press("p");
    assert!(screen.contains("other"), "{screen}");
    // The line stands on the open one.
    let review = m.desk.press("o");
    boxed(&review, "Open a session in maykr");
    m.desk.key(KeyCode::Esc);
    // It is moved to the other, which is not open.
    let other: ProjectKey = parsed("other");
    m.desk.key(KeyCode::End);

    let review = m.desk.press("o");
    boxed(&review, "Open a session in other");
    let screen = m.desk.press("y");

    assert!(screen.contains("uac of other is open."), "{screen}");
    assert!(running(&factory, &parsed("uac@other")).is_some());
    assert_eq!(running(&factory, &uac()), None);
    let state = factory.projects.ledger(&other).state();
    assert_eq!(state.seated.len(), 1);
}

#[test]
fn while_the_daemon_cannot_be_reached_nothing_is_sent() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    m.desk.press("o");
    factory.fault.set(Some(Fault::Gone));
    m.desk.pass(5);

    let screen = m.desk.press("y");

    let (_, lines) = boxed(&screen, "Open a session");
    let says = flat(&lines);
    assert!(says.contains("The daemon cannot be reached."), "{screen}");
    assert!(!screen.contains("y open"), "{screen}");
    assert_eq!(running(&factory, &uac()), None);
    // What he chose is still there, and a yes sends it when the daemon is
    // back.
    assert!(line(&screen, "yolo").contains("‹ off ›"), "{screen}");
    factory.fault.set(None);
    let screen = m.desk.pass(5);
    assert!(screen.contains("y open"), "{screen}");
    let screen = m.desk.press("y");
    assert!(screen.contains("uac of maykr is open."), "{screen}");
    assert_eq!(asked(&factory), 1);
    // With no daemon the key of the view does nothing at all: the screen
    // says why.
    m.desk.key(KeyCode::Esc);
    factory.fault.set(Some(Fault::Gone));
    m.desk.pass(5);
    let screen = m.desk.press("o");
    assert!(!screen.contains("Open a session in"), "{screen}");
}

/// The daemon goes while it is asked what can be opened: the box does not
/// wait for ever.
#[test]
fn a_question_that_is_lost_is_asked_again_with_the_same_key() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    factory.fault.set(Some(Fault::Gone));
    let screen = m.desk.press("o");
    let (_, lines) = boxed(&screen, "Open a session in maykr");
    let says = flat(&lines);
    assert!(says.contains("What can be opened is not known"), "{screen}");
    assert!(says.contains("nobody listens"), "{screen}");
    // While the daemon is away the key would do nothing, and is not named.
    assert!(!screen.contains("o ask again"), "{screen}");
    m.desk.hud.key(KeyCode::Char('o'));
    assert_eq!(m.desk.hud.write(), None);
    factory.fault.set(None);
    let screen = m.desk.pass(5);
    assert!(screen.contains("o ask again"), "{screen}");
    let screen = m.desk.press("o");
    assert!(screen.contains("y open"), "{screen}");
}

/// Left before it was asked: nobody waits for an answer.
#[test]
fn esc_takes_back_what_was_not_sent_yet() {
    let mut m = mission();
    m.desk.hud.key(KeyCode::Char('o'));
    m.desk.hud.key(KeyCode::Esc);
    assert_eq!(m.desk.hud.write(), None);
}

/// With the checks off the session can do whatever its account can: what
/// that means is on the screen to its end before a yes opens one.
#[test]
fn what_an_opening_means_is_read_to_its_end_before_a_yes_opens_one() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    several(&factory);
    m.desk.size = (60, 9);

    let screen = m.desk.press("o");

    assert!(screen.contains("read to the end"), "{screen}");
    assert!(!screen.contains("y open"), "{screen}");
    m.desk.press("y");
    assert_eq!(asked(&factory), 0);
    for _ in 0..30 {
        m.desk.key(KeyCode::Down);
    }
    let screen = m.desk.screen();
    assert!(screen.contains("y open"), "{screen}");
    // Another choice is another text: it is read anew.
    let screen = m.desk.key(KeyCode::Right);
    assert!(line(&screen, "interactive").contains("‹ off ›"), "{screen}");
    m.desk.key(KeyCode::Right);
    m.desk.press("y");
    assert_eq!(asked(&factory), 0);
    // And the way up is the way back: the text first, then the lines.
    for _ in 0..30 {
        m.desk.key(KeyCode::Down);
    }
    m.desk.key(KeyCode::Up);
    let screen = m.desk.key(KeyCode::Right);
    assert!(line(&screen, "interactive").contains("‹ off ›"), "{screen}");
    m.desk.key(KeyCode::Right);
    for _ in 0..30 {
        m.desk.key(KeyCode::Down);
    }
    for _ in 0..30 {
        m.desk.key(KeyCode::Up);
    }
    let screen = m.desk.key(KeyCode::Right);
    assert!(line(&screen, "role").contains("‹ pm ›"), "{screen}");
    m.desk.key(KeyCode::Left);
    for _ in 0..30 {
        m.desk.key(KeyCode::Down);
    }

    m.desk.press("y");

    assert_eq!(asked(&factory), 1);
    assert_eq!(started_as(&factory, &uac()), choice("alpha", true));
}

/// What the daemon says of an opening is taken by the box that waits for
/// it, and by no other.
#[test]
fn an_answer_nobody_waits_for_changes_no_screen() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    let token = m.desk.login.borrow().clone().unwrap();
    factory.add_project(&token, "other");
    m.desk.pass(1);
    // What can be opened in another Project.
    m.desk.hud.key(KeyCode::Char('o'));
    let own = m.desk.hud.write().expect("a question");
    assert_eq!(own, Ask::Openings(parsed("maykr")));
    let other = m.desk.source.answer(Ask::Openings(parsed("other")));
    m.desk.hud.told(other);
    let screen = m.desk.screen();
    assert!(screen.contains("Asking what can be opened"), "{screen}");
    let told = m.desk.source.answer(own.clone());
    m.desk.hud.told(told);
    // The Slayer reads what an opening means, and has not said yes.
    let review = m.desk.screen();
    assert!(review.contains("Shall it be opened?"), "{review}");
    let unasked = m.desk.source.answer(open("uac", "alpha", false));
    m.desk.hud.told(unasked);
    assert_eq!(m.desk.screen(), review);
    // Nor does a second answer to the question take a choice back.
    m.desk.hud.key(KeyCode::Down);
    m.desk.hud.key(KeyCode::Down);
    m.desk.hud.key(KeyCode::Right);
    let chosen = m.desk.screen();
    assert!(line(&chosen, "yolo").contains("‹ on ›"), "{chosen}");
    let again = m.desk.source.answer(own);
    m.desk.hud.told(again);
    assert_eq!(m.desk.screen(), chosen);

    // He says yes, and what comes first is about another Project.
    m.desk.hud.key(KeyCode::Char('y'));
    let ask = m.desk.hud.write().expect("something to send");
    let other = m.desk.source.answer(Ask::Open {
        interactive: true,
        project: parsed("other"),
        role: parsed("uac"),
        harness: "alpha".to_owned(),
        yolo: false,
    });
    m.desk.hud.told(other);
    let screen = m.desk.screen();
    assert!(screen.contains("On its way to the daemon"), "{screen}");
    // Or about another role of this one.
    let other = m.desk.source.answer(open("pm", "alpha", false));
    m.desk.hud.told(other);
    let screen = m.desk.screen();
    assert!(screen.contains("On its way to the daemon"), "{screen}");
    // The answer to his own is the one he is shown.
    let told = m.desk.source.answer(ask);
    m.desk.hud.told(told);
    let screen = m.desk.settle();
    assert!(screen.contains("uac@maykr  ("), "{screen}");
}

/// No size of the terminal breaks the drawing of it, at no step.
#[test]
fn any_size_can_be_drawn() {
    let mut m = mission();
    let every = |desk: &mut Desk| {
        for width in [1, 2, 7, 30, 69, 70, 99, 100, 300] {
            for height in [1, 2, 3, 5, 14, 19, 20, 90] {
                desk.size = (width, height);
                desk.screen();
            }
        }
        desk.size = (120, 40);
        desk.screen();
    };
    m.desk.hud.key(KeyCode::Char('o'));
    every(&mut m.desk);
    m.desk.settle();
    every(&mut m.desk);
    m.desk.factory.fault.set(Some(Fault::AnswerLost));
    m.desk.press("y");
    every(&mut m.desk);
    m.desk.factory.fault.set(None);
    m.desk.pass(5);
    m.desk.press("oy");
    every(&mut m.desk);
}

#[test]
fn the_key_is_named_where_it_fits_and_can_be_clicked() {
    let mut m = mission();
    for view in ["b", "w", "i", "v", "S"] {
        let screen = m.desk.press(view);
        assert!(screen.contains("o open a session"), "{view}:\n{screen}");
    }
    let screen = m.desk.press("p");

    let (x, y) = at(&screen, "o open a session");
    m.desk.hud.click(x, y);

    let screen = m.desk.settle();
    boxed(&screen, "Open a session in maykr");
    // A click opens nothing: the yes is a key of its own.
    assert_eq!(asked(&m.desk.factory), 0);
}

/// It is seen which line the arrows act upon: all of it is marked, and no
/// other.
#[test]
fn the_line_the_arrows_act_upon_is_marked() {
    let mut m = mission();
    let screen = m.desk.press("o");
    let ((x, _), _) = boxed(&screen, "Open a session");
    for marked in 0..3 {
        for (n, name) in ["role ", "harness ", "yolo "].into_iter().enumerate() {
            let (left, y) = at(&screen, name);
            assert_eq!(left, x + 2);
            let buffer = m.desk.drawn();
            let row: Vec<_> = (left..x + 98).map(|x| buffer[(x, y)].clone()).collect();
            let lit = |bg| row.iter().filter(|cell| cell.bg != bg).count();
            let bold = row
                .iter()
                .all(|cell| cell.modifier.contains(Modifier::BOLD));
            let all = if n == marked { row.len() } else { 0 };
            assert_eq!((lit(Color::Reset), bold), (all, n == marked), "{name}");
        }
        m.desk.key(KeyCode::Down);
    }
}

/// A click goes to a line, one more changes it. So do the keys that are
/// named.
#[test]
fn the_lines_of_the_choice_can_be_clicked() {
    let mut m = mission();
    several(&m.desk.factory);
    let screen = m.desk.press("o");
    let (x, y) = at(&screen, "‹ alpha ›");
    let click = |m: &mut super::Mission, x, y| {
        m.desk.hud.click(x, y);
        m.desk.settle()
    };
    let screen = click(&mut m, x, y);
    assert!(line(&screen, "harness").contains("‹ alpha ›"), "{screen}");
    let screen = click(&mut m, x, y);
    assert!(line(&screen, "harness").contains("‹ beta ›"), "{screen}");
    let (x, y) = at(&screen, "↑↓ line");
    click(&mut m, x, y);
    let (x, y) = at(&screen, "←→ change");
    let screen = click(&mut m, x, y);
    assert!(line(&screen, "yolo").contains("‹ off ›"), "{screen}");
    let (x, y) = at(&screen, "y open and go there");
    click(&mut m, x, y);
    assert_eq!(started_as(&m.desk.factory, &uac()), choice("beta", false));

    // In a text that was moved it goes to the line that is there now.
    let mut m = mission();
    several(&m.desk.factory);
    m.desk.size = (60, 9);
    m.desk.press("o");
    for _ in 0..4 {
        m.desk.key(KeyCode::Down);
    }
    let screen = m.desk.screen();
    assert!(!screen.contains("role "), "it was moved:\n{screen}");
    let (x, y) = at(&screen, "harness ");
    click(&mut m, x, y);
    let screen = click(&mut m, x, y);
    assert!(line(&screen, "role").contains("‹ uac ›"), "{screen}");
    assert!(line(&screen, "harness").contains("‹ beta ›"), "{screen}");
}

/// The box as it is drawn, on a narrow terminal and on a wide one.
#[test]
fn the_box_as_it_is_drawn() {
    let mut m = mission();
    m.desk.size = (80, 24);
    let screen = m.desk.press("o");
    let (_, lines) = boxed(&screen, "Open a session");
    assert_eq!(
        lines.join("\n"),
        "\
┌ Open a session in maykr ─────────────────────────────────────────────────┐
│ role          uac      the only one that is opened by hand here          │
│ harness       alpha    the only one that may run it                      │
│ yolo        ‹ off ›    it asks you before what its role may not do       │
│ interactive ‹ on ›     it asks you at its window                         │
│                                                                          │
│ It gets the tab `uac` in the session `maykr` of the mux on ganymede. It  │
│ stays until you leave it, also after a report, and mail for the seat     │
│ goes to it.                                                              │
│                                                                          │
│ Shall it be opened?                                                      │
│ y open and go there  esc leave  ↑↓ line  ←→ change                       │
└──────────────────────────────────────────────────────────────────────────┘",
        "{screen}"
    );

    let mut m = mission();
    several(&m.desk.factory);
    let screen = m.desk.press("o");
    let (_, lines) = boxed(&screen, "Open a session");
    assert_eq!(
        lines.join("\n"),
        "\
┌ Open a session in maykr ─────────────────────────────────────────────────────────────────────────┐
│ role        ‹ uac ›                                                                              │
│ harness     ‹ alpha ›                                                                            │
│ yolo        ‹ on ›     its harness checks nothing                                                │
│ interactive ‹ on ›     it asks you at its window                                                 │
│                                                                                                  │
│ It gets the tab `uac` in the session `maykr` of the mux on ganymede. It stays until you leave    │
│ it, also after a report, and mail for the seat goes to it.                                       │
│                                                                                                  │
│ With yolo on it can do whatever the account it runs under can, also while nobody looks.          │
│                                                                                                  │
│ Shall it be opened?                                                                              │
│ y open and go there  esc leave  ↑↓ line  ←→ change                                               │
└──────────────────────────────────────────────────────────────────────────────────────────────────┘",
        "{screen}"
    );
}

/// One that works alone: it is said before the yes, sent as chosen, and what
/// came of it says so.
#[test]
fn whether_it_talks_with_the_slayer_is_chosen_too() {
    let mut m = mission();
    let screen = m.desk.press("o");
    assert!(line(&screen, "interactive").contains("‹ on ›"), "{screen}");
    for _ in 0..3 {
        m.desk.key(KeyCode::Down);
    }

    let screen = m.desk.key(KeyCode::Right);

    assert!(line(&screen, "interactive").contains("‹ off ›"), "{screen}");
    assert!(
        screen.contains("it works alone, and asks on beads"),
        "{screen}"
    );
    assert!(
        screen.contains("what its role may not do is refused"),
        "{screen}"
    );
    let screen = m.desk.press("y");
    let started = started_as(&m.desk.factory, &uac()).expect("it was opened");
    assert!(!started.interactive);
    assert!(screen.contains("works alone"), "{screen}");
}

/// A role file that does not say that it is talked with: that it works alone
/// is proposed, and can be changed. Opened so, the foot says it, and why
/// nobody was shown it.
#[test]
fn a_role_that_works_alone_is_proposed_so() {
    let mut m = mission();
    let may = MayOpen {
        interactive: false,
        harness: "alpha".to_owned(),
        harnesses: vec!["alpha".to_owned()],
        yolo: true,
        refused: BTreeMap::new(),
    };
    let projects = m.desk.factory.projects.clone();
    projects.configure_openings(&parsed("maykr"), |openings| {
        openings.insert(parsed("uac"), may);
    });
    let screen = m.desk.press("o");
    assert!(line(&screen, "interactive").contains("‹ off ›"), "{screen}");
    let alone = "it works alone, and asks on beads";
    assert!(screen.contains(alone), "{screen}");
    for _ in 0..3 {
        m.desk.key(KeyCode::Down);
    }
    let screen = m.desk.key(KeyCode::Right);
    assert!(line(&screen, "interactive").contains("‹ on ›"), "{screen}");
    assert!(screen.contains("it asks you at its window"), "{screen}");
    m.desk.key(KeyCode::Left);
    m.desk.press("y");
    let screen = m.desk.key(KeyCode::Esc);
    let says =
        "uac of maykr is open (alpha, yolo on, works alone) · not shown: no app is connected";
    assert!(foot(&screen).starts_with(says), "{screen}");
}

/// Names that are longer than their place are cut, and it is seen that they
/// were. The lines stay lines.
#[test]
fn long_names_in_the_box_are_cut_cleanly() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    let harness = "a-harness-with-a-name-that-goes-on-and-on-and-on";
    lets_open(&factory, "uac", harness, &[harness, "beta"], false);
    m.desk.size = (80, 24);

    let screen = m.desk.press("o");

    let (_, lines) = boxed(&screen, "Open a session");
    assert!(lines.iter().all(|line| line.chars().count() == 76));
    assert!(lines[1].starts_with("│ role          uac "), "{screen}");
    assert!(
        lines[2].starts_with("│ harness     ‹ a-harness-"),
        "{screen}"
    );
    assert!(lines[2].contains("… ›"), "{screen}");
    assert!(lines[3].starts_with("│ yolo        ‹ off ›"), "{screen}");
    assert!(lines[1].ends_with("… │"), "the note is cut:\n{screen}");
}

/// Two harnesses whose names differ at their end look the same on their
/// line. The text beneath says which one a yes would take, whole.
#[test]
fn a_harness_whose_name_is_cut_is_named_whole_before_the_yes() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    let (first, second) = (
        "a-harness-of-a-long-name-one",
        "a-harness-of-a-long-name-two",
    );
    lets_open(&factory, "uac", first, &[first, second], false);
    m.desk.press("o");
    m.desk.key(KeyCode::Down);

    let screen = m.desk.key(KeyCode::Right);

    let (_, lines) = boxed(&screen, "Open a session");
    assert!(
        flat(&lines).contains(&format!("It runs on the harness {second}.")),
        "{screen}"
    );
    // Where it stands on its line whole it is not said twice.
    lets_open(&factory, "uac", "alpha", &["alpha", second], false);
    m.desk.key(KeyCode::Esc);
    let screen = m.desk.press("o");
    assert!(!screen.contains("It runs on the harness"), "{screen}");
    // On a small terminal it is cut earlier.
    let short = "a-harness-of-ours";
    lets_open(&factory, "uac", short, &[short, "alpha"], false);
    m.desk.key(KeyCode::Esc);
    m.desk.size = (30, 40);
    let screen = m.desk.press("o");
    let (_, lines) = boxed(&screen, "Open a session");
    assert!(flat(&lines).contains(short), "{screen}");
}

/// The end was on the screen, and then the terminal got smaller: what a yes
/// would do is not all there any more, and so it does not count.
#[test]
fn a_box_that_no_longer_shows_its_end_takes_no_yes() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    several(&factory);
    let screen = m.desk.press("o");
    assert!(screen.contains("Shall it be opened?"), "{screen}");

    m.desk.size = (60, 9);
    let screen = m.desk.screen();

    assert!(screen.contains("read to the end"), "{screen}");
    m.desk.press("y");
    assert_eq!(asked(&factory), 0);
    m.desk.size = (120, 40);
    m.desk.screen();
    // No key but the one that says yes opens one.
    let others = ('!'..='~').filter(|key| *key != 'y').map(KeyCode::Char);
    let named = [
        KeyCode::Enter,
        KeyCode::Tab,
        KeyCode::BackTab,
        KeyCode::Backspace,
    ];
    let named = named
        .into_iter()
        .chain([KeyCode::Delete, KeyCode::Insert, KeyCode::F(1)]);
    for key in others.chain(named).chain([KeyCode::Char(' ')]) {
        m.desk.key(key);
        assert_eq!(asked(&factory), 0, "{key:?}");
    }
    // Pasted it is a text, and none is asked for.
    m.desk.hud.paste("y");
    m.desk.settle();
    assert_eq!(asked(&factory), 0);
    m.desk.press("yy");
    assert_eq!(asked(&factory), 1);
}
