//! The Slayer has a session of the UAC opened from the browser: `u` says
//! what that means, `y` asks the daemon for it, once, and what the daemon
//! said stays on the screen until Esc.

use maykr_api::Verb;
use maykr_core::{Mux, ProjectKey, SeatAddress};
use maykr_hud::{Ask, Daemon, Source};
use ratatui::crossterm::event::KeyCode;

use super::{Factory, Fault, mission, parsed, uac};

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

#[test]
fn u_says_what_it_does_and_only_y_opens_one() {
    let mut m = mission();
    let factory = m.desk.factory.clone();

    let screen = m.desk.press("u");

    assert!(
        screen.contains("Open a session of the UAC in maykr"),
        "{screen}"
    );
    for part in [
        "The daemon opens a terminal in the mux of the UAC's Arena",
        "It stays until you leave it.",
        "The mail and the reports for the seat go to it too",
        "With yolo = true under [open] in the role file of the UAC",
        "its harness checks nothing",
        "also while nobody looks",
        "Without that line it asks you first",
        "y open",
        "esc leave",
    ] {
        assert!(screen.contains(part), "no {part:?}:\n{screen}");
    }
    // Nothing was asked of the daemon, and no other key asks.
    m.desk.enter();
    m.desk.press("uo Y");
    assert_eq!(asked(&factory), 0);
    // Esc leaves, and `y` is an ordinary key again.
    let left = m.desk.key(KeyCode::Esc);
    assert!(left.contains("Ship the skeleton"), "{left}");
    m.desk.press("y");
    assert_eq!(asked(&factory), 0);
    assert_eq!(running(&factory, &uac()), None);

    m.desk.press("u");
    m.desk.press("y");

    assert_eq!(asked(&factory), 1);
    assert!(running(&factory, &uac()).is_some());
    // Once: a second yes sends nothing.
    m.desk.press("yy");
    assert_eq!(asked(&factory), 1);
    assert_eq!(factory.projects.mux().started().len(), 1);
}

#[test]
fn the_name_to_switch_to_stays_on_the_screen_until_esc() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    // The file of the role says yolo for a session the Slayer opens.
    factory.projects.open_in_yolo(&parsed("maykr"));
    m.desk.press("u");

    let screen = m.desk.press("y");

    let id = running(&factory, &uac()).expect("a session");
    for part in [
        "The UAC of maykr is open.",
        &format!("switch to  uac@maykr  ({id})"),
        "arena      ganymede, in its mux",
        "mode       started with yolo",
        "\"bypass permissions on\"",
        "`maykr seat leave uac@maykr`",
        "esc leave",
    ] {
        assert!(screen.contains(part), "no {part:?}:\n{screen}");
    }
    // The role file was read as it should: nothing is said of the next
    // start of the daemon.
    assert!(!screen.contains("next start of the daemon"), "{screen}");
    // The token of the session is its own: it is nowhere on the screen.
    let token = factory.session(&uac()).expect("a token");
    assert!(!screen.contains(&token), "{screen}");
    // It stays while the browser reads on, and no key but Esc takes it away.
    let later = m.desk.pass(30);
    assert!(later.contains("switch to  uac@maykr"), "{later}");
    let still = m.desk.press("bwiq");
    assert!(still.contains("switch to  uac@maykr"), "{still}");
    assert!(!m.desk.hud.over());
    let still = m.desk.enter();
    assert!(still.contains("switch to  uac@maykr"), "{still}");

    let left = m.desk.key(KeyCode::Esc);

    assert!(!left.contains("switch to"), "{left}");
    assert!(left.contains("Ship the skeleton"), "{left}");
    assert_eq!(asked(&factory), 1);
}

#[test]
fn without_yolo_in_the_role_file_the_screen_says_that_the_session_asks() {
    let mut m = mission();
    m.desk.press("u");

    let screen = m.desk.press("y");

    assert!(screen.contains("The UAC of maykr is open."), "{screen}");
    let mode = "mode       started asking: it asks you before what its role may not do";
    assert!(screen.contains(mode), "{screen}");
    assert!(!screen.contains("yolo"), "{screen}");
    // The line that switches the checks off was named before the yes. The
    // daemon reads a role file when it starts, and the screen says so.
    let counts = "A line added to the role file counts from the next start of the daemon.";
    assert!(screen.contains(counts), "{screen}");
}

/// The mux asks the app of that terminal, where it knows one, to show the
/// session. Outside of a terminal nothing is said of one.
#[test]
fn the_terminal_the_slayer_asked_from_reaches_the_mux() {
    for terminal in [None, Some("terminal:1".to_owned())] {
        let m = mission();
        let factory = m.desk.factory.clone();
        let login = m.desk.login.borrow().clone();
        let mut source = Daemon::new(factory.clone(), move || Ok(login.clone()));
        source = source.asked_from(terminal.clone());

        source.answer(Ask::Open(parsed("maykr")));

        let id = running(&factory, &uac()).expect("a session");
        let switched = factory.projects.mux().switched();
        assert_eq!(switched, [(parsed("ganymede"), parsed(&id), terminal)]);
    }
}

#[test]
fn an_opening_without_an_answer_may_be_asked_again() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    m.desk.press("u");
    factory.fault.set(Some(Fault::AnswerLost));

    let screen = m.desk.press("y");

    assert!(
        screen.contains("Whether it was opened is not known"),
        "{screen}"
    );
    assert!(screen.contains("press `u` again"), "{screen}");
    // It was done, and nobody told the browser.
    let id = running(&factory, &uac()).expect("a session");
    factory.fault.set(None);
    // A yes alone does not send it again.
    m.desk.press("y");
    assert_eq!(asked(&factory), 1);
    m.desk.pass(5);

    let review = m.desk.press("u");
    assert!(review.contains("y open"), "{review}");
    let screen = m.desk.press("y");

    // The one that is open is not opened twice, and the browser says where
    // it is. How that one runs is not said.
    assert!(
        screen.contains("The UAC of maykr was open already: nothing was started."),
        "{screen}"
    );
    assert!(
        screen.contains(&format!("switch to  uac@maykr  ({id})")),
        "{screen}"
    );
    assert!(!screen.contains("mode "), "{screen}");
    assert_eq!(asked(&factory), 2);
    assert_eq!(factory.projects.mux().started().len(), 1);
}

#[test]
fn while_an_opening_is_on_its_way_no_key_leaves_it_or_sends_it_again() {
    let mut m = mission();
    m.desk.press("u");
    // The yes, and the daemon takes its time.
    m.desk.hud.key(KeyCode::Char('y'));
    let ask = m.desk.hud.write().expect("something to send");
    assert_eq!(ask, Ask::Open(parsed("maykr")));
    let screen = m.desk.screen();
    assert!(screen.contains("On its way to the daemon"), "{screen}");

    for key in [KeyCode::Esc, KeyCode::Char('y'), KeyCode::Char('u')] {
        m.desk.hud.key(key);
    }

    assert_eq!(m.desk.hud.write(), None);
    // Whoever had left would not hear where the session is.
    let told = m.desk.source.answer(ask);
    m.desk.hud.told(told);
    let screen = m.desk.settle();
    assert!(screen.contains("The UAC of maykr is open."), "{screen}");
    assert_eq!(asked(&m.desk.factory), 1);
}

#[test]
fn a_seat_in_use_is_not_opened_and_the_screen_says_what_fills_it() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    let token = m.desk.login.borrow().clone().unwrap();
    // Mail for the seat: the daemon starts a session of its own for it.
    let post = Verb::Post {
        to: uac(),
        about: None,
        text: "Look at this.".to_owned(),
    };
    factory.call_as(Some(&token), None, post).unwrap();
    factory.beat();
    let own = running(&factory, &uac()).expect("a session of the daemon");
    m.desk.pass(2);
    m.desk.press("u");

    let screen = m.desk.press("y");

    assert!(
        screen.contains("Not opened: the seat is in use"),
        "{screen}"
    );
    assert!(screen.contains(&own), "{screen}");
    assert_eq!(factory.projects.mux().started().len(), 1);
    // Asked again from that screen, when the seat may be free.
    let review = m.desk.press("u");
    assert!(review.contains("y open"), "{review}");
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
    let review = m.desk.press("u");
    assert!(
        review.contains("Open a session of the UAC in maykr"),
        "{review}"
    );
    m.desk.key(KeyCode::Esc);
    // It is moved to the other, which is not open.
    let other: ProjectKey = parsed("other");
    m.desk.key(KeyCode::End);

    let review = m.desk.press("u");
    assert!(
        review.contains("Open a session of the UAC in other"),
        "{review}"
    );
    let screen = m.desk.press("y");

    assert!(screen.contains("The UAC of other is open."), "{screen}");
    assert!(screen.contains("switch to  uac@other"), "{screen}");
    assert!(running(&factory, &parsed("uac@other")).is_some());
    assert_eq!(running(&factory, &uac()), None);
    let state = factory.projects.ledger(&other).state();
    assert_eq!(state.seated.len(), 1);
}

#[test]
fn while_the_daemon_cannot_be_reached_nothing_is_sent() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    m.desk.press("u");
    factory.fault.set(Some(Fault::Gone));
    m.desk.pass(5);

    let screen = m.desk.press("y");

    assert!(screen.contains("The daemon cannot be reached"), "{screen}");
    assert!(!screen.contains("y open"), "{screen}");
    assert_eq!(running(&factory, &uac()), None);
    // What it means is still there, and a yes sends it when the daemon is
    // back.
    assert!(screen.contains("It stays until you leave it."), "{screen}");
    factory.fault.set(None);
    let screen = m.desk.pass(5);
    assert!(screen.contains("y open"), "{screen}");
    let screen = m.desk.press("y");
    assert!(screen.contains("The UAC of maykr is open."), "{screen}");
    assert_eq!(asked(&factory), 1);
    // With no daemon the key of the view does nothing at all.
    m.desk.key(KeyCode::Esc);
    factory.fault.set(Some(Fault::Gone));
    m.desk.pass(5);
    let screen = m.desk.press("u");
    assert!(!screen.contains("Open a session of the UAC"), "{screen}");
}

/// With the checks off the session can do whatever its account can: what
/// that means is on the screen to its end before a yes opens one.
#[test]
fn what_an_opening_means_is_read_to_its_end_before_a_yes_opens_one() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    m.desk.size = (60, 9);

    let screen = m.desk.press("u");

    assert!(screen.contains("read to the end"), "{screen}");
    assert!(!screen.contains("y open"), "{screen}");
    m.desk.press("y");
    assert_eq!(asked(&factory), 0);
    for _ in 0..30 {
        m.desk.key(KeyCode::Down);
    }
    let screen = m.desk.screen();
    assert!(screen.contains("y open"), "{screen}");
    m.desk.press("y");
    assert_eq!(asked(&factory), 1);
    assert!(running(&factory, &uac()).is_some());
}

/// What the daemon says of an opening is taken by the screen that waits for
/// it, and by no other.
#[test]
fn an_answer_nobody_waits_for_changes_no_screen() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    let token = m.desk.login.borrow().clone().unwrap();
    factory.add_project(&token, "other");
    m.desk.pass(1);
    // The Slayer reads what an opening means, and has not said yes.
    let review = m.desk.press("u");
    assert!(review.contains("Shall it be opened?"), "{review}");
    let unasked = m.desk.source.answer(Ask::Open(parsed("maykr")));

    m.desk.hud.told(unasked);

    let screen = m.desk.screen();
    assert!(screen.contains("Shall it be opened?"), "{screen}");
    assert!(!screen.contains("switch to"), "{screen}");

    // He says yes, and what comes first is about another Project.
    m.desk.hud.key(KeyCode::Char('y'));
    let ask = m.desk.hud.write().expect("something to send");
    let other = m.desk.source.answer(Ask::Open(parsed("other")));
    m.desk.hud.told(other);
    let screen = m.desk.screen();
    assert!(screen.contains("On its way to the daemon"), "{screen}");
    assert!(!screen.contains("switch to"), "{screen}");
    // The answer to his own is the one he is shown.
    let told = m.desk.source.answer(ask);
    m.desk.hud.told(told);
    let screen = m.desk.settle();
    assert!(screen.contains("switch to  uac@maykr"), "{screen}");
}

/// No size of the terminal breaks the drawing of it, at no step.
#[test]
fn any_size_can_be_drawn() {
    let mut m = mission();
    for key in ["u", "y"] {
        m.desk.press(key);
        for width in [1, 2, 7, 30, 99, 100, 300] {
            for height in [1, 2, 3, 5, 14, 90] {
                m.desk.size = (width, height);
                m.desk.screen();
            }
        }
    }
}

#[test]
fn the_key_is_named_where_it_fits_and_can_be_clicked() {
    let mut m = mission();
    let screen = m.desk.press("p");
    let name = "u open the UAC";
    let mut lines = screen.lines().enumerate();
    let (y, line) = lines
        .find(|(_, line)| line.contains(name))
        .unwrap_or_else(|| panic!("no {name:?}:\n{screen}"));
    let x = line[..line.find(name).unwrap()].chars().count();

    m.desk
        .hud
        .click(u16::try_from(x).unwrap(), u16::try_from(y).unwrap());

    let screen = m.desk.settle();
    assert!(
        screen.contains("Open a session of the UAC in maykr"),
        "{screen}"
    );
    // A click opens nothing: the yes is a key of its own.
    assert_eq!(asked(&m.desk.factory), 0);
}
