//! The exit condition of `PLAN.md` step 12: the Slayer steers one Mission
//! from the browser alone.

use maykr_api::{BRIEFING, Reply, Verb};
use maykr_core::{
    Actor, BeadId, BeadKind, BeadState, BeadStore, BeadUpdate, ChangeKind, InboxKind, Lander,
    Landing, NewBead, Put, Report, SeatAddress, WaitingOn,
};
use ratatui::crossterm::event::KeyCode;

use super::{Mission, mission, parsed, uac};

#[test]
fn the_slayer_steers_one_mission_from_the_browser_alone() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    let card = BeadUpdate::new().set_metadata(BRIEFING, "ELI5: we build a widget.");
    let mut store = factory.store("maykr");
    store
        .update(&Actor::Slayer, &m.tracker, card, factory.now())
        .unwrap();

    // The one Project is open, with its Briefing on top.
    let screen = m.desk.pass(2);
    assert!(screen.contains("ELI5: we build a widget."), "{screen}");
    assert!(screen.contains("Ship the skeleton"), "{screen}");
    factory.beat();
    assert_eq!(factory.session(&uac()), None, "nobody is woken yet");

    // The Mission gets its go: first what it would do, then the yes.
    m.desk.press("w");
    m.desk.select(&m.mission);
    let before = factory.changes().len();
    let preview = m.desk.press("g");
    assert!(preview.contains("Go on"), "{preview}");
    for title in ["Ship the skeleton", "Add the workspace", "Add the check"] {
        assert!(preview.contains(title), "{preview}");
    }
    assert_eq!(factory.changes().len(), before, "a preview writes nothing");
    let done = m.desk.press("y");
    assert!(done.contains("Go is on"), "{done}");
    let go = factory.changes().pop().unwrap();
    assert_eq!((go.actor, go.bead), (Actor::Slayer, m.mission.clone()));
    let label = "steer:go".to_owned();
    assert_eq!(go.what, ChangeKind::LabelAdded { label });
    // It is seen on the Mission and on what lies below it.
    let work = super::between(&done, "May run", "Without a go").to_owned();
    assert!(work.contains("Ship the skeleton"), "{done}");
    assert!(work.contains("Add the check"), "{done}");

    // The factory takes it up: the UAC is woken, and asks.
    factory.beat();
    let session = factory.session(&uac()).expect("the UAC was woken");
    let as_uac = |verb| factory.call_as(Some(&session), None, verb).unwrap();
    as_uac(Verb::Brief { summon: None });
    as_uac(Verb::Ask {
        about: m.mission.clone(),
        question: "Which way to ship?".to_owned(),
        options: vec!["All at once".to_owned(), "Bit by bit".to_owned()],
        recommendation: Some("Bit by bit".to_owned()),
    });

    // The browser hears of it by itself.
    let screen = m.desk.pass(2);
    assert!(screen.contains("Inbox 1"), "{screen}");
    let inbox = m.desk.press("i");
    assert!(inbox.contains("Which way to ship?"), "{inbox}");
    assert!(inbox.contains("uac@maykr"), "{inbox}");
    // Two options and a text of one's own; the recommended one is marked
    // and is where the choice begins.
    let choice = m.desk.press("a");
    assert!(choice.contains("Bit by bit  (recommended)"), "{choice}");
    let review = m.desk.enter();
    assert!(review.contains("Answer: Bit by bit"), "{review}");
    let screen = m.desk.press("y");
    assert!(!screen.contains("Which way to ship?"), "{screen}");
    assert!(!screen.contains("Inbox 1"), "{screen}");

    let store = factory.store("maykr");
    let all = store.list(&maykr_core::BeadFilter::default()).unwrap();
    let decision = all
        .iter()
        .find(|bead| bead.title == "Which way to ship?")
        .unwrap();
    assert_eq!(decision.state, BeadState::Closed);
    assert_eq!(decision.metadata["answer"], "Bit by bit");
    let closed = factory
        .changes()
        .into_iter()
        .rev()
        .find(|c| c.what == ChangeKind::Closed);
    assert_eq!(closed.unwrap().actor, Actor::Slayer);
}

/// From an idea to a closed Mission: what the Slayer does is done with the
/// keys, and what they know is on the screen. The roles play as their
/// sessions do, by the API.
#[test]
fn an_idea_becomes_a_closed_mission_from_the_browser_alone() {
    let mut m = mission();
    let factory = m.desk.factory.clone();
    let (pm, project) = (parsed("pm@maykr"), parsed("maykr"));
    let mut store = factory.store("maykr");
    let idea = NewBead::new(BeadKind::Idea, "A widget for the briefing");
    let idea = store.create(&Actor::Slayer, idea, factory.now()).unwrap();
    // Time for the daemon to end a session that reported.
    let later = |m: &mut Mission| {
        for _ in 0..6 {
            m.desk.pass(5);
            factory.projects.gate(&project).finish_all();
            factory.beat();
        }
        m.desk.pass(2)
    };
    let as_seat = |seat: &SeatAddress, verb| {
        let session = factory.session(seat);
        let session = session.unwrap_or_else(|| panic!("{seat} was not woken"));
        factory.call_as(Some(&session), None, verb).unwrap()
    };
    let brief = || Verb::Brief { summon: None };
    let report = |report| Verb::Report { report };

    // 1. The idea gets its go.
    later(&mut m);
    m.desk.press("b");
    m.desk.select(&idea);
    m.desk.press("g");
    let done = m.desk.press("y");
    assert!(done.contains("Go is on"), "{done}");

    // 2. The planner asks, and is answered from the Inbox.
    later(&mut m);
    as_seat(&pm, brief());
    let ask = Verb::Ask {
        about: idea.clone(),
        question: "One Mission or two?".to_owned(),
        options: vec!["One".to_owned(), "Two".to_owned()],
        recommendation: Some("One".to_owned()),
    };
    let asked = as_seat(&pm, ask);
    let Reply::Asked { decision, .. } = asked else {
        panic!("not asked: {asked:?}");
    };
    let on = WaitingOn::Bead { bead: decision };
    as_seat(&pm, report(Report::Waiting { on }));
    let screen = later(&mut m);
    assert!(screen.contains("Inbox 1"), "{screen}");
    m.desk.press("i");
    m.desk.press("a");
    let review = m.desk.enter();
    assert!(review.contains("Answer: One"), "{review}");
    let done = m.desk.press("y");
    assert!(done.contains("is answered"), "{done}");

    // 3. The plan arrives as a reply, and its Mission gets its go.
    later(&mut m);
    as_seat(&pm, brief());
    let make = |kind, title: &str, parent: Option<&BeadId>| {
        let made = Verb::Create {
            kind,
            title: title.to_owned(),
            description: String::new(),
            acceptance: String::new(),
            parent: parent.cloned(),
        };
        match as_seat(&pm, made) {
            Reply::Created { bead } => bead,
            other => panic!("no bead: {other:?}"),
        }
    };
    let plan = make(BeadKind::Epic, "Ship the widget", None);
    let task = make(BeadKind::Task, "Add the model", Some(&plan));
    let told = format!("The plan is the Mission {plan}.");
    let reply = Verb::Notify {
        bead: idea,
        kind: InboxKind::Reply,
        text: told.clone(),
    };
    as_seat(&pm, reply);
    as_seat(&pm, report(Report::Done { head: None }));
    later(&mut m);
    let inbox = m.desk.press("i");
    assert!(inbox.contains(&told), "{inbox}");
    m.desk.press("b");
    m.desk.select(&plan);
    m.desk.press("g");
    let done = m.desk.press("y");
    assert!(done.contains("Go is on"), "{done}");

    // 4. It is built and lands, while the browser shows its page.
    let page = m.desk.enter();
    assert!(!page.contains("✓ closed"), "{page}");
    later(&mut m);
    as_seat(&uac(), brief());
    let seat: SeatAddress = parsed(&format!("sentinel@maykr/{task}"));
    let assign = Verb::Assign {
        bead: task.clone(),
        seat: seat.clone(),
    };
    as_seat(&uac(), assign);
    as_seat(&uac(), report(Report::Done { head: None }));
    later(&mut m);
    as_seat(&seat, brief());
    let head = Some(parsed(&"a".repeat(40)));
    as_seat(&seat, report(Report::Done { head }));
    later(&mut m);
    as_seat(&uac(), brief());
    let land = || Verb::Land {
        bead: task.clone(),
        failed: None,
    };
    let Reply::Landing { landing, .. } = as_seat(&uac(), land()) else {
        panic!("no landing");
    };
    let Landing::May(may) = landing else {
        panic!("it may land: {landing:?}");
    };
    let mut forge = factory.projects.forge(&project);
    assert_eq!(forge.land(&may, &mut || true), Ok(Put::Done));
    as_seat(&uac(), land());
    as_seat(&uac(), report(Report::Done { head: None }));
    let page = later(&mut m);
    assert!(page.contains("✓ closed · epic"), "{page}");
    assert_eq!(store.show(&task).unwrap().state, BeadState::Closed);
    assert_eq!(forge.landings().len(), 1);
}

/// Hold reaches everything below, and the browser says whose session it
/// stops before the Slayer says yes. Taking it off leaves the go.
#[test]
fn a_hold_and_its_end_leave_the_go_as_it_was() {
    let mut m = working();
    let (one, mission) = (m.one.clone(), m.mission.clone());
    let preview = m.desk.press("wh");
    // The first line is what is at work: `h` acts on the line selected.
    assert!(preview.contains("Hold on"), "{preview}");
    m.desk.key(ratatui::crossterm::event::KeyCode::Esc);
    m.desk.select(&mission);
    let preview = m.desk.press("h");
    let stops = format!("stops the session of sentinel@maykr/{one}");
    assert!(preview.contains(&stops), "{preview}");
    let screen = m.desk.press("y");
    let held = super::between(&screen, "Held", "Without a go");
    for title in ["Ship the skeleton", "Add the workspace", "Add the check"] {
        assert!(held.contains(title), "{screen}");
    }
    m.desk.select(&mission);
    m.desk.press("H");
    let screen = m.desk.press("y");
    assert!(!screen.contains("Held"), "{screen}");
    let store = m.desk.factory.store("maykr");
    let labels = store.show(&mission).unwrap().labels;
    assert_eq!(labels.into_iter().collect::<Vec<_>>(), ["steer:go"]);
    // And the go is taken back by its own key.
    m.desk.select(&mission);
    m.desk.press("G");
    let screen = m.desk.press("y");
    assert!(screen.contains("Without a go"), "{screen}");
    assert!(store.show(&mission).unwrap().labels.is_empty());
}

/// The Mission has a go, and a Sentinel works on its first task.
pub(super) fn working() -> Mission {
    let mut m = mission();
    m.desk.press("w");
    m.desk.select(&m.mission.clone());
    m.desk.press("gy");
    let factory = m.desk.factory.clone();
    let token = m.desk.login.borrow().clone();
    let seat: maykr_core::SeatAddress = parsed(&format!("sentinel@maykr/{}", m.one));
    let assign = Verb::Assign {
        bead: m.one.clone(),
        seat: seat.clone(),
    };
    factory.call_as(token.as_deref(), None, assign).unwrap();
    factory.beat();
    let session = factory.session(&seat).expect("the Sentinel was woken");
    let brief = Verb::Brief { summon: None };
    factory.call_as(Some(&session), None, brief).unwrap();
    let screen = m.desk.pass(2);
    let at_work = super::between(&screen, "At work", "May run");
    assert!(at_work.contains("Add the workspace"), "{screen}");
    m.desk.press("b");
    m
}

/// Between the preview and the yes the Mission changed: nothing is
/// applied, the new preview is shown and wants a yes of its own.
#[test]
fn a_go_is_for_what_was_shown_and_for_nothing_else() {
    let mut m = mission();
    m.desk.press("w");
    m.desk.select(&m.mission.clone());
    m.desk.press("g");
    let retitled = BeadUpdate::new().title("Ship something else");
    let mut store = m.desk.factory.store("maykr");
    let now = m.desk.factory.now();
    store
        .update(&Actor::Slayer, &m.mission, retitled, now)
        .unwrap();
    let screen = m.desk.press("y");
    assert!(screen.contains("It has changed since"), "{screen}");
    assert!(screen.contains("Ship something else"), "{screen}");
    assert!(store.show(&m.mission).unwrap().labels.is_empty());
    let screen = m.desk.press("y");
    assert!(screen.contains("Go is on"), "{screen}");
    assert!(store.show(&m.mission).unwrap().labels.contains("steer:go"));
}

/// No key but `y` applies, and none does before the whole preview was on
/// the screen.
#[test]
fn a_long_preview_is_read_to_its_end_before_it_is_applied() {
    let mut m = mission();
    m.desk.size = (60, 12);
    m.desk.press("w");
    m.desk.select(&m.mission.clone());
    let screen = m.desk.press("g");
    assert!(screen.contains("read to the end"), "{screen}");
    m.desk.press("y");
    m.desk.enter();
    let store = m.desk.factory.store("maykr");
    assert!(store.show(&m.mission).unwrap().labels.is_empty());
    for _ in 0..30 {
        m.desk.key(ratatui::crossterm::event::KeyCode::Down);
    }
    m.desk.press("y");
    assert!(store.show(&m.mission).unwrap().labels.contains("steer:go"));
}

/// The Slayer turned away from one preview and asked for another. What
/// comes late for the first is not shown as the second.
#[test]
fn a_late_preview_is_not_taken_for_another_one() {
    let mut m = mission();
    m.desk.select(&m.one.clone());
    m.desk.hud.key(KeyCode::Char('g'));
    let first = m.desk.hud.write().unwrap();
    m.desk.hud.key(KeyCode::Esc);
    m.desk.hud.key(KeyCode::Down);
    m.desk.hud.key(KeyCode::Char('h'));
    let second = m.desk.hud.write().unwrap();
    let told = m.desk.source.answer(first);
    m.desk.hud.told(told);
    let screen = m.desk.screen();
    assert!(!screen.contains("y do it"), "{screen}");
    m.desk.hud.key(KeyCode::Char('y'));
    assert!(m.desk.hud.write().is_none(), "nothing is sent");
    let told = m.desk.source.answer(second);
    m.desk.hud.told(told);
    let screen = m.desk.screen();
    assert!(screen.contains("y do it"), "{screen}");
    m.desk.press("y");
    let store = m.desk.factory.store("maykr");
    assert!(store.show(&m.one).unwrap().labels.is_empty());
    let held = store.show(&m.two).unwrap().labels;
    assert!(held.contains("steer:hold"), "{held:?}");
}
