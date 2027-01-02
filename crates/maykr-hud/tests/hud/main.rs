//! The browser without a terminal: its state and its data layer against
//! the engine over the fakes, behind the API in memory. What the Slayer
//! would see is drawn into a buffer and read as text.

mod boxes;
mod newer;
mod newproject;
mod opens;
mod orders;
mod sessions;
mod stale;
mod steers;
mod truth;
mod views;
mod words;
mod writes;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::str::FromStr;
use std::time::Duration;

use maykr_api::{
    Api, ApiError, Credentials, Envelope, ErrorCode, InMemory, Reply, Request, Response, Settings,
    Transport, TransportError, Verb,
};
use maykr_core::rule::SeatScope;
use maykr_core::{
    Actor, BeadId, BeadKind, BeadStore, Change, ChangeSeq, LedgerState, Mux, NewBead, ParseError,
    ProjectKey, SeatAddress, Timestamp,
};
use maykr_engine::{Config, DEFAULT_MAX_HOPS, RoleConfig};
use maykr_hud::{Daemon, Hud, Source, draw};
use maykr_testkit::{FakeProjects, FakeProof, FakeTokens, SharedBeadStore};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::KeyCode;

const T0: u64 = 1_798_000_000_000;

fn parsed<T: FromStr<Err = ParseError>>(text: &str) -> T {
    text.parse().unwrap_or_else(|e| panic!("{text:?}: {e}"))
}

fn uac() -> SeatAddress {
    parsed("uac@maykr")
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
        cap: 3,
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

/// What is wrong with the way to the daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fault {
    /// Nobody is there: the request was not carried out.
    Gone,
    /// The request was carried out and the answer is lost.
    AnswerLost,
}

/// A daemon in memory, built anew for every call, and the way to it.
#[derive(Clone)]
struct Factory {
    projects: FakeProjects,
    tokens: FakeTokens,
    proof: FakeProof,
    /// Seconds since `T0`.
    clock: Rc<Cell<u64>>,
    fault: Rc<Cell<Option<Fault>>>,
    /// What the daemon refuses the browser, by the name of the verb: in the
    /// words of the test, whatever the daemon behind it says or will say.
    refuses: Rc<RefCell<BTreeMap<&'static str, ApiError>>>,
    /// The name of every verb that was asked, in order.
    asked: Rc<RefCell<Vec<&'static str>>>,
}

impl Transport for Factory {
    fn call(&mut self, envelope: &Envelope) -> Result<Response, TransportError> {
        let lost = || {
            Err(TransportError::Unreachable {
                reason: "unix:/run/d.sock: nobody listens".to_owned(),
            })
        };
        if self.fault.get() == Some(Fault::Gone) {
            return lost();
        }
        self.asked.borrow_mut().push(envelope.request.verb.name());
        let mut api = self.api();
        let now = self.now();
        let mut wire =
            InMemory::new(|request: &Request, who: &Credentials| api.handle(request, who, now));
        let refused = self.refuses.borrow();
        let answer = match refused.get(envelope.request.verb.name()) {
            Some(error) => Ok(Response::Refused(error.clone())),
            None => wire.call(envelope),
        };
        if self.fault.get() == Some(Fault::AnswerLost) {
            return lost();
        }
        answer
    }
}

impl Factory {
    fn new() -> Self {
        Self {
            projects: FakeProjects::new(config()),
            tokens: FakeTokens::new(),
            proof: FakeProof::new("the Slayer's key"),
            clock: Rc::default(),
            fault: Rc::default(),
            refuses: Rc::default(),
            asked: Rc::default(),
        }
    }

    /// From now on the browser is refused this verb, in these words.
    fn refuse(&self, verb: &'static str, code: ErrorCode, message: &str) {
        let error = ApiError::new(code, message);
        self.refuses.borrow_mut().insert(verb, error);
    }

    /// The daemon behind it answers again.
    fn refuse_nothing(&self) {
        self.refuses.borrow_mut().clear();
    }

    fn api(&self) -> Api<FakeProjects, FakeTokens, FakeProof> {
        Api::new(
            self.projects.clone(),
            self.tokens.clone(),
            self.proof.clone(),
            Settings::default(),
        )
    }

    fn now(&self) -> Timestamp {
        Timestamp::from_unix_millis(T0 + self.clock.get() * 1000)
    }

    fn call_as(
        &self,
        token: Option<&str>,
        project: Option<&str>,
        verb: Verb,
    ) -> Result<Reply, ApiError> {
        let who = Credentials {
            token: token.map(str::to_owned),
            ..Credentials::none()
        };
        let mut request = Request::new(verb);
        request.project = project.map(parsed);
        self.api().handle(&request, &who, self.now()).into_result()
    }

    /// The Slayer proves who they are; gives the token of the login.
    fn login(&self) -> String {
        let Ok(Reply::Challenge { challenge, .. }) = self.call_as(None, None, Verb::Challenge {})
        else {
            panic!("no challenge");
        };
        let login = Verb::Login {
            proof: self.proof.sign(&challenge),
            challenge,
            device: None,
        };
        match self.call_as(None, None, login) {
            Ok(Reply::Session { token }) => token,
            other => panic!("no login: {other:?}"),
        }
    }

    fn add_project(&self, token: &str, key: &str) -> BeadId {
        let project = parsed(key);
        match self.call_as(Some(token), None, Verb::ProjectAdd { project }) {
            Ok(Reply::ProjectAdded { tracker, .. }) => tracker,
            other => panic!("no project: {other:?}"),
        }
    }

    fn store(&self, project: &str) -> SharedBeadStore {
        self.projects.store(&parsed(project))
    }

    fn changes(&self) -> Vec<Change> {
        self.store("maykr").changes_since(ChangeSeq(0)).unwrap()
    }

    /// The daemon's clock ticks once.
    fn beat(&self) {
        for (project, done) in self.api().beat(self.now()).projects {
            done.unwrap_or_else(|error| panic!("{project}: {error}"));
        }
    }

    /// The token of the session that runs for a seat, if one runs.
    fn session(&self, seat: &SeatAddress) -> Option<String> {
        let config = self.projects.config(&seat.project);
        let sessions = self
            .projects
            .mux()
            .list(&config.roles[&seat.role].arena)
            .ok()?;
        let mut sessions = sessions.into_iter();
        let fills = |s: &maykr_core::Session| s.running && s.spec.seat == *seat;
        self.tokens.token_of(&sessions.find(fills)?.id)
    }
}

/// The browser on a device of the Slayer's, and the daemon it asks.
struct Desk {
    factory: Factory,
    hud: Hud,
    source: Box<dyn Source>,
    /// The login of the device.
    login: Rc<RefCell<Option<String>>>,
    size: (u16, u16),
}

/// The Project `maykr`: the epic `mission` with the tasks `one` and `two`
/// below it, and no go yet.
struct Mission {
    desk: Desk,
    tracker: BeadId,
    mission: BeadId,
    one: BeadId,
    two: BeadId,
}

impl Desk {
    fn over(factory: Factory, token: Option<String>, project: Option<&str>) -> Self {
        let login = Rc::new(RefCell::new(token));
        let held = Rc::clone(&login);
        let source = Daemon::new(factory.clone(), move || Ok(held.borrow().clone()));
        let hud = Hud::new(project.map(parsed), factory.now());
        Self {
            factory,
            hud,
            source: Box::new(source),
            login,
            size: (120, 40),
        }
    }

    /// A second browser on the same daemon.
    fn another(&self) -> Self {
        let token = self.login.borrow().clone();
        let mut desk = Self::over(self.factory.clone(), token, Some("maykr"));
        desk.settle();
        desk
    }

    /// Everything the browser asks now is answered, until it asks nothing
    /// more. Gives what is on the screen then.
    fn settle(&mut self) -> String {
        for _ in 0..50 {
            self.hud.tick(self.factory.now());
            let Some(ask) = self.hud.write().or_else(|| self.hud.read()) else {
                return self.screen();
            };
            let told = self.source.answer(ask);
            self.hud.told(told);
        }
        panic!("the browser never stops asking:\n{}", self.screen());
    }

    /// Draws the browser once, as the loop around it does.
    fn drawn(&mut self) -> Buffer {
        let (width, height) = self.size;
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        let mut seen = None;
        terminal
            .draw(|frame| seen = Some(draw(frame, &self.hud)))
            .unwrap();
        self.hud.seen(seen.unwrap());
        terminal.backend().buffer().clone()
    }

    fn screen(&mut self) -> String {
        let buffer = self.drawn();
        let rows = buffer.content.chunks(usize::from(buffer.area.width));
        let rows = rows.map(|row| {
            let row: String = row.iter().map(|cell| cell.symbol()).collect();
            row.trim_end().to_owned()
        });
        rows.collect::<Vec<_>>().join("\n")
    }

    /// Time goes by, and the browser asks what it asks then.
    fn pass(&mut self, seconds: u64) -> String {
        self.factory.clock.set(self.factory.clock.get() + seconds);
        self.settle()
    }

    fn key(&mut self, key: KeyCode) -> String {
        self.hud.key(key);
        self.settle()
    }

    /// Each character is a key.
    fn press(&mut self, keys: &str) -> String {
        for key in keys.chars() {
            self.key(KeyCode::Char(key));
        }
        self.screen()
    }

    fn enter(&mut self) -> String {
        self.key(KeyCode::Enter)
    }

    /// Moves down until the bead is the one the keys act upon.
    fn select(&mut self, bead: &BeadId) {
        self.key(KeyCode::Home);
        for _ in 0..50 {
            if self.hud.bead().is_some_and(|(_, at)| at == *bead) {
                return;
            }
            self.key(KeyCode::Down);
        }
        panic!("{bead} cannot be reached:\n{}", self.screen());
    }
}

fn mission() -> Mission {
    let factory = Factory::new();
    let token = factory.login();
    let tracker = factory.add_project(&token, "maykr");
    let mut store = factory.store("maykr");
    let at = factory.now();
    let mut add = |kind, title: &str, parent: Option<&BeadId>| {
        let mut new = NewBead::new(kind, title);
        new.parent = parent.cloned();
        store.create(&Actor::Slayer, new, at).unwrap()
    };
    let mission = add(BeadKind::Epic, "Ship the skeleton", None);
    let one = add(BeadKind::Task, "Add the workspace", Some(&mission));
    let two = add(BeadKind::Task, "Add the check", Some(&mission));
    // What was set up wakes nobody.
    let project: ProjectKey = parsed("maykr");
    factory.projects.ledger(&project).set(LedgerState {
        cursor: factory.changes().last().unwrap().seq,
        ..LedgerState::default()
    });
    let mut desk = Desk::over(factory, Some(token), None);
    desk.settle();
    Mission {
        desk,
        tracker,
        mission,
        one,
        two,
    }
}

/// The part of a screen between two texts.
fn between<'a>(screen: &'a str, from: &str, to: &str) -> &'a str {
    let start = screen
        .find(from)
        .unwrap_or_else(|| panic!("no {from:?}:\n{screen}"));
    let rest = &screen[start..];
    &rest[..rest.find(to).unwrap_or(rest.len())]
}

/// Where a text is on the screen.
fn at(screen: &str, text: &str) -> (u16, u16) {
    let mut lines = screen.lines().enumerate();
    let found = lines.find_map(|(y, line)| {
        let x = line[..line.find(text)?].chars().count();
        Some((u16::try_from(x).unwrap(), u16::try_from(y).unwrap()))
    });
    found.unwrap_or_else(|| panic!("no {text:?}:\n{screen}"))
}

/// The box whose title begins like this, line by line with its frame, and
/// where its corner is.
fn boxed(screen: &str, title: &str) -> ((u16, u16), Vec<String>) {
    let (x, y) = at(screen, &format!("┌ {title}"));
    let (left, top) = (usize::from(x), usize::from(y));
    let rows: Vec<Vec<char>> = screen.lines().map(|line| line.chars().collect()).collect();
    let width = rows[top][left..].iter().position(|c| *c == '┐');
    let width = width.unwrap_or_else(|| panic!("the box has no other corner:\n{screen}")) + 1;
    let mut lines = Vec::new();
    for row in &rows[top..] {
        let line: String = row.iter().skip(left).take(width).collect();
        let last = line.starts_with('└');
        lines.push(line);
        if last {
            return ((x, y), lines);
        }
    }
    panic!("the box has no lower edge:\n{screen}");
}

/// What a box says, without its frame and as one line: how a text is cut
/// into lines does not matter then.
fn flat(lines: &[String]) -> String {
    let inside = lines.iter().map(|line| line.trim_matches(['│', ' ']));
    inside.collect::<Vec<_>>().join(" ")
}
