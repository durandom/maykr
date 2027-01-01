//! The exit test of step 10: the engine over the real git forge and the
//! real local gate, in throwaway repositories.
//!
//! - A red gate goes back to the owner three times and no more.
//! - A landing that meets a conflict does not land.
//! - A Sentinel that falls silent is brought back without the Slayer.
//!
//! Sessions are scripted: a Sentinel works in the worktree of its seat,
//! publishes its branch and reports its head; the coordinating role asks
//! for the landing when the gate is green. The work store, the mux and the
//! ledger are the fakes; the gate runs a real check on real commits and
//! the forge lands on a real remote.

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::thread;
use std::time::{Duration, Instant};

use maykr_core::rule::{RuleSet, SeatScope};
use maykr_core::steering::{Action, Guarded, Steering};
use maykr_core::{
    Actor, ArenaName, BeadId, BeadKind, BeadState, BeadStore, ChangeKind, ChangeSeq, CommitId,
    Gate, Lander, Landing, LandingResult, LedgerState, Mux, NewBead, ParseError, Put, Report,
    SeatAddress, SessionId, SummonId, Timestamp, Verdict, Worktrees,
};
use maykr_engine::{
    Brief, Config, DEFAULT_HOLD_DEADLINE, DEFAULT_MAX_HOPS, DEFAULT_SILENT_AFTER, Engine,
    MAY_LAND_RULE, RoleConfig, SILENT_TEXT, pointer,
};
use maykr_forge_git::GitForge;
use maykr_git_lab::{Lab, MAIN};
use maykr_testkit::{FakeGate, FakeLedger, FakeMux, SharedBeadStore};

const T0: Timestamp = Timestamp::from_unix_millis(1_798_000_000_000);

fn t(seconds: u64) -> Timestamp {
    Timestamp::from_unix_millis(T0.unix_millis() + seconds * 1000)
}

fn parsed<T: FromStr<Err = ParseError>>(text: &str) -> T {
    text.parse().unwrap_or_else(|e| panic!("{text:?}: {e}"))
}

fn uac() -> SeatAddress {
    parsed("uac@maykr")
}

fn sentinel(bead: &BeadId) -> SeatAddress {
    parsed(&format!("sentinel@maykr/{bead}"))
}

/// Three roles on two Arenas, as the Project of the engine's own tests.
fn config() -> Config {
    let role = |arena: &str, scope, claims| RoleConfig {
        arena: parsed::<ArenaName>(arena),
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
        hold_deadline: DEFAULT_HOLD_DEADLINE,
        silent_after: DEFAULT_SILENT_AFTER,
        not_arrived: maykr_engine::DEFAULT_NOT_ARRIVED.to_owned(),
        new_summon: maykr_engine::DEFAULT_NEW_SUMMON.to_owned(),
    }
}

/// What the `nth` session of a Sentinel does in the worktree of its seat.
/// It commits there; publishing and the report are the stage's.
type Work = fn(&Lab, &Path, usize);

const ROUNDS: usize = 60;

/// A daemon over the real forge and a gate, a Mission with one task that
/// the Slayer has assigned to its Sentinel seat, and scripted sessions.
struct Stage<G: Gate> {
    lab: Lab,
    store: SharedBeadStore,
    mux: FakeMux,
    ledger: FakeLedger,
    engine: Engine<SharedBeadStore, FakeMux, FakeLedger, G, GitForge>,
    /// The Arena's side of the forge: the worktrees of the seats.
    arena: GitForge,
    config: Config,
    task: BeadId,
    start: CommitId,
    clock: u64,
    /// How many seconds pass from one round to the next.
    pace: u64,
    work: Work,
    /// The first brief of a Sentinel leads to work and to no report: the
    /// session stops and sits there until it gets another brief.
    falls_silent: bool,
    /// Lets every gate run that is under way come to its end.
    gate_ends: Box<dyn Fn()>,
    /// Every brief a session got: its seat and the rule of the summon.
    woken: Vec<(SeatAddress, String)>,
    /// Every head a Sentinel reported, in order.
    heads: Vec<CommitId>,
}

impl<G: Gate> Stage<G> {
    fn new(lab: Lab, forge: GitForge, gate: G, gate_ends: Box<dyn Fn()>, work: Work) -> Self {
        let mut store = SharedBeadStore::new();
        let mut add = |kind, title: &str, parent: Option<&BeadId>| {
            let mut new = NewBead::new(kind, title);
            new.parent = parent.cloned();
            store.create(&Actor::Slayer, new, T0).expect("create")
        };
        add(BeadKind::Tracker, "maykr", None);
        let mission = add(BeadKind::Epic, "Ship the skeleton", None);
        let task = add(BeadKind::Task, "Add the workspace", Some(&mission));
        // The Slayer says go on the Mission and assigns the task.
        let steering = Steering::default();
        let preview = steering.preview(&store, Action::Go, &mission);
        let token = preview.expect("preview").token;
        steering
            .apply(&mut store, &token, &Actor::Slayer, T0)
            .expect("apply");
        let ledger = FakeLedger::new();
        let last = |store: &SharedBeadStore| {
            let changes = store.changes_since(ChangeSeq(0)).expect("changes");
            changes.last().map_or(ChangeSeq(0), |change| change.seq)
        };
        ledger.set(LedgerState {
            cursor: last(&store),
            ..LedgerState::default()
        });
        store
            .assign(&Actor::Slayer, &task, &sentinel(&task), T0)
            .expect("assign");

        let (mux, config) = (FakeMux::new(), config());
        let engine = Engine::new(
            Guarded::new(store.clone(), Steering::default()),
            mux.clone(),
            ledger.clone(),
            (gate, forge.clone()),
            RuleSet::default_set(),
            config.clone(),
        )
        .expect("a valid configuration");
        let start = lab.tip();
        Self {
            lab,
            store,
            mux,
            ledger,
            engine,
            arena: forge,
            config,
            task,
            start,
            clock: 0,
            pace: 1,
            work,
            falls_silent: false,
            gate_ends,
            woken: Vec::new(),
            heads: Vec::new(),
        }
    }

    fn last_change(&self) -> ChangeSeq {
        let changes = self.store.changes_since(ChangeSeq(0)).expect("changes");
        changes.last().map_or(ChangeSeq(0), |change| change.seq)
    }

    /// The session that runs for a seat: the id it runs under, and what it
    /// calls itself.
    fn session_of(&self, seat: &SeatAddress) -> Option<(SummonId, SessionId)> {
        let arena = &self.config.roles[&seat.role].arena;
        let sessions = self.mux.list(arena).ok()?;
        let fills = |session: &maykr_core::Session| session.running && session.spec.seat == *seat;
        let running = sessions.into_iter().find(fills)?;
        let started = self.mux.started();
        let nth = started.iter().rposition(|(_, id)| *id == running.id)?;
        Some((running.id, parsed(&format!("s-{}", nth + 1))))
    }

    /// The session of a seat fetches the brief it was started with and
    /// every brief it was pointed to, each once.
    fn fetch(&mut self, seat: &SeatAddress, now: Timestamp) -> Vec<Brief> {
        let Some((carrier, session)) = self.session_of(seat) else {
            return Vec::new();
        };
        let arena = &self.config.roles[&seat.role].arena;
        let sent = self.mux.sent(arena, &carrier);
        let state = self.ledger.state();
        let pointed = state.intents.keys();
        let pointed = pointed.filter(|id| sent.contains(&pointer(id)));
        let fetched = |id: &&SummonId| {
            let intent = state.intents.get(id);
            intent.is_some_and(|intent| intent.receipt.is_some())
        };
        let ids = std::iter::once(&carrier).chain(pointed);
        let ids: Vec<SummonId> = ids.filter(|id| !fetched(id)).cloned().collect();
        let briefs = ids.iter();
        briefs
            .filter_map(|id| self.engine.brief(id, &session, now).ok())
            .collect()
    }

    /// A Sentinel works in the worktree of its seat, in step with the
    /// remote.
    fn work(&mut self, seat: &SeatAddress) {
        let started = self.mux.started();
        let nth = started.iter().filter(|(_, id)| id.seat() == seat).count();
        self.arena.sync().expect("sync");
        let tree = self.arena.worktree(seat).expect("the worktree of the seat");
        (self.work)(&self.lab, &tree.path, nth);
    }

    /// A Sentinel: it works, publishes its branch and reports the head.
    fn build(&mut self, seat: &SeatAddress) -> Report {
        self.work(seat);
        let head = self.arena.publish(seat).expect("publish");
        self.heads.push(head.clone());
        Report::Done { head: Some(head) }
    }

    /// What `maykr land` does.
    fn land(&mut self, actor: &Actor, bead: &BeadId, now: Timestamp) {
        let green = "a green verdict to land on";
        let asked = self.engine.request_landing(actor, bead, None, now);
        if let Landing::May(may) = asked.expect(green) {
            let put = support::lander(&self.lab).land(&may, &mut || true);
            assert_eq!(put, Ok(Put::Done));
            let seen = self.engine.request_landing(actor, bead, None, now);
            assert!(matches!(seen, Ok(Landing::Landed { .. })), "{seen:?}");
        }
    }

    /// The coordinating role: woken for a green verdict, it lands the head. Woken for a silent session, it looks at what waits and tells
    /// the seat to go on. Whatever else it is woken for, it looks and
    /// reports done.
    fn coordinate(&mut self, seat: &SeatAddress, briefs: &[Brief], now: Timestamp) -> Report {
        let actor = Actor::Seat {
            seat: seat.clone(),
            session: None,
        };
        for brief in briefs {
            let rule = brief.summon.rule().to_string();
            if rule == "landing" || rule == MAY_LAND_RULE {
                self.land(&actor, &brief.bead, now);
            }
            if rule == "silent" {
                let waits = self.engine.waits().expect("the view").waits;
                let silent = waits.iter().find(|wait| wait.bead == brief.bead);
                let who = silent.and_then(|wait| wait.who.clone());
                let who = who.expect("a row that says which session is silent");
                self.engine
                    .post(
                        &actor,
                        &who,
                        Some(&brief.bead),
                        "Finish it, and report.",
                        now,
                    )
                    .expect("post");
            }
        }
        Report::Done { head: None }
    }

    /// One round: the daemon, then every session, then the gate.
    fn round(&mut self) {
        self.clock += self.pace;
        let now = t(self.clock);
        self.engine.pump(now).expect("pump");
        self.engine.tick(now).expect("tick");
        for (arena, id) in self.mux.running() {
            let seat = id.seat().clone();
            let briefs = self.fetch(&seat, now);
            let Some((carrier, session)) = self.session_of(&seat) else {
                continue;
            };
            for brief in &briefs {
                let rule = brief.summon.rule().to_string();
                self.woken.push((seat.clone(), rule));
            }
            if self.falls_silent && seat == sentinel(&self.task) && self.woken(&seat).len() < 2 {
                if !briefs.is_empty() {
                    self.work(&seat);
                }
                continue;
            }
            if !briefs.is_empty() {
                for mail in self.engine.inbox(&seat).expect("inbox") {
                    self.engine.ack(&seat, mail.id, now).expect("ack");
                }
                let report = match seat.role.as_str() {
                    "sentinel" => self.build(&seat),
                    _ => self.coordinate(&seat, &briefs, now),
                };
                self.engine.report(&session, report, now).expect("report");
            }
            self.mux.end(&arena, &carrier);
        }
        (self.gate_ends)();
    }

    fn quiet(&self) -> bool {
        let state = self.ledger.state();
        self.mux.running().is_empty()
            && state.intents.is_empty()
            && state.reactions.is_empty()
            && state.facts.is_empty()
            && state.closing.is_empty()
            && state.cursor == self.last_change()
    }

    /// Plays rounds until `done` says so.
    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        for _ in 0..ROUNDS {
            if done(self) {
                return;
            }
            self.round();
        }
        panic!(
            "never came: {what}\n{:#?}\n{:#?}",
            self.facts(),
            self.ledger.state()
        );
    }

    /// Plays rounds until nothing is left to do.
    fn settle(&mut self) {
        self.round();
        self.until("quiet", Self::quiet);
    }

    /// The rules the sessions of a seat were woken by, in order.
    fn woken(&self, seat: &SeatAddress) -> Vec<&str> {
        let theirs = self.woken.iter().filter(|(woken, _)| woken == seat);
        theirs.map(|(_, rule)| rule.as_str()).collect()
    }

    /// What the gate and the forge came to on the task, oldest first.
    fn facts(&self) -> Vec<ChangeKind> {
        let changes = self.store.changes_since(ChangeSeq(0)).expect("changes");
        let evidence = |what: &ChangeKind| {
            matches!(
                what,
                ChangeKind::GateVerdict { .. } | ChangeKind::LandingResult { .. }
            )
        };
        let on_task = changes
            .into_iter()
            .filter(|change| change.bead == self.task);
        on_task.map(|change| change.what).filter(evidence).collect()
    }

    /// The verdicts of the gate on the task: head, base, verdict and where
    /// the evidence is.
    fn verdicts(&self) -> Vec<(CommitId, CommitId, Verdict, Option<String>)> {
        let facts = self.facts().into_iter();
        facts
            .filter_map(|what| match what {
                ChangeKind::GateVerdict {
                    head,
                    base,
                    verdict,
                    evidence,
                } => Some((head, base, verdict, evidence)),
                _ => None,
            })
            .collect()
    }

    /// What the forge said about the landings of the task.
    fn landings(&self) -> Vec<LandingResult> {
        let facts = self.facts().into_iter();
        facts
            .filter_map(|what| match what {
                ChangeKind::LandingResult { result } => Some(result),
                _ => None,
            })
            .collect()
    }

    fn is_closed(&self) -> bool {
        self.store.show(&self.task).expect("show").state == BeadState::Closed
    }

    /// Whether a commit is on the main line of the remote.
    fn on_main(&self, commit: &CommitId) -> bool {
        let remote = self.lab.remote();
        let asked = ["merge-base", "--is-ancestor", commit.as_str(), MAIN];
        self.lab.try_git(&remote, &asked).status.success()
    }

    /// A file as it is on the main line of the remote.
    fn on_main_is(&self, file: &str) -> String {
        let name = format!("{MAIN}:{file}");
        self.lab.git(&self.lab.remote(), &["show", &name])
    }

    /// The branch of the task's seat.
    fn branch(&self) -> String {
        format!("maykr/sentinel/{}", self.task)
    }
}

/// Waits until every run under a directory has its verdict.
fn runs_end(runs: PathBuf) -> Box<dyn Fn()> {
    Box::new(move || {
        let deadline = Instant::now() + support::PATIENCE;
        loop {
            let entries = fs::read_dir(&runs).expect("the runs");
            let open = entries
                .flatten()
                .filter(|entry| !entry.path().join("verdict").exists())
                .count();
            if open == 0 {
                return;
            }
            assert!(Instant::now() < deadline, "{open} runs do not end");
            thread::sleep(Duration::from_millis(20));
        }
    })
}

/// A stage with the real local gate, which runs `check` with `sh`.
fn with_the_local_gate(what: &str, check: &str, work: Work) -> Stage<maykr_gate_local::LocalGate> {
    let lab = Lab::new(what);
    let forge = support::forge(&lab);
    let gate = support::gate(&lab, &forge, check);
    let ends = runs_end(lab.dir("runs"));
    Stage::new(lab, forge, gate, ends, work)
}

/// The check of a Project whose tree must not hold a file called `fail`.
const NO_FAIL: &str = r#"
echo "checking $MAYKR_GATE_HEAD"
if [ -e fail ]; then echo "fail is in the tree"; exit 1; fi
"#;

/// A Sentinel that never gets it right: every head has `fail` in it.
fn never_right(lab: &Lab, tree: &Path, nth: usize) {
    lab.commit_in(tree, "fail", &format!("attempt {nth}\n"));
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_red_gate_goes_back_to_the_owner_three_times_and_then_to_the_coordinating_role() {
    let mut stage = with_the_local_gate("exit-red", NO_FAIL, never_right);
    let seat = sentinel(&stage.task);

    stage.settle();

    // Red goes back to the owner three times. The fourth red verdict goes
    // to the coordinating role, and the owner is left alone.
    assert_eq!(
        stage.woken(&seat),
        ["r4-assign", "r8-gate-red", "r8-gate-red", "r8-gate-red"]
    );
    assert_eq!(stage.woken(&uac()), ["r8-gate-red"]);
    // Four heads, each really published and really checked on the base.
    assert_eq!(stage.heads.len(), 4);
    assert_eq!(
        stage.lab.on_remote(&stage.branch()),
        stage.heads.last().cloned()
    );
    let verdicts = stage.verdicts();
    let judged: Vec<_> = verdicts
        .iter()
        .map(|(head, base, verdict, _)| (head, base, *verdict))
        .collect();
    let wanted: Vec<_> = stage
        .heads
        .iter()
        .map(|head| (head, &stage.start, Verdict::Red))
        .collect();
    assert_eq!(judged, wanted);
    for (head, _, _, evidence) in &verdicts {
        let path = evidence
            .as_ref()
            .expect("a red verdict points to its evidence");
        let text = fs::read_to_string(path).expect("the evidence is there");
        assert!(text.starts_with("The check failed: exit code 1."), "{text}");
        assert!(text.contains(&format!("checking {head}")), "{text}");
        assert!(text.contains("fail is in the tree"), "{text}");
    }
    // Nothing landed and nothing was tried.
    assert_eq!(stage.landings(), []);
    assert_eq!(stage.lab.tip(), stage.start);
    assert!(!stage.is_closed());
    let owner = stage.store.show(&stage.task).unwrap().owner;
    assert_eq!(owner.map(|owner| owner.seat), Some(seat));
}

/// A Sentinel whose first head changes a line that somebody else changes
/// on the main line while it works. Woken again, it brings its branch up
/// to its base and keeps its own line.
fn collides_then_resolves(lab: &Lab, tree: &Path, nth: usize) {
    if nth == 1 {
        lab.land("a.txt", "theirs\n");
        lab.commit_in(tree, "a.txt", "mine\n");
    } else {
        let theirs = format!("origin/{MAIN}");
        let message = "Bring the branch up to its base";
        lab.git(tree, &["merge", "-q", "-X", "ours", "-m", message, &theirs]);
    }
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_landing_that_meets_a_conflict_does_not_land() {
    // A gate that does not look: it says green to a head that cannot go
    // onto its base. The forge is the last line.
    let lab = Lab::new("exit-conflict");
    let forge = support::forge(&lab);
    let gate = FakeGate::new();
    let ends = {
        let gate = gate.clone();
        Box::new(move || gate.finish_all())
    };
    let mut stage = Stage::new(lab, forge, gate, ends, collides_then_resolves);
    let seat = sentinel(&stage.task);

    stage.until("the conflict", |stage| !stage.landings().is_empty());

    // The forge said conflict, and the main line is where the others left
    // it: nothing of the head is on it.
    assert_eq!(stage.landings(), [LandingResult::Conflict]);
    let theirs = stage.lab.tip();
    assert_ne!(theirs, stage.start);
    assert_eq!(stage.on_main_is("a.txt"), "theirs");
    assert!(!stage.on_main(&stage.heads[0]));
    assert!(!stage.is_closed());
    // The clone of the daemon has no merge left over either.
    let clone = stage.arena.repo().path().to_owned();
    let seen = stage.lab.commit_of(&clone, &stage.arena.repo().seen_base());
    assert_eq!(seen, theirs);

    stage.settle();

    // The owner was woken for the conflict, brought the branch up to its
    // base, and that head landed.
    assert_eq!(stage.woken(&seat), ["r4-assign", "r8-conflict"]);
    let resolved = stage.heads[1].clone();
    assert_eq!(
        stage.landings(),
        [
            LandingResult::Conflict,
            LandingResult::Landed {
                commit: resolved.clone()
            }
        ]
    );
    assert_eq!(stage.lab.tip(), resolved);
    assert_eq!(stage.on_main_is("a.txt"), "mine");
    assert!(stage.on_main(&theirs), "what the others landed is kept");
    assert!(stage.is_closed());
}

#[test]
#[ignore = "full check: needs the real git"]
fn the_local_gate_is_red_for_a_head_that_would_meet_a_conflict() {
    // With the gate of this step the conflict is found before anybody asks
    // for a landing: the run is red, and red goes back to the owner.
    let mut stage = with_the_local_gate("exit-gate-conflict", "true", collides_then_resolves);
    let seat = sentinel(&stage.task);

    stage.settle();

    let verdicts = stage.verdicts();
    // What the others landed is the second parent of the owner's merge.
    let merged = format!("{}^2", stage.heads[1]);
    let theirs = stage.lab.commit_of(&stage.lab.remote(), &merged);
    assert_ne!(theirs, stage.start);
    assert_eq!(verdicts.len(), 2, "{verdicts:?}");
    let (head, base, verdict, evidence) = &verdicts[0];
    assert_eq!(
        (head, base, *verdict),
        (&stage.heads[0], &theirs, Verdict::Red)
    );
    let text = fs::read_to_string(evidence.as_ref().unwrap()).unwrap();
    assert!(text.contains("does not go onto the base"), "{text}");
    assert!(text.lines().any(|line| line == "a.txt"), "{text}");
    let (head, base, verdict, _) = &verdicts[1];
    assert_eq!(
        (head, base, *verdict),
        (&stage.heads[1], &theirs, Verdict::Green)
    );
    assert_eq!(stage.woken(&seat), ["r4-assign", "r8-gate-red"]);
    // One landing was asked for, and it went through.
    let resolved = stage.heads[1].clone();
    assert_eq!(
        stage.landings(),
        [LandingResult::Landed {
            commit: resolved.clone()
        }]
    );
    assert_eq!(stage.lab.tip(), resolved);
    assert_eq!(stage.on_main_is("a.txt"), "mine");
    assert!(stage.is_closed());
}

/// A Sentinel that stops in the middle of its work and does the rest when
/// it is told to go on.
fn half_then_whole(lab: &Lab, tree: &Path, _: usize) {
    let begun = tree.join("half").exists();
    lab.commit_in(tree, if begun { "whole" } else { "half" }, "done\n");
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_sentinel_that_falls_silent_is_brought_back_without_the_slayer() {
    let mut stage = with_the_local_gate("exit-silent", NO_FAIL, half_then_whole);
    stage.falls_silent = true;
    stage.pace = 30;
    let seat = sentinel(&stage.task);

    stage.until("the silence", |stage| !stage.woken(&uac()).is_empty());
    // It was reminded once before anybody else heard of it.
    let (session, _) = stage.session_of(&seat).expect("it still runs");
    let arena = &config().roles[&seat.role].arena;
    assert_eq!(stage.mux.sent(arena, &session), [SILENT_TEXT]);
    assert_eq!(stage.woken(&uac()), ["silent"]);
    stage.settle();

    // The same session went on, and its work landed.
    assert_eq!(stage.woken(&seat), ["r4-assign", "r4-comment"]);
    let silences = |rule: &&&str| **rule == "silent";
    assert_eq!(stage.woken(&uac()).iter().filter(silences).count(), 1);
    let started = stage.mux.started();
    assert_eq!(
        started.iter().filter(|(_, id)| *id.seat() == seat).count(),
        1
    );
    assert_eq!(stage.mux.stopped(), []);
    assert_eq!(stage.on_main_is("half"), "done");
    assert_eq!(stage.on_main_is("whole"), "done");
    assert!(stage.is_closed());
    assert_eq!(stage.engine.inbox_slayer().expect("the Inbox"), []);
    assert_eq!(stage.engine.waits().expect("the view").waits, []);
}
