//! The summon pump against the fakes: from a change to one session, the
//! receipt, the reconciling tick and the cap, and all of it again with the
//! engine killed after every side effect.

mod adopt;
mod alarms;
mod arrival;
mod brief;
mod closing;
mod config;
mod crash;
mod delivery;
mod end_to_end;
mod ending;
mod flows;
mod forget;
mod gate;
mod hidden;
mod hold;
mod hops;
mod inbox;
mod kept;
mod landing;
mod lease;
mod lifecycle;
mod limits;
mod mail;
mod opened;
mod pace;
mod parent;
mod pump;
mod scenario;
mod seated;
mod silence;
mod stalls;
mod tick;
mod tier;
mod waits;
mod work;
mod worktrees;

use std::collections::BTreeMap;
use std::str::FromStr;
use std::time::Duration;

use maykr_core::rule::{RuleSet, SeatScope};
use maykr_core::steering::{Action, Guarded, Steering};
use maykr_core::{
    Actor, ArenaName, BeadId, BeadKind, BeadState, BeadStore, ChangeKind, ChangeSeq, CommitId,
    ForgeError, GateRun, InboxKind, Intent, Lander, Landing, LandingResult, LedgerState, MayLand,
    Models, Mux, NewBead, NotLanded, Owner, ParseError, Put, Report, SeatAddress, SessionId,
    SummonId, Timestamp, Verdict,
};
use maykr_engine::{
    Brief, Config, DEFAULT_MAX_HOPS, Engine, EngineError, InboxItem, RoleConfig, Tiers, pointer,
};
use maykr_testkit::{Crash, FakeForge, FakeGate, FakeLedger, FakeMux, SharedBeadStore};

const T0: Timestamp = Timestamp::from_unix_millis(1_798_000_000_000);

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

/// Where the coordinating role and the planner run.
fn ganymede() -> ArenaName {
    parsed("ganymede")
}

/// Where the Sentinels run.
fn triton() -> ArenaName {
    parsed("triton")
}

fn uac() -> SeatAddress {
    parsed("uac@maykr")
}

/// The Sentinel seat of a bead.
fn sentinel(bead: &BeadId) -> SeatAddress {
    parsed(&format!("sentinel@maykr/{bead}"))
}

/// The id of the summon that rule `rule` gives for change `seq` and a seat.
fn summon(seq: ChangeSeq, rule: &str, seat: &SeatAddress) -> SummonId {
    SummonId::new(seq, &parsed(rule), seat)
}

/// A commit id made of one hex digit: a head a Sentinel reports.
fn commit(digit: char) -> CommitId {
    let text: String = std::iter::repeat_n(digit, 40).collect();
    parsed(&text)
}

/// The verdict of the gate as the daemon records it.
fn verdict(head: &CommitId, base: &CommitId, verdict: Verdict) -> ChangeKind {
    let evidence = (verdict == Verdict::Red).then(|| EVIDENCE.to_owned());
    ChangeKind::GateVerdict {
        head: head.clone(),
        base: base.clone(),
        verdict,
        evidence,
    }
}

/// Where the gate of the tests says the evidence of a red run is.
const EVIDENCE: &str = "gate/run.log";

fn landed(commit: &CommitId) -> ChangeKind {
    ChangeKind::LandingResult {
        result: LandingResult::Landed {
            commit: commit.clone(),
        },
    }
}

/// The receipt deadline of the test configuration, in seconds.
const DEADLINE: u64 = 60;

/// How long a session has to stop on a hold in the test configuration, in
/// seconds.
const HOLD_DEADLINE: u64 = 120;

/// The lease of the test configuration, in seconds. The daemon renews it
/// when less than half is left.
const LEASE: u64 = 3600;

/// Three roles on two Arenas: planner and coordinator on ganymede, one seat
/// each for the Project; Sentinels on triton, one seat per bead, claiming.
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
        receipt_deadline: Duration::from_secs(DEADLINE),
        lease: Duration::from_secs(LEASE),
        max_starts: 3,
        max_hops: DEFAULT_MAX_HOPS,
        hold_deadline: Duration::from_secs(HOLD_DEADLINE),
        silent_after: Duration::ZERO,
        not_arrived: maykr_engine::DEFAULT_NOT_ARRIVED.to_owned(),
        new_summon: maykr_engine::DEFAULT_NEW_SUMMON.to_owned(),
    }
}

/// What the tiers stand for in these tests: on `some-agent`, which every
/// role names, and on `other-agent`. A third harness has no such table.
fn tiers() -> Tiers {
    let models = |[flagship, balanced, budget]: [&str; 3]| Models {
        flagship: flagship.to_owned(),
        balanced: balanced.to_owned(),
        budget: budget.to_owned(),
    };
    Tiers {
        harness: "some-agent".to_owned(),
        models: BTreeMap::from([
            (
                "some-agent".to_owned(),
                models(["large", "medium", "small"]),
            ),
            ("other-agent".to_owned(), models(["vast", "fair", "tiny"])),
        ]),
        efforts: BTreeMap::from([("some-agent".to_owned(), "high".to_owned())]),
    }
}

type TestEngine = Engine<SharedBeadStore, FakeMux, FakeLedger, FakeGate, FakeForge>;

/// The fakes an engine runs over, and a Mission with a go: the epic
/// `mission` with the tasks `one` and `two` below it. The fakes outlive
/// every engine built over them. The ledger is caught up: what the setup
/// wrote is behind the cursor.
struct World {
    crash: Crash,
    store: SharedBeadStore,
    mux: FakeMux,
    ledger: FakeLedger,
    gate: FakeGate,
    forge: FakeForge,
    /// The rules the engines of this world run under.
    rules: RuleSet,
    config: Config,
    mission: BeadId,
    one: BeadId,
    two: BeadId,
}

fn world() -> World {
    let crash = Crash::new();
    let mut store = SharedBeadStore::new().crashing(&crash);
    let mut add = |kind, title: &str, parent: Option<&BeadId>| {
        let mut new = NewBead::new(kind, title);
        new.parent = parent.cloned();
        store.create(&Actor::Slayer, new, T0).expect("create")
    };
    let mission = add(BeadKind::Epic, "Ship the skeleton", None);
    let one = add(BeadKind::Task, "Add the workspace", Some(&mission));
    let two = add(BeadKind::Task, "Add the check", Some(&mission));
    let w = World {
        mux: FakeMux::new().crashing(&crash),
        ledger: FakeLedger::new().crashing(&crash),
        gate: FakeGate::new().crashing(&crash),
        forge: FakeForge::new().crashing(&crash),
        rules: RuleSet::default_set(),
        crash,
        store,
        config: config(),
        mission,
        one,
        two,
    };
    w.steer(Action::Go, &w.mission);
    w.catch_up();
    w
}

impl World {
    /// A new engine over the same fakes: what a restarted daemon is.
    fn engine(&self) -> TestEngine {
        let store = Guarded::new(self.store.clone(), Steering::default());
        let (mux, ledger) = (self.mux.clone(), self.ledger.clone());
        let evidence = (self.gate.clone(), self.forge.clone());
        Engine::new(
            store,
            mux,
            ledger,
            evidence,
            self.rules.clone(),
            self.config.clone(),
        )
        .expect("a valid configuration")
    }

    /// The work store as the Slayer and the tests write to it.
    fn store(&self) -> SharedBeadStore {
        self.store.clone()
    }

    /// Creates a bead as the Slayer.
    fn add(&self, kind: BeadKind, title: &str, parent: Option<&BeadId>) -> BeadId {
        let mut new = NewBead::new(kind, title);
        new.parent = parent.cloned();
        self.store()
            .create(&Actor::Slayer, new, T0)
            .expect("create")
    }

    /// Previews an action and applies it, as the Slayer.
    fn steer(&self, action: Action, bead: &BeadId) {
        let steering = Steering::default();
        let mut store = self.store();
        let preview = steering.preview(&store, action, bead).expect("preview");
        steering
            .apply(&mut store, &preview.token, &Actor::Slayer, T0)
            .expect("apply");
    }

    /// The number of the latest change.
    fn last_change(&self) -> ChangeSeq {
        let changes = self.store.changes_since(ChangeSeq(0)).expect("changes");
        changes.last().map_or(ChangeSeq(0), |change| change.seq)
    }

    /// The number of the latest change an actor made.
    fn last_change_of(&self, actor: &Actor) -> ChangeSeq {
        let changes = self.store.changes_since(ChangeSeq(0)).expect("changes");
        let theirs = changes.iter().rev().find(|change| change.actor == *actor);
        theirs.map_or(ChangeSeq(0), |change| change.seq)
    }

    /// Puts the cursor on the latest change and forgets everything else, as
    /// a daemon that begins now.
    fn catch_up(&self) {
        self.ledger.set(LedgerState {
            cursor: self.last_change(),
            ..LedgerState::default()
        });
    }

    /// The Slayer assigns a bead to its Sentinel seat. Gives the id of the
    /// summon that follows from it under the default rules.
    fn assign(&self, bead: &BeadId) -> SummonId {
        let seat = sentinel(bead);
        self.store()
            .assign(&Actor::Slayer, bead, &seat, T0)
            .expect("assign");
        summon(self.last_change(), "r4-assign", &seat)
    }

    /// The Slayer says go on a new epic. Gives the id of the summon for the
    /// coordinating role that follows from it under the default rules.
    fn go_on_a_new_epic(&self, title: &str) -> SummonId {
        let epic = self.add(BeadKind::Epic, title, None);
        self.steer(Action::Go, &epic);
        summon(self.last_change(), "r3", &uac())
    }

    /// The Slayer assigns a bead; its Sentinel is started at second 1 and
    /// fetches its brief as `session` at second 2. Gives the summon the
    /// session runs under.
    fn at_work(&self, bead: &BeadId, session: &str) -> SummonId {
        let id = self.assign(bead);
        let mut engine = self.engine();
        engine.pump(t(1)).expect("pump");
        engine.brief(&id, &parsed(session), t(2)).expect("brief");
        id
    }

    /// The coordinating role is at work: the Slayer said go on a new epic,
    /// the session was started at second 1 and fetched its brief as
    /// `session` at second 2. Gives the summon the session runs under.
    fn coordinating(&self, session: &str) -> SummonId {
        let id = self.go_on_a_new_epic("One more Mission");
        let mut engine = self.engine();
        engine.pump(t(1)).expect("pump");
        engine.brief(&id, &parsed(session), t(2)).expect("brief");
        id
    }

    /// The Sentinel of a bead works as `session`, reports done with a head
    /// at second 3 and its process exits. The daemon reads the report at
    /// second 4: under the default rules the gate is started for the head.
    fn offered(&self, bead: &BeadId, session: &str, head: &CommitId) {
        self.at_work(bead, session);
        let report = Report::Done {
            head: Some(head.clone()),
        };
        let mut engine = self.engine();
        engine
            .report(&parsed(session), report, t(3))
            .expect("report");
        self.exit(&sentinel(bead));
        engine.pump(t(4)).expect("pump");
    }

    /// As `offered`, and the gate has run: its verdict is on the bead at
    /// second 5. Green unless the test scripted the head to fail.
    fn judged(&self, bead: &BeadId, session: &str, head: &CommitId) {
        self.offered(bead, session, head);
        self.gate.finish_all();
        self.engine().tick(t(5)).expect("tick");
    }

    /// What `maykr land` does: it asks what may land, puts that on the main
    /// line, and asks what became of it.
    fn land(&self, actor: &Actor, bead: &BeadId, now: Timestamp) -> Result<Landing, EngineError> {
        let asked = self.engine().request_landing(actor, bead, None, now)?;
        let Landing::May(may) = asked else {
            return Ok(asked);
        };
        let failed = self.put(&may);
        self.engine()
            .request_landing(actor, bead, failed.as_ref(), now)
    }

    /// Puts on the main line what may land. Gives why it did not go through.
    fn put(&self, may: &MayLand) -> Option<NotLanded> {
        let (refused, reason) = match self.forge.clone().land(may, &mut || true) {
            Ok(Put::Done | Put::Moved) => return None,
            Ok(Put::Refused { reason }) => (true, reason),
            Err(ForgeError::Unavailable { reason }) => (false, reason),
            Err(error) => (false, error.to_string()),
        };
        let head = may.head.clone();
        Some(NotLanded {
            head,
            refused,
            reason,
        })
    }

    /// The run of the gate for a head of a bead on a base.
    fn run(&self, bead: &BeadId, head: &CommitId, base: &CommitId) -> GateRun {
        GateRun {
            bead: bead.clone(),
            head: head.clone(),
            base: base.clone(),
        }
    }

    fn is_closed(&self, bead: &BeadId) -> bool {
        self.store.show(bead).expect("show").state == BeadState::Closed
    }

    /// The session that runs for a seat: the id it runs under, and what it
    /// calls itself. Every start gives a session of another name.
    fn session_of(&self, seat: &SeatAddress) -> Option<(SummonId, SessionId)> {
        let arena = &self.config.roles[&seat.role].arena;
        let sessions = self.mux.list(arena).ok()?;
        let fills = |session: &maykr_core::Session| session.running && session.spec.seat == *seat;
        let running = sessions.into_iter().find(fills)?;
        let started = self.mux.started();
        let nth = started.iter().rposition(|(_, id)| *id == running.id)?;
        Some((running.id, parsed(&format!("s-{}", nth + 1))))
    }

    /// The session of a seat makes its first calls: it fetches the brief it
    /// was started with and every brief it was pointed to. Gives what it
    /// got; nothing when no session runs for the seat.
    fn fetch(&self, engine: &mut TestEngine, seat: &SeatAddress, now: Timestamp) -> Vec<Brief> {
        let Some((carrier, session)) = self.session_of(seat) else {
            return Vec::new();
        };
        let arena = &self.config.roles[&seat.role].arena;
        let sent = self.mux.sent(arena, &carrier);
        let state = self.ledger.state();
        let pointed = state
            .intents
            .keys()
            .filter(|id| sent.contains(&pointer(id)));
        let ids = std::iter::once(&carrier).chain(pointed);
        ids.filter_map(|id| engine.brief(id, &session, now).ok())
            .collect()
    }

    /// The process of the session of a seat exits.
    fn exit(&self, seat: &SeatAddress) {
        if let Some((carrier, _)) = self.session_of(seat) {
            self.mux.end(&self.config.roles[&seat.role].arena, &carrier);
        }
    }

    /// Creates the tracker bead of the Project.
    fn tracker(&self) -> BeadId {
        self.add(BeadKind::Tracker, "maykr", None)
    }

    /// The owner of a bead, if it has one.
    fn owner(&self, bead: &BeadId) -> Option<Owner> {
        self.store.show(bead).expect("show").owner
    }

    /// Every change to a bead that is not a creation, with its actor.
    fn changes_to(&self, bead: &BeadId) -> Vec<(Actor, ChangeKind)> {
        let changes = self.store.changes_since(ChangeSeq(0)).expect("changes");
        let on_bead = changes.into_iter().filter(|change| change.bead == *bead);
        on_bead.map(|change| (change.actor, change.what)).collect()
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
        let changes = self.changes_to(bead).into_iter();
        let facts = changes.filter(|(actor, what)| *actor == Actor::Daemon && fact(what));
        facts.map(|(_, what)| what).collect()
    }

    /// The bead of the change that led to a summon the ledger holds.
    fn intent_bead(&self, id: &SummonId) -> BeadId {
        self.intent(id).bead
    }

    /// The intent the ledger holds under an id.
    fn intent(&self, id: &SummonId) -> Intent {
        let state = self.ledger.state();
        let intent = state.intents.get(id);
        intent
            .unwrap_or_else(|| panic!("the ledger holds no intent {id}"))
            .clone()
    }
}

/// The daemon beats from second `from` on, `beats` times.
fn beat(w: &World, from: u64, beats: u64) {
    for second in from..from + beats {
        w.engine().pump(t(second)).unwrap();
        w.engine().tick(t(second)).unwrap();
    }
}

/// The notices that wait in the Inbox: each with its bead.
fn notices(w: &World) -> Vec<(BeadId, String)> {
    let items = w.engine().inbox_slayer().unwrap().into_iter();
    let notice = |item| match item {
        InboxItem::Note {
            bead,
            kind: InboxKind::Notice,
            text,
        } => Some((bead, text)),
        _ => None,
    };
    items.filter_map(notice).collect()
}

/// The one notice there is, which must be on `bead` and say all of `words`.
fn the_notice(w: &World, bead: &BeadId, words: &[&str]) {
    let notices = notices(w);
    let [(on, text)] = &notices[..] else {
        panic!("not one notice: {notices:?}");
    };
    assert_eq!(on, bead);
    for word in words {
        assert!(text.contains(word), "no {word:?} in {text:?}");
    }
}

/// The Slayer read the notice and took it out of the Inbox. Long after, it
/// has not come back.
fn dismissed_for_good(w: &World, bead: &BeadId, at: u64) {
    w.engine().dismiss(bead, &Actor::Slayer, t(at)).unwrap();
    beat(w, at, 3);
    beat(w, at + 100 * DEADLINE, 3);
    assert_eq!(notices(w), []);
}
