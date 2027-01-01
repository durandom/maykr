//! What the layer says of a mission is so: agreed only when it was marked and still reads the
//! same, done when it is closed, and a hand only for what nobody but the Slayer can bring on.

use maykr_api::{ErrorCode, Reply, Verb};
use maykr_core::agreed::{MARK, fingerprint};
use maykr_core::{
    Actor, BeadId, BeadKind, BeadState, BeadStore, BeadUpdate, ChangeSeq, InboxKind, LaunchSpec,
    Mux, NewBead, ProgramStatus, SummonId,
};
use ratatui::crossterm::event::KeyCode;
use ratatui::style::Color;

use super::{Desk, Mission, at, boxed, flat, mission, parsed, uac};

const HAND: &str = "\u{f256}";
const NOTE: &str = "\u{f01ee}";
const ORANGE: Color = Color::Rgb(240, 120, 48);
const MUTED: Color = Color::Rgb(127, 132, 156);
const GREEN: Color = Color::Rgb(166, 227, 161);

/// The same daemon, looked at in a layer.
fn layer(m: &mut Mission) {
    let token = m.desk.login.borrow().clone();
    m.desk = Desk::over(m.desk.factory.clone(), token, Some("maykr"));
    m.desk.hud.in_layer(None, Vec::new());
    m.desk.settle();
}

fn layered() -> Mission {
    let mut m = mission();
    for bead in [&m.mission, &m.one, &m.two] {
        write(&m.desk, bead, BeadUpdate::new().acceptance("It is there."));
    }
    let plan = BeadUpdate::new()
        .set_metadata("plan.not-in", "Nothing.")
        .set_metadata("plan.risk", "None.");
    write(&m.desk, &m.mission, plan);
    layer(&mut m);
    m
}

fn write(desk: &Desk, bead: &BeadId, update: BeadUpdate) {
    let mut store = desk.factory.store("maykr");
    let now = desk.factory.now();
    store.update(&Actor::Slayer, bead, update, now).unwrap();
}

/// As `maykr agreed` does it.
fn agrees(desk: &Desk, bead: &BeadId) {
    let held = desk.factory.store("maykr").show(bead).unwrap();
    let text = fingerprint(&held.title, &held.description, &held.acceptance);
    write(desk, bead, BeadUpdate::new().set_metadata(MARK, text));
}

fn notice(desk: &Desk, bead: &BeadId, text: &str) {
    let entry = format!("{}: {text}", InboxKind::Notice);
    write(desk, bead, BeadUpdate::new().set_metadata("inbox.1", entry));
    let mut store = desk.factory.store("maykr");
    let now = desk.factory.now();
    store.add_label(&Actor::Daemon, bead, "inbox", now).unwrap();
}

fn add(desk: &Desk, title: &str) -> BeadId {
    let new = NewBead::new(BeadKind::Task, title).acceptance("It is there.");
    let mut store = desk.factory.store("maykr");
    store
        .create(&Actor::Slayer, new, desk.factory.now())
        .unwrap()
}

fn close(desk: &Desk, bead: &BeadId) {
    call(desk, Verb::Close { bead: bead.clone() });
    let held = desk.factory.store("maykr").show(bead).unwrap();
    assert_eq!(held.state, BeadState::Closed);
}

fn call(desk: &Desk, verb: Verb) -> Reply {
    let token = desk.login.borrow().clone();
    let said = desk.factory.call_as(token.as_deref(), Some("maykr"), verb);
    said.unwrap()
}

/// The UAC runs, says this of itself, and asks about a bead when it is to.
fn asks(desk: &Desk, about: &BeadId, question: &str) {
    let id: SummonId = parsed("45:r3-post:uac@maykr");
    let spec = LaunchSpec::for_summon(&id, about);
    let arena = parsed("ganymede");
    let mut mux = desk.factory.projects.mux();
    mux.start(&arena, &id, &spec).unwrap();
    mux.report(&arena, &id, ProgramStatus::Working);
    let mut store = desk.factory.store("maykr");
    let now = desk.factory.now();
    let mut new = NewBead::new(BeadKind::Decision, question);
    new.parent = Some(about.clone());
    let decision = store.create(&Actor::Daemon, new, now).unwrap();
    let from = BeadUpdate::new().set_metadata("reply-to", uac().to_string());
    store.update(&Actor::Daemon, &decision, from, now).unwrap();
    store
        .add_label(&Actor::Daemon, &decision, "inbox", now)
        .unwrap();
}

fn line<'a>(screen: &'a str, holds: &str) -> &'a str {
    let found = screen.lines().skip(1).find(|line| line.contains(holds));
    found.unwrap_or_else(|| panic!("no {holds:?}:\n{screen}"))
}

/// The colour a text on the screen has.
fn color(desk: &mut Desk, text: &str) -> Color {
    let screen = desk.screen();
    let place = at(&screen, text);
    desk.drawn()[place].fg
}

#[test]
fn only_a_mark_that_fits_every_text_makes_a_plan_ready_for_the_go() {
    let mut m = layered();
    let says = |m: &mut Mission| {
        let screen = m.desk.pass(3);
        line(&screen, "Ship the skeleton").to_owned()
    };
    assert!(says(&mut m).contains("2 tasks, not discussed yet"));
    assert_eq!(color(&mut m.desk, "2 tasks, not"), MUTED);
    // The mission's own mark is not enough: each open task has one.
    agrees(&m.desk, &m.mission);
    agrees(&m.desk, &m.one);
    assert!(says(&mut m).contains("2 tasks, not discussed yet"));
    agrees(&m.desk, &m.two);
    assert!(says(&mut m).contains("2 tasks, ready for your go"));
    assert_eq!(color(&mut m.desk, "2 tasks, ready"), GREEN);
    // What else is written on a bead takes nothing back.
    let more = BeadUpdate::new().set_metadata("branch", "model");
    write(&m.desk, &m.one, more);
    assert!(says(&mut m).contains("ready for your go"));
    write(&m.desk, &m.two, BeadUpdate::new().description("More."));
    assert!(says(&mut m).contains("2 tasks, changed since you agreed"));
    assert_ne!(color(&mut m.desk, "2 tasks, changed"), GREEN);
    // One that is closed is not asked any more.
    close(&m.desk, &m.two);
    assert!(says(&mut m).contains("2 tasks, ready for your go"));
}

#[test]
fn a_single_task_is_ready_only_when_it_was_agreed_to() {
    let mut m = layered();
    let alone = add(&m.desk, "Alone");
    m.desk.pass(3);
    m.desk.key(KeyCode::End);
    let says = |screen: &str| line(screen, "Alone").to_owned();
    let screen = m.desk.enter();
    assert!(says(&screen).contains("not discussed yet"), "{screen}");
    agrees(&m.desk, &alone);
    let screen = m.desk.pass(3);
    assert!(says(&screen).contains("ready for your go"), "{screen}");
}

/// A change of one bead has only that one read again, and as long as it is not read nothing is
/// said of it.
#[test]
fn texts_that_are_not_read_yet_make_no_claim() {
    let mut m = layered();
    for bead in [&m.mission, &m.one, &m.two] {
        agrees(&m.desk, bead);
    }
    m.desk.pass(3);
    write(&m.desk, &m.two, BeadUpdate::new().description("More."));
    m.desk.factory.clock.set(m.desk.factory.clock.get() + 3);
    m.desk.hud.tick(m.desk.factory.now());
    m.desk.factory.asked.borrow_mut().clear();
    let mut before = Vec::new();
    while let Some(ask) = m.desk.hud.read() {
        let view = matches!(ask, maykr_hud::Ask::View { .. });
        if view {
            before.push(line(&m.desk.screen(), "Ship the").to_owned());
        }
        let told = m.desk.source.answer(ask);
        m.desk.hud.told(told);
    }
    let [unread] = &before[..] else {
        panic!("one bead was to be read: {before:?}");
    };
    assert!(unread.contains("2 tasks"), "{unread}");
    for claim in ["ready", "discussed", "changed"] {
        assert!(!unread.contains(claim), "{unread}");
    }
    let screen = m.desk.screen();
    assert!(screen.contains("changed since you agreed"), "{screen}");
}

#[test]
fn the_page_and_the_box_warn_and_a_go_can_be_given_all_the_same() {
    let mut m = layered();
    m.desk.select(&m.mission.clone());
    let page = m.desk.enter();
    assert!(page.contains("⚠ Not discussed yet"), "{page}");
    assert!(page.contains("g  Go, all 2 tasks"), "{page}");
    assert!(line(&page, "Add the check").contains("not discussed yet"));
    let asked = m.desk.press("g");
    let (_, lines) = boxed(&asked, "Go");
    assert!(flat(&lines).contains("⚠ Not discussed yet"), "{asked}");
    let after = m.desk.press("y");
    assert!(after.contains("ENGAGED"), "{after}");
}

#[test]
fn what_was_agreed_to_goes_without_a_second_question() {
    let mut m = layered();
    for bead in [&m.mission, &m.one, &m.two] {
        agrees(&m.desk, bead);
    }
    m.desk.pass(3);
    m.desk.select(&m.mission.clone());
    let page = m.desk.enter();
    assert!(page.contains("The plan is ready. Go?"), "{page}");
    assert!(!page.contains('⚠'), "{page}");
    let after = m.desk.press("g");
    assert!(after.contains("ENGAGED"), "{after}");
}

#[test]
fn a_closed_mission_is_done_whatever_lies_in_its_inbox() {
    let mut m = layered();
    notice(&m.desk, &m.mission, "It landed.");
    for bead in [&m.one, &m.two, &m.mission] {
        close(&m.desk, bead);
    }
    let screen = m.desk.pass(3);
    for nothing in [HAND, NOTE, "ENGAGED", "It landed."] {
        assert!(!screen.contains(nothing), "{nothing}\n{screen}");
    }
    let screen = m.desk.press("i");
    assert!(screen.contains("Nothing else waits for you."), "{screen}");
    // The Inbox of the browser says the same, of the open Project and of another one.
    let token = m.desk.login.borrow().clone().unwrap();
    m.desk.factory.add_project(&token, "other");
    for open in ["maykr", "other"] {
        let token = Some(token.clone());
        let mut desk = Desk::over(m.desk.factory.clone(), token, Some(open));
        desk.settle();
        let screen = desk.pass(30);
        assert!(screen.contains("Inbox 0"), "{open}\n{screen}");
    }
}

#[test]
fn an_open_question_about_a_closed_mission_still_counts_and_is_reached() {
    let mut m = layered();
    for bead in [&m.one, &m.two, &m.mission] {
        close(&m.desk, bead);
    }
    asks(&m.desk, &m.mission, "Keep the branch?");
    let screen = m.desk.pass(6);
    assert!(
        screen
            .lines()
            .next()
            .unwrap()
            .contains(&format!("{HAND} 1"))
    );
    assert!(!screen.contains("ENGAGED"), "{screen}");
    let page = m.desk.press("i");
    assert!(page.contains("YOUR CALL   Keep the branch?"), "{page}");
}

#[test]
fn a_notice_has_a_mark_of_its_own_and_hides_nothing() {
    let mut m = layered();
    let quiet = add(&m.desk, "Alone");
    add(&m.desk, "Folded");
    notice(&m.desk, &m.two, "Half way.");
    notice(&m.desk, &quiet, "Seen.");
    let screen = m.desk.pass(3);
    assert!(!screen.contains(HAND), "{screen}");
    assert!(!screen.contains("ENGAGED"), "{screen}");
    let says = line(&screen, "Ship the skeleton").to_owned();
    assert!(
        says.contains(NOTE) && says.contains("not discussed yet"),
        "{says}"
    );
    assert_ne!(color(&mut m.desk, NOTE), ORANGE);
    // It is seen although the others of its kind are folded away.
    assert!(line(&screen, "Alone").contains(NOTE), "{screen}");
    assert!(!screen.contains("Folded"), "{screen}");
    assert!(m.desk.press("i").contains("Nothing else waits for you."));
    // The page of the mission says which task it is.
    m.desk.select(&m.mission.clone());
    let page = m.desk.enter();
    assert!(line(&page, "Add the check").contains(NOTE), "{page}");
    assert!(!line(&page, "Add the workspace").contains(NOTE), "{page}");
    m.desk.key(KeyCode::Esc);
    // The page says it beside what is next, and `d` puts it away.
    m.desk.select(&quiet);
    let page = m.desk.enter();
    assert!(
        page.contains("Seen.") && page.contains("d  Put it away"),
        "{page}"
    );
    assert!(page.contains("g  Go"), "{page}");
    let after = m.desk.press("dy");
    assert!(!after.contains("Seen."), "{after}");
}

#[test]
fn a_notice_on_the_card_of_the_project_has_a_line_and_no_hand() {
    let mut m = layered();
    notice(&m.desk, &m.tracker, "The backup is old.");
    m.desk.pass(3);
    m.desk.select(&m.tracker.clone());
    let screen = m.desk.screen();
    assert!(screen.contains(NOTE) && !screen.contains(HAND), "{screen}");
    let page = m.desk.enter();
    assert!(page.contains("The backup is old."), "{page}");
    assert!(!page.contains("YOUR CALL"), "{page}");
}

#[test]
fn a_question_has_the_hand_and_d_puts_the_notice_away_first() {
    let mut m = layered();
    asks(&m.desk, &m.mission, "Left or right?");
    notice(&m.desk, &m.mission, "Half way.");
    let screen = m.desk.pass(6);
    assert!(line(&screen, "Ship the").contains(HAND), "{screen}");
    assert!(
        screen
            .lines()
            .next()
            .unwrap()
            .contains(&format!("{HAND} 1"))
    );
    m.desk.select(&m.mission.clone());
    let page = m.desk.enter();
    assert!(page.contains("Left or right?") && page.contains("Half way."));
    let after = m.desk.press("dy");
    assert!(after.contains("Left or right?"), "{after}");
    assert!(!after.contains("Half way."), "{after}");
}

/// Under a go nothing is said of an agreement, and the texts are not read. What was read before
/// is not taken for what stands there when the go is off again.
#[test]
fn a_text_that_changed_under_a_go_does_not_fit_when_the_go_is_taken_back() {
    let mut m = layered();
    for bead in [&m.mission, &m.one, &m.two] {
        agrees(&m.desk, bead);
    }
    m.desk.pass(3);
    m.desk.select(&m.mission.clone());
    m.desk.enter();
    assert!(m.desk.press("g").contains("ENGAGED"));
    write(&m.desk, &m.two, BeadUpdate::new().description("More."));
    m.desk.pass(3);
    m.desk.press("Gy");
    m.desk.key(KeyCode::Esc);
    let screen = m.desk.pass(3);
    let says = line(&screen, "Ship the skeleton");
    assert!(says.contains("2 tasks, changed since you agreed"), "{says}");
}

#[test]
fn the_card_of_the_project_is_no_open_skirmish() {
    let mut m = layered();
    notice(&m.desk, &m.tracker, "The backup is old.");
    let screen = m.desk.pass(3);
    assert!(screen.contains(NOTE), "{screen}");
    assert!(!screen.contains("1 open"), "{screen}");
    add(&m.desk, "Alone");
    let screen = m.desk.pass(3);
    assert!(screen.contains("SKIRMISHES  1 open"), "{screen}");
}

#[test]
fn a_notice_in_another_project_has_no_hand_and_is_not_gone_to() {
    let mut m = layered();
    let token = m.desk.login.borrow().clone().unwrap();
    m.desk.factory.add_project(&token, "other");
    m.desk = Desk::over(m.desk.factory.clone(), Some(token), Some("other"));
    m.desk.hud.in_layer(None, Vec::new());
    notice(&m.desk, &m.two, "Half way.");
    m.desk.settle();
    let screen = m.desk.pass(30);
    assert!(
        screen.contains("other") && !screen.contains(HAND),
        "{screen}"
    );
    assert!(m.desk.press("i").contains("Nothing else waits for you."));
    asks(&m.desk, &m.two, "Left or right?");
    let screen = m.desk.pass(30);
    let top = screen.lines().next().unwrap();
    assert!(top.contains(&format!("{HAND} 1")), "{screen}");
    assert!(m.desk.press("i").contains("Left or right?"));
}

/// A task that has a go of its own belongs to what is agreed to, so it is read too.
#[test]
fn a_task_with_a_go_of_its_own_needs_its_mark_too() {
    let mut m = layered();
    agrees(&m.desk, &m.mission);
    agrees(&m.desk, &m.two);
    m.desk.select(&m.mission.clone());
    m.desk.enter();
    // The first of its tasks.
    let page = m.desk.enter();
    assert!(page.contains("› Add the workspace"), "{page}");
    let page = m.desk.press("gy");
    assert!(
        line(&page, "› Add the workspace").contains("   go "),
        "{page}"
    );
    layer(&mut m);
    let screen = m.desk.screen();
    let says = line(&screen, "Ship the skeleton");
    assert!(says.contains("2 tasks, not discussed yet"), "{says}");
    agrees(&m.desk, &m.one);
    assert!(m.desk.pass(3).contains("2 tasks, ready for your go"));
}

#[test]
fn a_project_that_was_left_is_read_anew() {
    let mut m = layered();
    for bead in [&m.mission, &m.one, &m.two] {
        agrees(&m.desk, bead);
    }
    let token = m.desk.login.borrow().clone().unwrap();
    m.desk.factory.add_project(&token, "other");
    layer(&mut m);
    assert!(m.desk.screen().contains("2 tasks, ready for your go"));
    m.desk.key(KeyCode::Right);
    write(&m.desk, &m.two, BeadUpdate::new().description("More."));
    let screen = m.desk.key(KeyCode::Left);
    assert!(screen.contains("2 tasks, changed since you"), "{screen}");
}

/// A number the daemon does not have yet is that of another store: every bead may be another.
#[test]
fn what_changed_is_said_only_of_a_change_the_daemon_knows() {
    let mut m = layered();
    let mut touched = |known: Option<ChangeSeq>| {
        let ask = maykr_hud::Ask::Project(parsed("maykr"), known);
        match m.desk.source.answer(ask) {
            maykr_hud::Told::Project(_, Ok(snapshot)) => (snapshot.seen, snapshot.touched),
            other => panic!("{other:?}"),
        }
    };
    let (seen, all) = touched(None);
    assert_eq!(all, None);
    assert_eq!(touched(Some(seen)).1, Some(Vec::new()));
    assert_eq!(touched(Some(ChangeSeq(seen.0 + 1))).1, None);
}

#[test]
fn a_changed_text_that_cannot_be_read_makes_no_claim() {
    let mut m = layered();
    for bead in [&m.mission, &m.one, &m.two] {
        agrees(&m.desk, bead);
    }
    assert!(m.desk.pass(3).contains("2 tasks, ready for your go"));
    write(&m.desk, &m.two, BeadUpdate::new().description("More."));
    m.desk
        .factory
        .refuse("show", ErrorCode::Unavailable, "It is busy.");
    let screen = m.desk.pass(3);
    let says = line(&screen, "Ship the skeleton");
    assert!(says.contains("2 tasks") && !says.contains(','), "{says}");
}
