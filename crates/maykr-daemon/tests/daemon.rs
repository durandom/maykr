//! The daemon, turn by turn, over the fakes: which Project is beaten when,
//! that a Project which cannot be opened stops no other, that a Session
//! gets its hints, and that a daemon killed at any point and built anew
//! loses nothing and does nothing twice.
//!
//! The work store, the mux, the gate and the forge are the fakes; the
//! ledger and the token store are the daemon's own files in a throwaway
//! directory, so a kill here is a kill of everything the process holds in
//! memory and of nothing else.

mod scratch;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::str::FromStr;
use std::time::Duration;

use maykr_api::{
    Added, Answer, Api, ApiError, ByHand, Credentials, ErrorCode, Hint, Lookup, MayOpen,
    OnboardParts, Parts, ProjectError, Projects, Reply, Request, Response, SessionRow, Settings,
    TerminalClaim, Tokens, Verb, WhichSession,
};
use maykr_core::rule::{RuleSet, SeatScope};
use maykr_core::steering::{Action, Steering};
use maykr_core::{
    ArenaName, Backlog, BeadId, BeadKind, BeadState, BeadStore, ChangeKind, ChangeSeq, CommitId,
    Lander, Landing, Ledger, LedgerError, LedgerState, OldBead, ParseError, ProjectKey, Put,
    Report, RoleName, SeatAddress, SummonId, Timestamp, Worktrees,
};
use maykr_daemon::backups::{Backups, Copies, Inline, Plan};
use maykr_daemon::{Daemon, FileLedger, FileOnboardings, FileTokens, ONBOARDING, Turn};
use maykr_engine::{
    Config, DEFAULT_MAX_HOPS, MAY_LAND_RULE, Pumped, RoleConfig, Step, Ticked, pointer,
};
use maykr_testkit::{
    Crash, FakeCheckouts, FakeForge, FakeGate, FakeMux, FakeProof, FakeShipping, FakeTerminals,
    FakeWorktrees, SharedBeadStore,
};
use scratch::Scratch;

const T0: u64 = 1_798_000_000_000;
const RHYTHM: Duration = Duration::from_secs(2);

fn parsed<T>(text: &str) -> T
where
    T: FromStr<Err = ParseError>,
{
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

/// The ledger file of a Project, counted as a side effect of the daemon:
/// a kill may come right after any save.
#[derive(Debug, Clone)]
struct Counted {
    ledger: FileLedger,
    crash: Crash,
}

impl Ledger for Counted {
    fn load(&self) -> Result<LedgerState, LedgerError> {
        self.ledger.load()
    }

    fn save(&mut self, state: &LedgerState) -> Result<(), LedgerError> {
        self.ledger.save(state)?;
        self.crash.effect();
        Ok(())
    }
}

#[derive(Debug, Clone)]
struct Held {
    store: SharedBeadStore,
    ledger: Counted,
    gate: FakeGate,
    forge: FakeForge,
    /// The clone of the one Arena with seats of beads.
    trees: FakeWorktrees,
    unavailable: bool,
}

/// The Projects of a factory whose every fake counts its side effects on
/// one `Crash`, with the ledgers as files.
#[derive(Debug, Clone)]
struct Factory {
    held: Rc<RefCell<BTreeMap<ProjectKey, Held>>>,
    mux: FakeMux,
    crash: Crash,
    state: PathBuf,
    /// The repositories of the one Arena, for a look at a path.
    checkouts: FakeCheckouts,
    /// The terminals the Slayer may sit at.
    terminals: FakeTerminals,
}

impl Factory {
    fn new(state: PathBuf, crash: &Crash) -> Self {
        Self {
            held: Rc::default(),
            mux: FakeMux::new().crashing(crash),
            crash: crash.clone(),
            state,
            checkouts: FakeCheckouts::new(),
            terminals: FakeTerminals::new(),
        }
    }

    fn of(&self, project: &ProjectKey) -> Held {
        self.held.borrow()[project].clone()
    }

    fn make_unavailable(&self, project: &ProjectKey) {
        let mut held = self.held.borrow_mut();
        held.get_mut(project).expect("the project").unavailable = true;
    }
}

impl Projects for Factory {
    type Store = SharedBeadStore;
    type Mux = FakeMux;
    type Ledger = Counted;
    type Gate = FakeGate;
    type Forge = FakeForge;

    fn add(&mut self, project: &ProjectKey) -> Result<Added, ProjectError> {
        let mut held = self.held.borrow_mut();
        if held.contains_key(project) {
            return Ok(Added::Existed);
        }
        let ledger = self
            .state
            .join("projects")
            .join(project.as_str())
            .join("ledger.json");
        let new = Held {
            store: SharedBeadStore::new().crashing(&self.crash),
            ledger: Counted {
                ledger: FileLedger::new(ledger).not_waiting_for_the_disk(),
                crash: self.crash.clone(),
            },
            gate: FakeGate::new().crashing(&self.crash),
            forge: FakeForge::new().crashing(&self.crash),
            trees: FakeWorktrees::new().crashing(&self.crash),
            unavailable: false,
        };
        held.insert(project.clone(), new);
        Ok(Added::New)
    }

    fn list(&self) -> Result<Vec<ProjectKey>, ProjectError> {
        Ok(self.held.borrow().keys().cloned().collect())
    }

    fn open(
        &self,
        project: &ProjectKey,
    ) -> Result<Parts<SharedBeadStore, FakeMux, Counted, FakeGate, FakeForge>, ProjectError> {
        let held = self.held.borrow();
        let Some(held) = held.get(project) else {
            return Err(ProjectError::Unknown {
                project: project.clone(),
            });
        };
        if held.unavailable {
            return Err(ProjectError::Unavailable {
                project: project.clone(),
                reason: "the test took it away".to_owned(),
            });
        }
        Ok(Parts {
            store: held.store.clone(),
            mux: self.mux.clone(),
            ledger: held.ledger.clone(),
            gate: held.gate.clone(),
            forge: held.forge.clone(),
            rules: RuleSet::default_set(),
            config: Config {
                project: project.clone(),
                ..config()
            },
            steering: Steering::default(),
        })
    }

    fn by_hand(&self, _: &ProjectKey) -> Option<ByHand> {
        Some(ByHand {
            terminals: Box::new(self.terminals.clone()),
            prompt: String::new(),
        })
    }

    /// The coordinating role of every Project, as its shipped file says it.
    fn openings(&self, _: &ProjectKey) -> BTreeMap<RoleName, MayOpen> {
        let may = MayOpen {
            interactive: true,
            harness: "alpha".to_owned(),
            harnesses: vec!["alpha".to_owned()],
            yolo: true,
            refused: BTreeMap::new(),
        };
        BTreeMap::from([(parsed("uac"), may)])
    }

    /// One Arena, with the records as files in the state of the daemon.
    fn acts_as_slayer(&self, _: &ProjectKey) -> Option<RoleName> {
        None
    }

    fn onboarding(&self) -> Result<OnboardParts<FakeMux>, String> {
        let may = self.openings(&parsed("any")).remove(&parsed("uac"));
        Ok(OnboardParts {
            mux: self.mux.clone(),
            checkouts: Box::new(self.checkouts.clone()),
            kept: Box::new(FileOnboardings::new(self.state.join(ONBOARDING))),
            arenas: vec![(parsed("ganymede"), may.expect("the coordinating role"))],
        })
    }

    fn branch(&self, _: &ProjectKey, seat: &SeatAddress) -> Option<String> {
        Some(maykr_testkit::branch_of(seat))
    }

    fn worktrees(&self, project: &ProjectKey, _: &ArenaName) -> Option<Box<dyn Worktrees>> {
        let held = self.held.borrow();
        Some(Box::new(held.get(project)?.trees.clone()))
    }
}

type TestDaemon = Daemon<Factory, FileTokens, FakeProof>;

/// A factory, its daemon, and the clock the test turns.
struct Stage {
    factory: Factory,
    tokens: FileTokens,
    proof: FakeProof,
    crash: Crash,
    daemon: RefCell<TestDaemon>,
    clock: Cell<u64>,
    /// How often the daemon was killed and built anew.
    kills: Cell<u32>,
    slayer: Credentials,
    _scratch: Scratch,
}

impl Stage {
    fn new() -> Self {
        let scratch = Scratch::new("daemon");
        let crash = Crash::new();
        let factory = Factory::new(scratch.path().join("state"), &crash);
        let tokens =
            FileTokens::new(scratch.path().join("state/tokens.json")).not_waiting_for_the_disk();
        let proof = FakeProof::new("the Slayer's key");
        let daemon = RefCell::new(build(&factory, &tokens, &proof));
        let mut stage = Self {
            factory,
            tokens,
            proof,
            crash,
            daemon,
            clock: Cell::new(T0),
            kills: Cell::new(0),
            slayer: Credentials::none(),
            _scratch: scratch,
        };
        stage.slayer = stage.login();
        stage
    }

    fn now(&self) -> Timestamp {
        Timestamp::from_unix_millis(self.clock.get())
    }

    fn pass(&self, time: Duration) {
        let by = u64::try_from(time.as_millis()).expect("a short time");
        self.clock.set(self.clock.get() + by);
    }

    /// The daemon is gone with everything it held in memory; a new one is
    /// built over what is on the disk and in the fakes.
    fn restart(&self) {
        self.kills.set(self.kills.get() + 1);
        *self.daemon.borrow_mut() = build(&self.factory, &self.tokens, &self.proof);
    }

    /// One request. A caller whose call the daemon died in calls again,
    /// as a CLI that got no answer does.
    fn ask(&self, who: &Credentials, request: &Request) -> Answer {
        loop {
            let now = self.now();
            let asked = Crash::catch(|| self.daemon.borrow_mut().answer(request, who, now));
            match asked {
                Ok(answer) => return answer,
                Err(_) => self.restart(),
            }
        }
    }

    fn call(&self, who: &Credentials, verb: Verb) -> Result<Reply, ApiError> {
        self.ask(who, &Request::new(verb)).response.into_result()
    }

    fn ok(&self, who: &Credentials, verb: Verb) -> Reply {
        let asked = verb.clone();
        self.call(who, verb)
            .unwrap_or_else(|error| panic!("{asked:?}: {error}"))
    }

    /// One turn of the daemon. A daemon that died in it is built anew, as
    /// its supervisor would start it again.
    fn turn(&self) -> Option<Turn> {
        let now = self.now();
        match Crash::catch(|| self.daemon.borrow_mut().turn(now)) {
            Ok(turn) => turn,
            Err(_) => {
                self.restart();
                None
            }
        }
    }

    /// Turns until no beat is due. Gives the Projects beaten, in order.
    fn turns(&self) -> Vec<ProjectKey> {
        let mut beaten = Vec::new();
        for _ in 0..50 {
            match self.turn() {
                Some(turn) => beaten.push(turn.project),
                None => return beaten,
            }
        }
        panic!("the beats never came to an end: {beaten:?}");
    }

    fn login(&self) -> Credentials {
        let nobody = Credentials::none();
        let Reply::Challenge { challenge, .. } = self.ok(&nobody, Verb::Challenge {}) else {
            panic!("no challenge");
        };
        let login = Verb::Login {
            proof: self.proof.sign(&challenge),
            challenge,
            device: None,
        };
        match self.ok(&nobody, login) {
            Reply::Session { token } => Credentials::token(token),
            other => panic!("no login: {other:?}"),
        }
    }

    fn add_project(&self, project: &str) -> ProjectKey {
        let project: ProjectKey = parsed(project);
        let add = Verb::ProjectAdd {
            project: project.clone(),
        };
        self.ok(&self.slayer, add);
        project
    }

    fn create(
        &self,
        project: &ProjectKey,
        kind: BeadKind,
        title: &str,
        parent: Option<&BeadId>,
    ) -> BeadId {
        let create = Verb::Create {
            kind,
            title: title.to_owned(),
            description: String::new(),
            acceptance: String::new(),
            parent: parent.cloned(),
        };
        let request = Request::new(create).in_project(project.clone());
        match self.ask(&self.slayer, &request).response.into_result() {
            Ok(Reply::Created { bead }) => bead,
            other => panic!("no bead: {other:?}"),
        }
    }

    fn go(&self, project: &ProjectKey, bead: &BeadId) {
        let preview = Verb::Preview {
            action: Action::Go,
            bead: bead.clone(),
        };
        let request = Request::new(preview).in_project(project.clone());
        let Ok(Reply::Preview(preview)) = self.ask(&self.slayer, &request).response.into_result()
        else {
            panic!("no preview");
        };
        let apply = Request::new(Verb::Apply {
            token: preview.token,
        });
        let kills = self.kills.get();
        let applied = self.ask(&self.slayer, &apply.in_project(project.clone()));
        match applied.response.into_result() {
            Ok(_) => {}
            // The daemon died in the call after it had applied the go: to
            // the call that was made again the preview is stale.
            Err(error) if error.code == ErrorCode::Stale && self.kills.get() != kills => {}
            Err(error) => panic!("apply: {error}"),
        }
    }

    /// The live token of the session that runs under a summon: what its
    /// launch handed it, for the store does not tell it again.
    fn token_of(&self, summon: &SummonId) -> Option<Credentials> {
        let arena = &config().roles[&summon.seat().role].arena;
        let token = self.factory.mux.launched(arena, summon)?.run.token?;
        let live = self.tokens.lookup(token.expose()).expect("the tokens");
        matches!(live, Lookup::Live(_)).then(|| Credentials::token(token.expose()))
    }

    fn ledger(&self, project: &ProjectKey) -> LedgerState {
        self.factory.of(project).ledger.load().expect("the ledger")
    }
}

fn build(factory: &Factory, tokens: &FileTokens, proof: &FakeProof) -> TestDaemon {
    let api = Api::new(
        factory.clone(),
        tokens.clone(),
        proof.clone(),
        Settings::default(),
    );
    Daemon::new(api, RHYTHM)
}

// Which Project is beaten when.

#[test]
fn a_turn_beats_one_project_and_every_project_gets_its_turn() {
    let stage = Stage::new();
    let orrery = stage.add_project("orrery");
    let maykr = stage.add_project("maykr");
    // A daemon that is new owes every Project a beat, one per turn.
    let first = stage.turn().expect("a beat is due");
    let second = stage.turn().expect("a beat is due");
    assert_eq!(
        BTreeSet::from([first.project, second.project]),
        BTreeSet::from([orrery, maykr])
    );
    assert_eq!(stage.turn(), None, "every Project was beaten");
}

#[test]
fn a_quiet_project_is_beaten_once_per_rhythm() {
    let stage = Stage::new();
    let maykr = stage.add_project("maykr");
    assert_eq!(stage.turns(), std::slice::from_ref(&maykr));
    stage.pass(RHYTHM - Duration::from_millis(1));
    assert_eq!(stage.turns(), []);
    assert_eq!(
        stage.daemon.borrow().rest(stage.now()),
        Duration::from_millis(1)
    );
    stage.pass(Duration::from_millis(1));
    assert_eq!(stage.daemon.borrow().rest(stage.now()), Duration::ZERO);
    assert_eq!(stage.turns(), [maykr]);
}

#[test]
fn a_project_a_request_wrote_to_is_beaten_at_once() {
    let stage = Stage::new();
    let orrery = stage.add_project("orrery");
    let maykr = stage.add_project("maykr");
    stage.turns();
    stage.pass(Duration::from_millis(10));

    // A read stirs nothing.
    let list = Request::new(Verb::Ready { limit: None }).in_project(maykr.clone());
    stage.ask(&stage.slayer, &list);
    assert_eq!(stage.turns(), []);

    // A write makes the beat of its Project due, and of no other.
    stage.create(&maykr, BeadKind::Task, "Add the check", None);
    assert_eq!(stage.daemon.borrow().rest(stage.now()), Duration::ZERO);
    assert_eq!(stage.turns(), std::slice::from_ref(&maykr));
    assert_eq!(stage.turns(), []);
    // And the change was read: the cursor stands on it.
    let last = stage
        .factory
        .of(&maykr)
        .store
        .changes_since(ChangeSeq(0))
        .unwrap();
    assert_eq!(stage.ledger(&maykr).cursor, last.last().unwrap().seq);
    let _ = orrery;
}

/// The verb names its Project itself, not the request. With more than one
/// Project nothing else says which one it is about.
#[test]
fn a_project_that_got_old_beads_is_beaten_at_once() {
    let stage = Stage::new();
    let one = stage.add_project("maykr");
    stage.add_project("orrery");
    stage.turns();
    let adopt = Verb::ProjectAdopt {
        project: one.clone(),
        backlog: Backlog {
            beads: vec![OldBead::new(parsed("old-1"), BeadKind::Task, "Old")],
            ..Backlog::default()
        },
        part: maykr_api::Part::All,
    };
    stage.ok(&stage.slayer, adopt);
    assert_eq!(stage.turns(), [one]);
}

#[test]
fn the_project_that_waited_longest_goes_first() {
    let stage = Stage::new();
    let orrery = stage.add_project("orrery");
    let maykr = stage.add_project("maykr");
    stage.turns();
    stage.pass(Duration::from_millis(500));
    // maykr is beaten again now, so orrery has waited longer when both
    // are due.
    stage.create(&maykr, BeadKind::Task, "Add the check", None);
    assert_eq!(stage.turns(), std::slice::from_ref(&maykr));
    stage.pass(RHYTHM);
    assert_eq!(stage.turns(), [orrery, maykr]);
}

#[test]
fn a_project_that_cannot_be_opened_is_reported_and_stops_no_other() {
    let stage = Stage::new();
    let argent = stage.add_project("argent");
    let maykr = stage.add_project("maykr");
    stage.factory.make_unavailable(&argent);

    let mut turns = [stage.turn().unwrap(), stage.turn().unwrap()];
    turns.sort_by(|a, b| a.project.cmp(&b.project));
    let [broken, fine] = &turns[..] else {
        panic!("two turns");
    };
    assert_eq!(broken.project, argent);
    assert_eq!(
        broken.beaten.as_ref().unwrap_err().code,
        ErrorCode::Unavailable
    );
    let line = broken.line().expect("a line for the log");
    assert!(
        line.contains("argent") && line.contains("not beaten"),
        "{line}"
    );
    assert_eq!(fine.project, maykr);
    assert!(fine.beaten.is_ok());
    // It is not tried again in a tight loop: it waits for the rhythm.
    assert_eq!(stage.turn(), None);
    stage.pass(RHYTHM);
    assert_eq!(stage.turns().len(), 2);
    // And the Project that is there answers all along.
    stage.create(&maykr, BeadKind::Task, "Add the check", None);
}

#[test]
fn a_clock_that_was_set_back_makes_no_project_wait() {
    let stage = Stage::new();
    let maykr = stage.add_project("maykr");
    stage.turns();
    stage.clock.set(T0 - 3_600_000);
    assert_eq!(stage.turns(), [maykr]);
}

#[test]
fn a_daemon_built_anew_owes_every_project_a_beat() {
    let stage = Stage::new();
    let maykr = stage.add_project("maykr");
    stage.turns();
    assert_eq!(stage.turns(), []);
    stage.restart();
    assert_eq!(stage.turns(), [maykr]);
}

#[test]
fn a_quiet_beat_is_no_line_in_the_log() {
    let stage = Stage::new();
    stage.add_project("maykr");
    stage.turns();
    stage.pass(RHYTHM);
    let turn = stage.turn().expect("a beat");
    assert_eq!(turn.line(), None);
}

/// What a mux says of a terminal that stands in its way.
const STRAY: &str = "the terminal labelled \"notes\" is none of this mux: close it";

/// A session that is not started says nothing itself: its program never
/// ran. Why is in the log or nowhere.
#[test]
fn why_a_session_was_not_started_and_which_one_is_silent_is_in_the_log() {
    let summon: SummonId = parsed("7:r3:uac@maykr");
    let reason = "the arena ganymede: the Slayer has not approved 1 of the hook commands";
    let not_started = Step::Unknown {
        reason: reason.to_owned(),
    };
    let pumped = Pumped {
        cursor: ChangeSeq(7),
        summons: vec![(summon.clone(), not_started.clone())],
        reactions: Vec::new(),
        undeliverable: Vec::new(),
        not_saved: None,
    };
    let ticked = Ticked {
        summons: vec![(summon.clone(), not_started)],
        stalled: Vec::new(),
        crashed: Vec::new(),
        silent: vec![parsed("sentinel@maykr/maykr-12")],
        expired: Vec::new(),
        unreachable: vec![parsed("rhea")],
        refused: BTreeMap::from([(parsed("triton"), format!("{STRAY}\n"))]),
        not_saved: None,
    };
    let turn = Turn {
        project: parsed("maykr"),
        beaten: Ok((pumped, ticked)),
        tokens_killed: 0,
        cut: false,
    };

    let line = turn.line().expect("a line for the log");

    // Once, though the pump and the tick both tried, and on one line.
    let said = format!("{summon}: {reason}");
    assert_eq!(line.matches(&said).count(), 1, "{line}");
    assert!(!line.contains('\n'), "{line}");
    assert!(line.contains("silent: sentinel@maykr/maykr-12"), "{line}");
    // One Arena is away, and one is there and has a reason.
    assert!(line.contains("cannot ask rhea;"), "{line}");
    let why = format!("triton does not list its sessions: {STRAY}");
    assert!(line.contains(&why), "{line}");
}

// The sessions of a small Mission, played against the daemon.

/// A Mission with two tasks, the second of which waits for the first.
struct Mission {
    project: ProjectKey,
    epic: BeadId,
    tasks: [BeadId; 2],
}

fn mission(stage: &Stage) -> Mission {
    let project = stage.add_project("maykr");
    let epic = stage.create(&project, BeadKind::Epic, "Ship the widget", None);
    let model = stage.create(&project, BeadKind::Task, "Add the model", Some(&epic));
    let view = stage.create(&project, BeadKind::Task, "Add the view", Some(&epic));
    let dep = Verb::DepAdd {
        bead: view.clone(),
        on: model.clone(),
    };
    stage.ok(&stage.slayer, dep);
    // What the setup wrote wakes nobody: the daemon begins after it.
    stage.turns();
    Mission {
        project,
        epic,
        tasks: [model, view],
    }
}

/// The head a Sentinel reports for a bead.
fn head_of(bead: &BeadId) -> CommitId {
    let digits: String = bead
        .to_string()
        .chars()
        .filter(char::is_ascii_digit)
        .collect();
    let number: u64 = digits.parse().expect("a bead id with a number");
    parsed(&format!("{number:040x}"))
}

impl Stage {
    /// The briefs a session fetches: the one it was started for, and every
    /// one the daemon pointed it to.
    fn briefs(
        &self,
        m: &Mission,
        arena: &ArenaName,
        carrier: &SummonId,
        who: &Credentials,
    ) -> Vec<(String, BeadId)> {
        let sent = self.factory.mux.sent(arena, carrier);
        let pointed: Vec<SummonId> = self
            .ledger(&m.project)
            .intents
            .into_keys()
            .filter(|id| sent.contains(&pointer(id)))
            .collect();
        let mut asked = vec![Verb::Brief { summon: None }];
        asked.extend(
            pointed
                .into_iter()
                .map(|id| Verb::Brief { summon: Some(id) }),
        );
        let mut briefs = Vec::new();
        for verb in asked {
            if let Ok(Reply::Brief(brief)) = self.call(who, verb) {
                briefs.push((brief.summon.rule().to_string(), brief.bead.clone()));
            }
        }
        briefs
    }

    /// Every session that runs plays its role to the end: the coordinating
    /// role assigns and asks for landings, a Sentinel builds and reports
    /// its head.
    fn sessions(&self, m: &Mission) {
        for (arena, carrier) in self.factory.mux.running() {
            let Some(who) = self.token_of(&carrier) else {
                continue;
            };
            let seat = carrier.seat().clone();
            let briefs = self.briefs(m, &arena, &carrier, &who);
            if briefs.is_empty() {
                // Refused its brief: it ends, as told.
                self.factory.mux.end(&arena, &carrier);
                continue;
            }
            let report = if seat.role.as_str() == "sentinel" {
                let bead = seat.bead.as_ref().expect("a seat of a bead");
                Report::Done {
                    head: Some(head_of(bead)),
                }
            } else {
                for (rule, bead) in &briefs {
                    if rule == "r3" {
                        for task in &m.tasks {
                            let assign = Verb::Assign {
                                bead: task.clone(),
                                seat: parsed(&format!("sentinel@maykr/{task}")),
                            };
                            self.ok(&who, assign);
                        }
                    }
                    if rule == "landing" || rule == MAY_LAND_RULE {
                        self.land(&who, m, bead);
                    }
                }
                if let Ok(Reply::Mail { mail }) = self.call(&who, Verb::Inbox {}) {
                    for mail in mail {
                        self.ok(&who, Verb::Ack { mail: mail.id });
                    }
                }
                Report::Done { head: None }
            };
            // A report the daemon died in may have gone through. Then the
            // token is dead; or the daemon died before it could end the
            // session, the report made again finds no session in work,
            // and the next beat ends the session.
            let kills = self.kills.get();
            match self.call(&who, Verb::Report { report }) {
                Ok(_) => {}
                Err(error) if self.kills.get() != kills => {
                    let over = [ErrorCode::DeadToken, ErrorCode::NoSession];
                    assert!(over.contains(&error.code), "the report of {seat}: {error}");
                }
                Err(error) => panic!("the report of {seat}: {error}"),
            }
        }
    }

    /// What `maykr land` does. The daemon may die in any of its answers.
    fn land(&self, who: &Credentials, m: &Mission, bead: &BeadId) {
        let ask = || {
            let verb = Verb::Land {
                bead: bead.clone(),
                failed: None,
            };
            match self.call(who, verb) {
                Ok(Reply::Landing { landing, .. }) => landing,
                other => panic!("the landing of {bead}: {other:?}"),
            }
        };
        if let Landing::May(may) = ask() {
            let mut forge = self.factory.of(&m.project).forge;
            let mut still = || ask() == Landing::May(may.clone());
            let Ok(put) = Crash::catch(|| forge.land(&may, &mut still)) else {
                // The command was cut off right after its push, and the
                // daemon lives on: it has to find out by itself.
                self.kills.set(self.kills.get() + 1);
                return;
            };
            assert!(matches!(put, Ok(Put::Done | Put::Moved)), "{put:?}");
            ask();
        }
    }

    fn quiet(&self, m: &Mission) -> bool {
        let held = self.factory.of(&m.project);
        let state = self.ledger(&m.project);
        let last = held.store.changes_since(ChangeSeq(0)).expect("changes");
        self.factory.mux.running().is_empty()
            && held.gate.running().is_empty()
            && state.intents.is_empty()
            && state.reactions.is_empty()
            && state.facts.is_empty()
            && state.closing.is_empty()
            && Some(state.cursor) == last.last().map(|change| change.seq)
    }

    /// Plays rounds until nothing is left to do: the daemon's turns, then
    /// every session, then every gate run comes to its end.
    fn play(&self, m: &Mission) {
        for _ in 0..120 {
            self.pass(RHYTHM);
            self.turns();
            self.sessions(m);
            self.factory.of(&m.project).gate.finish_all();
            if self.quiet(m) && !self.crash.is_armed() {
                return;
            }
            if self.quiet(m) {
                // The kill that is still to come finds a daemon at rest.
                self.crash.disarm();
            }
        }
        panic!(
            "the Mission never came to rest: {:#?}",
            self.ledger(&m.project)
        );
    }
}

/// What must hold when a Mission has come to rest, however often the
/// daemon was killed on the way.
fn landed_once_and_closed(stage: &Stage, m: &Mission) {
    let held = stage.factory.of(&m.project);
    let landings = held.forge.landings();
    let landed: Vec<&BeadId> = landings.iter().map(|(bead, ..)| bead).collect();
    assert_eq!(
        landed,
        [&m.tasks[0], &m.tasks[1]],
        "each task landed once, in order"
    );
    let changes = held.store.changes_since(ChangeSeq(0)).expect("changes");
    for task in &m.tasks {
        assert_eq!(held.store.show(task).unwrap().state, BeadState::Closed);
        let on_task = || changes.iter().filter(|change| change.bead == *task);
        let count = |is: fn(&ChangeKind) -> bool| on_task().filter(|c| is(&c.what)).count();
        assert_eq!(
            count(|what| matches!(what, ChangeKind::Closed)),
            1,
            "{task}"
        );
        let results = count(|what| matches!(what, ChangeKind::LandingResult { .. }));
        assert_eq!(results, 1, "{task}: the landing is on the bead once");
        let verdicts = count(|what| matches!(what, ChangeKind::GateVerdict { .. }));
        assert_eq!(verdicts, 1, "{task}: the verdict is on the bead once");
        let ended = count(|what| matches!(what, ChangeKind::SessionEnded { .. }));
        assert_eq!(ended, 1, "{task}: one session ended, with its report");
        let owners: BTreeSet<SeatAddress> = on_task()
            .filter_map(|change| match &change.what {
                ChangeKind::Claimed { owner, .. } => Some(owner.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(owners.len(), 1, "{task}: one owner");
    }
    // One gate run per head. A daemon killed right after a landing went
    // through finds the main line moved when it comes back, and checks the
    // head once more on it before it learns that the head has landed: one
    // run more per landing at most, and never a second landing.
    let runs = held.gate.started().len();
    let spare = stage.kills.get().min(2) as usize;
    assert!(
        (2..=2 + spare).contains(&runs),
        "{:#?}",
        held.gate.started()
    );
    // No session of a Sentinel was started twice.
    let started = stage.factory.mux.started();
    for task in &m.tasks {
        let theirs = started
            .iter()
            .filter(|(_, id)| id.seat().bead.as_ref() == Some(task));
        assert_eq!(theirs.count(), 1, "{task}: one session built it");
    }
    assert_eq!(
        stage.tokens.sessions().unwrap(),
        [],
        "no session outlived it"
    );
    assert_eq!(held.store.show(&m.epic).unwrap().state, BeadState::Closed);
}

#[test]
fn a_mission_lands_task_by_task_through_the_daemons_turns() {
    let stage = Stage::new();
    let m = mission(&stage);
    stage.go(&m.project, &m.epic);
    stage.play(&m);
    landed_once_and_closed(&stage, &m);
    assert_eq!(stage.kills.get(), 0);
}

#[test]
fn the_worktrees_of_a_closed_mission_are_gone_an_hour_later_wherever_the_daemon_dies() {
    // Kills after the n-th side effect of the clearing; 0: none.
    let clearing = |n: u64| {
        let stage = Stage::new();
        let m = mission(&stage);
        stage.go(&m.project, &m.epic);
        stage.play(&m);
        let mut trees = stage.factory.of(&m.project).trees;
        for task in &m.tasks {
            let seat = parsed(&format!("sentinel@{}/{task}", m.project));
            trees.worktree(&seat).expect("a worktree");
        }
        // Notes that nobody needs them, and keeps them for the hour.
        stage.pass(RHYTHM);
        stage.turns();
        let notes = stage.ledger(&m.project).worktrees;
        let until = notes.values().map(|kept| kept.until.expect("a time"));
        let first = until.min().expect("a note").unix_millis();
        assert!(first > T0 + 3600 * 1000, "an hour has not passed");
        stage.clock.set(first - 1);
        stage.turns();
        assert_eq!(trees.there().len(), m.tasks.len());

        let before = stage.crash.effects();
        if n > 0 {
            stage.crash.after(n);
        }
        for _ in 0..12 {
            stage.pass(RHYTHM);
            stage.turns();
        }
        stage.crash.disarm();
        assert_eq!(trees.there(), [], "killed after {n}");
        assert!(stage.ledger(&m.project).worktrees.is_empty());
        assert_eq!(stage.kills.get(), u32::from(n > 0), "killed after {n}");
        stage.crash.effects() - before
    };
    let effects = clearing(0);
    assert!(effects >= 6, "{effects} side effects");
    for n in 1..=effects {
        clearing(n);
    }
}

#[test]
fn a_session_gets_its_hints_with_the_answers_of_the_daemon() {
    let stage = Stage::new();
    let m = mission(&stage);
    stage.go(&m.project, &m.epic);
    stage.turns();
    let [(_, carrier)] = &stage.factory.mux.running()[..] else {
        panic!("the coordinating role was not started");
    };
    let who = stage.token_of(carrier).expect("its token");
    // Before its brief it is told that it has none.
    let answer = stage.ask(&who, &Request::new(Verb::Ready { limit: None }));
    assert_eq!(answer.hints, [Hint::NoBrief {}]);
    // The Slayer gets none.
    let answer = stage.ask(&stage.slayer, &Request::new(Verb::Ready { limit: None }));
    assert_eq!(answer.hints, []);
    assert!(matches!(answer.response, Response::Done(_)));
}

/// The daemon of a stage, whose beats find their time over at every look:
/// each does the least a beat does.
fn hurried(stage: &Stage) -> TestDaemon {
    let api = Api::new(
        stage.factory.clone(),
        stage.tokens.clone(),
        stage.proof.clone(),
        Settings::default(),
    );
    let pace = maykr_engine::Pace {
        elapsed: Rc::new(|| Duration::from_secs(100)),
        changes: Duration::from_secs(5),
        beat: Duration::from_secs(10),
    };
    Daemon::new(api.paced(pace), RHYTHM)
}

#[test]
fn a_mission_lands_though_no_beat_ever_has_time_for_more_than_one_thing() {
    let stage = Stage::new();
    let m = mission(&stage);
    *stage.daemon.borrow_mut() = hurried(&stage);
    stage.go(&m.project, &m.epic);
    let mut cuts = 0;
    // As `play`, whose every wait is a turn: here they are more and smaller.
    for _ in 0..3000 {
        let turn = stage.turn();
        cuts += u32::from(turn.as_ref().is_some_and(|turn| turn.cut));
        if turn.is_none() {
            stage.sessions(&m);
            stage.factory.of(&m.project).gate.finish_all();
            stage.pass(RHYTHM);
            if stage.quiet(&m) {
                break;
            }
        }
    }
    assert!(
        stage.quiet(&m),
        "{cuts} cuts: {:#?}",
        stage.ledger(&m.project)
    );
    assert!(cuts > 20, "only {cuts} beats were cut");
    landed_once_and_closed(&stage, &m);
    // What a beat does beside the engine is done too: the tokens of the
    // sessions that are gone are dead.
    let live = stage.tokens.sessions().unwrap();
    assert!(live.is_empty(), "{live:?}");
}

#[test]
fn a_beat_that_was_cut_goes_on_with_the_next_one_after_the_other_projects() {
    let stage = Stage::new();
    let maykr = stage.add_project("maykr");
    let orrery = stage.add_project("orrery");
    stage.turns();
    *stage.daemon.borrow_mut() = hurried(&stage);
    for title in ["One", "Two", "Three"] {
        stage.create(&maykr, BeadKind::Task, title, None);
    }
    let mut first = Vec::new();
    for _ in 0..8 {
        // A beat whose time is over took longer than the rhythm.
        stage.pass(RHYTHM);
        let turn = stage.turn().expect("a beat is due");
        first.push((turn.project, turn.cut));
    }
    let beaten: Vec<&ProjectKey> = first.iter().map(|(at, _)| at).collect();
    assert!(first.contains(&(maykr.clone(), true)), "{first:?}");
    // In turn, though the one has much to do and the other nothing.
    assert!(beaten.windows(2).all(|two| two[0] != two[1]), "{first:?}");
    let _ = orrery;
    let last = stage.factory.of(&maykr).store;
    let last = last.changes_since(ChangeSeq(0)).unwrap();
    assert_eq!(stage.ledger(&maykr).cursor, last.last().unwrap().seq);
}

/// The Slayer has a session of the UAC opened, and asks again when the daemon
/// died in the call. Gives the summon it runs under.
fn open(stage: &Stage, project: &ProjectKey) -> SummonId {
    let opening = Verb::SeatOpen {
        interactive: None,
        role: parsed("uac"),
        harness: None,
        yolo: None,
        asked_from: None,
    };
    let request = Request::new(opening).in_project(project.clone());
    match stage.ask(&stage.slayer, &request).response.into_result() {
        Ok(Reply::SeatOpened(opened)) => opened.summon,
        other => panic!("nothing was opened: {other:?}"),
    }
}

/// The token is minted before the ledger says that the seat is filled, and
/// both before the program runs. Wherever the daemon dies in between, there
/// is one session afterwards, with the token it was started with, and no
/// other token of the seat lives.
#[test]
fn an_opening_the_daemon_dies_in_leaves_one_session_and_one_token() {
    let opened = |n: u64| {
        let stage = Stage::new();
        let project = stage.add_project("maykr");
        stage.turns();
        let before = stage.crash.effects();
        if n > 0 {
            stage.crash.after(n);
        }
        let summon = open(&stage, &project);
        let effects = stage.crash.effects() - before;
        assert_eq!(stage.kills.get(), u32::from(n > 0), "killed after {n}");

        // What the dead one left is swept with the next beat.
        stage.pass(RHYTHM);
        stage.turns();
        let running = [(parsed("ganymede"), summon.clone())];
        assert_eq!(stage.factory.mux.running(), running, "killed after {n}");
        assert!(stage.token_of(&summon).is_some(), "killed after {n}");
        let live = stage.tokens.sessions().expect("the tokens");
        let live: Vec<_> = live.into_iter().map(|grant| grant.summon).collect();
        assert_eq!(live, std::slice::from_ref(&summon), "killed after {n}");
        let seated = stage.ledger(&project).seated;
        let seated: Vec<_> = seated.into_values().map(|seated| seated.id).collect();
        assert_eq!(seated, [summon], "killed after {n}");
        effects
    };
    let effects = opened(0);
    assert!(effects >= 2, "{effects} side effects");
    for n in 1..=effects {
        opened(n);
    }
}

/// A report ends neither an opened session nor its seat, and a daemon that is
/// killed after it and started again finds both as they were, long after it
/// would have stopped a session of its own. The next mail goes there too.
#[test]
fn an_opened_session_that_reported_is_still_there_for_a_daemon_that_starts_again() {
    let stage = Stage::new();
    let project = stage.add_project("maykr");
    stage.turns();
    let summon = open(&stage, &project);
    let session = stage.token_of(&summon).expect("its token");
    let running = [(parsed("ganymede"), summon.clone())];
    for (nth, text) in ["Where does it stand?", "And its view?"].iter().enumerate() {
        let post = Verb::Post {
            to: parsed("uac@maykr"),
            about: None,
            text: (*text).to_owned(),
        };
        let post = Request::new(post).in_project(project.clone());
        let posted = stage.ask(&stage.slayer, &post).response.into_result();
        assert!(posted.is_ok(), "{posted:?}");
        stage.pass(RHYTHM);
        stage.turns();
        let waiting = stage.ledger(&project).intents.into_keys();
        let id = waiting.max().expect("a summon for the mail");
        let sent = stage.factory.mux.sent(&running[0].0, &summon);
        assert!(sent.contains(&pointer(&id)), "{nth}: {sent:?}");

        let brief = Verb::Brief { summon: Some(id) };
        let Reply::Brief(brief) = stage.ok(&session, brief) else {
            panic!("no brief");
        };
        assert_eq!(brief.mail.len(), 1, "{nth}");
        let mail = brief.mail[0].id;
        stage.ok(&session, Verb::Ack { mail });
        let report = Report::Done { head: None };
        let told = stage.ok(&session, Verb::Report { report });
        let goes_on = matches!(told, Reply::Reported { goes_on: true, .. });
        assert!(goes_on, "{nth}: {told:?}");

        stage.restart();
        for _ in 0..30 {
            stage.pass(RHYTHM);
            stage.turns();
        }
        assert_eq!(stage.factory.mux.running(), running, "{nth}");
        assert_eq!(stage.factory.mux.started(), running, "{nth}");
        assert!(stage.token_of(&summon).is_some(), "{nth}");
    }
}

/// The daemon dies right after it minted the token, before the ledger says
/// anything: nothing holds the token, and it is dead with the next beat.
#[test]
fn a_token_nothing_was_started_with_is_dead_after_the_next_beat() {
    let stage = Stage::new();
    let project = stage.add_project("maykr");
    stage.turns();
    let summon: SummonId = parsed("0:opened:uac@maykr");
    let mut tokens = stage.tokens.clone();
    let minted = (tokens.mint_session(summon.seat(), &summon)).expect("the tokens");

    stage.restart();
    stage.turns();

    assert_eq!(tokens.lookup(&minted.token), Ok(Lookup::Dead));
    // And the seat is free: it can be opened.
    open(&stage, &project);
}

/// How many side effects the daemon has from the go to the rest.
fn effects_of_a_mission() -> u64 {
    let stage = Stage::new();
    let m = mission(&stage);
    let before = stage.crash.effects();
    stage.go(&m.project, &m.epic);
    stage.play(&m);
    stage.crash.effects() - before
}

/// The Mission with one kill, right after the `n`-th side effect from the
/// go: in the go itself, in a beat or in the call of a session.
fn killed_after(n: u64) {
    let stage = Stage::new();
    let m = mission(&stage);
    stage.crash.after(n);
    stage.go(&m.project, &m.epic);
    stage.play(&m);
    assert_eq!(stage.kills.get(), 1, "the kill after effect {n} never came");
    landed_once_and_closed(&stage, &m);
}

#[test]
fn a_daemon_killed_after_any_one_side_effect_loses_nothing_and_does_nothing_twice() {
    let effects = effects_of_a_mission();
    assert!(effects > 40, "the Mission has only {effects} side effects");
    // Every kill point is a Mission of its own with its own files, so
    // they are played side by side.
    const SIDE_BY_SIDE: u64 = 8;
    std::thread::scope(|scope| {
        for lane in 0..SIDE_BY_SIDE {
            scope.spawn(move || {
                for n in (1..=effects).filter(|n| n % SIDE_BY_SIDE == lane) {
                    killed_after(n);
                }
            });
        }
    });
}

#[test]
fn a_daemon_killed_again_and_again_still_brings_the_mission_to_its_end() {
    for every in [3, 5, 7, 11] {
        let stage = Stage::new();
        let m = mission(&stage);
        stage.crash.after(every);
        stage.go(&m.project, &m.epic);
        for _ in 0..400 {
            stage.pass(RHYTHM);
            let before = stage.kills.get();
            stage.turns();
            stage.sessions(&m);
            stage.factory.of(&m.project).gate.finish_all();
            if stage.kills.get() != before || !stage.crash.is_armed() {
                // It died in this round: the next kill is on its way.
                stage.crash.after(every);
            }
            if stage.quiet(&m) {
                break;
            }
        }
        stage.crash.disarm();
        stage.play(&m);
        assert!(
            stage.kills.get() > 5,
            "killed only {} times",
            stage.kills.get()
        );
        landed_once_and_closed(&stage, &m);
    }
}

// The backups beside the beats.

/// Copies nothing worth keeping, and fails for the Projects it is told to.
#[derive(Debug, Clone)]
struct Copying {
    projects: Vec<ProjectKey>,
    broken: Rc<RefCell<BTreeSet<ProjectKey>>>,
}

impl Copies for Copying {
    fn projects(&self) -> Result<Vec<ProjectKey>, String> {
        Ok(self.projects.clone())
    }

    fn copy(&mut self, project: &ProjectKey, to: &std::path::Path) -> Result<(), String> {
        if self.broken.borrow().contains(project) {
            return Err("the copy does not restore".to_owned());
        }
        std::fs::create_dir_all(to).map_err(|error| error.to_string())
    }
}

#[test]
fn a_backup_that_fails_and_a_target_out_of_reach_reach_the_inbox_once_and_stop_no_beat() {
    let stage = Stage::new();
    let argent = stage.add_project("argent");
    let maykr = stage.add_project("maykr");
    let every = Duration::from_secs(3600);
    let target = FakeShipping::new();
    target.make_unreachable();
    let copying = Copying {
        projects: vec![argent.clone(), maykr.clone()],
        broken: Rc::new(RefCell::new(BTreeSet::from([maykr.clone()]))),
    };
    let dir = stage._scratch.path().join("state/backups");
    let build_daemon = || {
        let backups = Backups::new(&dir, Plan { every, keep: 3 }, Box::new(copying.clone()))
            .not_waiting_for_the_disk()
            .shipping(Box::new(Inline::new(Box::new(target.clone()))));
        build(&stage.factory, &stage.tokens, &stage.proof)
            .with_backups(Rc::new(RefCell::new(backups)))
    };
    *stage.daemon.borrow_mut() = build_daemon();
    let keep = || {
        for _ in 0..50 {
            if stage.daemon.borrow_mut().keep(stage.now()).is_none() {
                return;
            }
        }
        panic!("the backups never come to rest");
    };
    let notices = || -> Vec<(ProjectKey, String)> {
        match stage.ok(&stage.slayer, Verb::Inbox {}) {
            Reply::Inbox { items } => items
                .iter()
                .map(|item| {
                    let text = serde_json::to_string(item).unwrap();
                    (item.project.clone(), text)
                })
                .collect(),
            other => panic!("no inbox: {other:?}"),
        }
    };

    keep();

    let told = notices();
    let about = |project: &ProjectKey, what: &str| {
        told.iter()
            .filter(|(at, text)| at == project && text.contains(what))
            .count()
    };
    assert_eq!(told.len(), 2, "{told:?}");
    // The failed copy lies with its own Project; the target is about none.
    assert_eq!(about(&maykr, "cannot be backed up"), 1);
    assert_eq!(about(&argent, "do not reach their target memory"), 1);
    // The beats go on, and it stays at one notice each, over the rhythm
    // and over a daemon that starts again, even one that is dismissed.
    assert_eq!(stage.turns().len(), 2);
    let trackers = [&argent, &maykr].map(|project| {
        let store = stage.factory.of(project).store;
        let beads = store.list(&maykr_core::BeadFilter::default()).unwrap();
        (project.clone(), beads[0].id.clone())
    });
    for (project, bead) in trackers {
        let dismiss = Request::new(Verb::Dismiss { bead }).in_project(project);
        let done = stage.ask(&stage.slayer, &dismiss);
        assert!(done.response.into_result().is_ok());
    }
    for _ in 0..3 {
        stage.pass(every);
        keep();
        *stage.daemon.borrow_mut() = build_daemon();
        keep();
    }
    assert_eq!(notices(), []);

    // Both are well again, and the next failure is news.
    copying.broken.borrow_mut().clear();
    target.make_reachable();
    stage.pass(every);
    keep();
    assert_eq!(notices(), []);
    target.make_unreachable();
    stage.pass(every);
    keep();
    assert_eq!(notices().len(), 1);
}

#[test]
fn what_no_project_takes_is_told_when_one_does() {
    let stage = Stage::new();
    let broken = Rc::new(RefCell::new(BTreeSet::from([parsed("maykr")])));
    let copying = Copying {
        projects: vec![parsed("maykr")],
        broken,
    };
    let dir = stage._scratch.path().join("state/backups");
    let plan = Plan {
        every: Duration::from_secs(3600),
        keep: 3,
    };
    let backups = Rc::new(RefCell::new(
        Backups::new(dir, plan, Box::new(copying)).not_waiting_for_the_disk(),
    ));
    *stage.daemon.borrow_mut() =
        build(&stage.factory, &stage.tokens, &stage.proof).with_backups(Rc::clone(&backups));
    let keep = || stage.daemon.borrow_mut().keep(stage.now());
    backups
        .borrow_mut()
        .add_news("Something happened.")
        .unwrap();
    // There is no Project yet: it is not lost, and not tried in a loop.
    assert!(keep().is_some_and(|line| line.contains("cannot be told")));
    assert_eq!(keep(), None);
    let maykr = stage.add_project("maykr");
    stage.pass(Duration::from_secs(60));
    for _ in 0..10 {
        keep();
    }
    assert_eq!(backups.borrow().untold(), []);
    let store = stage.factory.of(&maykr).store;
    let beads = store.list(&maykr_core::BeadFilter::default()).unwrap();
    assert!(
        beads[0]
            .metadata
            .values()
            .any(|entry| entry.contains("Something happened."))
    );
}

/// An Arena that is there and does not list its sessions comes back only
/// when a person puts right what its mux complains of. So he hears it, with
/// the reason, and once for all the Projects that have seats there.
#[test]
fn why_an_arena_lists_no_sessions_reaches_the_inbox_once_when_it_stays_so() {
    let stage = Stage::new();
    // The first of them takes what is about none.
    let (argent, maykr) = (stage.add_project("argent"), stage.add_project("maykr"));
    let refuses = |why: Option<&str>| (stage.factory.mux).refuses_lists(&parsed("triton"), why);
    // The beats of a time, and what the daemon says to it.
    let beats = |seconds: u64| {
        for _ in 0..seconds / RHYTHM.as_secs() {
            stage.pass(RHYTHM);
            assert_eq!(stage.turns().len(), 2);
            let mut daemon = stage.daemon.borrow_mut();
            if let Some(line) = daemon.look(stage.now()) {
                assert!(line.contains("the Slayer was told"), "{line}");
                // With that all is said.
                assert_eq!(daemon.look(stage.now()), None);
            }
        }
    };
    let ask = |verb| {
        let request = Request::new(verb).in_project(argent.clone());
        let answer = stage.ask(&stage.slayer, &request).response.into_result();
        answer.expect("an answer")
    };
    let inbox = || match ask(Verb::Inbox {}) {
        Reply::Inbox { items } => items,
        other => panic!("no inbox: {other:?}"),
    };
    // The one notice there is, which he reads and dismisses.
    let read = || {
        let items = inbox();
        let [notice] = &items[..] else {
            panic!("not one notice: {items:?}");
        };
        let bead = notice.bead.clone();
        ask(Verb::Dismiss { bead });
        assert_eq!(inbox(), []);
        notice.text.clone()
    };

    // A mux that is slow for a moment is no news, and not the next time
    // either: it is counted from the beginning.
    for _ in 0..3 {
        refuses(Some("it gave no answer in time"));
        beats(40);
        refuses(None);
        beats(4);
    }
    assert_eq!(inbox(), []);

    // A terminal in its way stays there.
    refuses(Some(STRAY));
    beats(60);
    assert_eq!(inbox(), []);
    beats(2);
    let told = read();
    assert!(told.contains(STRAY) && told.contains("triton"), "{told}");
    // Nothing is said twice, whichever Project has its beat.
    beats(300);
    assert_eq!(inbox(), []);

    // He closes it, and the mux names the next one.
    let next = "the terminal labelled \"logs\" is none of this mux: close it";
    refuses(Some(next));
    beats(62);
    assert!(read().contains(next));

    // That one goes too, and all is well. What a Project said that can be
    // opened no more does not stand for ever: the first one is news again.
    stage.factory.make_unavailable(&maykr);
    refuses(None);
    beats(4);
    refuses(Some(STRAY));
    beats(62);
    assert!(read().contains(STRAY));
}

/// A host nobody ever hears from.
struct Gone;

impl maykr_core::ArenaExec for Gone {
    fn run(
        &self,
        arena: &ArenaName,
        _: &maykr_core::Call,
    ) -> Result<maykr_core::Ran, maykr_core::ExecError> {
        Err(maykr_core::ExecError::Unreachable {
            arena: arena.clone(),
            reason: "no answer".to_owned(),
        })
    }
}

#[test]
fn an_arena_that_stays_away_reaches_the_inbox_once_and_as_soon_as_there_is_one() {
    let stage = Stage::new();
    let time = Rc::new(Cell::new(Duration::ZERO));
    let clock = Rc::clone(&time);
    let contacts = maykr_daemon::Contacts::by_clock(Rc::new(move || clock.get()));
    contacts.watch(&parsed("triton"), Rc::new(Gone), None);
    let daemon = build(&stage.factory, &stage.tokens, &stage.proof).with_contacts(contacts);
    *stage.daemon.borrow_mut() = daemon;
    let look = || {
        let line = stage.daemon.borrow_mut().look(stage.now());
        line.unwrap_or_default()
    };
    let wait = || {
        time.set(time.get() + maykr_api::AWAY);
        stage.pass(maykr_api::AWAY);
    };
    assert!(look().contains("triton: it does not answer"));
    assert_eq!(look(), "", "once is no news for the Slayer");
    // There is no Project yet, and so no Inbox.
    wait();
    assert!(look().contains("the Slayer cannot be told"));
    assert_eq!(look(), "", "not in a tight loop");
    stage.add_project("maykr");
    for _ in 0..4 {
        wait();
        look();
    }
    let Reply::Inbox { items } = stage.ok(&stage.slayer, Verb::Inbox {}) else {
        panic!("no inbox");
    };
    let told: Vec<String> = items
        .iter()
        .map(|item| serde_json::to_string(item).unwrap())
        .filter(|text| text.contains("The arena triton does not answer"))
        .collect();
    assert_eq!(told.len(), 1, "{told:?}");
}

/// A host that hangs as long as it is away, and that only answers else.
struct Comes(Rc<Cell<bool>>);

impl maykr_core::ArenaExec for Comes {
    fn run(
        &self,
        arena: &ArenaName,
        call: &maykr_core::Call,
    ) -> Result<maykr_core::Ran, maykr_core::ExecError> {
        if self.0.get() {
            return Gone.run(arena, call);
        }
        Ok(maykr_core::Ran {
            code: Some(0),
            stdout: String::new(),
            stderr: String::new(),
        })
    }
}

/// The Arena of the Sentinels goes away before the first of them starts, and
/// comes back minutes later. Meanwhile whoever asks is answered, and the
/// other Arena works on: its role takes up a second Mission and assigns the
/// tasks. Then everything that waited is done, once.
#[test]
fn an_arena_that_stops_answering_in_the_middle_holds_up_nobody() {
    let stage = Stage::new();
    let triton: ArenaName = parsed("triton");
    let (time, away) = (Rc::new(Cell::new(Duration::ZERO)), Rc::default());
    let clock = Rc::clone(&time);
    let contacts = maykr_daemon::Contacts::by_clock(Rc::new(move || clock.get()));
    contacts.watch(&triton, Rc::new(Comes(Rc::clone(&away))), None);
    let daemon = build(&stage.factory, &stage.tokens, &stage.proof).with_contacts(contacts);
    *stage.daemon.borrow_mut() = daemon;

    let first = mission(&stage);
    let (project, epic) = (&first.project, BeadKind::Epic);
    let second = stage.create(project, epic, "Ship the gadget", None);
    let task = |title| stage.create(project, BeadKind::Task, title, Some(&second));
    let second = Mission {
        project: project.clone(),
        tasks: [task("Its model"), task("Its view")],
        epic: second,
    };
    stage.turns();
    let all = || first.tasks.iter().chain(&second.tasks);
    let show = |bead: &BeadId| stage.factory.of(project).store.show(bead).unwrap();
    // A minute of the daemon, with the sessions that run meanwhile. What the
    // daemon said of the Arena is given.
    let minute = |m: &Mission| {
        let mut said = String::new();
        for _ in 0..30 {
            time.set(time.get() + RHYTHM);
            stage.pass(RHYTHM);
            stage.turns();
            said += &stage
                .daemon
                .borrow_mut()
                .look(stage.now())
                .unwrap_or_default();
            stage.sessions(m);
            // Nobody who asks is held up or refused.
            stage.ok(&stage.slayer, Verb::Inbox {});
        }
        said
    };
    let told = || {
        let Reply::Inbox { items } = stage.ok(&stage.slayer, Verb::Inbox {}) else {
            panic!("no inbox");
        };
        let items = items
            .iter()
            .map(|item| serde_json::to_string(item).unwrap());
        items
            .filter(|text| text.contains("The arena triton does not answer"))
            .count()
    };

    away.set(true);
    stage.factory.mux.make_unreachable(&triton);
    stage.go(project, &first.epic);
    let said = minute(&first);
    assert!(said.contains("triton: it does not answer"), "{said}");
    stage.go(project, &second.epic);
    for _ in 0..4 {
        minute(&second);
    }
    for task in all() {
        let seat = parsed(&format!("sentinel@maykr/{task}"));
        assert_eq!(show(task).assigned, Some(seat), "{task} is assigned");
    }
    let of_sentinels = || {
        let started = stage.factory.mux.started().into_iter();
        let beads = started.filter_map(|(_, id)| id.seat().bead.clone());
        beads.collect::<Vec<_>>()
    };
    assert_eq!(of_sentinels(), []);
    assert_eq!(told(), 1, "the Slayer hears of it, once");

    away.set(false);
    stage.factory.mux.make_reachable(&triton);
    let said = minute(&second);
    assert!(said.contains("it answers again"), "{said}");
    stage.play(&second);
    let landed = stage.factory.of(project).forge.landings();
    for task in all() {
        assert_eq!(show(task).state, BeadState::Closed, "{task}");
        let landings = landed.iter().filter(|(bead, ..)| bead == task);
        assert_eq!(landings.count(), 1, "one landing of {task}");
        let started = of_sentinels().into_iter().filter(|bead| bead == task);
        assert_eq!(started.count(), 1, "one session for {task}");
    }
    for epic in [&first.epic, &second.epic] {
        assert_eq!(show(epic).state, BeadState::Closed);
    }
    assert_eq!(told(), 1, "told more than once");
}

/// A chore that says each time that it had a turn.
#[derive(Debug)]
struct Counting(Rc<Cell<u32>>);

impl maykr_daemon::Chore for Counting {
    fn turn(&mut self, _: Timestamp) -> Option<String> {
        self.0.set(self.0.get() + 1);
        None
    }
}

/// An onboarding session belongs to no Project, so no beat looks after it:
/// the daemon does, between two beats and once per rhythm.
#[test]
fn an_onboarding_session_that_ended_is_let_go_between_two_beats() {
    let stage = Stage::new();
    let arena: ArenaName = parsed("ganymede");
    stage.factory.checkouts.arena(&arena, "/home/tester");
    let made = maykr_testkit::Made {
        dir: "work/widget".to_owned(),
        remotes: vec![(
            "origin".to_owned(),
            "git@forge.example:acme/widget.git".to_owned(),
        )],
        ..maykr_testkit::Made::default()
    };
    stage.factory.checkouts.make(&arena, made);
    let ask = maykr_api::OnboardAsk {
        path: "~/work/widget".to_owned(),
        ..maykr_api::OnboardAsk::default()
    };
    let Reply::OnboardOpened(opened) = stage.ok(&stage.slayer, Verb::OnboardOpen { ask }) else {
        panic!("not opened");
    };
    // The record is a file in the state of the daemon, for its owner alone.
    let record = stage.factory.state.join(ONBOARDING).join("widget.json");
    assert!(record.is_file());
    let tidy = || stage.daemon.borrow_mut().tidy(stage.now());

    // It runs: there is nothing to say, however often the daemon looks.
    assert_eq!(tidy(), None);
    stage.pass(RHYTHM);
    assert_eq!(tidy(), None);

    stage.factory.mux.end(&arena, &opened.summon);
    // Within one rhythm the mux is asked once.
    assert_eq!(tidy(), None);
    stage.pass(RHYTHM);
    let line = tidy().expect("it ended");
    assert_eq!(
        line,
        "the onboarding session of widget has ended: nothing of it is kept"
    );
    assert!(!record.exists());
    assert_eq!(stage.factory.mux.forgotten(), [(arena, opened.summon)]);
    stage.pass(RHYTHM);
    assert_eq!(tidy(), None);
}

#[test]
fn the_chore_has_its_turn_beside_the_onboarding_sessions() {
    let stage = Stage::new();
    let turns = Rc::new(Cell::new(0));
    let daemon = build(&stage.factory, &stage.tokens, &stage.proof)
        .with_chore(Box::new(Counting(Rc::clone(&turns))));
    *stage.daemon.borrow_mut() = daemon;

    for _ in 0..3 {
        assert_eq!(stage.daemon.borrow_mut().tidy(stage.now()), None);
    }

    assert_eq!(turns.get(), 3);
}

#[test]
fn every_chore_has_its_turn() {
    let stage = Stage::new();
    let (one, two) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let daemon = build(&stage.factory, &stage.tokens, &stage.proof)
        .with_chore(Box::new(Counting(Rc::clone(&one))))
        .with_chore(Box::new(Counting(Rc::clone(&two))));
    *stage.daemon.borrow_mut() = daemon;

    stage.daemon.borrow_mut().tidy(stage.now());

    assert_eq!((one.get(), two.get()), (1, 1));
}

/// The Slayer sits at a terminal of their own and takes the seat of the
/// coordinating role. A daemon built anew knows it from the ledger alone.
#[test]
fn a_seat_taken_by_hand_is_in_the_list_and_is_shown_also_by_the_next_daemon() {
    let stage = Stage::new();
    let project = stage.add_project("maykr");
    let here = parsed("ganymede");
    stage.factory.terminals.open(&here, "terminal:1", 4711);
    let terminal = Some(TerminalClaim {
        name: "terminal:1".to_owned(),
        under: vec![4711, 1],
    });
    let at = stage.now();
    stage.ok(&stage.slayer, Verb::SeatTake { terminal });
    stage.restart();
    let uac: SeatAddress = parsed("uac@maykr");
    let listed = || match stage.ok(&stage.slayer, Verb::Sessions {}) {
        Reply::Sessions { sessions, .. } => sessions,
        other => panic!("no sessions: {other:?}"),
    };
    let shown = || {
        let session = WhichSession::Seat(uac.clone());
        match stage.ok(&stage.slayer, Verb::SessionShow { session }) {
            Reply::SessionShown { session, .. } => *session,
            other => panic!("no session: {other:?}"),
        }
    };
    let said = |row: &SessionRow| (row.seat.clone(), row.state.clone(), row.known.since);

    let rows = listed();
    assert_eq!(rows.len(), 1, "{rows:?}");
    let wanted = (uac.clone(), "running".to_owned(), Some(at));
    assert_eq!(said(&rows[0]), wanted);
    assert_eq!(said(&shown()), wanted);

    // The terminal is closed, and no beat has seen it yet.
    stage.factory.terminals.close(&here, "terminal:1");
    for row in [listed().remove(0), shown()] {
        assert_eq!(row.state, "absent");
        assert!(
            row.problem
                .is_some_and(|why| why.contains("terminal is gone"))
        );
    }
    // The next beat gives the seat back.
    stage.pass(RHYTHM);
    stage.turns();
    assert!(stage.ledger(&project).seated.is_empty());
    assert_eq!(listed(), []);
}
