//! What each view shows, and how one gets from one to the next.

use maykr_core::{Actor, BeadStore, InboxKind};
use ratatui::crossterm::event::KeyCode;

use super::{Desk, at, mission, parsed};

#[test]
fn the_beads_are_a_tree_that_folds_filters_and_leaves_closed_ones_out() {
    let mut m = mission();
    let now = m.desk.factory.now();
    let mut store = m.desk.factory.store("maykr");
    store.close(&Actor::Slayer, &m.two, now).unwrap();
    let screen = m.desk.pass(2);
    assert!(screen.contains("Add the workspace"), "{screen}");
    assert!(!screen.contains("Add the check"), "{screen}");
    assert!(m.desk.press("s").contains("Add the check"));
    m.desk.select(&m.mission.clone());
    let folded = m.desk.press(" ");
    assert!(folded.contains("Ship the skeleton"), "{folded}");
    assert!(!folded.contains("Add the check"), "{folded}");
    // A filter looks below what is folded, and shows the way to it.
    m.desk.press("/CHECK");
    let found = m.desk.enter();
    assert!(found.contains("Add the check"), "{found}");
    assert!(found.contains("Ship the skeleton"), "{found}");
    assert!(!found.contains("Add the workspace"), "{found}");
    let screen = m.desk.press("x");
    assert!(!screen.contains("Add the check"), "{screen}");
}

/// While a filter is typed every key is a letter: `q` does not quit, and
/// `g` does not steer.
#[test]
fn a_filter_that_is_typed_takes_every_key() {
    let mut m = mission();
    let screen = m.desk.press("/qghy");
    assert!(screen.contains("/qghy"), "{screen}");
    assert!(!m.desk.hud.over());
    m.desk.key(KeyCode::Esc);
    m.desk.press("q");
    assert!(m.desk.hud.over());
}

#[test]
fn a_bead_is_shown_in_full_with_its_comments_its_log_and_its_way() {
    let mut m = mission();
    let now = m.desk.factory.now();
    let mut store = m.desk.factory.store("maykr");
    store
        .add_dependency(&Actor::Slayer, &m.two, &m.one, now)
        .unwrap();
    store
        .comment(
            &Actor::Slayer,
            &m.one,
            None,
            "Mind the lock file.\nIt is old.",
            now,
        )
        .unwrap();
    m.desk.pass(2);
    m.desk.select(&m.one.clone());
    let screen = m.desk.enter();
    assert!(screen.contains("Mind the lock file."), "{screen}");
    assert!(screen.contains("It is old."), "{screen}");
    assert!(!screen.contains("Log, the latest first"), "{screen}");
    let screen = m.desk.press("l");
    let log = super::between(&screen, "Log, the latest first", "Comments 1");
    assert!(log.contains("slayer: comment added"), "{screen}");
    // Above it the Mission, and the bead that waits for it.
    assert!(screen.contains("above"), "{screen}");
    let waits = screen
        .lines()
        .position(|line| line.contains("waited for by"));
    assert!(waits.is_some(), "{screen}");
    m.desk.key(KeyCode::Tab);
    let screen = m.desk.enter();
    assert_eq!(m.desk.hud.bead().unwrap().1, m.two, "{screen}");
    // One step back at a time.
    m.desk.key(KeyCode::Esc);
    assert_eq!(m.desk.hud.bead().unwrap().1, m.one);
    m.desk.key(KeyCode::Esc);
    assert!(m.desk.screen().contains("Ship the skeleton"));
}

/// The Briefing is on top of the beads and the work, whole on its own.
#[test]
fn the_briefing_says_how_old_it_is_and_when_there_is_none() {
    let mut m = mission();
    assert!(m.desk.screen().contains("No Briefing is written yet"));
    let lines: Vec<String> = (1..=30).map(|n| format!("line {n}.")).collect();
    let card = maykr_core::BeadUpdate::new().set_metadata("briefing", lines.join("\n"));
    let mut store = m.desk.factory.store("maykr");
    let now = m.desk.factory.now();
    store.update(&Actor::Slayer, &m.tracker, card, now).unwrap();
    let screen = m.desk.pass(3600);
    assert!(screen.contains("written 1 h ago"), "{screen}");
    assert!(screen.contains("line 1."), "{screen}");
    // Nor is it repeated on the tracker that carries it.
    assert!(!screen.contains("line 9."), "{screen}");
    assert!(m.desk.press("v").contains("line 30."));
}

/// The Inbox is one over all Projects, and what is in it leads to its bead.
#[test]
fn the_inbox_is_over_all_projects() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    let token = m.desk.login.borrow().clone().unwrap();
    let tracker = factory.add_project(&token, "another");
    let other = parsed("another");
    let mut api = factory.api();
    api.tell(Some(&other), "The backup is old.", factory.now())
        .unwrap();
    api.tell(
        Some(&parsed("maykr")),
        "A tool was not upgraded.",
        factory.now(),
    )
    .unwrap();
    m.desk.press("p");
    m.desk.press("r");
    let screen = m.desk.press("i");
    assert!(screen.contains("Inbox 2"), "{screen}");
    assert!(screen.contains("The backup is old."), "{screen}");
    assert!(screen.contains("A tool was not upgraded."), "{screen}");
    // `another` comes before `maykr`: its bead opens in its Project.
    m.desk.key(KeyCode::Home);
    m.desk.enter();
    assert_eq!(m.desk.hud.bead(), Some((other, tracker)));
    assert!(m.desk.screen().contains("another"));
}

/// It is of all Projects and needs none that is open: reading them anew
/// does not take it off the screen.
#[test]
fn the_inbox_stays_though_no_project_is_open() {
    let m = mission();
    let factory = m.desk.factory.clone();
    let token = m.desk.login.borrow().clone();
    factory.add_project(token.as_deref().unwrap(), "another");
    let mut api = factory.api();
    api.tell(
        Some(&parsed("maykr")),
        "A tool was not upgraded.",
        factory.now(),
    )
    .unwrap();
    let mut desk = Desk::over(factory, token, None);
    desk.settle();
    desk.press("i");

    let screen = desk.press("r");

    assert!(screen.contains("A tool was not upgraded."), "{screen}");
}

/// The place is kept by what is selected, not by its number: a new line
/// above does not move the keys to another bead.
#[test]
fn a_line_that_comes_or_goes_leaves_the_selection_where_it_is() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    let mut store = factory.store("maykr");
    let mut note = |bead: &maykr_core::BeadId, text: &str| {
        let entry = format!("{}: {text}", InboxKind::Notice);
        let update = maykr_core::BeadUpdate::new().set_metadata("inbox.1", entry);
        store
            .update(&Actor::Daemon, bead, update, factory.now())
            .unwrap();
        store
            .add_label(&Actor::Daemon, bead, "inbox", factory.now())
            .unwrap();
    };
    note(&m.two, "About the check.");
    m.desk.pass(2);
    m.desk.press("i");
    note(&m.one, "About the workspace.");
    let screen = m.desk.pass(2);
    assert!(screen.contains("Inbox 2"), "{screen}");
    let review = m.desk.press("d");
    assert!(review.contains("About the check."), "{review}");
    m.desk.press("y");
    let screen = m.desk.screen();
    assert!(!screen.contains("About the check."), "{screen}");
    assert!(screen.contains("About the workspace."), "{screen}");
}

/// The same for the work, where no key has moved the selection yet: a
/// bead that is held goes to the top, and is not the one steered then.
#[test]
fn what_is_shown_as_selected_stays_selected() {
    let mut m = mission();
    m.desk.press("w");
    let first = m.desk.hud.bead().unwrap().1;
    assert_eq!(first, m.mission);
    let hold = maykr_api::Verb::Preview {
        action: maykr_core::steering::Action::Hold,
        bead: m.two.clone(),
    };
    let token = m.desk.login.borrow().clone();
    let call = |verb| {
        let factory = &m.desk.factory;
        factory
            .call_as(token.as_deref(), Some("maykr"), verb)
            .unwrap()
    };
    let maykr_api::Reply::Preview(preview) = call(hold) else {
        panic!("no preview");
    };
    call(maykr_api::Verb::Apply {
        token: preview.token,
    });
    let screen = m.desk.pass(2);
    let line = |text: &str| screen.lines().position(|line| line.contains(text));
    assert!(line("Held") < line("Without a go"), "{screen}");
    assert_eq!(m.desk.hud.bead().unwrap().1, first, "{screen}");
}

#[test]
fn each_project_keeps_its_own_place() {
    let mut m = mission();
    let token = m.desk.login.borrow().clone().unwrap();
    m.desk.factory.add_project(&token, "another");
    m.desk.select(&m.one.clone());
    m.desk.press("pr");
    m.desk.key(KeyCode::Home);
    let screen = m.desk.enter();
    assert!(!screen.contains("Ship the skeleton"), "{screen}");
    m.desk.press("p");
    m.desk.key(KeyCode::End);
    m.desk.enter();
    assert_eq!(m.desk.hud.bead().unwrap().1, m.one);
}

/// What an agent wrote cannot move the cursor of the Slayer's terminal.
#[test]
fn a_control_character_in_a_text_is_not_drawn() {
    let mut m = mission();
    let now = m.desk.factory.now();
    let mut store = m.desk.factory.store("maykr");
    let text = "red \u{1b}[31m bell \u{7} back\rover\ttab";
    store
        .comment(&Actor::Daemon, &m.one, None, text, now)
        .unwrap();
    m.desk.pass(2);
    m.desk.select(&m.one.clone());
    let screen = m.desk.enter();
    assert!(screen.contains("bell"), "{screen}");
    let shown = |c: char| c == '\n' || !c.is_control();
    assert!(screen.chars().all(shown), "{screen:?}");
}

#[test]
fn a_project_named_at_the_start_is_opened() {
    let m = mission();
    let token = m.desk.login.borrow().clone().unwrap();
    m.desk.factory.add_project(&token, "other");
    let mut desk = Desk::over(m.desk.factory.clone(), Some(token.clone()), Some("maykr"));
    assert!(desk.settle().contains("Ship the skeleton"));
    // More than one and none named: the Slayer chooses.
    let mut desk = Desk::over(m.desk.factory.clone(), Some(token.clone()), None);
    let screen = desk.settle();
    assert!(
        screen.contains("other") && screen.contains("maykr"),
        "{screen}"
    );
    // One that is not there.
    let mut desk = Desk::over(m.desk.factory.clone(), Some(token), Some("nowhere"));
    let screen = desk.settle();
    assert!(screen.contains("There is no Project nowhere"), "{screen}");
}

#[test]
fn a_click_selects_a_second_one_opens_and_the_keys_can_be_clicked() {
    let mut m = mission();
    let (x, y) = at(&m.desk.screen(), "Add the check");
    m.desk.hud.click(x, y);
    let screen = m.desk.settle();
    assert_eq!(m.desk.hud.bead().unwrap().1, m.two, "{screen}");
    assert!(!screen.contains("Hangs together with"), "{screen}");
    m.desk.hud.click(x, y);
    let screen = m.desk.settle();
    assert!(screen.contains("Hangs together with"), "{screen}");
    let (x, y) = at(&screen, "Work");
    m.desk.hud.click(x, y);
    let screen = m.desk.settle();
    assert!(screen.contains("Without a go"), "{screen}");
    let (x, y) = at(&screen, "h hold");
    m.desk.hud.click(x, y);
    let screen = m.desk.settle();
    assert!(screen.contains("Hold on"), "{screen}");
    // What lies under it is not reached.
    let before = m.desk.hud.bead();
    let (x, y) = at(&screen, "Add the check");
    m.desk.hud.click(x, y + 4);
    assert!(m.desk.settle().contains("Hold on"));
    assert_eq!(m.desk.hud.bead(), before);
}

/// No size of the terminal breaks the drawing, in no view.
#[test]
fn any_size_can_be_drawn() {
    let mut m = mission();
    for key in ["p", "b", "w", "i", "v", "b", "g"] {
        m.desk.press(key);
        for width in [1, 2, 7, 30, 99, 100, 300] {
            for height in [1, 2, 3, 5, 14, 90] {
                m.desk.size = (width, height);
                m.desk.screen();
            }
        }
    }
}

/// A list longer than its place moves with the selection.
#[test]
fn the_selected_line_is_always_on_the_screen() {
    let mut m = mission();
    let now = m.desk.factory.now();
    let mut store = m.desk.factory.store("maykr");
    for n in 10..90 {
        let new = maykr_core::NewBead::new(maykr_core::BeadKind::Task, format!("Task {n}."));
        store.create(&Actor::Slayer, new, now).unwrap();
    }
    m.desk.pass(2);
    assert!(!m.desk.screen().contains("Task 89."));
    assert!(m.desk.key(KeyCode::End).contains("Task 89."));
    assert!(m.desk.key(KeyCode::Up).contains("Task 88."));
}

/// A Project that was added elsewhere is there when they are looked at.
#[test]
fn a_new_project_is_found_when_the_projects_are_shown() {
    let mut m = mission();
    let token = m.desk.login.borrow().clone().unwrap();
    m.desk.factory.add_project(&token, "other");
    assert!(m.desk.press("p").contains("other"));
}
