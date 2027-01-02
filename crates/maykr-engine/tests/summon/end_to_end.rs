//! Whole scenarios of `docs/scenarios.md` over the fakes, from the first
//! change of the Slayer to the last close, with scripted sessions.
//!
//! A script says what a session of a role does when it finds itself
//! started: it reads its briefs, makes its calls and gives the report it
//! ends with. The stage plays rounds: the daemon pumps and ticks, every
//! session that runs fetches its briefs, plays its script, reports and
//! exits, and every gate run that is under way comes to its end. What must
//! hold at every moment is checked in every round.

use std::collections::{BTreeMap, BTreeSet};

use maykr_core::steering::Action;
use maykr_core::{
    Actor, ArenaName, Bead, BeadFilter, BeadId, BeadKind, BeadState, BeadStore, ChangeKind,
    ChangeSeq, CommitId, InboxKind, LandingResult, Mux, NewBead, Reaction, ReactionIntent, Report,
    SeatAddress, Verdict, WaitingOn,
};
use maykr_engine::{Brief, InboxItem, MAY_LAND_RULE};

use super::{
    EVIDENCE, TestEngine, World, landed, parsed, sentinel, t, triton, uac, verdict, world,
};

/// One session at work: what its script sees and can call.
struct Call<'a> {
    w: &'a World,
    engine: &'a mut TestEngine,
    seat: &'a SeatAddress,
    briefs: &'a [Brief],
    /// The how-manieth session of its seat this is, from one.
    nth: usize,
    now: maykr_core::Timestamp,
}

impl Call<'_> {
    fn actor(&self) -> Actor {
        Actor::Seat {
            seat: self.seat.clone(),
            session: None,
        }
    }

    /// The rules of the summons the session was woken for.
    fn rules(&self) -> Vec<(String, BeadId)> {
        let briefs = self.briefs.iter();
        briefs
            .map(|brief| (brief.summon.rule().to_string(), brief.bead.clone()))
            .collect()
    }
}

/// What a session of a role does, and the report it ends with.
type Script = fn(&mut Call) -> Report;

struct Stage {
    w: World,
    scripts: BTreeMap<&'static str, Script>,
    clock: u64,
    /// The most sessions that ran at once.
    most_running: usize,
    /// Every brief a session got: its seat and the rule of the summon.
    woken: Vec<(SeatAddress, String)>,
    /// Every Arena a tick could not ask.
    unreachable: BTreeSet<ArenaName>,
}

const ROUNDS: usize = 80;

impl Stage {
    /// A stage with the usual cast: a planner, a coordinating role that
    /// assigns and asks for landings, and Sentinels that report a head.
    fn new(w: World) -> Self {
        let scripts: [(&'static str, Script); 3] =
            [("pm", planner), ("uac", coordinator), ("sentinel", builder)];
        Self {
            w,
            scripts: BTreeMap::from(scripts),
            clock: 0,
            most_running: 0,
            woken: Vec::new(),
            unreachable: BTreeSet::new(),
        }
    }

    fn now(&self) -> maykr_core::Timestamp {
        t(self.clock)
    }

    /// One round: the daemon, then every session, then the gate.
    fn round(&mut self) {
        self.clock += 1;
        let now = self.now();
        let mut engine = self.w.engine();
        engine.pump(now).expect("pump");
        let ticked = engine.tick(now).expect("tick");
        self.unreachable.extend(ticked.unreachable);
        self.sound();
        for (arena, id) in self.w.mux.running() {
            // A session the daemon cannot reach cannot reach the daemon.
            if self.w.mux.list(&arena).is_err() {
                continue;
            }
            let seat = id.seat().clone();
            let briefs = self.w.fetch(&mut engine, &seat, now);
            let Some((_, session)) = self.w.session_of(&seat) else {
                continue;
            };
            // A session that was refused its brief ends, as told.
            if !briefs.is_empty() {
                for brief in &briefs {
                    let rule = brief.summon.rule().to_string();
                    self.woken.push((seat.clone(), rule));
                }
                let started = self.w.mux.started();
                let nth = started.iter().filter(|(_, id)| id.seat() == &seat).count();
                let script = self.scripts[seat.role.as_str()];
                let report = script(&mut Call {
                    w: &self.w,
                    engine: &mut engine,
                    seat: &seat,
                    briefs: &briefs,
                    nth,
                    now,
                });
                engine.report(&session, report, now).expect("report");
            }
            self.w.exit(&seat);
        }
        self.w.gate.finish_all();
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
        panic!("never came: {what}\n{:#?}", self.w.ledger.state());
    }

    /// Plays rounds until nothing is left to do: no session runs, the
    /// daemon has nothing in hand and every change is dealt with.
    fn settle(&mut self) {
        self.round();
        self.until("quiet", |w| {
            let state = w.ledger.state();
            w.mux.running().is_empty()
                && w.gate.running().is_empty()
                && state.intents.is_empty()
                && state.reactions.is_empty()
                && state.facts.is_empty()
                && state.closing.is_empty()
                && state.cursor == w.last_change()
        });
    }

    /// What must hold at every moment.
    fn sound(&mut self) {
        let running = self.w.mux.running();
        // The cap on sessions that run at once.
        assert!(running.len() <= self.w.config.cap as usize, "{running:?}");
        self.most_running = self.most_running.max(running.len());
        // No seat has two sessions.
        let seats: BTreeSet<&SeatAddress> = running.iter().map(|(_, id)| id.seat()).collect();
        assert_eq!(seats.len(), running.len(), "{running:?}");
        // No session was started twice under one id while it ran, and no
        // bead ever had two owners.
        let owners = owners(&self.w);
        for (bead, seats) in &owners {
            assert_eq!(seats.len(), 1, "{bead} had the owners {seats:?}");
        }
        // A closed bead is owned by nobody.
        for bead in all(&self.w) {
            let closed = bead.state == BeadState::Closed;
            assert!(
                !(closed && bead.owner.is_some()),
                "{} is closed and owned",
                bead.id
            );
        }
    }

    /// The rules the sessions of a seat were woken by, in order.
    fn woken(&self, seat: &SeatAddress) -> Vec<&str> {
        let theirs = self.woken.iter().filter(|(woken, _)| woken == seat);
        theirs.map(|(_, rule)| rule.as_str()).collect()
    }

    /// How many sessions were started for the seats of a role.
    fn sessions_of(&self, role: &str) -> usize {
        let started = self.w.mux.started();
        let of_role =
            |(_, id): &&(ArenaName, maykr_core::SummonId)| id.seat().role.as_str() == role;
        started.iter().filter(of_role).count()
    }
}

fn all(w: &World) -> Vec<Bead> {
    w.store.list(&BeadFilter::default()).expect("list")
}

fn below(w: &World, parent: &BeadId) -> Vec<Bead> {
    let filter = BeadFilter {
        parent: Some(parent.clone()),
        ..BeadFilter::default()
    };
    w.store.list(&filter).expect("list")
}

/// Every seat that ever claimed a bead, per bead.
fn owners(w: &World) -> BTreeMap<BeadId, BTreeSet<SeatAddress>> {
    let changes = w.store.changes_since(ChangeSeq(0)).expect("changes");
    let mut owners: BTreeMap<BeadId, BTreeSet<SeatAddress>> = BTreeMap::new();
    for change in changes {
        if let ChangeKind::Claimed { owner, .. } = change.what {
            owners.entry(change.bead).or_default().insert(owner);
        }
    }
    owners
}

/// The number of the first change of a kind on a bead.
fn first(w: &World, bead: &BeadId, is: impl Fn(&ChangeKind) -> bool) -> ChangeSeq {
    let changes = w.store.changes_since(ChangeSeq(0)).expect("changes");
    let found = changes
        .iter()
        .find(|change| change.bead == *bead && is(&change.what));
    found
        .unwrap_or_else(|| panic!("no such change on {bead}"))
        .seq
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
fn planner(call: &mut Call) -> Report {
    let actor = call.actor();
    for (rule, bead) in call.rules() {
        if rule == "r1" {
            let options = ["One".to_owned(), "Two".to_owned()];
            let decision = call
                .engine
                .ask(call.seat, &bead, QUESTION, &options, Some("One"), call.now)
                .expect("ask");
            let on = WaitingOn::Bead { bead: decision };
            return Report::Waiting { on };
        }
        if rule == "r5" {
            let idea = call.w.store.show(&bead).expect("show").parent;
            let idea = idea.expect("a decision lies below the bead it concerns");
            let store = call.engine.store_mut();
            let mut add = |kind, title: &str, parent: Option<&BeadId>| {
                let mut new = NewBead::new(kind, title);
                new.parent = parent.cloned();
                store.create(&actor, new, call.now).expect("create")
            };
            let mission = add(BeadKind::Epic, MISSION, None);
            let model = add(BeadKind::Task, "Add the model", Some(&mission));
            add(BeadKind::Task, "Add the view", Some(&mission));
            let wiring = add(BeadKind::Task, "Wire the view to the model", Some(&mission));
            store
                .add_dependency(&actor, &wiring, &model, call.now)
                .expect("a dependency before the go");
            let text = format!("The plan is the Mission {mission}.");
            call.engine
                .notify(&idea, InboxKind::Reply, &text, call.now)
                .expect("notify");
        }
    }
    Report::Done { head: None }
}

/// The coordinating role. Woken for a go, it assigns every bead below to
/// its Sentinel seat. Woken for a green verdict, it asks for the landing.
/// Whatever else it is woken for, it looks and reports done.
fn coordinator(call: &mut Call) -> Report {
    let actor = call.actor();
    for (rule, bead) in call.rules() {
        if rule == "r3" {
            for task in below(call.w, &bead) {
                let seat = sentinel(&task.id);
                let store = call.engine.store_mut();
                store
                    .assign(&actor, &task.id, &seat, call.now)
                    .expect("assign");
            }
        }
        if rule == "landing" || rule == MAY_LAND_RULE {
            call.w
                .land(&actor, &bead, call.now)
                .expect("a green verdict to land on");
        }
    }
    for mail in call.engine.inbox(call.seat).expect("inbox") {
        call.engine.ack(call.seat, mail.id, call.now).expect("ack");
    }
    Report::Done { head: None }
}

/// A Sentinel. Whatever it is woken for, it builds and reports a new head.
fn builder(call: &mut Call) -> Report {
    let bead = call.seat.bead.as_ref().expect("a seat of a bead");
    Report::Done {
        head: Some(head_of(bead, call.nth)),
    }
}

// Scenario 1.

/// Plays scenario 1 from the idea to the closed Mission, with at most
/// `cap` sessions at once. Gives the stage, the Mission and its tasks.
fn from_an_idea_to_a_closed_mission(cap: u32) -> (Stage, BeadId, Vec<BeadId>) {
    let mut w = world();
    w.config.cap = cap;
    w.tracker();
    w.catch_up();
    let mut stage = Stage::new(w);

    // 1. The Slayer has an idea and says go on it.
    let idea = stage
        .w
        .add(BeadKind::Idea, "A widget for the briefing", None);
    stage.w.steer(Action::Go, &idea);
    stage.settle();

    // 2. The planner asked, and waits: the question is in the Inbox.
    let inbox = stage.w.engine().inbox_slayer().unwrap();
    let [
        InboxItem::Decision {
            bead: decision,
            about,
            asked_by,
            ..
        },
    ] = &inbox[..]
    else {
        panic!("one decision waits for the Slayer, got: {inbox:?}");
    };
    assert_eq!(about.as_ref(), Some(&idea));
    assert_eq!(asked_by.as_ref(), Some(&parsed("pm@maykr")));
    assert_eq!(stage.w.mux.started().len(), 1);

    // 3. The Slayer answers. The planner writes the plan.
    let now = stage.now();
    stage
        .w
        .engine()
        .answer(decision, Some("One"), None, &Actor::Slayer, now)
        .unwrap();
    stage.settle();
    let epics = all(&stage.w).into_iter();
    let mut planned = epics.filter(|bead| bead.title == MISSION);
    let mission = planned.next().expect("the planner made a Mission").id;
    let tasks: Vec<BeadId> = below(&stage.w, &mission)
        .into_iter()
        .map(|b| b.id)
        .collect();
    assert_eq!(tasks.len(), 3);
    let waits_for = stage.w.store.show(&tasks[2]).unwrap().dependencies;
    assert_eq!(waits_for, BTreeSet::from([tasks[0].clone()]));
    // No go on the plan yet: nobody builds.
    assert_eq!(stage.w.mux.started().len(), 2);
    assert_eq!(stage.sessions_of("pm"), 2);

    // 4. The Slayer says go on the Mission. The rest runs by itself.
    stage.w.steer(Action::Go, &mission);
    stage.settle();
    (stage, mission, tasks)
}

#[test]
fn scenario_1_from_an_idea_to_a_landed_and_closed_mission() {
    let start = world().forge.tip();
    let (stage, mission, tasks) = from_an_idea_to_a_closed_mission(3);
    let w = &stage.w;

    // Every task landed and is closed, with the commit on the main line
    // as a fact on the bead.
    let landings = w.forge.landings();
    assert_eq!(landings.len(), 3);
    let mut base = start;
    for (bead, head, on_main) in &landings {
        assert!(tasks.contains(bead));
        assert!(w.is_closed(bead));
        assert_eq!(w.owner(bead), None);
        assert_eq!(w.facts(bead).last(), Some(&landed(on_main)));
        // One landing at a time: each head was green on the base as the
        // landing before it had left it.
        let green = verdict(head, &base, Verdict::Green);
        assert!(
            w.facts(bead).contains(&green),
            "{bead}: no verdict on {base}"
        );
        base = on_main.clone();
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
    let closes: Vec<_> = w.changes_to(&mission);
    assert_eq!(closes.last(), Some(&(Actor::Daemon, ChangeKind::Closed)));

    // No bead ever had two owners: each task was claimed once, by its seat.
    let owners = owners(w);
    assert_eq!(owners.len(), 3);
    for task in &tasks {
        assert_eq!(owners[task], BTreeSet::from([sentinel(task)]));
        let claims = w.changes_to(task);
        let claimed = |(_, what): &&(Actor, ChangeKind)| matches!(what, ChangeKind::Claimed { .. });
        assert_eq!(claims.iter().filter(claimed).count(), 1);
    }
    // The sessions that were started are the ones the scenario needs: the
    // planner twice (the idea, the answer), one Sentinel per task, and the
    // coordinating role for the go, for the green verdicts (the first two
    // came together and found one session), once per landing, and for the
    // head whose base the first landing had moved.
    assert_eq!(stage.sessions_of("pm"), 2);
    assert_eq!(stage.sessions_of("sentinel"), 3);
    for task in &tasks {
        let started = w.mux.started();
        let theirs = started
            .iter()
            .filter(|(_, id)| id.seat() == &sentinel(task));
        assert_eq!(theirs.count(), 1);
    }
    assert_eq!(
        stage.woken(&uac()),
        [
            "r3", "landing", "landing", "r9", "may-land", "r9", "landing", "r9"
        ]
    );
    assert_eq!(stage.sessions_of("uac"), 6);
    assert_eq!(w.mux.started().len(), 11);
    // The cap was respected, and it was not idle: two Sentinels and the
    // coordinating role fit under it.
    assert!(stage.most_running <= 3);
    assert!(stage.most_running >= 2);
    // The Mission that was there before stayed as it was.
    assert!(!w.is_closed(&w.mission));
    assert_eq!(w.facts(&w.one), []);
    // Each gate run was started once.
    let runs = w.gate.started();
    let distinct: BTreeSet<_> = runs.iter().collect();
    assert_eq!(distinct.len(), runs.len());
}

#[test]
fn scenario_1_runs_through_with_one_session_at_a_time() {
    let (stage, mission, tasks) = from_an_idea_to_a_closed_mission(1);

    assert_eq!(stage.most_running, 1);
    assert!(stage.w.is_closed(&mission));
    assert_eq!(stage.w.forge.landings().len(), 3);
    assert_eq!(stage.w.forge.landings()[2].0, tasks[2]);
    assert_eq!(stage.sessions_of("sentinel"), 3);
    assert_eq!(stage.sessions_of("pm"), 2);
}

// Scenario 8.

/// The Mission of `world()` with a tracker bead; the Slayer has assigned
/// the first task to its Sentinel seat.
fn building() -> Stage {
    let w = world();
    w.tracker();
    w.catch_up();
    w.assign(&w.one);
    Stage::new(w)
}

#[test]
fn scenario_8_a_red_gate_a_base_that_moved_and_a_conflict_all_end_in_a_landing() {
    let mut stage = building();
    let one = stage.w.one.clone();
    let seat = sentinel(&one);
    let start = stage.w.forge.tip();
    // The first four heads of the Sentinel do not pass the gate.
    for nth in 1..=4 {
        stage.w.gate.fail(&head_of(&one, nth), EVIDENCE);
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
    assert_eq!(stage.w.forge.landings(), []);
    assert!(!stage.w.is_closed(&one));
    assert_eq!(stage.w.owner(&one).unwrap().seat, seat);

    // The Slayer has a word with the owner: the fifth head passes. Before
    // the coordinating role can ask for the landing, somebody else lands,
    // and the fifth head will not go onto the new base.
    let fifth = head_of(&one, 5);
    let now = stage.now();
    stage
        .w
        .store()
        .comment(&Actor::Slayer, &one, None, "Try the other way.", now)
        .unwrap();
    let green = verdict(&fifth, &start, Verdict::Green);
    stage.until("the green verdict", |w| w.facts(&w.one).contains(&green));
    let moved = stage.w.forge.advance();
    stage.w.forge.conflict(&fifth);
    let conflict = ChangeKind::LandingResult {
        result: LandingResult::Conflict,
    };
    stage.until("the conflict", |w| w.facts(&w.one).contains(&conflict));

    // The base had moved: the gate ran again on the new base before the
    // landing was tried, and nothing landed on a verdict for the old one.
    let runs = stage.w.gate.started();
    assert!(runs.contains(&stage.w.run(&one, &fifth, &start)));
    assert!(runs.contains(&stage.w.run(&one, &fifth, &moved)));
    let facts = stage.w.facts(&one);
    let tail = &facts[facts.len() - 3..];
    assert_eq!(
        tail,
        [
            green,
            verdict(&fifth, &moved, Verdict::Green),
            conflict.clone()
        ]
    );
    assert_eq!(stage.w.forge.landings(), []);

    // The conflict goes back to the owner, who brings the branch up to its
    // base: the sixth head passes and lands.
    stage.settle();
    assert_eq!(stage.woken(&seat)[4..], ["r2", "r8-conflict"]);
    let sixth = head_of(&one, 6);
    let on_main = stage.w.forge.tip();
    assert_eq!(
        stage.w.forge.landings(),
        [(one.clone(), sixth, on_main.clone())]
    );
    assert_eq!(stage.w.facts(&one).last(), Some(&landed(&on_main)));
    assert!(stage.w.is_closed(&one));
    assert_eq!(stage.w.owner(&one), None);
    // One seat did all of it, in six sessions, one after the other.
    assert_eq!(stage.sessions_of("sentinel"), 6);
    assert_eq!(owners(&stage.w)[&one], BTreeSet::from([seat]));
    assert_eq!(stage.most_running, 1);
}

// Scenario 4, second half.

#[test]
fn scenario_4_a_hold_after_the_green_verdict_lands_nothing_until_it_is_cleared() {
    let mut stage = building();
    let one = stage.w.one.clone();
    let head = head_of(&one, 1);
    let green = verdict(&head, &stage.w.forge.tip(), Verdict::Green);
    stage.until("the green verdict", |w| w.facts(&w.one).contains(&green));

    // The Slayer puts a hold on the Mission before anybody asked for the
    // landing.
    stage.w.steer(Action::Hold, &stage.w.mission);
    stage.rounds(10);

    // Nothing lands, nobody is woken, the bead stays with its owner.
    assert_eq!(stage.w.forge.landings(), []);
    assert_eq!(stage.woken(&uac()), [] as [&str; 0]);
    assert!(!stage.w.is_closed(&one));
    assert_eq!(stage.w.owner(&one).unwrap().seat, sentinel(&one));
    // Not even when the Slayer herself asks for it.
    let now = stage.now();
    stage.w.land(&Actor::Slayer, &one, now).unwrap();
    stage.rounds(10);
    assert_eq!(stage.w.forge.landings(), []);

    // The hold is cleared: it lands.
    stage.w.steer(Action::ClearHold, &stage.w.mission);
    stage.settle();

    assert_eq!(stage.w.forge.landings().len(), 1);
    assert!(stage.w.is_closed(&one));
    assert_eq!(stage.w.owner(&one), None);
    assert_eq!(stage.w.gate.started().len(), 1);
}

#[test]
fn scenario_4_a_landing_asked_for_before_the_hold_waits_for_it_too() {
    let mut stage = building();
    let one = stage.w.one.clone();
    let head = head_of(&one, 1);
    let green = verdict(&head, &stage.w.forge.tip(), Verdict::Green);
    stage.until("the green verdict", |w| w.facts(&w.one).contains(&green));
    // The forge is away when the coordinating role asks: the landing
    // waits in the ledger.
    stage.w.forge.make_unavailable();
    stage.until("the landing to be asked for", |w| {
        let asked = |held: &ReactionIntent| matches!(held.reaction, Reaction::Land { .. });
        w.ledger.state().reactions.iter().any(asked)
    });
    assert_eq!(stage.w.forge.landings(), []);

    stage.w.steer(Action::Hold, &stage.w.mission);
    stage.w.forge.make_available();
    stage.rounds(10);
    assert_eq!(stage.w.forge.landings(), []);
    assert!(!stage.w.is_closed(&one));

    stage.w.steer(Action::ClearHold, &stage.w.mission);
    stage.settle();
    assert_eq!(stage.w.forge.landings().len(), 1);
    assert!(stage.w.is_closed(&one));
}

// Scenario 10.

#[test]
fn scenario_10_gate_and_landing_go_on_while_the_arena_of_the_sentinel_cannot_be_reached() {
    let mut stage = building();
    let (one, two) = (stage.w.one.clone(), stage.w.two.clone());
    // The second task waits for the first and is assigned already.
    let now = stage.now();
    let mut store = stage.w.store();
    store
        .add_dependency(&Actor::Slayer, &two, &one, now)
        .unwrap();
    store
        .assign(&Actor::Slayer, &two, &sentinel(&two), now)
        .unwrap();

    // The Sentinel on triton reports done. Then triton is off the network.
    let reported = |w: &World| !w.facts(&w.one).is_empty();
    stage.until("the report of the Sentinel", reported);
    stage.w.mux.make_unreachable(&triton());
    assert_eq!(stage.unreachable, BTreeSet::new());

    // The coordinating role runs elsewhere, and neither the gate nor the
    // forge is in an Arena: the head is gated, landed and its bead closed.
    stage.until("the landing", |w| w.is_closed(&w.one));
    stage.rounds(10);
    assert_eq!(stage.w.forge.landings().len(), 1);
    assert_eq!(stage.w.owner(&one), None);
    // The Arena that cannot be asked is named, and only that one.
    assert_eq!(stage.unreachable, BTreeSet::from([triton()]));
    // The second task became ready, and its Sentinel belongs on triton:
    // nothing is started there, and nothing anywhere twice.
    assert_eq!(stage.sessions_of("sentinel"), 1);
    assert!(stage.w.owner(&two).is_none());
    let started = stage.w.mux.started();
    let distinct: BTreeSet<_> = started.iter().collect();
    assert_eq!(distinct.len(), started.len(), "{started:?}");

    // triton is back: the Sentinel of the second task starts, once, and
    // the rest runs through.
    stage.w.mux.make_reachable(&triton());
    stage.settle();
    assert_eq!(stage.sessions_of("sentinel"), 2);
    assert_eq!(stage.woken(&sentinel(&two)), ["ready-assigned"]);
    assert_eq!(stage.w.forge.landings().len(), 2);
    assert!(stage.w.is_closed(&two));
    // And the Mission, with both tasks closed, is closed by the daemon
    // when the coordinating role reports done.
    assert!(stage.w.is_closed(&stage.w.mission));
    let started = stage.w.mux.started();
    let distinct: BTreeSet<_> = started.iter().collect();
    assert_eq!(distinct.len(), started.len(), "{started:?}");
}
