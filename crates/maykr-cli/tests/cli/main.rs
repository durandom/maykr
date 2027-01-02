//! The exit test of `PLAN.md` step 7: everything goes through the CLI, the
//! transport and the API to the engine over the fakes. Every write the
//! scenarios make is a command line here, and no command line makes its
//! caller the Slayer or a seat without the token that says so.

mod adopt;
mod agreed;
mod board;
mod commands;
mod credential;
mod guide;
mod hints;
mod history;
mod identity;
mod land;
mod login;
mod onboard;
mod onboarding;
mod open;
mod output;
mod scenarios;
mod seat;
mod secrets;
mod session;
mod usage;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::str::FromStr;
use std::time::Duration;

use maykr_api::{
    Answer, Api, Credentials, Envelope, InMemory, Request, Response, Settings, Transport,
    TransportError,
};
use maykr_cli::{Env, Output, TOKEN_ENV};
use maykr_core::rule::SeatScope;
use maykr_core::{
    Actor, ArenaName, BeadId, BeadState, BeadStore, Change, ChangeKind, ChangeSeq, ForgeError,
    Lander, LedgerState, MayLand, Mux, ParseError, ProjectKey, Put, SeatAddress, Secret, SummonId,
    Timestamp,
};
use maykr_engine::{Config, DEFAULT_MAX_HOPS, RoleConfig, Ticked};
use maykr_testkit::{
    FakeForgeTokens, FakeProjects, FakeProof, FakeSecrets, FakeTokens, SharedBeadStore,
};
use serde_json::Value;

const T0: Timestamp = Timestamp::from_unix_millis(1_798_000_000_000);

/// Where the tests say the executable is.
const BIN: &str = "~/.local/bin/maykr";

/// An environment in which every command has what it needs: something is
/// piped in, which `secret set` alone reads, and old beads can be read,
/// which `project adopt` needs.
fn piped() -> Env {
    adopt::env().with_piped(Secret::new("a value of the test"))
}

/// Parses a value the test takes for granted.
fn parsed<T>(text: &str) -> T
where
    T: FromStr<Err = ParseError>,
{
    text.parse().unwrap_or_else(|e| panic!("{text:?}: {e}"))
}

fn ganymede() -> ArenaName {
    parsed("ganymede")
}

fn triton() -> ArenaName {
    parsed("triton")
}

fn uac() -> SeatAddress {
    parsed("uac@maykr")
}

fn sentinel(bead: &BeadId) -> SeatAddress {
    parsed(&format!("sentinel@maykr/{bead}"))
}

/// Three roles on two Arenas, as in the tests of the engine.
fn config() -> Config {
    let role = |arena: ArenaName, scope, claims| RoleConfig {
        arena,
        scope,
        claims,
        model: Default::default(),
        tiers: None,
    };
    Config {
        project: parsed("maykr"),
        roles: BTreeMap::from([
            (parsed("pm"), role(ganymede(), SeatScope::Project, false)),
            (parsed("uac"), role(ganymede(), SeatScope::Project, false)),
            (parsed("sentinel"), role(triton(), SeatScope::Bead, true)),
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

/// The text of a JSON value that is a text.
fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_else(|| panic!("no text: {value}"))
}

/// A command line that prints JSON. The flag stands in front: behind `--`
/// it would be one of the command `secret run` starts.
fn json<'a>(args: &[&'a str]) -> Vec<&'a str> {
    [&["--json"], args].concat()
}

/// What a git does with what may land. It has the question whether it still
/// may.
type Landed = Box<dyn FnOnce(&MayLand, &mut dyn FnMut() -> bool) -> Result<Put, ForgeError>>;

/// The git of whoever runs the CLI.
struct Git<'a>(&'a World);

impl Lander for Git<'_> {
    fn land(&mut self, may: &MayLand, still: &mut dyn FnMut() -> bool) -> Result<Put, ForgeError> {
        let own = self.0.git.borrow_mut().take();
        match own {
            Some(own) => own(may, still),
            None => self.0.projects.forge(&self.0.project).land(may, still),
        }
    }
}

/// The way to the daemon, which a test can cut.
struct Line<'a> {
    inner: &'a mut dyn Transport,
    cut: Rc<Cell<bool>>,
}

impl Transport for Line<'_> {
    fn call(&mut self, envelope: &Envelope) -> Result<Response, TransportError> {
        self.ask(envelope).map(|answer| answer.response)
    }

    fn ask(&mut self, envelope: &Envelope) -> Result<Answer, TransportError> {
        if self.cut.get() {
            let reason = "the test cut the line".to_owned();
            return Err(TransportError::Unreachable { reason });
        }
        self.inner.ask(envelope)
    }
}

/// A daemon over the fakes, a clock the test moves, and a Slayer who has
/// logged in. Everybody talks to the daemon through the CLI.
struct World {
    projects: FakeProjects,
    tokens: FakeTokens,
    proof: FakeProof,
    /// The mint of forge tokens on the daemon's host. It allows nothing
    /// until a test says so.
    mint: FakeForgeTokens,
    /// The secrets of the daemon. None is declared until a test does it.
    secrets: FakeSecrets,
    project: ProjectKey,
    /// What the git of whoever runs the next `maykr land` does, in place of
    /// putting it on the main line of the Project.
    git: RefCell<Option<Landed>>,
    /// Nobody reaches the daemon.
    cut: Rc<Cell<bool>>,
    /// Seconds after `T0`.
    clock: Cell<u64>,
    /// The token of the Slayer's session.
    slayer: String,
}

/// The Project `maykr` with the epic `mission` and the tasks `one` and
/// `two` below it, with a go, as in the tests of the engine: all of it
/// made by the Slayer through the CLI.
struct Mission {
    w: World,
    tracker: BeadId,
    mission: BeadId,
    one: BeadId,
    two: BeadId,
}

/// A daemon without any Project, and nobody logged in.
fn nobody() -> World {
    World {
        projects: FakeProjects::new(config()),
        tokens: FakeTokens::new(),
        proof: FakeProof::new("the Slayer's key"),
        mint: FakeForgeTokens::new(),
        secrets: FakeSecrets::new(),
        project: parsed("maykr"),
        git: RefCell::default(),
        cut: Rc::default(),
        clock: Cell::new(0),
        slayer: String::new(),
    }
}

/// A daemon without any Project; the Slayer has logged in.
fn empty() -> World {
    let mut w = nobody();
    w.slayer = w.login();
    w
}

/// A daemon with the Project `maykr` and nothing in it but its tracker.
fn project() -> (World, BeadId) {
    let w = empty();
    let added = w.slayer(&["project", "add", "maykr"]);
    let tracker = parsed(text(&added["tracker"]));
    (w, tracker)
}

fn mission() -> Mission {
    let (w, tracker) = project();
    let mission = w.create(&w.slayer, "epic", "Ship the skeleton", None);
    let one = w.create(&w.slayer, "task", "Add the workspace", Some(&mission));
    let two = w.create(&w.slayer, "task", "Add the check", Some(&mission));
    w.steer(&["go"], &mission);
    w.catch_up();
    Mission {
        w,
        tracker,
        mission,
        one,
        two,
    }
}

impl World {
    fn now(&self) -> Timestamp {
        Timestamp::from_unix_millis(T0.unix_millis() + self.clock.get() * 1000)
    }

    /// The clock moves on.
    fn pass(&self, seconds: u64) {
        self.clock.set(self.clock.get() + seconds);
    }

    fn api(&self) -> Api<FakeProjects, FakeTokens, FakeProof> {
        let settings = Settings::default();
        Api::new(
            self.projects.clone(),
            self.tokens.clone(),
            self.proof.clone(),
            settings,
        )
        .with_forge_tokens(Box::new(self.mint.clone()))
        .with_secrets(Box::new(self.secrets.clone()))
    }

    /// One run of the CLI with an environment: the command line goes
    /// through the transport in memory to a daemon built anew.
    fn run_in(&self, env: &Env, args: &[&str]) -> Output {
        let mut api = self.api();
        let now = self.now();
        let mut transport =
            InMemory::new(|request: &Request, who: &Credentials| api.answer(request, who, now));
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        let mut line = Line {
            inner: &mut transport,
            cut: self.cut.clone(),
        };
        maykr_cli::land::run(&args, env, &mut line, &mut Git(self))
    }

    /// One run of the CLI by whoever holds `token`.
    fn run(&self, token: Option<&str>, args: &[&str]) -> Output {
        let env = match token {
            Some(token) => piped().with(TOKEN_ENV, token),
            None => piped(),
        };
        self.run_in(&env, args)
    }

    /// One run that must go well; gives the reply as JSON.
    fn ok(&self, token: &str, args: &[&str]) -> Value {
        let out = self.run(Some(token), &json(args));
        assert_eq!(out.code, 0, "maykr {}: {}", args.join(" "), out.stdout);
        serde_json::from_str(&out.stdout).unwrap_or_else(|e| panic!("{e}: {}", out.stdout))
    }

    /// One run that must go well; gives what it printed.
    fn toon(&self, token: &str, args: &[&str]) -> String {
        let out = self.run(Some(token), args);
        assert_eq!(out.code, 0, "maykr {}: {}", args.join(" "), out.stdout);
        // Nothing but what the daemon adds for a Session (`hints`).
        let added = out.stderr.lines().all(|line| line.starts_with("hint: "));
        assert!(added, "{}", out.stderr);
        out.stdout
    }

    /// One run that must not go well; gives the exit code and the code of
    /// the error.
    fn fails(&self, token: Option<&str>, args: &[&str]) -> (u8, String) {
        let out = self.run(token, &json(args));
        let error: Value =
            serde_json::from_str(&out.stdout).unwrap_or_else(|e| panic!("{e}: {}", out.stdout));
        let code = error["error"]["code"].as_str();
        let code = code.unwrap_or_else(|| panic!("maykr {} went well: {error}", args.join(" ")));
        (out.code, code.to_owned())
    }

    /// One run of the Slayer that must go well.
    fn slayer(&self, args: &[&str]) -> Value {
        self.ok(&self.slayer, args)
    }

    /// The Slayer proves who they are, in the two steps of the CLI. Gives
    /// the token of the session.
    fn login(&self) -> String {
        let out = self.run(None, &["login", "--json"]);
        let asked: Value = serde_json::from_str(&out.stdout).expect("a challenge");
        let challenge = text(&asked["challenge"]);
        let proof = self.proof.sign(challenge);
        let login = [
            "login",
            "--challenge",
            challenge,
            "--proof",
            &proof,
            "--json",
        ];
        let out = self.run(None, &login);
        assert_eq!(out.code, 0, "{}", out.stdout);
        let session: Value = serde_json::from_str(&out.stdout).expect("a session");
        text(&session["token"]).to_owned()
    }

    fn create(&self, token: &str, kind: &str, title: &str, parent: Option<&BeadId>) -> BeadId {
        let parent = parent.map(ToString::to_string);
        let mut line = vec!["create", kind, title];
        if let Some(parent) = &parent {
            line.extend(["--parent", parent]);
        }
        parsed(text(&self.ok(token, &line)["bead"]))
    }

    /// The Slayer previews a steering action and applies what the preview
    /// gave. `how` is the command: `go`, `hold`, `clear hold`, `clear go`.
    fn steer(&self, how: &[&str], bead: &BeadId) {
        let bead = bead.to_string();
        let mut line = how.to_vec();
        line.push(&bead);
        let preview = self.slayer(&line);
        self.slayer(&["apply", text(&preview["token"])]);
    }

    fn store(&self) -> SharedBeadStore {
        self.projects.store(&self.project)
    }

    fn changes(&self) -> Vec<Change> {
        self.store().changes_since(ChangeSeq(0)).expect("changes")
    }

    fn last_change(&self) -> ChangeSeq {
        self.changes()
            .last()
            .map_or(ChangeSeq(0), |change| change.seq)
    }

    /// Puts the cursor of the daemon on the latest change, as a daemon
    /// that begins now: what the setup wrote wakes nobody.
    fn catch_up(&self) {
        self.projects.ledger(&self.project).set(LedgerState {
            cursor: self.last_change(),
            ..LedgerState::default()
        });
    }

    /// The daemon's clock ticks once. Gives what the tick of the Project
    /// found.
    fn beat(&self) -> Ticked {
        let mut beat = self.api().beat(self.now());
        let (project, done) = beat.projects.remove(0);
        done.unwrap_or_else(|error| panic!("{project}: {error}")).1
    }

    /// The summon the session of a seat runs under, if one runs.
    fn running(&self, seat: &SeatAddress) -> Option<SummonId> {
        let arena = self.arena(seat);
        let sessions = self.projects.mux().list(&arena).ok()?;
        let fills = |s: &maykr_core::Session| s.running && s.spec.seat == *seat;
        sessions.into_iter().find(fills).map(|session| session.id)
    }

    fn arena(&self, seat: &SeatAddress) -> ArenaName {
        let config = self.projects.config(&self.project);
        config.roles[&seat.role].arena.clone()
    }

    /// The token the launch handed the session that runs for a seat.
    fn session(&self, seat: &SeatAddress) -> String {
        let summon = self.running(seat).expect("a running session");
        let token = self.tokens.token_of(&summon);
        token.expect("a token for the session")
    }

    /// The process of the session of a seat exits.
    fn exit(&self, seat: &SeatAddress) {
        if let Some(summon) = self.running(seat) {
            self.projects.mux().end(&self.arena(seat), &summon);
        }
    }

    /// The Slayer assigns a task to its Sentinel seat, the daemon starts
    /// the session and it fetches its brief. Gives the token of the
    /// session.
    fn sentinel_at_work(&self, bead: &BeadId) -> String {
        let seat = sentinel(bead);
        self.slayer(&["assign", &bead.to_string(), &seat.to_string()]);
        self.pass(1);
        self.beat();
        let token = self.session(&seat);
        self.ok(&token, &["brief"]);
        token
    }

    fn is_closed(&self, bead: &BeadId) -> bool {
        self.store().show(bead).expect("show").state == BeadState::Closed
    }

    /// The facts the daemon recorded on a bead, oldest first.
    fn facts(&self, bead: &BeadId) -> Vec<ChangeKind> {
        let fact = |what: &ChangeKind| {
            matches!(
                what,
                ChangeKind::SessionEnded { .. }
                    | ChangeKind::GateVerdict { .. }
                    | ChangeKind::LandingResult { .. }
                    | ChangeKind::LeaseExpired
                    | ChangeKind::TimerFired
                    | ChangeKind::BecameReady
            )
        };
        let changes = self.changes().into_iter();
        let by_daemon = changes.filter(|c| c.bead == *bead && c.actor == Actor::Daemon);
        by_daemon
            .map(|change| change.what)
            .filter(|what| fact(what))
            .collect()
    }
}

/// The Mission with everything under way that a command could act on: a
/// Sentinel at work on `one`, mail for its seat, a decision and a notice
/// that wait for the Slayer, and a preview nobody applied yet.
struct Busy {
    m: Mission,
    /// The token of the Sentinel's session.
    session: String,
    /// The number of a mail for the seat of the Sentinel.
    mail: String,
    decision: String,
    /// The token of a preview of a hold on the Mission.
    preview: String,
}

fn busy() -> Busy {
    let m = mission();
    let session = m.w.sentinel_at_work(&m.one);
    let one = m.one.to_string();
    let seat = sentinel(&m.one).to_string();
    let post = ["post", &seat, "Mind the tests.", "--about", &one];
    let mail = m.w.slayer(&post)["mail"].to_string();
    let ask = [
        "ask",
        &one,
        "Left or right?",
        "--option",
        "left",
        "--option",
        "right",
    ];
    let decision = text(&m.w.ok(&session, &ask)["decision"]).to_owned();
    m.w.ok(&session, &["notify", &one, "Half way."]);
    let preview = m.w.slayer(&["hold", &m.mission.to_string()]);
    let preview = text(&preview["token"]).to_owned();
    Busy {
        m,
        session,
        mail,
        decision,
        preview,
    }
}

impl Busy {
    /// One command line for every command that asks the daemon (`asking`),
    /// each one that would do something in this world if it were let
    /// through. The first word or two are the command.
    fn lines(&self) -> Vec<Vec<String>> {
        let one = self.m.one.to_string();
        let two = self.m.two.to_string();
        let mission = self.m.mission.to_string();
        let seat_two = sentinel(&self.m.two).to_string();
        let head = "a".repeat(40);
        let lines: Vec<Vec<&str>> = vec![
            vec!["brief"],
            vec!["may-work"],
            vec!["renew", "--claim", "1"],
            vec!["release", "--claim", "1"],
            vec!["report", "done", "--head", &head],
            vec!["report", "waiting", "--slayer"],
            vec!["report", "gave-up", "--reason", "The host is gone."],
            vec!["ack", &self.mail],
            vec![
                "ask",
                &one,
                "Up or down?",
                "--option",
                "up",
                "--option",
                "down",
            ],
            vec!["decided", &self.decision, "--option", "left"],
            vec!["notify", &one, "It is done."],
            vec!["inbox"],
            vec!["post", "uac@maykr", "Look at this.", "--about", &one],
            vec!["reply", &self.mail, "Seen."],
            vec!["show", &one],
            vec!["board"],
            vec!["list"],
            vec!["ready"],
            vec!["waits"],
            vec!["changes"],
            vec!["history"],
            vec!["briefing"],
            vec!["create", "task", "One more", "--parent", &mission],
            vec!["update", &two, "--set", "note=seen"],
            vec!["agreed", &two],
            vec!["comment", &one, "A word."],
            vec!["label", "add", &two, "parser"],
            vec!["label", "remove", &two, "parser"],
            vec!["dep", "add", &two, &one],
            vec!["dep", "remove", &two, &one],
            vec!["assign", &two, &seat_two],
            vec!["close", &two],
            vec!["reopen", &two],
            vec!["land", &one],
            vec!["forge", "credential", "forge.example/slayer/maykr"],
            vec!["secret", "list"],
            vec!["secret", "run", "--for", "catalog", "--", "catalog", "sync"],
            vec!["steering", "explain", &one],
            vec!["rule", "explain", "3"],
            vec!["project", "list"],
            vec!["session", "list"],
            vec!["session", "show", &seat_two],
            vec!["session", "switch", &seat_two],
            vec!["tool", "list"],
            vec!["health"],
            vec!["login"],
            vec!["login", "list"],
            vec!["logout"],
            vec!["go", &two],
            vec!["hold", &mission],
            vec!["clear", "go", &mission],
            vec!["clear", "hold", &mission],
            vec!["apply", &self.preview],
            vec!["answer", &self.decision, "--option", "left"],
            vec!["dismiss", &one],
            vec!["notify", "list"],
            vec!["secret", "set", "catalog"],
            vec!["project", "add", "other"],
            vec!["project", "adopt", "maykr", "../old.jsonl", "--apply"],
            vec![
                "onboard",
                "--key",
                "another",
                "--remote",
                "https://forge.example/acme/another.git",
                "--check",
                "true",
                "--apply",
            ],
            vec!["onboard", "open", "~/work/widget"],
            vec!["onboard", "close", "widget"],
            vec!["worktree", "show", &seat_two],
            vec!["worktree", "discard", &seat_two, "0000000000000000"],
            vec!["tool", "check", "mux"],
            vec!["tool", "upgrade", "mux"],
            vec!["open", "uac"],
            vec!["seat", "take"],
            vec!["seat", "leave"],
        ];
        let owned = |line: Vec<&str>| line.into_iter().map(str::to_owned).collect();
        lines.into_iter().map(owned).collect()
    }
}

/// The commands that ask the daemon something: all but the guides, which
/// are text of the program.
fn asking() -> impl Iterator<Item = &'static maykr_cli::args::Command> {
    let guide = [maykr_cli::guide::WORD];
    let commands = maykr_cli::commands::COMMANDS.iter();
    commands.filter(move |command| command.path != guide)
}

/// The command a line of `Busy::lines` runs.
fn command_of(line: &[String]) -> &'static maykr_cli::args::Command {
    let words: Vec<&str> = line.iter().map(String::as_str).collect();
    let two = maykr_cli::commands::command(&words[..words.len().min(2)]);
    two.or_else(|| maykr_cli::commands::command(&words[..1]))
        .unwrap_or_else(|| panic!("no command: {line:?}"))
}
