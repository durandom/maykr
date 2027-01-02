//! The exit test of `PLAN.md` step 7, as far as the API goes: who is
//! calling is decided by the daemon alone, and every entry point of the
//! engine can be reached by the one who may reach it.

mod adopt;
mod alarms;
mod beads;
mod forge;
mod hints;
mod history;
mod identity;
mod inbox;
mod known;
mod look;
mod onboard;
mod opened;
mod projects;
mod seating;
mod seats;
mod secrets;
mod sessions;
mod steering;
mod switch;
mod tools;
mod trust;
mod waits;
mod wire;

use std::collections::BTreeMap;
use std::str::FromStr;
use std::time::Duration;

use maykr_api::{
    Api, ApiError, Credentials, Declaration, ErrorCode, Reply, Request, Response, SecretValue,
    Settings, Verb, WhichSession,
};
use maykr_core::rule::SeatScope;
use maykr_core::steering::Action;
use maykr_core::{
    Actor, ArenaName, Backlog, BeadId, BeadKind, BeadStore, Change, ChangeSeq, ClaimNumber,
    InboxKind, LedgerState, Mux, NewBead, OldBead, ParseError, ProjectKey, Report, SeatAddress,
    SummonId, Timestamp,
};
use maykr_engine::{Config, DEFAULT_MAX_HOPS, RoleConfig};
use maykr_testkit::{FakeProjects, FakeProof, FakeTokens};

const T0: Timestamp = Timestamp::from_unix_millis(1_798_000_000_000);

/// How many seconds a session may run on that is gone without a stop of the
/// daemon's.
const HIDDEN: u64 = maykr_engine::HIDDEN_FOR.as_secs();

/// A time some seconds after `T0`.
const fn t(seconds: u64) -> Timestamp {
    Timestamp::from_unix_millis(T0.unix_millis() + seconds * 1000)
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

type TestApi = Api<FakeProjects, FakeTokens, FakeProof>;

/// A factory with the Project `maykr`: a tracker bead, and the epic
/// `mission` with the tasks `one` and `two` below it, with a go. The fakes
/// outlive every API built over them.
struct World {
    projects: FakeProjects,
    tokens: FakeTokens,
    proof: FakeProof,
    project: ProjectKey,
    tracker: BeadId,
    mission: BeadId,
    one: BeadId,
    two: BeadId,
}

/// A factory without any Project.
fn empty() -> (FakeProjects, FakeTokens, FakeProof) {
    let projects = FakeProjects::new(config());
    (
        projects,
        FakeTokens::new(),
        FakeProof::new("the Slayer's key"),
    )
}

fn api_over(projects: &FakeProjects, tokens: &FakeTokens, proof: &FakeProof) -> TestApi {
    let settings = Settings::default();
    Api::new(projects.clone(), tokens.clone(), proof.clone(), settings)
}

/// Proves to be the Slayer and gives the credentials of the session.
fn login(api: &mut TestApi, proof: &FakeProof, now: Timestamp) -> Credentials {
    let nobody = Credentials::none();
    let asked = api.handle(&Request::new(Verb::Challenge {}), &nobody, now);
    let Response::Done(Reply::Challenge { challenge, .. }) = asked else {
        panic!("no challenge: {asked:?}");
    };
    let login = Verb::Login {
        proof: proof.sign(&challenge),
        challenge,
        device: None,
    };
    match api.handle(&Request::new(login), &nobody, now) {
        Response::Done(Reply::Session { token, .. }) => Credentials::token(token),
        other => panic!("no Slayer session: {other:?}"),
    }
}

fn world() -> World {
    let (projects, tokens, proof) = empty();
    let mut api = api_over(&projects, &tokens, &proof);
    let slayer = login(&mut api, &proof, T0);
    let project: ProjectKey = parsed("maykr");
    let add = Verb::ProjectAdd {
        project: project.clone(),
    };
    let added = api.handle(&Request::new(add), &slayer, T0);
    let Response::Done(Reply::ProjectAdded { tracker, .. }) = added else {
        panic!("no project: {added:?}");
    };
    let mut store = projects.store(&project);
    let mut add = |kind, title: &str, parent: Option<&BeadId>| {
        let mut new = NewBead::new(kind, title);
        new.parent = parent.cloned();
        store.create(&Actor::Slayer, new, T0).expect("create")
    };
    let mission = add(BeadKind::Epic, "Ship the skeleton", None);
    let one = add(BeadKind::Task, "Add the workspace", Some(&mission));
    let two = add(BeadKind::Task, "Add the check", Some(&mission));
    let w = World {
        projects,
        tokens,
        proof,
        project,
        tracker,
        mission,
        one,
        two,
    };
    w.steer(&slayer, Action::Go, &w.mission);
    w.catch_up();
    w
}

impl World {
    /// A new API over the same fakes: what a restarted daemon is.
    fn api(&self) -> TestApi {
        api_over(&self.projects, &self.tokens, &self.proof)
    }

    /// A new session of the Slayer, proven at `T0`.
    fn slayer(&self) -> Credentials {
        login(&mut self.api(), &self.proof, T0)
    }

    fn call_at(&self, who: &Credentials, verb: Verb, now: Timestamp) -> Result<Reply, ApiError> {
        self.api()
            .handle(&Request::new(verb), who, now)
            .into_result()
    }

    /// One call at second 1.
    fn call(&self, who: &Credentials, verb: Verb) -> Result<Reply, ApiError> {
        self.call_at(who, verb, t(1))
    }

    /// One call that must be refused; gives the code.
    fn refused(&self, who: &Credentials, verb: Verb) -> ErrorCode {
        match self.call(who, verb.clone()) {
            Err(error) => error.code,
            Ok(reply) => panic!("{verb:?} must be refused, got {reply:?}"),
        }
    }

    /// Previews an action and applies it, as the Slayer, through the API.
    fn steer(&self, slayer: &Credentials, action: Action, bead: &BeadId) {
        let bead = bead.clone();
        let preview = self.call(slayer, Verb::Preview { action, bead });
        let Ok(Reply::Preview(preview)) = preview else {
            panic!("no preview: {preview:?}");
        };
        let token = preview.token;
        self.call(slayer, Verb::Apply { token }).expect("apply");
    }

    fn store(&self) -> maykr_testkit::SharedBeadStore {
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

    /// The daemon's clock ticks once.
    fn beat(&self, now: Timestamp) {
        let beat = self.api().beat(now);
        for (project, done) in beat.projects {
            done.unwrap_or_else(|error| panic!("{project}: {error}"));
        }
    }

    /// The summon the session of a seat runs under, if one runs.
    fn running(&self, seat: &SeatAddress) -> Option<SummonId> {
        let arena = &self.projects.config(&self.project).roles[&seat.role].arena;
        let sessions = self.projects.mux().list(arena).ok()?;
        let fills = |s: &maykr_core::Session| s.running && s.spec.seat == *seat;
        sessions.into_iter().find(fills).map(|session| session.id)
    }

    /// The credentials of the session that runs for a seat: the token its
    /// launch handed it.
    fn session(&self, seat: &SeatAddress) -> Credentials {
        let summon = self.running(seat).expect("a running session");
        let token = self.tokens.token_of(&summon);
        Credentials::token(token.expect("a token for the session"))
    }

    /// The Slayer assigns a task to its Sentinel seat; the daemon starts
    /// the session. Gives the credentials of that session.
    fn sentinel_at_work(&self, bead: &BeadId) -> Credentials {
        let seat = sentinel(bead);
        let assign = Verb::Assign {
            bead: bead.clone(),
            seat: seat.clone(),
        };
        self.call(&self.slayer(), assign).expect("assign");
        self.beat(t(1));
        self.session(&seat)
    }

    /// The process of the session of a seat exits.
    fn exit(&self, seat: &SeatAddress) {
        let arena = self.projects.config(&self.project).roles[&seat.role]
            .arena
            .clone();
        if let Some(summon) = self.running(seat) {
            self.projects.mux().end(&arena, &summon);
        }
    }
}

/// The Slayer has a session of this role opened, and chooses nothing.
fn opening(role: &str) -> Verb {
    Verb::SeatOpen {
        interactive: None,
        role: parsed(role),
        harness: None,
        yolo: None,
        asked_from: None,
    }
}

/// What the Slayer declares of a Project, complete.
fn declaration() -> Declaration {
    Declaration {
        remote: "https://forge.example/acme/widget.git".to_owned(),
        base: Some("trunk".to_owned()),
        repository: Some(parsed("forge.example/acme/widget")),
        check: vec!["/bin/sh".to_owned(), "scripts/check.sh".to_owned()],
        time_limit: 600,
    }
}

/// One request of every verb, each one that would do something if it were
/// let through.
fn every_verb(w: &World) -> Vec<Verb> {
    let bead = || w.one.clone();
    let verbs = vec![
        Verb::Health {},
        Verb::Challenge {},
        Verb::Login {
            challenge: "made-up".to_owned(),
            proof: "made-up".to_owned(),
            device: None,
        },
        Verb::Logout {},
        Verb::LogoutEverywhere {},
        Verb::LoginList {},
        Verb::Home {},
        Verb::Brief { summon: None },
        Verb::Report {
            report: Report::Done { head: None },
        },
        Verb::MayWork {},
        Verb::Renew {
            claim: ClaimNumber(1),
        },
        Verb::Release {
            claim: ClaimNumber(1),
        },
        Verb::Post {
            to: uac(),
            about: Some(bead()),
            text: "Look at this.".to_owned(),
        },
        Verb::Reply {
            mail: ChangeSeq(1),
            text: "Seen.".to_owned(),
        },
        Verb::Inbox {},
        Verb::Ack { mail: ChangeSeq(1) },
        Verb::Ask {
            about: bead(),
            question: "Left or right?".to_owned(),
            options: vec!["left".to_owned(), "right".to_owned()],
            recommendation: None,
        },
        Verb::Notify {
            bead: bead(),
            kind: InboxKind::Notice,
            text: "It is done.".to_owned(),
        },
        Verb::Answer {
            decision: bead(),
            option: None,
            text: Some("Left.".to_owned()),
        },
        Verb::Decided {
            decision: bead(),
            option: None,
            text: Some("Left.".to_owned()),
            why: Some("It is shorter.".to_owned()),
        },
        Verb::Dismiss { bead: bead() },
        Verb::Show { bead: bead() },
        Verb::List {
            kind: None,
            state: None,
            label: None,
            parent: None,
            assigned: None,
            steering: false,
            limit: None,
        },
        Verb::Ready { limit: None },
        Verb::Waits { limit: None },
        Verb::Changes {
            since: ChangeSeq(0),
            bead: None,
            limit: None,
        },
        Verb::History {
            bead: None,
            who: None,
            since: None,
            limit: None,
        },
        Verb::Briefing {},
        Verb::Create {
            kind: BeadKind::Task,
            title: "One more".to_owned(),
            description: String::new(),
            acceptance: String::new(),
            parent: None,
        },
        Verb::Update {
            bead: bead(),
            title: None,
            description: None,
            acceptance: None,
            set: BTreeMap::from([("note".to_owned(), "seen".to_owned())]),
            unset: Vec::new(),
        },
        Verb::Move {
            bead: bead(),
            parent: None,
        },
        Verb::Comment {
            bead: bead(),
            text: "A word.".to_owned(),
        },
        Verb::LabelAdd {
            bead: bead(),
            label: "urgent".to_owned(),
        },
        Verb::LabelRemove {
            bead: bead(),
            label: "urgent".to_owned(),
        },
        Verb::DepAdd {
            bead: w.two.clone(),
            on: bead(),
        },
        Verb::DepRemove {
            bead: w.two.clone(),
            on: bead(),
        },
        Verb::Assign {
            bead: bead(),
            seat: sentinel(&w.one),
        },
        Verb::Close { bead: bead() },
        Verb::Reopen { bead: bead() },
        Verb::Land {
            bead: bead(),
            failed: None,
        },
        Verb::ForgeCredential {
            repository: parsed("forge.example/slayer/maykr"),
        },
        Verb::SecretList {},
        Verb::SecretEnv {
            purpose: parsed("catalog"),
        },
        Verb::SecretSet {
            name: parsed("catalog"),
            value: SecretValue::new("a value of the test"),
        },
        Verb::Preview {
            action: Action::Hold,
            bead: bead(),
        },
        Verb::Apply {
            token: format!("hold:0000000000000000:{}", w.one),
        },
        Verb::ExplainSteering { bead: bead() },
        Verb::ExplainRule {
            change: ChangeSeq(1),
        },
        Verb::ProjectAdd {
            project: parsed("other"),
        },
        Verb::ProjectDeclare {
            project: parsed("another"),
            declaration: declaration(),
            backlog: Some(Backlog::default()),
            part: maykr_api::Part::All,
        },
        Verb::ProjectAdopt {
            project: w.project.clone(),
            backlog: Backlog {
                beads: vec![OldBead::new(parsed("old-1"), BeadKind::Task, "Old")],
                left_out: Vec::new(),
            },
            part: maykr_api::Part::All,
        },
        Verb::ProjectList {},
        Verb::WorktreeShow {
            seat: sentinel(&w.one),
        },
        Verb::WorktreeDiscard {
            seat: sentinel(&w.one),
            token: "0000000000000000".to_owned(),
        },
        Verb::Sessions {},
        Verb::SessionShow {
            session: WhichSession::Seat(sentinel(&w.one)),
        },
        Verb::SessionSwitch {
            session: WhichSession::Seat(sentinel(&w.one)),
            asked_from: Some("terminal:1".to_owned()),
        },
        Verb::ToolList {},
        Verb::ToolCheck {
            name: parsed("mux"),
            arena: None,
        },
        Verb::ToolUpgrade {
            name: parsed("mux"),
            arena: Some(triton()),
        },
        Verb::SeatTake {
            terminal: Some(maykr_api::TerminalClaim {
                name: "terminal:1".to_owned(),
                under: vec![4711],
            }),
        },
        Verb::SeatLeave { seat: Some(uac()) },
        Verb::Openings {},
        opening("uac"),
        Verb::OnboardLook {
            path: "~/work/widget".to_owned(),
            arena: None,
            key: None,
        },
        Verb::OnboardOpen {
            ask: maykr_api::OnboardAsk {
                path: "~/work/widget".to_owned(),
                ..maykr_api::OnboardAsk::default()
            },
        },
        Verb::OnboardClose {
            key: parsed("widget"),
        },
    ];
    // Every verb there is, once: a new verb must be added here to compile
    // into the tests below.
    let names: Vec<&str> = verbs.iter().map(Verb::name).collect();
    assert_eq!(names, Verb::NAMES);
    verbs
}
