//! The HUD and the CLI say the same. One made-up Project with a mission in every state and every
//! section is given to both, over the same daemon: what the HUD draws on its screen is read as
//! text and held against what `maykr board` and `maykr show` print. Neither is asked through
//! `maykr-view`: the test fails when one of the two is changed alone.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::str::FromStr;
use std::time::Duration;

use maykr_api::{
    Api, Credentials, Envelope, InMemory, Reply, Request, Response, Settings, Tokens, Transport,
    TransportError, Verb,
};
use maykr_cli::{Env, TOKEN_ENV};
use maykr_core::agreed::{MARK, fingerprint};
use maykr_core::rule::SeatScope;
use maykr_core::steering::Action;
use maykr_core::{
    Actor, BeadId, BeadKind, BeadStore, BeadUpdate, BlockedOn, InboxKind, LaunchSpec, Mux, NewBead,
    ParseError, ProgramStatus, SeatAddress, SummonId, Timestamp,
};
use maykr_engine::{Config, DEFAULT_MAX_HOPS, RoleConfig};
use maykr_hud::{Daemon, Hud, Source, draw};
use maykr_testkit::{FakeProjects, FakeProof, FakeTokens, SharedBeadStore};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::KeyCode;
use serde_json::Value;

const NOW: Timestamp = Timestamp::from_unix_millis(1_798_000_000_000);

/// What the HUD draws for each state, and the word the CLI has for it.
const STATES: [(&str, &str); 10] = [
    ("\u{f256}", "waits for you"),
    ("✗", "failed"),
    ("●", "works"),
    ("○", "ready"),
    ("◐", "waits"),
    ("·", "new"),
    ("\u{f0717}", "on hold"),
    ("?", "unclear"),
    ("\u{f01ee}", "notice"),
    ("✓", "done"),
];

fn parsed<T: FromStr<Err = ParseError>>(text: &str) -> T {
    text.parse().unwrap_or_else(|e| panic!("{text:?}: {e}"))
}

fn config() -> Config {
    let role = |arena: &str, scope, claims| RoleConfig {
        arena: parsed(arena),
        scope,
        claims,
        model: Default::default(),
        tiers: None,
    };
    Config {
        project: parsed("maykr"),
        roles: BTreeMap::from([
            (parsed("pm"), role("ganymede", SeatScope::Project, false)),
            (parsed("uac"), role("ganymede", SeatScope::Project, false)),
            (parsed("sentinel"), role("triton", SeatScope::Bead, true)),
        ]),
        cap: 9,
        receipt_deadline: Duration::from_secs(60),
        lease: Duration::from_secs(3600),
        max_starts: 3,
        max_hops: DEFAULT_MAX_HOPS,
        hold_deadline: Duration::from_secs(120),
        silent_after: Duration::ZERO,
        not_arrived: maykr_engine::DEFAULT_NOT_ARRIVED.to_owned(),
        new_summon: maykr_engine::DEFAULT_NEW_SUMMON.to_owned(),
    }
}

/// A daemon in memory, built anew for every call.
#[derive(Clone)]
struct Wire {
    projects: FakeProjects,
    tokens: FakeTokens,
    proof: FakeProof,
    /// The name of every verb that was asked.
    asked: Rc<RefCell<Vec<&'static str>>>,
}

impl Transport for Wire {
    fn call(&mut self, envelope: &Envelope) -> Result<Response, TransportError> {
        self.asked.borrow_mut().push(envelope.request.verb.name());
        let mut api = self.api();
        InMemory::new(|request: &Request, who: &Credentials| api.handle(request, who, NOW))
            .call(envelope)
    }
}

impl Wire {
    fn api(&self) -> Api<FakeProjects, FakeTokens, FakeProof> {
        Api::new(
            self.projects.clone(),
            self.tokens.clone(),
            self.proof.clone(),
            Settings::default(),
        )
    }

    fn ask(&self, token: Option<&str>, verb: Verb) -> Reply {
        let who = Credentials {
            token: token.map(str::to_owned),
            ..Credentials::none()
        };
        let said = self.api().handle(&Request::new(verb), &who, NOW);
        said.into_result().unwrap()
    }
}

struct World {
    wire: Wire,
    /// The login of the Slayer.
    slayer: String,
    /// The Session of a Sentinel of the Project.
    session: String,
    ids: BTreeMap<&'static str, BeadId>,
}

impl World {
    fn store(&self) -> SharedBeadStore {
        self.wire.projects.store(&parsed("maykr"))
    }

    fn add(&mut self, kind: BeadKind, title: &'static str, above: Option<&str>) -> BeadId {
        let mut new = NewBead::new(kind, title);
        new.parent = above.map(|above| self.ids[above].clone());
        let bead = self.store().create(&Actor::Slayer, new, NOW).unwrap();
        self.ids.insert(title, bead.clone());
        bead
    }

    fn write(&self, bead: &str, update: BeadUpdate) {
        let bead = &self.ids[bead];
        (self.store().update(&Actor::Slayer, bead, update, NOW)).unwrap();
    }

    /// The texts of it and everything below say all there is to say.
    fn plans(&self, beads: &[&str]) {
        for bead in beads {
            let update = BeadUpdate::new()
                .acceptance("It is there.")
                .set_metadata("plan.what", "All of it.")
                .set_metadata("plan.not-in", "Nothing.")
                .set_metadata("plan.risk", "None.");
            self.write(bead, update);
        }
    }

    fn agrees(&self, beads: &[&str]) {
        for bead in beads {
            let held = self.store().show(&self.ids[bead]).unwrap();
            let text = fingerprint(&held.title, &held.description, &held.acceptance);
            self.write(bead, BeadUpdate::new().set_metadata(MARK, text));
        }
    }

    fn steer(&self, action: Action, bead: &str) {
        let bead = self.ids[bead].clone();
        let Reply::Preview(preview) =
            (self.wire).ask(Some(&self.slayer), Verb::Preview { action, bead })
        else {
            panic!("no preview");
        };
        let token = preview.token.clone();
        self.wire.ask(Some(&self.slayer), Verb::Apply { token });
    }

    fn assign(&self, bead: &str, role: &str) -> SeatAddress {
        let id = &self.ids[bead];
        let seat = match role {
            "sentinel" => parsed(&format!("sentinel@maykr/{id}")),
            role => parsed(&format!("{role}@maykr")),
        };
        (self.store().assign(&Actor::Slayer, id, &seat, NOW)).unwrap();
        seat
    }

    /// A session of the seat runs and says this of itself.
    fn runs(&self, seat: &SeatAddress, bead: &str, says: ProgramStatus) -> SummonId {
        let id: SummonId = parsed(&format!("45:r4-assign:{seat}"));
        let arena = self.wire.projects.config(&seat.project).roles[&seat.role]
            .arena
            .clone();
        let mut mux = self.wire.projects.mux();
        let spec = LaunchSpec::for_summon(&id, &self.ids[bead]);
        mux.start(&arena, &id, &spec).unwrap();
        mux.report(&arena, &id, says);
        id
    }

    fn asks(&mut self, question: &'static str, about: &str, who: &str) {
        let decision = self.add(BeadKind::Decision, question, Some(about));
        self.write(question, BeadUpdate::new().set_metadata("reply-to", who));
        (self
            .store()
            .add_label(&Actor::Daemon, &decision, "inbox", NOW))
        .unwrap();
    }

    fn notes(&self, bead: &str, text: &str) {
        let entry = format!("{}: {text}", InboxKind::Notice);
        self.write(bead, BeadUpdate::new().set_metadata("inbox.1", entry));
        let bead = &self.ids[bead];
        (self.store().add_label(&Actor::Daemon, bead, "inbox", NOW)).unwrap();
    }

    fn close(&self, bead: &str) {
        (self.store().close(&Actor::Slayer, &self.ids[bead], NOW)).unwrap();
    }

    /// What a command prints, as JSON.
    fn cli(&self, token: &str, line: &[&str]) -> Value {
        let mut args = vec!["--json".to_owned()];
        args.extend(line.iter().map(|arg| (*arg).to_owned()));
        let env = Env::new("maykr").with(TOKEN_ENV, token);
        let out = maykr_cli::run(&args, &env, &mut self.wire.clone());
        assert_eq!(out.code, 0, "{line:?}: {}", out.stdout);
        serde_json::from_str(&out.stdout).unwrap_or_else(|e| panic!("{e}: {}", out.stdout))
    }

    fn hud(&self) -> Screen {
        let token = self.slayer.clone();
        let mut hud = Hud::new(Some(parsed("maykr")), NOW);
        hud.in_layer(None, Vec::new());
        let source = Daemon::new(self.wire.clone(), move || Ok(Some(token.clone())));
        let mut screen = Screen {
            hud,
            source: Box::new(source),
        };
        screen.settle();
        screen
    }
}

struct Screen {
    hud: Hud,
    source: Box<dyn Source>,
}

impl Screen {
    fn settle(&mut self) {
        for _ in 0..200 {
            self.hud.tick(NOW);
            let Some(ask) = self.hud.write().or_else(|| self.hud.read()) else {
                return;
            };
            let told = self.source.answer(ask);
            self.hud.told(told);
        }
        panic!("the HUD never stops asking");
    }

    /// What is on the screen, so wide that nothing is cut.
    fn text(&mut self) -> String {
        let (width, height) = (400, 200);
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        let mut seen = None;
        terminal
            .draw(|frame| seen = Some(draw(frame, &self.hud)))
            .unwrap();
        self.hud.seen(seen.unwrap());
        let buffer = terminal.backend().buffer().clone();
        let rows = buffer.content.chunks(usize::from(width));
        let row = |row: &[ratatui::buffer::Cell]| {
            let row: String = row.iter().map(ratatui::buffer::Cell::symbol).collect();
            row.trim_end().to_owned()
        };
        rows.map(row).collect::<Vec<_>>().join("\n")
    }

    fn press(&mut self, key: KeyCode) {
        self.hud.key(key);
        self.settle();
    }

    /// The page of a mission or a single task.
    fn page(&mut self, bead: &BeadId) -> String {
        self.press(KeyCode::Home);
        for _ in 0..60 {
            if self.hud.bead().is_some_and(|(_, at)| at == *bead) {
                self.press(KeyCode::Enter);
                let text = self.text();
                self.press(KeyCode::Esc);
                return text;
            }
            self.press(KeyCode::Down);
        }
        panic!("{bead} cannot be reached:\n{}", self.text());
    }
}

/// A mission in every state and in every section, and each thing that can be next.
fn world() -> World {
    let projects = FakeProjects::new(config());
    let wire = Wire {
        projects,
        tokens: FakeTokens::new(),
        proof: FakeProof::new("the Slayer's key"),
        asked: Rc::default(),
    };
    let Reply::Challenge { challenge, .. } = wire.ask(None, Verb::Challenge {}) else {
        panic!("no challenge");
    };
    let login = Verb::Login {
        proof: wire.proof.sign(&challenge),
        challenge,
        device: None,
    };
    let Reply::Session { token: slayer } = wire.ask(None, login) else {
        panic!("no login");
    };
    let project = parsed("maykr");
    wire.ask(Some(&slayer), Verb::ProjectAdd { project });
    let mut w = World {
        wire,
        slayer,
        session: String::new(),
        ids: BTreeMap::new(),
    };
    use BeadKind::{Epic, Idea, Task};

    // Engaged: a question, a failed agent, one at work, one that waits, one that could begin.
    w.add(Epic, "Asked mission", None);
    w.add(Task, "Asked task", Some("Asked mission"));
    w.steer(Action::Go, "Asked mission");
    w.asks("Left or right?", "Asked mission", "uac@maykr");
    w.add(Epic, "Failed mission", None);
    w.add(Task, "Failed task", Some("Failed mission"));
    w.steer(Action::Go, "Failed mission");
    let seat = w.assign("Failed task", "sentinel");
    w.runs(&seat, "Failed task", ProgramStatus::Error);
    w.add(Epic, "Working mission", None);
    w.add(Task, "Working task", Some("Working mission"));
    w.add(Task, "Done task", Some("Working mission"));
    w.add(Task, "Later task", Some("Working mission"));
    w.steer(Action::Go, "Working mission");
    let seat = w.assign("Working task", "sentinel");
    w.runs(&seat, "Working task", ProgramStatus::Working);
    w.close("Done task");
    let (later, first) = (&w.ids["Later task"], &w.ids["Working task"]);
    (w.store().add_dependency(&Actor::Slayer, later, first, NOW)).unwrap();
    let sitrep = BeadUpdate::new()
        .set_metadata("sitrep.at", NOW.unix_millis().to_string())
        .set_metadata("sitrep.count", "0/3")
        .set_metadata("sitrep.now", "The model is built.");
    w.write("Working mission", sitrep);
    w.add(Epic, "Waiting mission", None);
    w.add(Task, "Waiting task", Some("Waiting mission"));
    w.steer(Action::Go, "Waiting mission");
    let (waiting, on) = (&w.ids["Waiting mission"], &w.ids["Working mission"]);
    (w.store().add_dependency(&Actor::Slayer, waiting, on, NOW)).unwrap();
    w.add(Epic, "Ready mission", None);
    w.add(Task, "Ready task", Some("Ready mission"));
    w.steer(Action::Go, "Ready mission");

    // Planning: nothing agreed, all agreed, a text changed since, gaps, no plan, on hold, a note.
    for (mission, task) in [
        ("New mission", "New task"),
        ("Agreed mission", "Agreed task"),
        ("Changed mission", "Changed task"),
        ("Held mission", "Held task"),
    ] {
        w.add(Epic, mission, None);
        w.add(Task, task, Some(mission));
        w.plans(&[mission, task]);
    }
    w.agrees(&["Agreed mission", "Agreed task"]);
    w.agrees(&["Changed mission", "Changed task"]);
    w.write("Changed task", BeadUpdate::new().description("More."));
    w.steer(Action::Hold, "Held mission");
    w.add(Epic, "Patchy mission", None);
    w.add(Task, "Patchy task", Some("Patchy mission"));
    w.agrees(&["Patchy mission", "Patchy task"]);
    w.add(Idea, "Bare idea", None);
    w.add(Epic, "Noted mission", None);
    w.notes("Noted mission", "uac@maykr: The plan is cut.");
    // Its pm was opened to talk, and its state is not known of another.
    w.add(Epic, "Talked mission", None);
    w.assign("Talked mission", "pm");
    let pm = parsed("pm@maykr");
    w.runs(
        &pm,
        "Talked mission",
        ProgramStatus::Blocked(BlockedOn::Question),
    );
    w.add(Epic, "Unclear mission", None);
    w.assign("Unclear mission", "uac");
    let uac = parsed("uac@maykr");
    w.runs(&uac, "Unclear mission", ProgramStatus::Unknown);

    // Single tasks, and what is done.
    w.add(Task, "Alone new", None);
    w.add(Task, "Alone agreed", None);
    w.plans(&["Alone agreed"]);
    w.agrees(&["Alone agreed"]);
    w.add(Task, "Alone ready", None);
    w.steer(Action::Go, "Alone ready");
    w.add(Epic, "Cleared mission", None);
    w.add(Task, "Cleared task", Some("Cleared mission"));
    w.close("Cleared task");
    w.close("Cleared mission");

    // The Session that asks is one of a bead of its own.
    let seat = "Working task";
    let id: SummonId = parsed(&format!("45:r4-assign:sentinel@maykr/{}", w.ids[seat]));
    let minted = w.wire.tokens.mint_session(id.seat(), &id).unwrap();
    w.session = minted.token;
    w
}

/// A text of the CLI with the seats as the HUD calls them: by a symbol or the role, where the CLI
/// has the whole address, for a command takes that.
fn drawn(text: &str) -> String {
    let text = text.replace("sentinel@maykr/", "\u{f0493} ");
    text.replace("uac@maykr", "u▲c").replace("pm@maykr", "pm")
}

fn said<'a>(value: &'a Value, key: &str) -> &'a str {
    let said = value[key].as_str();
    said.unwrap_or_else(|| panic!("no {key}: {value}"))
}

/// What the lines of the HUD say of each mission: section, state, progress, next.
fn lines(text: &str, titles: &BTreeSet<String>) -> BTreeMap<String, [String; 5]> {
    let mut section = String::new();
    let mut found = BTreeMap::new();
    for line in text.lines().skip(1) {
        for name in ["ENGAGED", "PLANNING", "SKIRMISHES", "CLEARED"] {
            if line.starts_with(&format!(" {name}")) {
                section = name.to_owned();
            }
        }
        let Some(title) = titles.iter().find(|title| line.contains(*title)) else {
            continue;
        };
        let (front, rest) = line.split_once(title.as_str()).unwrap();
        let mark = front.chars().nth(2).unwrap().to_string();
        let state = STATES.iter().find(|(symbol, _)| *symbol == mark);
        let state = state.unwrap_or_else(|| panic!("no state {mark:?}: {line}"));
        let noted = front.starts_with('\u{f01ee}');
        // The columns behind the title stand apart.
        let rest = rest.trim_matches(['█', '░', ' ']);
        let (done, rest) = match rest.split_once(' ') {
            Some((done, rest)) if done.contains('/') => (done, rest.trim_start()),
            _ => ("", rest),
        };
        let next = rest.split("  ").next().unwrap_or_default().trim_end();
        let says = [
            section.clone(),
            state.1.to_owned(),
            done.to_owned(),
            next.to_owned(),
            if noted { "noted" } else { "" }.to_owned(),
        ];
        found.insert(title.clone(), says);
    }
    found
}

fn boarded(board: &Value) -> BTreeMap<String, [String; 5]> {
    let missions = board["missions"].as_array().expect("missions");
    let line = |mission: &Value| {
        // The HUD has the bar only for what is engaged.
        let bar = said(mission, "section") == "ENGAGED" && mission["of"] != 0;
        let done = format!("{}/{}", mission["done"], mission["of"]);
        let says = [
            said(mission, "section").to_owned(),
            said(mission, "state").to_owned(),
            if bar { done } else { String::new() },
            drawn(said(mission, "next")),
            if mission["notice"] == true {
                "noted"
            } else {
                ""
            }
            .to_owned(),
        ];
        (said(mission, "title").to_owned(), says)
    };
    missions.iter().map(line).collect()
}

const ALL: [&str; 3] = ["board", "--cleared", "--single"];

#[test]
fn the_board_and_the_screen_say_the_same_of_every_mission() {
    let w = world();
    let board = w.cli(&w.slayer, &ALL);
    let boarded = boarded(&board);
    let titles: BTreeSet<String> = boarded.keys().cloned().collect();
    let mut hud = w.hud();
    // What is done, and then the single tasks.
    hud.press(KeyCode::Char('s'));
    hud.press(KeyCode::End);
    let mut on_screen = lines(&hud.text(), &titles);
    for _ in 0..60 {
        if on_screen.len() == titles.len() {
            break;
        }
        hud.press(KeyCode::Up);
        if hud.hud.bead().is_none() {
            hud.press(KeyCode::Enter);
        }
        on_screen = lines(&hud.text(), &titles);
    }
    let text = hud.text();
    for (title, says) in &boarded {
        assert_eq!(on_screen.get(title), Some(says), "{title}:\n{text}");
    }

    // The Project has every state and every section, or the test shows less than it says.
    let has = |at: usize| -> BTreeSet<&str> {
        let all = boarded.values().map(|says| says[at].as_str());
        all.collect()
    };
    let sections = BTreeSet::from(["CLEARED", "ENGAGED", "PLANNING", "SKIRMISHES"]);
    assert_eq!(has(0), sections);
    let states = STATES.iter().map(|(_, word)| *word);
    // A notice on the card of the Project has a test of its own.
    let states: BTreeSet<&str> = states.filter(|word| *word != "notice").collect();
    assert_eq!(has(1), states);
}

#[test]
fn a_session_is_told_what_the_slayer_is() {
    let w = world();
    let mut slayer = w.cli(&w.slayer, &ALL);
    let mut session = w.cli(&w.session, &ALL);
    for board in [&mut slayer, &mut session] {
        board.as_object_mut().unwrap().remove("you");
    }
    assert_eq!(slayer, session);
}

#[test]
fn a_notice_on_the_card_of_the_project_is_on_both() {
    let mut w = world();
    let Reply::Beads { beads, .. } = w.wire.ask(
        Some(&w.slayer),
        Verb::List {
            kind: Some(BeadKind::Tracker),
            state: None,
            label: None,
            parent: None,
            assigned: None,
            steering: false,
            limit: None,
        },
    ) else {
        panic!("no list");
    };
    let card = beads[0].clone();
    w.ids.insert("card", card.id);
    w.notes("card", "The night is over.");
    let boarded = boarded(&w.cli(&w.slayer, &ALL));
    let says = &boarded[&card.title];
    assert_eq!(says[1], "notice");
    let titles = BTreeSet::from([card.title.clone()]);
    let on_screen = lines(&w.hud().text(), &titles);
    assert_eq!(on_screen[&card.title][1..4], says[1..4]);
}

#[test]
fn show_says_of_a_mission_what_its_page_says() {
    let w = world();
    let mut hud = w.hud();
    hud.press(KeyCode::Char('s'));
    let boarded = boarded(&w.cli(&w.slayer, &["board", "--cleared"]));
    for title in boarded.keys() {
        let bead = &w.ids[title.as_str()];
        let page = hud.page(bead);
        let flat = page.split_whitespace().collect::<Vec<_>>().join(" ");
        let shown = w.cli(&w.slayer, &["show", bead.as_str()]);
        let says = &shown["page"];
        let holds = |text: &str| {
            let text = drawn(text);
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(
                flat.contains(&text),
                "{title}: no {text:?} on\n{page}\n{says}"
            );
        };
        holds(said(says, "phase"));
        let call = says["call"].as_array().expect("calls");
        assert_eq!(
            !call.is_empty(),
            page.contains("YOUR CALL"),
            "{title}:\n{page}"
        );
        for call in call {
            holds(call.as_str().unwrap());
        }
        let lacks = says["lacks"].as_array().expect("what it lacks");
        for lack in lacks {
            holds(&format!("⚠ {}", lack.as_str().unwrap()));
        }
        assert_eq!(page.matches('⚠').count(), lacks.len(), "{title}:\n{page}");
        // The state is told on the page by the phase and on the list by its word: the board and
        // the page of the CLI have one.
        assert_eq!(said(says, "state"), boarded[title][1], "{title}");
        assert_eq!(drawn(said(says, "next")), boarded[title][3], "{title}");
        if page.contains("SITREP") && says["of"] != 0 {
            holds(&format!("{}/{}", says["done"], says["of"]));
        }
        if let Some(since) = says["sitrep"]["done_since"].as_u64().filter(|n| *n > 0) {
            holds(&format!("since then {since} task"));
        }
        let tasks = says["tasks"].as_array().expect("tasks");
        for task in tasks {
            let name = said(task, "title");
            let line = page.lines().find(|line| {
                let front = line.split_once(name).map(|(front, _)| front.trim());
                front.is_some_and(|front| front.ends_with(said(task, "short")))
            });
            let line = line.unwrap_or_else(|| panic!("no line of {name}:\n{page}"));
            let symbol = STATES.iter().find(|(_, word)| *word == said(task, "state"));
            assert!(line.contains(symbol.unwrap().0), "{line}: {task}");
            assert!(line.contains(&drawn(said(task, "next"))), "{line}: {task}");
        }
    }
}

#[test]
fn what_is_agreed_to_is_told_by_its_own_word() {
    let w = world();
    let agreed = |title: &str| {
        let shown = w.cli(&w.slayer, &["show", w.ids[title].as_str()]);
        said(&shown["page"], "agreed").to_owned()
    };
    assert_eq!(agreed("Agreed mission"), "yes");
    assert_eq!(agreed("New mission"), "no");
    assert_eq!(agreed("Changed mission"), "changed since");
    assert_eq!(agreed("Alone agreed"), "yes");
}

#[test]
fn texts_are_read_up_to_a_bound_and_what_is_not_read_makes_no_claim() {
    let w = world();
    w.wire.asked.borrow_mut().clear();
    let board = w.cli(&w.slayer, &["board", "--texts", "3"]);
    let shows = |w: &World| {
        let asked = w.wire.asked.borrow();
        asked.iter().filter(|verb| **verb == "show").count()
    };
    assert_eq!(shows(&w), 3);
    let missions = board["missions"].as_array().unwrap();
    let unread: Vec<&Value> = (missions.iter())
        .filter(|mission| mission["agreed"] == "not read")
        .collect();
    assert!(!unread.is_empty(), "{board}");
    for mission in unread {
        let next = said(mission, "next");
        for claim in ["ready for", "discussed", "changed", "gaps"] {
            assert!(!next.contains(claim), "{mission}");
        }
    }
    assert!(!board["texts_not_read"].as_array().unwrap().is_empty());
}
