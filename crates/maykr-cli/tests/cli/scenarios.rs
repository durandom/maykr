//! Scenarios 1, 8, 4 and 10 of `docs/scenarios.md`, as the engine's own
//! end-to-end tests play them, replayed through the CLI: the Slayer and
//! every scripted session do what they do with a command line, and the
//! daemon is the API over the fakes.
//!
//! A script says what a session of a role does when it finds itself
//! started: it fetches its briefs, runs its commands and ends with its
//! report. The stage plays rounds: the daemon's clock ticks, every session
//! that runs plays its script and exits, and every gate run that is under
//! way comes to its end.

use std::collections::{BTreeMap, BTreeSet};

use maykr_core::{
    Actor, ArenaName, Bead, BeadFilter, BeadId, BeadState, BeadStore, ChangeKind, ChangeSeq,
    CommitId, GateRun, LandingResult, Mux, Reaction, ReactionIntent, SeatAddress, SummonId,
    Verdict,
};
use maykr_engine::pointer;
use serde_json::Value;

use super::{Mission, World, mission, parsed, project, sentinel, text, triton, uac};

/// Where the gate of the tests says the evidence of a red run is.
const EVIDENCE: &str = "gate/run.log";

fn verdict(head: &CommitId, base: &CommitId, verdict: Verdict) -> ChangeKind {
    let evidence = (verdict == Verdict::Red).then(|| EVIDENCE.to_owned());
    ChangeKind::GateVerdict {
        head: head.clone(),
        base: base.clone(),
        verdict,
        evidence,
    }
}

fn landed(commit: &CommitId) -> ChangeKind {
    ChangeKind::LandingResult {
        result: LandingResult::Landed {
            commit: commit.clone(),
        },
    }
}

/// One session at work: what its script knows and the CLI it calls.
struct Call<'a> {
    w: &'a World,
    /// The token the launch handed the session: all it has.
    token: &'a str,
    seat: &'a SeatAddress,
    /// The briefs it fetched, as the CLI printed them.
    briefs: &'a [Value],
    /// The how-manieth session of its seat this is, from one.
    nth: usize,
}

impl Call<'_> {
    /// One command of the session that must go well.
    fn maykr(&self, args: &[&str]) -> Value {
        self.w.ok(self.token, args)
    }

    /// The rules of the summons the session was woken for, and their beads.
    fn rules(&self) -> Vec<(String, String)> {
        let rule = |brief: &Value| {
            let summon: SummonId = parsed(text(&brief["summon"]));
            (summon.rule().to_string(), text(&brief["bead"]).to_owned())
        };
        self.briefs.iter().map(rule).collect()
    }
}

/// What a session of a role does. Gives the report it ends with, as the
/// arguments of `maykr report`.
type Script = fn(&Call) -> Vec<String>;

struct Stage {
    w: World,
    scripts: BTreeMap<&'static str, Script>,
    /// The most sessions that ran at once.
    most_running: usize,
    /// Every brief a session got: its seat and the rule of the summon.
    woken: Vec<(SeatAddress, String)>,
    /// Every Arena a tick could not ask.
    unreachable: BTreeSet<ArenaName>,
}

const ROUNDS: usize = 80;

impl Stage {
    fn new(w: World) -> Self {
        let scripts: [(&'static str, Script); 3] =
            [("pm", planner), ("uac", coordinator), ("sentinel", builder)];
        Self {
            w,
            scripts: BTreeMap::from(scripts),
            most_running: 0,
            woken: Vec::new(),
            unreachable: BTreeSet::new(),
        }
    }

    /// The briefs a session fetches with its first commands: the one it
    /// was started for, and every one the daemon pointed it to.
    fn fetch(&self, arena: &ArenaName, carrier: &SummonId, token: &str) -> Vec<Value> {
        let sent = self.w.projects.mux().sent(arena, carrier);
        let state = self.w.projects.ledger(&self.w.project).state();
        let pointed = state
            .intents
            .keys()
            .filter(|id| sent.contains(&pointer(id)));
        let mut lines = vec![vec!["brief".to_owned(), "--json".to_owned()]];
        for id in pointed {
            lines.push(vec![
                "brief".to_owned(),
                id.to_string(),
                "--json".to_owned(),
            ]);
        }
        let mut briefs = Vec::new();
        for line in lines {
            let line: Vec<&str> = line.iter().map(String::as_str).collect();
            let out = self.w.run(Some(token), &line);
            // A session that is refused its brief ends, as told.
            if out.code == 0 {
                briefs.push(serde_json::from_str(&out.stdout).expect("a brief"));
            }
        }
        briefs
    }

    /// One round: the daemon, then every session, then the gate.
    fn round(&mut self) {
        self.w.pass(1);
        let ticked = self.w.beat();
        self.unreachable.extend(ticked.unreachable);
        self.sound();
        let mux = self.w.projects.mux();
        for (arena, carrier) in mux.running() {
            // A session the daemon cannot reach cannot reach the daemon.
            if mux.list(&arena).is_err() {
                continue;
            }
            let seat = carrier.seat().clone();
            let Some(token) = self.w.tokens.token_of(&carrier) else {
                panic!("the session of {seat} was started without a token");
            };
            let briefs = self.fetch(&arena, &carrier, &token);
            if !briefs.is_empty() {
                for brief in &briefs {
                    let summon: SummonId = parsed(text(&brief["summon"]));
                    self.woken.push((seat.clone(), summon.rule().to_string()));
                }
                let started = mux.started();
                let nth = started.iter().filter(|(_, id)| id.seat() == &seat).count();
                let script = self.scripts[seat.role.as_str()];
                let report = script(&Call {
                    w: &self.w,
                    token: &token,
                    seat: &seat,
                    briefs: &briefs,
                    nth,
                });
                let mut line = vec!["report"];
                line.extend(report.iter().map(String::as_str));
                self.w.ok(&token, &line);
                // The report ended the session: its token opens nothing more.
                let (_, code) = self.w.fails(Some(&token), &["inbox"]);
                assert_eq!(code, "dead_token");
            }
            self.w.exit(&seat);
        }
        self.w.projects.gate(&self.w.project).finish_all();
    }

    fn rounds(&mut self, rounds: usize) {
        for _ in 0..rounds {
            self.round();
        }
    }

    /// Plays rounds until `done` says so.
    fn until(&mut self, what: &str, done: impl Fn(&World) -> bool) {
        for _ in 0..ROUNDS {
            if done(&self.w) {
                return;
            }
            self.round();
        }
        let state = self.w.projects.ledger(&self.w.project).state();
        panic!("never came: {what}\n{state:#?}");
    }

    /// Plays rounds until nothing is left to do.
    fn settle(&mut self) {
        self.round();
        self.until("quiet", |w| {
            let state = w.projects.ledger(&w.project).state();
            w.projects.mux().running().is_empty()
                && w.projects.gate(&w.project).running().is_empty()
                && state.intents.is_empty()
                && state.reactions.is_empty()
                && state.facts.is_empty()
                && state.closing.is_empty()
                && state.cursor == w.last_change()
        });
    }

    /// What must hold at every moment.
    fn sound(&mut self) {
        let running = self.w.projects.mux().running();
        let cap = self.w.projects.config(&self.w.project).cap as usize;
        assert!(running.len() <= cap, "{running:?}");
        self.most_running = self.most_running.max(running.len());
        let seats: BTreeSet<&SeatAddress> = running.iter().map(|(_, id)| id.seat()).collect();
        assert_eq!(seats.len(), running.len(), "{running:?}");
        for (bead, seats) in &owners(&self.w) {
            assert_eq!(seats.len(), 1, "{bead} had the owners {seats:?}");
        }
        for bead in all(&self.w) {
            let closed = bead.state == BeadState::Closed;
            assert!(
                !(closed && bead.owner.is_some()),
                "{} is closed and owned",
                bead.id
            );
        }
        // Every session that runs holds a token of its own, bound to its
        // seat, and nobody else's.
        let live = maykr_api::Tokens::sessions(&self.w.tokens).expect("sessions");
        for (_, carrier) in &running {
            let theirs = live.iter().filter(|grant| grant.summon == *carrier);
            assert_eq!(theirs.count(), 1, "{carrier}");
        }
    }

    /// The rules the sessions of a seat were woken by, in order.
    fn woken(&self, seat: &SeatAddress) -> Vec<&str> {
        let theirs = self.woken.iter().filter(|(woken, _)| woken == seat);
        theirs.map(|(_, rule)| rule.as_str()).collect()
    }

    /// How many sessions were started for the seats of a role.
    fn sessions_of(&self, role: &str) -> usize {
        let started = self.w.projects.mux().started();
        let of_role = |(_, id): &&(ArenaName, SummonId)| id.seat().role.as_str() == role;
        started.iter().filter(of_role).count()
    }

    /// The end of every scenario: no write was made past the CLI. A seat
    /// writes under its session, which only the token of its launch
    /// gives; and nobody was the Slayer without the Slayer's token.
    fn all_through_the_cli(&self) {
        let changes = self.w.changes();
        assert!(!changes.is_empty());
        for change in changes {
            let through = match &change.actor {
                Actor::Seat { session, .. } => session.is_some(),
                Actor::Slayer | Actor::Daemon => true,
            };
            assert!(through, "{change:?}");
        }
        // Every token a session ever had is dead now.
        let live = maykr_api::Tokens::sessions(&self.w.tokens).expect("sessions");
        assert_eq!(live, [], "sessions outlived the scenario");
    }
}

fn all(w: &World) -> Vec<Bead> {
    w.store().list(&BeadFilter::default()).expect("list")
}

fn below(w: &World, parent: &BeadId) -> Vec<Bead> {
    let filter = BeadFilter {
        parent: Some(parent.clone()),
        ..BeadFilter::default()
    };
    w.store().list(&filter).expect("list")
}

/// Every seat that ever claimed a bead, per bead.
fn owners(w: &World) -> BTreeMap<BeadId, BTreeSet<SeatAddress>> {
    let mut owners: BTreeMap<BeadId, BTreeSet<SeatAddress>> = BTreeMap::new();
    for change in w.changes() {
        if let ChangeKind::Claimed { owner, .. } = change.what {
            owners.entry(change.bead).or_default().insert(owner);
        }
    }
    owners
}

/// The number of the first change of a kind on a bead.
fn first(w: &World, bead: &BeadId, is: impl Fn(&ChangeKind) -> bool) -> ChangeSeq {
    let changes = w.changes();
    let found = changes.iter().find(|c| c.bead == *bead && is(&c.what));
    found
        .unwrap_or_else(|| panic!("no such change on {bead}"))
        .seq
}

/// Every change to a bead, with its actor.
fn changes_to(w: &World, bead: &BeadId) -> Vec<(Actor, ChangeKind)> {
    let on_bead = w.changes().into_iter().filter(|c| c.bead == *bead);
    on_bead.map(|c| (c.actor, c.what)).collect()
}

fn owner(w: &World, bead: &BeadId) -> Option<SeatAddress> {
    let owner = w.store().show(bead).expect("show").owner;
    owner.map(|owner| owner.seat)
}

/// The head the `nth` session of the Sentinel of a bead reports.
fn head_of(bead: &BeadId, nth: usize) -> CommitId {
    let digits: String = bead
        .to_string()
        .chars()
        .filter(char::is_ascii_digit)
        .collect();
    let number: u64 = digits.parse().expect("a bead id with a number");
    parsed(&format!("{number:036x}{nth:04x}"))
}

// The scripts.

const QUESTION: &str = "One Mission or two?";
const MISSION: &str = "Ship the widget";

/// The planner. Woken for a go on an idea, it asks the Slayer and waits.
/// Woken by the answer, it writes the plan: a Mission with three tasks,
/// the third of which waits for the first.
fn planner(call: &Call) -> Vec<String> {
    for (rule, bead) in call.rules() {
        if rule == "r1" {
            let ask = ["ask", &bead, QUESTION, "--option", "One", "--option", "Two"];
            let mut ask = ask.to_vec();
            ask.extend(["--recommend", "One"]);
            let decision = text(&call.maykr(&ask)["decision"]).to_owned();
            return vec!["waiting".to_owned(), "--bead".to_owned(), decision];
        }
        if rule == "r5" {
            let decision = call.maykr(&["show", &bead]);
            let idea = text(&decision["parent"]).to_owned();
            let add = |kind: &str, title: &str, parent: Option<&str>| {
                let mut line = vec!["create", kind, title];
                if let Some(parent) = parent {
                    line.extend(["--parent", parent]);
                }
                text(&call.maykr(&line)["bead"]).to_owned()
            };
            let mission = add("epic", MISSION, None);
            let model = add("task", "Add the model", Some(&mission));
            add("task", "Add the view", Some(&mission));
            let wiring = add("task", "Wire the view to the model", Some(&mission));
            call.maykr(&["dep", "add", &wiring, &model]);
            let plan = format!("The plan is the Mission {mission}.");
            call.maykr(&["notify", &idea, &plan, "--kind", "reply"]);
        }
    }
    vec!["done".to_owned()]
}

/// The coordinating role. Woken for a go, it assigns every bead below to
/// its Sentinel seat. Woken for a green verdict, it lands.
/// Whatever else it is woken for, it reads its mail and reports done.
fn coordinator(call: &Call) -> Vec<String> {
    for (rule, bead) in call.rules() {
        if rule == "r3" {
            let tasks = call.maykr(&["list", "--parent", &bead]);
            for task in tasks["beads"].as_array().expect("beads") {
                let id = text(&task["id"]);
                call.maykr(&["assign", id, &format!("sentinel@maykr/{id}")]);
            }
        }
        if rule == "landing" || rule == maykr_engine::MAY_LAND_RULE {
            // What does not land yet is an error, and says why.
            let out = call.w.run(Some(call.token), &["land", &bead]);
            let waits = out.stdout.contains("code: not_landed");
            assert!(out.code == 0 || waits, "{}", out.stdout);
        }
    }
    let mail = call.maykr(&["inbox"]);
    for mail in mail["mail"].as_array().expect("mail") {
        call.maykr(&["ack", &mail["id"].to_string()]);
    }
    vec!["done".to_owned()]
}

/// A Sentinel. Whatever it is woken for, it builds and reports a new head.
fn builder(call: &Call) -> Vec<String> {
    let bead = call.seat.bead.as_ref().expect("a seat of a bead");
    let head = head_of(bead, call.nth).to_string();
    vec!["done".to_owned(), "--head".to_owned(), head]
}

// Scenario 1.

/// Plays scenario 1 from the idea to the closed Mission, with at most
/// `cap` sessions at once. Gives the stage, the Mission and its tasks.
fn from_an_idea_to_a_closed_mission(cap: u32) -> (Stage, BeadId, Vec<BeadId>) {
    let (w, _) = project();
    w.projects.configure(&w.project, |config| config.cap = cap);
    w.catch_up();
    let mut stage = Stage::new(w);

    // 1. The Slayer has an idea and says go on it.
    let slayer = stage.w.slayer.clone();
    let idea = stage
        .w
        .create(&slayer, "idea", "A widget for the briefing", None);
    stage.w.steer(&["go"], &idea);
    stage.settle();

    // 2. The planner asked, and waits: the question is in the Inbox.
    let inbox = stage.w.slayer(&["inbox"]);
    let [item] = &inbox["items"].as_array().expect("items")[..] else {
        panic!("one decision waits for the Slayer, got: {inbox}");
    };
    assert_eq!(item["kind"], "decision");
    assert_eq!(item["text"], QUESTION);
    assert_eq!(item["about"], idea.to_string());
    assert_eq!(item["asked_by"], "pm@maykr");
    assert_eq!(item["options"], serde_json::json!(["One", "Two"]));
    assert_eq!(stage.w.projects.mux().started().len(), 1);

    // 3. The Slayer answers. The planner writes the plan.
    let decision = text(&item["bead"]).to_owned();
    // In the words the bell brings to the phone (`maykr-daemon`,
    // tests/bell.rs: the last line of a ring).
    let typed = ["answer", &decision, "--project", "maykr", "--option", "One"];
    stage.w.slayer(&typed);
    stage.settle();
    let mut planned = all(&stage.w)
        .into_iter()
        .filter(|bead| bead.title == MISSION);
    let mission = planned.next().expect("the planner made a Mission").id;
    let tasks: Vec<BeadId> = below(&stage.w, &mission)
        .into_iter()
        .map(|b| b.id)
        .collect();
    assert_eq!(tasks.len(), 3);
    let waits_for = stage.w.store().show(&tasks[2]).unwrap().dependencies;
    assert_eq!(waits_for, BTreeSet::from([tasks[0].clone()]));
    // The reply of the planner waits in the Inbox, under its name.
    let inbox = stage.w.slayer(&["notify", "list"]);
    let plan = format!("pm@maykr: The plan is the Mission {mission}.");
    assert_eq!(inbox["items"][0]["text"], plan);
    // No go on the plan yet: nobody builds.
    assert_eq!(stage.w.projects.mux().started().len(), 2);
    assert_eq!(stage.sessions_of("pm"), 2);

    // 4. The Slayer says go on the Mission. The rest runs by itself.
    stage.w.steer(&["go"], &mission);
    stage.settle();
    (stage, mission, tasks)
}

#[test]
fn scenario_1_from_an_idea_to_a_landed_and_closed_mission() {
    let (stage, mission, tasks) = from_an_idea_to_a_closed_mission(3);
    let w = &stage.w;
    let forge = w.projects.forge(&w.project);

    // Every task landed and is closed, with the commit on the main line
    // as a fact on the bead.
    let landings = forge.landings();
    assert_eq!(landings.len(), 3);
    for (bead, _, on_main) in &landings {
        assert!(tasks.contains(bead));
        assert!(w.is_closed(bead));
        assert_eq!(owner(w, bead), None);
        assert_eq!(w.facts(bead).last(), Some(&landed(on_main)));
    }
    let landed_beads: BTreeSet<&BeadId> = landings.iter().map(|(bead, ..)| bead).collect();
    assert_eq!(landed_beads.len(), 3, "every task landed once");
    // The task that waited was started only after the one it waited for
    // had landed and was closed, and it landed last.
    let claimed = first(w, &tasks[2], |what| {
        matches!(what, ChangeKind::Claimed { .. })
    });
    let closed = first(w, &tasks[0], |what| *what == ChangeKind::Closed);
    assert!(claimed > closed);
    assert_eq!(landings[2].0, tasks[2]);
    assert_eq!(stage.woken(&sentinel(&tasks[2])), ["ready-assigned"]);
    // The Mission is closed, by the daemon, after its last task.
    assert!(w.is_closed(&mission));
    let closes = changes_to(w, &mission);
    assert_eq!(closes.last(), Some(&(Actor::Daemon, ChangeKind::Closed)));

    // No bead ever had two owners: each task was claimed once, by its seat.
    let owners = owners(w);
    assert_eq!(owners.len(), 3);
    for task in &tasks {
        assert_eq!(owners[task], BTreeSet::from([sentinel(task)]));
    }
    // The sessions that were started are the ones the scenario needs, as
    // in the engine's own test of it.
    assert_eq!(stage.sessions_of("pm"), 2);
    assert_eq!(stage.sessions_of("sentinel"), 3);
    assert_eq!(
        stage.woken(&uac()),
        [
            "r3", "landing", "landing", "r9", "may-land", "r9", "landing", "r9"
        ]
    );
    assert_eq!(stage.sessions_of("uac"), 6);
    assert_eq!(w.projects.mux().started().len(), 11);
    assert!(stage.most_running <= 3);
    assert!(stage.most_running >= 2);

    // Who wrote what: the plan is the planner's, the assignments are the
    // coordinating role's, the go and the answer are the Slayer's.
    let by = |bead: &BeadId, is: fn(&ChangeKind) -> bool| {
        let changes = changes_to(w, bead).into_iter();
        let found = changes
            .filter(|(_, what)| is(what))
            .map(|(actor, _)| actor.to_string());
        found.collect::<Vec<String>>()
    };
    assert_eq!(
        by(&mission, |what| matches!(what, ChangeKind::Created { .. })),
        ["pm@maykr"]
    );
    assert_eq!(
        by(&tasks[0], |what| matches!(
            what,
            ChangeKind::Assigned { .. }
        )),
        ["uac@maykr"]
    );
    assert_eq!(
        by(&mission, |what| matches!(
            what,
            ChangeKind::LabelAdded { .. }
        )),
        ["slayer"]
    );
    stage.all_through_the_cli();
}

#[test]
fn scenario_1_runs_through_with_one_session_at_a_time() {
    let (stage, mission, tasks) = from_an_idea_to_a_closed_mission(1);
    let forge = stage.w.projects.forge(&stage.w.project);

    assert_eq!(stage.most_running, 1);
    assert!(stage.w.is_closed(&mission));
    assert_eq!(forge.landings().len(), 3);
    assert_eq!(forge.landings()[2].0, tasks[2]);
    assert_eq!(stage.sessions_of("sentinel"), 3);
    assert_eq!(stage.sessions_of("pm"), 2);
    stage.all_through_the_cli();
}

// Scenario 8.

/// The Mission of `mission()`; the Slayer has assigned the first task to
/// its Sentinel seat.
fn building() -> (Stage, Mission) {
    let m = mission();
    let seat = sentinel(&m.one);
    m.w.slayer(&["assign", &m.one.to_string(), &seat.to_string()]);
    let w = World {
        cut: Default::default(),
        git: Default::default(),
        projects: m.w.projects.clone(),
        tokens: m.w.tokens.clone(),
        proof: m.w.proof.clone(),
        mint: m.w.mint.clone(),
        secrets: m.w.secrets.clone(),
        project: m.w.project.clone(),
        clock: m.w.clock.clone(),
        slayer: m.w.slayer.clone(),
    };
    (Stage::new(w), m)
}

#[test]
fn scenario_8_a_red_gate_a_base_that_moved_and_a_conflict_all_end_in_a_landing() {
    let (mut stage, m) = building();
    let one = m.one.clone();
    let seat = sentinel(&one);
    let gate = stage.w.projects.gate(&stage.w.project);
    let forge = stage.w.projects.forge(&stage.w.project);
    let start = forge.tip();
    // The first four heads of the Sentinel do not pass the gate.
    for nth in 1..=4 {
        gate.fail(&head_of(&one, nth), EVIDENCE);
    }

    stage.settle();

    // Red goes back to the owner three times. The fourth red verdict goes
    // to the coordinating role, and the owner is left alone.
    assert_eq!(
        stage.woken(&seat),
        ["r4-assign", "r8-gate-red", "r8-gate-red", "r8-gate-red"]
    );
    assert_eq!(stage.woken(&uac()), ["r8-gate-red"]);
    let reds = stage.w.facts(&one).into_iter();
    let reds = reds.filter(|what| matches!(what, ChangeKind::GateVerdict { .. }));
    let wanted: Vec<_> = (1..=4)
        .map(|nth| verdict(&head_of(&one, nth), &start, Verdict::Red))
        .collect();
    assert_eq!(reds.collect::<Vec<_>>(), wanted);
    assert_eq!(forge.landings(), []);
    assert_eq!(owner(&stage.w, &one), Some(seat.clone()));

    // The Slayer has a word with the owner: the fifth head passes. Before
    // the coordinating role can ask for the landing, somebody else lands,
    // and the fifth head will not go onto the new base.
    let fifth = head_of(&one, 5);
    stage
        .w
        .slayer(&["comment", &one.to_string(), "Try the other way."]);
    let green = verdict(&fifth, &start, Verdict::Green);
    stage.until("the green verdict", |w| w.facts(&one).contains(&green));
    let moved = forge.advance();
    forge.conflict(&fifth);
    let conflict = ChangeKind::LandingResult {
        result: LandingResult::Conflict,
    };
    stage.until("the conflict", |w| w.facts(&one).contains(&conflict));

    // The base had moved: the gate ran again on the new base before the
    // landing was tried, and nothing landed on a verdict for the old one.
    let run = |base: &CommitId| GateRun {
        bead: one.clone(),
        head: fifth.clone(),
        base: base.clone(),
    };
    let runs = gate.started();
    assert!(runs.contains(&run(&start)));
    assert!(runs.contains(&run(&moved)));
    let facts = stage.w.facts(&one);
    let tail = &facts[facts.len() - 3..];
    let again = verdict(&fifth, &moved, Verdict::Green);
    assert_eq!(tail, [green, again, conflict.clone()]);
    assert_eq!(forge.landings(), []);

    // The conflict goes back to the owner, who brings the branch up to its
    // base: the sixth head passes and lands.
    stage.settle();
    assert_eq!(stage.woken(&seat)[4..], ["r2", "r8-conflict"]);
    let sixth = head_of(&one, 6);
    let on_main = forge.tip();
    assert_eq!(forge.landings(), [(one.clone(), sixth, on_main.clone())]);
    assert_eq!(stage.w.facts(&one).last(), Some(&landed(&on_main)));
    assert!(stage.w.is_closed(&one));
    assert_eq!(owner(&stage.w, &one), None);
    // One seat did all of it, in six sessions, one after the other.
    assert_eq!(stage.sessions_of("sentinel"), 6);
    assert_eq!(owners(&stage.w)[&one], BTreeSet::from([seat]));
    assert_eq!(stage.most_running, 1);
    stage.all_through_the_cli();
}

// Scenario 4, second half.

#[test]
fn scenario_4_a_hold_after_the_green_verdict_lands_nothing_until_it_is_cleared() {
    let (mut stage, m) = building();
    let one = m.one.clone();
    let forge = stage.w.projects.forge(&stage.w.project);
    let green = verdict(&head_of(&one, 1), &forge.tip(), Verdict::Green);
    stage.until("the green verdict", |w| w.facts(&one).contains(&green));

    // The Slayer puts a hold on the Mission before anybody asked for the
    // landing.
    stage.w.steer(&["hold"], &m.mission);
    stage.rounds(10);

    // Nothing lands, nobody is woken, the bead stays with its owner.
    assert_eq!(forge.landings(), []);
    assert_eq!(stage.woken(&uac()), [] as [&str; 0]);
    assert!(!stage.w.is_closed(&one));
    assert_eq!(owner(&stage.w, &one), Some(sentinel(&one)));
    // Not even when the Slayer herself asks for it.
    let slayer = stage.w.slayer.clone();
    let out = stage.w.run(Some(&slayer), &["land", &one.to_string()]);
    assert_eq!(out.code, 1);
    assert!(out.stdout.contains("a hold on"), "{}", out.stdout);
    stage.rounds(10);
    assert_eq!(forge.landings(), []);

    // The hold is cleared: it lands.
    stage.w.steer(&["clear", "hold"], &m.mission);
    stage.settle();

    assert_eq!(forge.landings().len(), 1);
    assert!(stage.w.is_closed(&one));
    assert_eq!(owner(&stage.w, &one), None);
    assert_eq!(stage.w.projects.gate(&stage.w.project).started().len(), 1);
    stage.all_through_the_cli();
}

#[test]
fn scenario_4_a_landing_asked_for_before_the_hold_waits_for_it_too() {
    let (mut stage, m) = building();
    let one = m.one.clone();
    let forge = stage.w.projects.forge(&stage.w.project);
    let green = verdict(&head_of(&one, 1), &forge.tip(), Verdict::Green);
    stage.until("the green verdict", |w| w.facts(&one).contains(&green));
    // The forge is away when the coordinating role asks: the landing
    // waits in the ledger.
    forge.make_unavailable();
    stage.until("the landing to be asked for", |w| {
        let asked = |held: &ReactionIntent| matches!(held.reaction, Reaction::Land { .. });
        let state = w.projects.ledger(&w.project).state();
        state.reactions.iter().any(asked)
    });
    assert_eq!(forge.landings(), []);

    stage.w.steer(&["hold"], &m.mission);
    forge.make_available();
    stage.rounds(10);
    assert_eq!(forge.landings(), []);
    assert!(!stage.w.is_closed(&one));

    stage.w.steer(&["clear", "hold"], &m.mission);
    stage.settle();
    assert_eq!(forge.landings().len(), 1);
    assert!(stage.w.is_closed(&one));
    stage.all_through_the_cli();
}

// Scenario 10.

#[test]
fn scenario_10_gate_and_landing_go_on_while_the_arena_of_the_sentinel_cannot_be_reached() {
    let (mut stage, m) = building();
    let (one, two) = (m.one.clone(), m.two.clone());
    let forge = stage.w.projects.forge(&stage.w.project);
    let mux = stage.w.projects.mux();
    // The second task waits for the first and is assigned already.
    stage
        .w
        .slayer(&["dep", "add", &two.to_string(), &one.to_string()]);
    let seat = sentinel(&two).to_string();
    stage.w.slayer(&["assign", &two.to_string(), &seat]);

    // The Sentinel on triton reports done. Then triton is off the network.
    stage.until("the report of the Sentinel", |w| !w.facts(&one).is_empty());
    mux.make_unreachable(&triton());
    assert_eq!(stage.unreachable, BTreeSet::new());

    // The coordinating role runs elsewhere, and neither the gate nor the
    // forge is in an Arena: the head is gated, landed and its bead closed.
    stage.until("the landing", |w| w.is_closed(&one));
    stage.rounds(10);
    assert_eq!(forge.landings().len(), 1);
    assert_eq!(owner(&stage.w, &one), None);
    // The Arena that cannot be asked is named, and only that one.
    assert_eq!(stage.unreachable, BTreeSet::from([triton()]));
    // The second task became ready, and its Sentinel belongs on triton:
    // nothing is started there, and nothing anywhere twice.
    assert_eq!(stage.sessions_of("sentinel"), 1);
    assert_eq!(owner(&stage.w, &two), None);
    let started = mux.started();
    let distinct: BTreeSet<_> = started.iter().collect();
    assert_eq!(distinct.len(), started.len(), "{started:?}");

    // triton is back: the Sentinel of the second task starts, once, and
    // the rest runs through.
    mux.make_reachable(&triton());
    stage.settle();
    assert_eq!(stage.sessions_of("sentinel"), 2);
    assert_eq!(stage.woken(&sentinel(&two)), ["ready-assigned"]);
    assert_eq!(forge.landings().len(), 2);
    assert!(stage.w.is_closed(&two));
    // And the Mission, with both tasks closed, is closed by the daemon
    // when the coordinating role reports done.
    assert!(stage.w.is_closed(&m.mission));
    let started = mux.started();
    let distinct: BTreeSet<_> = started.iter().collect();
    assert_eq!(distinct.len(), started.len(), "{started:?}");
    stage.all_through_the_cli();
}
