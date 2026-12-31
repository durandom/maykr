//! When the daemon is not there, the browser says so and shows nothing as
//! if it were fresh. And it hears of what happened without asking for
//! everything all the time.

use maykr_api::WhichSession;
use maykr_core::{Actor, BeadStore};
use maykr_hud::Ask;
use ratatui::crossterm::event::KeyCode;

use super::{Desk, Factory, Fault, mission, parsed};

#[test]
fn without_a_daemon_nothing_is_shown_and_it_is_said_why() {
    let mut m = mission();
    m.desk.factory.fault.set(Some(Fault::Gone));
    let screen = m.desk.pass(2);
    assert!(screen.contains("The daemon cannot be reached"), "{screen}");
    assert!(screen.contains("nobody listens"), "{screen}");
    for gone in [
        "Ship the skeleton",
        "Add the workspace",
        "Inbox 0",
        "No Briefing",
    ] {
        assert!(!screen.contains(gone), "{gone:?} is still shown:\n{screen}");
    }
    // No view shows anything, and no key steers.
    for key in ["w", "i", "b", "v", "g", "h"] {
        let screen = m.desk.press(key);
        assert!(screen.contains("The daemon cannot be reached"), "{screen}");
        assert!(!screen.contains("Ship the skeleton"), "{screen}");
    }
    // It asks again by itself, and reads everything anew.
    let mut store = m.desk.factory.store("maykr");
    store
        .close(&Actor::Slayer, &m.one, m.desk.factory.now())
        .unwrap();
    m.desk.factory.fault.set(None);
    let screen = m.desk.pass(5);
    m.desk.press("b");
    assert!(!screen.contains("cannot be reached"), "{screen}");
    let screen = m.desk.press("b");
    assert!(screen.contains("Ship the skeleton"), "{screen}");
    assert!(!screen.contains("Add the workspace"), "{screen}");
}

/// Whichever answer does not come: what is on the screen is not known any
/// more, and that is said at once.
#[test]
fn any_question_that_is_lost_says_that_the_daemon_is_away() {
    for ask in [
        Ask::Openings(parsed("maykr")),
        Ask::Open {
            interactive: true,
            project: parsed("maykr"),
            role: parsed("uac"),
            harness: "alpha".to_owned(),
            yolo: false,
        },
        Ask::Sessions,
        Ask::Switch(WhichSession::Summon(parsed("41:r2-comment:uac@maykr"))),
    ] {
        let mut m = mission();
        m.desk.factory.fault.set(Some(Fault::Gone));
        let told = m.desk.source.answer(ask.clone());
        m.desk.hud.told(told);
        let screen = m.desk.screen();
        assert!(
            screen.contains("The daemon cannot be reached"),
            "{ask:?}:\n{screen}"
        );
        assert!(!screen.contains("Ship the skeleton"), "{ask:?}:\n{screen}");
    }
}

/// What was said before the daemon went is as old as all the rest.
#[test]
fn a_message_from_before_goes_with_what_was_shown() {
    let mut m = mission();
    m.desk.press("oy");
    let screen = m.desk.key(KeyCode::Esc);
    assert!(screen.contains("uac of maykr is open"), "{screen}");
    m.desk.factory.fault.set(Some(Fault::Gone));
    let screen = m.desk.pass(5);
    assert!(!screen.contains("uac of maykr is open"), "{screen}");
}

/// The daemon is back, and the Project is not read yet: what was known
/// before is not shown in between.
#[test]
fn what_was_read_before_the_daemon_went_is_not_shown_when_it_is_back() {
    let mut m = mission();
    m.desk.factory.fault.set(Some(Fault::Gone));
    m.desk.pass(2);
    m.desk.factory.fault.set(None);
    let clock = m.desk.factory.clock.clone();
    clock.set(clock.get() + 5);
    m.desk.hud.tick(m.desk.factory.now());
    let ask = m.desk.hud.read().unwrap();
    let told = m.desk.source.answer(ask);
    m.desk.hud.told(told);
    let screen = m.desk.screen();
    assert!(!screen.contains("cannot be reached"), "{screen}");
    assert!(!screen.contains("Ship the skeleton"), "{screen}");
    assert!(screen.contains("Reading maykr"), "{screen}");
    assert!(m.desk.settle().contains("Ship the skeleton"));
}

/// A session's token in the place of the login is no login.
#[test]
fn a_token_that_is_not_the_slayers_is_no_login() {
    let mut m = super::steers::working();
    let seat = parsed(&format!("sentinel@maykr/{}", m.one));
    let session = m.desk.factory.session(&seat);
    assert!(session.is_some());
    m.desk.login.replace(session);
    let screen = m.desk.press("r");
    assert!(screen.contains("Run `maykr login`"), "{screen}");
}

#[test]
fn a_browser_started_without_a_daemon_says_so() {
    let factory = Factory::new();
    factory.fault.set(Some(Fault::Gone));
    let mut desk = Desk::over(factory, None, None);
    let screen = desk.settle();
    assert!(screen.contains("The daemon cannot be reached"), "{screen}");
}

/// A daemon that takes long: what is on the screen grows old, and says so.
#[test]
fn an_answer_that_does_not_come_makes_what_is_shown_old() {
    let mut m = mission();
    let clock = m.desk.factory.clock.clone();
    clock.set(clock.get() + 2);
    m.desk.hud.tick(m.desk.factory.now());
    assert!(m.desk.hud.read().is_some(), "it asks what happened");
    assert!(
        m.desk.hud.read().is_none(),
        "and nothing more until it is told"
    );
    assert!(!m.desk.screen().contains("may be out of date"));
    clock.set(clock.get() + 20);
    m.desk.hud.tick(m.desk.factory.now());
    let screen = m.desk.screen();
    assert!(
        screen.contains("not heard from the daemon for 22 s"),
        "{screen}"
    );
    assert!(screen.contains("may be out of date"), "{screen}");
}

#[test]
fn a_device_that_is_not_logged_in_is_told_how() {
    let mut m = mission();
    let token = m.desk.login.replace(None);
    let screen = m.desk.pass(2);
    assert!(screen.contains("Run `maykr login`"), "{screen}");
    assert!(!screen.contains("Ship the skeleton"), "{screen}");
    // The login is made in another window: the browser finds it.
    m.desk.login.replace(token);
    let screen = m.desk.pass(5);
    assert!(screen.contains("Ship the skeleton"), "{screen}");
}

#[test]
fn a_quiet_project_costs_one_small_question_at_a_time() {
    let mut m = mission();
    let asked = m.desk.factory.asked.clone();
    asked.borrow_mut().clear();
    m.desk.settle();
    assert_eq!(asked.borrow().len(), 0, "nothing is due");
    m.desk.pass(2);
    assert_eq!(*asked.borrow(), ["changes"]);
    // Something happened: now it is read anew, once.
    asked.borrow_mut().clear();
    let mut store = m.desk.factory.store("maykr");
    let now = m.desk.factory.now();
    store
        .add_label(&Actor::Daemon, &m.one, "parser", now)
        .unwrap();
    let screen = m.desk.pass(2);
    let lists = asked
        .borrow()
        .iter()
        .filter(|verb| **verb == "list")
        .count();
    assert_eq!(lists, 1, "{:?}", asked.borrow());
    // And what it was is said.
    assert!(screen.contains("maykrd: label parser added"), "{screen}");
}

/// One Project that cannot be opened stands in the way of no other.
#[test]
fn a_project_that_is_not_available_says_so_and_the_others_go_on() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    let token = m.desk.login.borrow().clone().unwrap();
    factory.add_project(&token, "broken");
    factory.projects.make_unavailable(&parsed("broken"));
    m.desk.press("p");
    let screen = m.desk.press("r");
    let broken = screen.lines().find(|line| line.contains("broken")).unwrap();
    assert!(broken.contains("not available"), "{screen}");
    m.desk.key(KeyCode::Home);
    let screen = m.desk.enter();
    assert!(screen.contains("the test took it away"), "{screen}");
    assert!(!screen.contains("Ship the skeleton"), "{screen}");
    m.desk.press("p");
    m.desk.key(KeyCode::End);
    let screen = m.desk.enter();
    assert!(screen.contains("Ship the skeleton"), "{screen}");
}
