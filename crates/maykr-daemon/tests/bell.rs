//! The bell over the fakes, one piece at a time: what it rings for and
//! when, what the Slayer gets to read, and that none of it holds up a
//! request or a beat.

mod scratch;

use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use maykr_api::wire::request_line;
use maykr_api::{
    Api, CameFrom, Credentials, Envelope, Reply, Request, Response, Settings, Tokens, Verb,
};
use maykr_core::rule::SeatScope;
use maykr_core::{
    BeadId, Bell, BellError, InboxKind, Mux, ParseError, ProjectKey, Ring, Timestamp,
};
use maykr_daemon::bell::{self, BELL, BellFile, Plan, Quiet, RECORD, Ringing, Rung};
use maykr_daemon::serve::{self, Call, Event};
use maykr_daemon::{CONFIG_ENV, Daemon, FilesError, Home, STATE_ENV};
use maykr_engine::{Config, DEFAULT_MAX_HOPS, RoleConfig};
use maykr_testkit::{Crash, FakeBell, FakeProjects, FakeProof, FakeTokens};
use scratch::Scratch;

const T0: u64 = 1_798_000_000_000;

/// The seconds of a minute: how often the daemon looks.
const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;

/// The times maykr ships: when a decision rings, from when it was first
/// seen, and when it does for the last time.
const AFTER: u64 = 15 * MINUTE;
const REMIND: u64 = HOUR;

const fn t(seconds: u64) -> Timestamp {
    Timestamp::from_unix_millis(T0 + seconds * 1000)
}

fn parsed<T>(text: &str) -> T
where
    T: FromStr<Err = ParseError>,
{
    text.parse().unwrap_or_else(|e| panic!("{text:?}: {e}"))
}

fn config() -> Config {
    let role = RoleConfig {
        arena: parsed("workshop"),
        scope: SeatScope::Project,
        claims: false,
        model: Default::default(),
        tiers: None,
    };
    Config {
        project: parsed("maykr"),
        roles: BTreeMap::from([(parsed("uac"), role)]),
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

type TestDaemon = Daemon<FakeProjects, FakeTokens, FakeProof>;

const RHYTHM: Duration = Duration::from_secs(2);

/// A daemon with a bell over some Projects. Its time is counted in seconds
/// from noon, by the clock of its host.
struct Bench {
    scratch: Scratch,
    projects: FakeProjects,
    tokens: FakeTokens,
    bell: FakeBell,
    plan: Plan,
    /// The minute of the day here. `None`: the system does not say.
    minute: Rc<Cell<Option<u16>>>,
    /// How often the system was asked for it.
    asked: Rc<Cell<u32>>,
    /// What was left of the job in hand when it was asked. `None`: there was
    /// no job.
    left: Rc<Cell<Option<Duration>>>,
    /// What the daemon writes down is a side effect it may die after.
    crash: Crash,
    daemon: TestDaemon,
    slayer: Credentials,
    /// What the session of the UAC of each Project calls with.
    uacs: BTreeMap<String, Credentials>,
}

impl Bench {
    fn new(projects: &[&str]) -> Self {
        let bell = FakeBell::new();
        Self::ringing(Box::new(bell.clone()), bell, Plan::default(), projects)
    }

    /// A bench whose daemon rings `rung`. What arrives does so at `bell`.
    fn ringing(rung: Box<dyn Bell>, bell: FakeBell, plan: Plan, projects: &[&str]) -> Self {
        let mut tokens = FakeTokens::new();
        let slayer = Credentials::token(tokens.mint_slayer("test", t(0)).unwrap());
        let scratch = Scratch::new("bell");
        let fakes = FakeProjects::new(config());
        let minute = Rc::new(Cell::new(Some(12 * 60)));
        let (asked, left, crash) = (Rc::default(), Rc::default(), Crash::new());
        let proof = FakeProof::new("the Slayer's key");
        let api = Api::new(fakes.clone(), tokens.clone(), proof, Settings::default());
        let mut bench = Self {
            scratch,
            projects: fakes,
            tokens,
            bell,
            plan,
            minute,
            asked,
            left,
            crash,
            daemon: Daemon::new(api, RHYTHM),
            slayer,
            uacs: BTreeMap::new(),
        };
        bench.start(rung);
        for project in projects {
            bench.add(project);
        }
        bench
    }

    /// Starts the daemon, once more when it ran before: all it knows then
    /// is on the disk. It rings `rung`.
    fn start(&mut self, rung: Box<dyn Bell>) {
        let proof = FakeProof::new("the Slayer's key");
        let (projects, tokens) = (self.projects.clone(), self.tokens.clone());
        let api = Api::new(projects, tokens, proof, Settings::default());
        let (minute, asked) = (Rc::clone(&self.minute), Rc::clone(&self.asked));
        let left = Rc::clone(&self.left);
        let clock = Box::new(move || {
            asked.set(asked.get() + 1);
            left.set(maykr_bounded::Job::left());
            minute.get()
        });
        let crash = self.crash.clone();
        let ringing = Ringing::new(&home(&self.scratch), self.plan, rung, clock)
            .telling(Rc::new(move || crash.effect()));
        self.daemon = Daemon::new(api, RHYTHM).with_bell(ringing);
    }

    /// Adds a Project, with a session of its UAC at work.
    fn add(&mut self, name: &str) {
        let project: ProjectKey = parsed(name);
        self.call(Request::new(Verb::ProjectAdd {
            project: project.clone(),
        }));
        let seat = parsed(&format!("uac@{name}"));
        let post = Verb::Post {
            to: parsed(&format!("uac@{name}")),
            about: None,
            text: "Look around.".to_owned(),
        };
        self.call(Request::new(post).in_project(project));
        while self.daemon.turn(t(0)).is_some() {}
        let sessions = self.projects.mux().list(&parsed("workshop")).unwrap();
        let session = sessions.into_iter().find(|held| held.spec.seat == seat);
        let token = self.tokens.token_of(&session.expect("a session").id);
        let uac = Credentials::token(token.expect("a token"));
        self.uacs.insert(name.to_owned(), uac);
    }

    fn done(&mut self, request: &Request, who: &Credentials) -> Reply {
        match self.daemon.answer(request, who, t(0)).response {
            Response::Done(reply) => reply,
            Response::Refused(error) => panic!("refused: {error:?}"),
        }
    }

    fn call(&mut self, request: Request) -> Reply {
        let slayer = self.slayer.clone();
        self.done(&request, &slayer)
    }

    fn uac(&mut self, project: &str, verb: Verb) -> Reply {
        let uac = self.uacs[project].clone();
        self.done(&Request::new(verb), &uac)
    }

    /// The UAC of a Project asks the Slayer, about the first bead there is.
    fn ask(
        &mut self,
        project: &str,
        question: &str,
        options: &[&str],
        recommendation: Option<&str>,
    ) -> BeadId {
        let verb = Verb::Ask {
            about: parsed("bead-1"),
            question: question.to_owned(),
            options: options.iter().map(|text| (*text).to_owned()).collect(),
            recommendation: recommendation.map(str::to_owned),
        };
        match self.uac(project, verb) {
            Reply::Asked { decision } => decision,
            other => panic!("nothing asked: {other:?}"),
        }
    }

    /// So many seconds after noon it is this late.
    fn at(&self, seconds: u64) -> Timestamp {
        if self.minute.get().is_some() {
            let minute = (12 * 60 + seconds / 60) % (24 * 60);
            self.minute.set(Some(u16::try_from(minute).unwrap()));
        }
        t(seconds)
    }

    /// Everything the bell has to do then, one piece after the other: the
    /// lines for the log.
    fn settle(&mut self, seconds: u64) -> Vec<String> {
        let now = self.at(seconds);
        let begun = Instant::now();
        let mut lines = Vec::new();
        loop {
            assert!(begun.elapsed() < Duration::from_secs(20), "{lines:?}");
            match self.daemon.ring(now) {
                Rung::Nothing => return lines,
                Rung::Waits => thread::sleep(Duration::from_millis(1)),
                Rung::Did(line) => lines.extend(line),
            }
        }
    }

    fn titles(&self) -> Vec<String> {
        let arrived = self.bell.arrived().into_iter();
        arrived.map(|ring| ring.title).collect()
    }

    /// The question of every ring that arrived: the beads of two Projects
    /// may have the same id here.
    fn questions(&self) -> Vec<String> {
        let question = |ring: Ring| {
            let line = ring.text.lines().next()?.split_once(": ")?.1.to_owned();
            Some(line)
        };
        let arrived = self.bell.arrived().into_iter();
        arrived
            .map(|ring| question(ring).expect("a question"))
            .collect()
    }

    /// What lies in the Slayer's Inbox beside the decisions. They read it
    /// and dismiss it.
    fn told(&mut self) -> Vec<String> {
        let Reply::Inbox { items } = self.call(Request::new(Verb::Inbox {})) else {
            panic!("no inbox");
        };
        let mut texts = Vec::new();
        for item in items {
            if item.kind != InboxKind::Decision {
                let dismiss = Request::new(Verb::Dismiss { bead: item.bead });
                self.call(dismiss.in_project(item.project));
                texts.push(item.text);
            }
        }
        texts
    }

    /// Where the daemon writes down when it rang.
    fn record(&self) -> PathBuf {
        home(&self.scratch).state().join(RECORD)
    }
}

fn waits(decision: &BeadId) -> String {
    format!("A decision waits: {decision}")
}

fn still_waits(decision: &BeadId) -> String {
    format!("A decision still waits: {decision}")
}

fn unreachable() -> BellError {
    let reason = "the test cut it off".to_owned();
    BellError::Unreachable { reason }
}

// When it rings.

#[test]
fn a_decision_rings_once_when_it_has_waited_long_enough_since_it_was_first_seen() {
    let mut b = Bench::new(&["widget"]);
    b.settle(0);
    let decision = b.ask("widget", "Keep the old API?", &["keep", "break"], None);
    // Asked right after a look, it is seen with the next one, and that is
    // when its time begins.
    b.settle(MINUTE - 1);
    let seen = MINUTE;
    b.settle(seen);
    b.settle(AFTER);
    assert_eq!(b.titles(), [""; 0]);
    assert_eq!(b.asked.get(), 0, "no ring is due, so the hour is all one");

    let lines = b.settle(seen + AFTER);

    assert_eq!(b.titles(), [waits(&decision)]);
    assert_eq!(lines, [format!("rang for {decision} of project widget")]);
    assert_eq!(b.asked.get(), 1);
    for minute in 1..30 {
        b.settle(seen + AFTER + minute * MINUTE);
    }
    assert_eq!(b.bell.tried(), 1);
}

#[test]
fn a_decision_answered_in_time_never_rings() {
    let mut b = Bench::new(&["widget"]);
    let answered = b.ask("widget", "Left or right?", &["left", "right"], None);
    let dismissed = b.ask("widget", "Red or green?", &["red", "green"], None);
    b.settle(0);
    b.settle(AFTER - MINUTE);
    b.call(Request::new(Verb::Answer {
        decision: answered,
        option: Some("left".to_owned()),
        text: None,
    }));
    b.call(Request::new(Verb::Dismiss { bead: dismissed }));
    for time in [AFTER, REMIND, 2 * REMIND] {
        b.settle(time);
    }
    assert_eq!(b.bell.tried(), 0);
}

#[test]
fn a_decision_that_still_waits_an_hour_after_it_was_first_seen_rings_once_more_and_then_never() {
    let mut b = Bench::new(&["widget"]);
    let decision = b.ask("widget", "Keep the old API?", &["keep", "break"], None);
    b.settle(0);
    b.settle(AFTER);
    b.settle(REMIND - MINUTE);
    assert_eq!(b.bell.tried(), 1);
    let lines = b.settle(REMIND);
    assert_eq!(b.titles(), [waits(&decision), still_waits(&decision)]);
    assert_eq!(
        lines,
        [format!("rang again for {decision} of project widget")]
    );
    // By day, on the next one and the one after that.
    for time in [REMIND + MINUTE, 2 * REMIND, 24 * HOUR, 48 * HOUR] {
        b.settle(time);
    }
    assert_eq!(b.bell.tried(), 2);
}

#[test]
fn a_notice_and_a_reply_never_ring() {
    let mut b = Bench::new(&["widget"]);
    for kind in [InboxKind::Notice, InboxKind::Reply] {
        let text = "Decide this at once!".to_owned();
        let bead = parsed("bead-1");
        b.uac("widget", Verb::Notify { bead, kind, text });
    }
    for time in [0, AFTER, REMIND] {
        b.settle(time);
    }
    assert_eq!(b.bell.tried(), 0);
    assert_eq!(b.told().len(), 2, "they wait in the Inbox");
}

#[test]
fn quiet_hours_over_midnight_hold_a_ring_and_give_one_at_their_end() {
    // Nothing rings from half past ten to half past seven.
    let (night, morning) = (10 * HOUR + 30 * MINUTE, 19 * HOUR + 30 * MINUTE);
    let mut b = Bench::new(&["widget"]);
    b.settle(0);
    // One that rings before the night: its second ring falls into it.
    let early = b.ask("widget", "Left or right?", &["left", "right"], None);
    b.settle(night - 20 * MINUTE);
    b.settle(night - 5 * MINUTE);
    assert_eq!(b.titles(), [waits(&early)]);
    // One whose first and second ring both fall into it.
    let late = b.ask("widget", "Red or green?", &["red", "green"], None);
    b.settle(night - MINUTE);
    for time in [night, night + AFTER, night + 2 * HOUR, morning - MINUTE] {
        b.settle(time);
        assert_eq!(b.bell.tried(), 1, "{time}");
    }

    b.settle(morning);

    let rung = b.titles();
    assert_eq!(rung[1..], [still_waits(&early), waits(&late)]);
    // Neither has another one to come: the night took it.
    for time in [morning + MINUTE, morning + REMIND, morning + 2 * REMIND] {
        b.settle(time);
    }
    assert_eq!(b.bell.tried(), 3);
}

#[test]
fn an_inbox_that_cannot_be_read_answers_no_decision() {
    let mut b = Bench::new(&["gadget", "widget"]);
    b.ask("gadget", "Left or right?", &["left", "right"], None);
    b.settle(0);
    let gadget: ProjectKey = parsed("gadget");
    b.projects.make_unavailable(&gadget);
    b.ask("widget", "Red or green?", &["red", "green"], None);
    let lines = b.settle(MINUTE);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("gadget"), "{lines:?}");
    // The log says so once, and not with every look.
    assert_eq!(b.settle(2 * MINUTE), Vec::<String>::new());
    b.settle(MINUTE + AFTER);
    // It holds up no other Project, and rings for nothing it cannot see.
    assert_eq!(b.questions(), ["Red or green?"]);

    b.projects.make_available(&gadget);
    b.settle(2 * MINUTE + AFTER);

    // Its time went on.
    assert_eq!(b.questions(), ["Red or green?", "Left or right?"]);

    b.projects.make_unavailable(&gadget);
    let lines = b.settle(3 * MINUTE + AFTER);
    assert_eq!(lines.len(), 1, "gone once more is news: {lines:?}");
}

#[test]
fn while_the_system_does_not_say_what_time_it_is_nothing_rings_and_the_slayer_is_told() {
    let mut b = Bench::new(&["widget"]);
    let decision = b.ask("widget", "Keep the old API?", &["keep", "break"], None);
    b.settle(0);
    b.minute.set(None);
    for minute in 0..3 {
        b.settle(AFTER + minute * MINUTE);
    }
    assert_eq!(b.bell.tried(), 0);
    let told = b.told();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("what time it is"), "{told:?}");
    b.minute.set(Some(0));
    b.settle(AFTER + 5 * MINUTE);
    assert_eq!(b.titles(), [waits(&decision)]);
}

#[test]
fn a_clock_that_was_set_back_makes_a_decision_wait_its_time_anew_and_no_longer() {
    let mut b = Bench::new(&["widget"]);
    b.ask("widget", "Keep the old API?", &["keep", "break"], None);
    b.settle(6 * HOUR);
    b.settle(HOUR);
    b.settle(HOUR + AFTER - MINUTE);
    assert_eq!(b.bell.tried(), 0);
    b.settle(HOUR + AFTER);
    assert_eq!(b.bell.tried(), 1);
}

#[test]
fn a_clock_that_was_set_back_after_the_first_ring_makes_the_last_one_wait_its_time_anew() {
    let mut b = Bench::new(&["widget"]);
    let decision = b.ask("widget", "Keep the old API?", &["keep", "break"], None);
    b.settle(6 * HOUR);
    b.settle(6 * HOUR + AFTER);
    assert_eq!(b.titles(), [waits(&decision)]);
    // Five hours back. An hour from there it rings once more.
    b.settle(HOUR);
    b.settle(HOUR + REMIND - MINUTE);
    assert_eq!(b.bell.tried(), 1);
    b.settle(HOUR + REMIND);
    assert_eq!(b.titles(), [waits(&decision), still_waits(&decision)]);
    // And then never, wherever the clock goes.
    for time in [30 * MINUTE, 30 * MINUTE + REMIND, 3 * HOUR, 9 * HOUR] {
        b.settle(time);
    }
    assert_eq!(b.bell.tried(), 2);
}

// A ring that does not arrive.

#[test]
fn a_ring_that_did_not_arrive_is_tried_again_and_told_once() {
    let mut b = Bench::new(&["widget"]);
    let decision = b.ask("widget", "Keep the old API?", &["keep", "break"], None);
    b.settle(0);
    let reason = "the test takes none".to_owned();
    b.bell.fail_with(Some(BellError::Refused { reason }));

    let mut lines = b.settle(AFTER);
    let told = b.told();
    // They read it and dismissed it. It is not over, and nothing is new.
    for minute in 1..5 {
        lines.extend(b.settle(AFTER + minute * MINUTE));
    }

    assert_eq!(b.bell.tried(), 5, "once a minute");
    assert_eq!(told.len(), 1, "{told:?}");
    for part in ["memory", "the test takes none", "maykrd ring"] {
        assert!(told[0].contains(part), "{told:?}");
    }
    assert_eq!(b.told(), [""; 0]);
    let of_the_try = |line: &&String| line.starts_with(&format!("no ring for {decision}"));
    assert_eq!(lines.iter().filter(of_the_try).count(), 1, "{lines:?}");
    assert_eq!(lines.len(), 2, "and that the Slayer was told: {lines:?}");

    // It arrives after all. That it failed is no receipt: this is the first.
    b.bell.fail_with(None);
    b.settle(AFTER + 5 * MINUTE);
    assert_eq!(b.titles(), [waits(&decision)]);
    // The next trouble is news again.
    b.bell.fail_with(Some(unreachable()));
    b.settle(REMIND);
    assert_eq!(b.told().len(), 1);
}

#[test]
fn a_bell_that_stays_broken_is_told_anew_with_the_next_decision() {
    let mut b = Bench::new(&["widget"]);
    b.bell.fail_with(Some(unreachable()));
    let first = b.ask("widget", "Left or right?", &["left", "right"], None);
    b.settle(0);
    b.settle(AFTER);
    assert_eq!(b.told().len(), 1);
    // It waits over a night in which nothing rings, and is no news in the
    // morning.
    let morning = 20 * HOUR;
    for time in [11 * HOUR, morning] {
        b.settle(time);
        assert_eq!(b.told(), [""; 0], "{time}");
    }
    assert_eq!(b.bell.tried(), 2);

    b.call(Request::new(Verb::Dismiss { bead: first }));
    b.ask("widget", "Red or green?", &["red", "green"], None);
    let seen = morning + MINUTE;
    b.settle(seen);
    assert_eq!(b.told(), [""; 0]);
    b.settle(seen + AFTER);
    assert_eq!(b.told().len(), 1);
}

#[test]
fn a_bell_that_stays_broken_fills_no_inbox() {
    let mut b = Bench::new(&["widget"]);
    b.bell.fail_with(Some(unreachable()));
    // Nobody reads their Inbox, and one decision comes after the other.
    for half_hour in 0..3 {
        let seen = half_hour * 30 * MINUTE;
        let decision = b.ask("widget", "Left or right?", &["left", "right"], None);
        b.settle(seen);
        b.settle(seen + AFTER);
        b.call(Request::new(Verb::Dismiss { bead: decision }));
        b.settle(seen + AFTER + MINUTE);
    }
    assert_eq!(b.bell.tried(), 3);
    assert_eq!(b.told().len(), 1, "the same words lie there once");
}

#[test]
fn a_reason_that_changes_is_said_once_in_the_log_and_is_no_second_notice() {
    let mut b = Bench::new(&["widget"]);
    let decision = b.ask("widget", "Keep the old API?", &["keep", "break"], None);
    b.settle(0);
    let reason = "the test takes none".to_owned();
    b.bell.fail_with(Some(BellError::Refused { reason }));
    b.settle(AFTER);
    assert_eq!(b.told().len(), 1);

    b.bell.fail_with(Some(unreachable()));
    let lines = b.settle(AFTER + MINUTE);

    let why = unreachable();
    let news = format!("no ring for {decision} of project widget: memory: {why}");
    assert_eq!(lines, [news]);
    assert_eq!(b.settle(AFTER + 2 * MINUTE), [""; 0]);
    assert_eq!(b.told(), [""; 0]);
}

#[test]
fn a_bell_that_was_broken_before_the_daemon_started_again_is_no_news_after_it() {
    let mut b = Bench::new(&["widget"]);
    b.ask("widget", "Keep the old API?", &["keep", "break"], None);
    b.settle(0);
    b.bell.fail_with(Some(unreachable()));
    b.settle(AFTER);
    // They read it and dismissed it.
    assert_eq!(b.told().len(), 1);

    b.start(Box::new(b.bell.clone()));
    let lines = b.settle(AFTER + MINUTE);

    assert_eq!(b.bell.tried(), 2, "it is tried on");
    assert_eq!(lines, [""; 0]);
    assert_eq!(b.told(), [""; 0]);
}

#[test]
fn what_nobody_could_be_told_is_told_later() {
    let mut b = Bench::new(&["widget"]);
    b.ask("widget", "Keep the old API?", &["keep", "break"], None);
    b.settle(0);
    b.bell.fail_with(Some(unreachable()));
    // The Project goes away while the ring is out.
    let widget: ProjectKey = parsed("widget");
    let now = b.at(AFTER);
    assert_eq!(b.daemon.ring(now), Rung::Did(None));
    b.projects.make_unavailable(&widget);
    let lines = b.settle(AFTER);
    let not_told = |lines: &[String]| lines.iter().any(|l| l.contains("cannot be told"));
    assert!(not_told(&lines), "{lines:?}");
    assert!(
        !not_told(&b.settle(AFTER + MINUTE - 1)),
        "not in a tight loop"
    );
    b.projects.make_available(&widget);
    b.settle(AFTER + MINUTE);
    assert_eq!(b.told().len(), 1);
}

#[test]
fn what_nobody_could_be_told_is_told_later_though_no_ring_is_due_any_more() {
    let mut b = Bench::new(&["widget"]);
    let decision = b.ask("widget", "Keep the old API?", &["keep", "break"], None);
    b.settle(0);
    b.bell.fail_with(Some(unreachable()));
    // The Project is away while the ring is out, and when the Slayer is to
    // be told.
    let widget: ProjectKey = parsed("widget");
    let now = b.at(AFTER);
    assert_eq!(b.daemon.ring(now), Rung::Did(None));
    b.projects.make_unavailable(&widget);
    let begun = Instant::now();
    loop {
        assert!(begun.elapsed() < Duration::from_secs(20));
        match b.daemon.ring(now) {
            Rung::Did(Some(line)) if line.contains("cannot be told") => break,
            Rung::Did(_) => {}
            Rung::Waits => thread::sleep(Duration::from_millis(1)),
            Rung::Nothing => panic!("nobody was to be told"),
        }
    }
    // It comes back, and the Slayer dismisses the decision: no ring is due.
    b.projects.make_available(&widget);
    b.call(Request::new(Verb::Dismiss { bead: decision }));
    assert_eq!(b.settle(AFTER), [""; 0]);
    assert_eq!(b.told(), [""; 0]);

    b.settle(AFTER + MINUTE);
    assert_eq!(b.told().len(), 1, "that the bell was broken is still news");
}

/// A bell that takes no ring with a certain word in it.
struct Picky(FakeBell);

impl Bell for Picky {
    fn channel(&self) -> String {
        self.0.channel()
    }

    fn ring(&mut self, ring: &Ring) -> Result<(), BellError> {
        if ring.text.contains("poison") {
            return Err(unreachable());
        }
        self.0.ring(ring)
    }
}

#[test]
fn a_ring_that_never_arrives_holds_up_none_of_another_decision() {
    let bell = FakeBell::new();
    let picky = Box::new(Picky(bell.clone()));
    let mut b = Bench::ringing(picky, bell, Plan::default(), &["gadget", "widget"]);
    b.ask("gadget", "Is this poison?", &["yes", "no"], None);
    b.ask("gadget", "Left or right?", &["left", "right"], None);
    b.ask("widget", "Red or green?", &["red", "green"], None);
    b.settle(0);
    b.settle(AFTER);
    assert_eq!(b.questions(), ["Left or right?", "Red or green?"]);
}

#[test]
fn a_ring_that_arrives_ends_the_trouble_and_the_next_one_that_does_not_is_news() {
    let bell = FakeBell::new();
    let picky = Box::new(Picky(bell.clone()));
    let mut b = Bench::ringing(picky, bell, Plan::default(), &["widget"]);
    b.ask("widget", "Is this poison?", &["yes", "no"], None);
    b.ask("widget", "Left or right?", &["left", "right"], None);
    b.settle(0);
    // The first ring does not arrive and the Slayer is told. The second
    // one does: the bell rings.
    b.settle(AFTER);
    assert_eq!(b.questions(), ["Left or right?"]);
    assert_eq!(b.told().len(), 1);

    b.settle(AFTER + MINUTE);

    assert_eq!(b.told().len(), 1, "it does not ring once more");
    // And goes on as every trouble does: told once.
    b.settle(AFTER + 2 * MINUTE);
    assert_eq!(b.told(), [""; 0]);
}

/// A bell with a fault in it.
struct Broken;

impl Bell for Broken {
    fn channel(&self) -> String {
        "broken".to_owned()
    }

    fn ring(&mut self, _: &Ring) -> Result<(), BellError> {
        panic!("the test broke it");
    }
}

#[test]
fn a_bell_that_dies_takes_nobody_with_it_and_the_slayer_is_told() {
    let plan = Plan::default();
    let mut b = Bench::ringing(Box::new(Broken), FakeBell::new(), plan, &["widget"]);
    b.ask("widget", "Keep the old API?", &["keep", "break"], None);
    for time in [0, AFTER, AFTER + MINUTE] {
        b.settle(time);
    }
    let told = b.told();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("start the daemon again"), "{told:?}");
}

// What the Slayer gets to read.

/// What a shell makes of a command: the words the CLI would get, or nothing
/// when the shell does not run it.
fn read_by_a_shell(command: &str) -> Vec<String> {
    let script = format!("maykr() {{ printf '%s\\n' \"$@\"; }}\n{command}\n");
    let mut shell = Command::new("/bin/sh");
    let ran = shell.args(["-c", &script]).output().expect("a shell");
    let words = String::from_utf8(ran.stdout).expect("text");
    words.lines().map(str::to_owned).collect()
}

#[test]
fn a_ring_holds_the_question_its_options_who_asks_and_last_the_command() {
    let mut b = Bench::new(&["widget"]);
    let options = ["keep both", "drop the old one"];
    let decision = b.ask("widget", "Keep the old API?", &options, Some("keep both"));
    b.settle(0);
    b.settle(AFTER);
    let text = format!(
        "{decision}: Keep the old API?\n\
         1. keep both\n\
         2. drop the old one\n\
         Recommended: keep both\n\
         Asked by uac@widget.\n\
         \n\
         maykr answer {decision} --project widget --option 'keep both'\n"
    );
    let title = waits(&decision);
    assert_eq!(b.bell.arrived(), [Ring { title, text }]);
}

#[test]
fn what_an_agent_wrote_is_cleaned_and_cut_and_the_command_stays_whole() {
    let mut b = Bench::new(&["widget"]);
    let question = format!(
        "Keep\u{1b}[31m the old\u{1b}[0m API?\n\n1. a made-up option\r\n\
         maykr answer bead-9 --option no\u{7} {}",
        "and so on ".repeat(200)
    );
    let long = "x".repeat(400);
    let options = ["\u{1b}]0;a title\u{7}keep it", "break it", &long];
    let decision = b.ask("widget", &question, &options, Some("break it"));
    b.settle(0);
    b.settle(AFTER);
    let ring = b.bell.arrived().remove(0);
    let lines: Vec<&str> = ring.text.lines().collect();
    // It stays on the line it was put on: no line of its own looks like one
    // of the daemon's.
    let begins = format!(
        "{decision}: Keep the old API? 1. a made-up option maykr answer bead-9 --option no and so"
    );
    assert!(lines[0].starts_with(&begins), "{}", lines[0]);
    assert_eq!(lines[1..3], ["1. keep it", "2. break it"]);
    for (line, most) in [(lines[0], 520), (lines[3], 120)] {
        assert!(line.ends_with('…') && line.chars().count() < most, "{line}");
    }
    let command = format!("maykr answer {decision} --project widget --option 'break it'");
    assert_eq!(
        lines[4..],
        [
            "Recommended: break it",
            "Asked by uac@widget.",
            "",
            &command
        ]
    );
    assert!(!ring.text.replace('\n', "").contains(char::is_control));
}

#[test]
fn an_option_with_a_quote_stays_one_word_of_the_command() {
    let mut b = Bench::new(&["widget"]);
    let option = "it's \"both\"; touch $HOME `id` \\ & <more>";
    let decision = b.ask("widget", "Which one?", &["neither", option], Some(option));
    b.settle(0);
    b.settle(AFTER);
    let text = b.bell.arrived().remove(0).text;
    let command = text.lines().last().expect("a command");
    let id = decision.as_str();
    let words = ["answer", id, "--project", "widget", "--option", option];
    assert_eq!(read_by_a_shell(command), words);
}

#[test]
fn whatever_mark_a_shell_acts_on_an_option_comes_back_as_it_was_written() {
    let mut b = Bench::new(&["widget"]);
    // One mark each, and nothing else that would have the option quoted.
    let options = [
        "$HOME", "`id`", "a;b", "a&b", "a|b", "a>b", "a<b", "~", "*", "a?", "#a", "!a", "(a)",
        "{a,b}", "[a]", "a\\b", "\"a\"", "'a'", "a b", "a%b", "a^b", "ä", "-a", "a=b",
    ];
    let mut decisions = Vec::new();
    for (n, option) in options.iter().enumerate() {
        let question = format!("Is it way {n}?");
        decisions.push(b.ask("widget", &question, &["plain", option], Some(option)));
    }
    b.settle(0);
    b.settle(AFTER);
    let arrived = b.bell.arrived();
    assert_eq!(arrived.len(), options.len());
    for ((ring, decision), option) in arrived.iter().zip(&decisions).zip(options) {
        let command = ring.text.lines().last().expect("a command");
        let id = decision.as_str();
        let words = ["answer", id, "--project", "widget", "--option", option];
        assert_eq!(read_by_a_shell(command), words, "{command}");
    }
}

#[test]
fn the_command_carries_the_recommendation_or_no_option_at_all() {
    let mut b = Bench::new(&["widget"]);
    let long = "y".repeat(400);
    let cases: [(&str, &[&str], Option<&str>, &str); 6] = [
        ("One?", &["keep", "break"], Some("keep"), "--option keep"),
        ("Two?", &["keep", "break"], None, "--option <option>"),
        // No answer the daemon would take.
        (
            "Three?",
            &["keep", "break"],
            Some("both"),
            "--option <option>",
        ),
        // Shown cut or cleaned it is not the option any more.
        ("Four?", &["keep", &long], Some(&long), "--option <option>"),
        (
            "Five?",
            &["a\u{7}b", "c"],
            Some("a\u{7}b"),
            "--option <option>",
        ),
        ("Six?", &[], Some("Say what you want."), "--text <text>"),
    ];
    for (question, options, recommendation, _) in cases {
        b.ask("widget", question, options, recommendation);
    }
    b.settle(0);
    b.settle(AFTER);
    let arrived = b.bell.arrived();
    assert_eq!(arrived.len(), cases.len());
    for (ring, (question, _, _, ends)) in arrived.iter().zip(cases) {
        assert!(ring.text.contains(question), "{}", ring.text);
        let command = ring.text.lines().last().expect("a command");
        assert!(
            command.ends_with(&format!(" --project widget {ends}")),
            "{command}"
        );
        // What is still to be filled in answers nothing when it is not.
        let runs = !read_by_a_shell(command).is_empty();
        assert_eq!(runs, !ends.contains('<'), "{command}");
    }
}

#[test]
fn of_many_options_the_first_ones_are_listed_and_the_rest_is_counted() {
    let mut b = Bench::new(&["widget"]);
    let options: Vec<String> = (1..=30).map(|n| format!("way {n}")).collect();
    let options: Vec<&str> = options.iter().map(String::as_str).collect();
    b.ask("widget", "Which way?", &options, Some("way 30"));
    b.settle(0);
    b.settle(AFTER);
    let text = b.bell.arrived().remove(0).text;
    assert!(text.contains("\n9. way 9\nand 21 more\n"), "{text}");
    assert!(text.ends_with(" --option 'way 30'\n"), "{text}");
}

// What it costs the rest, and what survives a kill.

/// A bell that says when it is rung, and rings once it is let go.
struct Held {
    bell: FakeBell,
    rung: mpsc::Sender<()>,
    go: mpsc::Receiver<()>,
}

/// The test's end of a `Held`.
struct Hand {
    rung: mpsc::Receiver<()>,
    go: mpsc::Sender<()>,
}

impl Held {
    fn new(bell: &FakeBell) -> (Box<Self>, Hand) {
        let (rung, hears) = mpsc::channel();
        let (lets, go) = mpsc::channel();
        let bell = bell.clone();
        let hand = Hand {
            rung: hears,
            go: lets,
        };
        (Box::new(Self { bell, rung, go }), hand)
    }
}

impl Bell for Held {
    fn channel(&self) -> String {
        self.bell.channel()
    }

    fn ring(&mut self, ring: &Ring) -> Result<(), BellError> {
        let _ = self.rung.send(());
        // A test that goes wrong ends all the same.
        match self.go.recv_timeout(Duration::from_secs(20)) {
            Ok(()) => self.bell.ring(ring),
            Err(_) => Err(unreachable()),
        }
    }
}

impl Hand {
    /// Waits until the bell is rung, lets it go and waits until the ring is
    /// out. The daemon does not know of it yet.
    fn let_go(&self, bell: &FakeBell) {
        let tried = bell.tried();
        let rung = self.rung.recv_timeout(Duration::from_secs(20));
        rung.expect("the bell is rung");
        self.go.send(()).expect("it waits for this");
        while bell.tried() == tried {
            thread::sleep(Duration::from_millis(1));
        }
    }
}

#[test]
fn a_look_reads_one_inbox_per_turn_and_the_next_one_begins_a_minute_after_its_end() {
    let mut b = Bench::new(&["gadget", "widget"]);
    let read = Rung::Did(None);
    assert_eq!(b.daemon.ring(t(0)), read);
    // Something else took its time.
    assert_eq!(b.daemon.ring(t(50)), read);
    assert_eq!(b.daemon.ring(t(50)), Rung::Nothing);
    assert_eq!(b.daemon.ring(t(50 + MINUTE - 1)), Rung::Nothing);
    assert_eq!(b.daemon.ring(t(50 + MINUTE)), read);
}

#[test]
fn what_the_bell_runs_is_held_to_the_limit_of_a_job_like_all_else() {
    let mut b = Bench::new(&["widget"]);
    b.ask("widget", "Keep the old API?", &["keep", "break"], None);
    b.settle(0);
    b.settle(AFTER);
    assert_eq!(b.asked.get(), 1);
    let left = b.left.get().expect("a job");
    assert!(left <= maykr_api::JOB, "{left:?}");
}

#[test]
fn the_inboxes_are_read_in_jobs_with_requests_and_beats_in_between() {
    let names = ["gadget", "widget", "zipper"];
    let mut b = Bench::new(&names);
    // No Inbox can be read, so that every look into one has a line for the
    // log.
    for name in names {
        b.projects.make_unavailable(&parsed(name));
    }
    // A daemon that was started just now owes every Project a beat.
    b.start(Box::new(b.bell.clone()));
    let (calls, queue) = mpsc::channel();
    let stop = AtomicBool::new(false);
    let mut seen = Vec::new();
    let mut answers = Vec::new();
    // A test that goes wrong ends all the same.
    let begun = Instant::now();
    let clock = || {
        if begun.elapsed() > Duration::from_secs(20) {
            stop.store(true, Ordering::SeqCst);
        }
        t(0)
    };
    serve::run(&mut b.daemon, &queue, clock, &stop, |event| {
        seen.push(match event {
            Event::Answered { .. } => "answer",
            Event::Turned { .. } => "beat",
            Event::Kept { line, .. } => {
                assert!(line.starts_with("bell: the inbox of project "), "{line}");
                // Somebody asks while this Inbox is looked into.
                let (reply, answer) = mpsc::channel();
                let line = request_line(&Envelope {
                    request: Request::new(Verb::Health {}),
                    token: None,
                });
                let arrived = Instant::now();
                let call = Call {
                    line,
                    from: CameFrom::Socket,
                    arrived,
                    reply,
                };
                calls.send(call).unwrap();
                answers.push(answer);
                "look"
            }
            Event::Tidied { .. } => panic!("this daemon has no chore"),
        });
        if seen.len() == 3 * names.len() {
            stop.store(true, Ordering::SeqCst);
        }
    });
    let round = ["look", "answer", "beat"];
    let all: Vec<&str> = round.iter().copied().cycle().take(9).collect();
    assert_eq!(seen, all);
}

#[test]
fn a_decision_that_is_answered_while_another_rings_does_not_ring() {
    let bell = FakeBell::new();
    let (held, hand) = Held::new(&bell);
    let mut b = Bench::ringing(held, bell, Plan::default(), &["widget"]);
    let first = b.ask("widget", "Left or right?", &["left", "right"], None);
    let second = b.ask("widget", "Red or green?", &["red", "green"], None);
    b.settle(0);
    let now = b.at(AFTER);
    assert_eq!(b.daemon.ring(now), Rung::Did(None));
    assert_eq!(b.daemon.ring(now), Rung::Waits);
    b.call(Request::new(Verb::Dismiss { bead: second }));
    hand.let_go(&b.bell);
    b.settle(AFTER);
    assert_eq!(b.titles(), [waits(&first)]);
}

#[test]
fn a_channel_that_hangs_holds_up_no_request_and_no_beat() {
    let bell = FakeBell::new();
    let (held, hand) = Held::new(&bell);
    let plan = Plan {
        after: Duration::ZERO,
        ..Plan::default()
    };
    let mut b = Bench::ringing(held, bell, plan, &["widget"]);
    b.ask("widget", "Keep the old API?", &["keep", "break"], None);
    let (calls, queue) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let beats = Arc::new(AtomicU32::new(0));
    let client = {
        let (stop, beats) = (Arc::clone(&stop), Arc::clone(&beats));
        thread::spawn(move || {
            let patience = Duration::from_secs(10);
            hand.rung.recv_timeout(patience).expect("it rings");
            let (before, begun) = (beats.load(Ordering::SeqCst), Instant::now());
            let (reply, answer) = mpsc::channel();
            let line = request_line(&Envelope {
                request: Request::new(Verb::Health {}),
                token: None,
            });
            let arrived = Instant::now();
            let call = Call {
                line,
                from: CameFrom::Socket,
                arrived,
                reply,
            };
            calls.send(call).unwrap();
            let answered = answer.recv_timeout(patience).is_ok();
            let beaten = || beats.load(Ordering::SeqCst) > before;
            while !beaten() && begun.elapsed() < patience {
                thread::sleep(Duration::from_millis(1));
            }
            let done = (answered, beaten());
            stop.store(true, Ordering::SeqCst);
            // The bell hangs until here.
            drop(hand);
            done
        })
    };
    // A clock that runs a hundred times as fast: the beats are soon due.
    let begun = Instant::now();
    let clock = || t(0).unix_millis() + begun.elapsed().as_millis() as u64 * 100;
    let clock = || Timestamp::from_unix_millis(clock());
    serve::run(&mut b.daemon, &queue, clock, &stop, |event| {
        if matches!(event, Event::Turned { .. }) {
            beats.fetch_add(1, Ordering::SeqCst);
        }
    });
    let (answered, beaten) = client.join().unwrap();
    assert!(answered, "a request waits for the bell");
    assert!(beaten, "a beat waits for the bell");
}

/// The daemon does all it has to do then. Every ring that goes out is a
/// side effect it may die after, as everything it writes down is.
fn play(b: &mut Bench, hand: &Hand, seconds: u64) {
    let now = b.at(seconds);
    let mut out = false;
    loop {
        assert!(b.bell.tried() < 20, "it rings on and on");
        match b.daemon.ring(now) {
            Rung::Nothing => return,
            Rung::Did(_) => out = false,
            Rung::Waits if out => thread::sleep(Duration::from_millis(1)),
            Rung::Waits => {
                hand.let_go(&b.bell);
                out = true;
                b.crash.effect();
            }
        }
    }
}

/// Two decisions of two Projects, from when they are asked until nothing
/// rings any more, with a daemon that is killed after its `n`-th side
/// effect and started again. Gives the bench, whether the kill came, and
/// how many side effects there were.
fn two_decisions(n: Option<u64>) -> (Bench, bool, u64) {
    let bell = FakeBell::new();
    let (held, mut hand) = Held::new(&bell);
    let mut b = Bench::ringing(held, bell, Plan::default(), &["gadget", "widget"]);
    b.ask("gadget", "Left or right?", &["left", "right"], None);
    b.ask("widget", "Red or green?", &["red", "green"], None);
    if let Some(n) = n {
        b.crash.after(n);
    }
    let mut killed = false;
    for time in [0, AFTER, AFTER + MINUTE, REMIND, REMIND + MINUTE, 24 * HOUR] {
        while Crash::catch(|| play(&mut b, &hand, time)).is_err() {
            killed = true;
            let (held, other) = Held::new(&b.bell);
            hand = other;
            b.start(held);
        }
    }
    let effects = b.crash.effects();
    (b, killed, effects)
}

#[test]
fn a_daemon_killed_after_any_side_effect_rings_once_more_at_most() {
    let (b, killed, effects) = two_decisions(None);
    assert!(!killed);
    assert_eq!(b.bell.arrived().len(), 4, "two for each decision");
    // Each Project seen, and each ring out and written down.
    assert_eq!(effects, 2 + 4 * 2);
    for n in 1..=effects {
        let (b, killed, _) = two_decisions(Some(n));
        assert!(killed, "the kill after step {n} never came");
        let rung = b.questions();
        for question in ["Left or right?", "Red or green?"] {
            let times = rung.iter().filter(|held| *held == question).count();
            assert!(times >= 2, "step {n}: {rung:?}");
        }
        assert!(rung.len() <= 5, "step {n}: {rung:?}");
    }
}

#[test]
fn what_is_written_down_is_for_the_daemon_alone_and_holds_no_text_of_the_work() {
    let mut b = Bench::new(&["widget"]);
    b.settle(0);
    assert!(!b.record().exists(), "nothing waits, nothing is written");
    let options = ["keep it", "break it"];
    b.ask("widget", "Keep the old API?", &options, Some("keep it"));
    b.settle(MINUTE);
    b.bell.fail_with(Some(unreachable()));
    let mut said = b.settle(MINUTE + AFTER);
    said.extend(b.told());
    b.bell.fail_with(None);
    said.extend(b.settle(2 * MINUTE + AFTER));
    said.push(fs::read_to_string(b.record()).unwrap());
    // It did not arrive, the Slayer was told, their Inbox, it arrived, and
    // the file.
    assert_eq!(said.len(), 5, "{said:?}");
    for text in ["API", "keep", "break"] {
        let holds = said.iter().find(|said| said.contains(text));
        assert_eq!(holds, None, "{text}");
    }
    let mode = fs::metadata(b.record()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn a_record_that_is_lost_costs_one_more_ring_and_nothing_else() {
    let mut b = Bench::new(&["widget"]);
    let decision = b.ask("widget", "Keep the old API?", &["keep", "break"], None);
    b.settle(0);
    b.settle(AFTER);
    b.start(Box::new(b.bell.clone()));
    b.settle(AFTER + MINUTE);
    assert_eq!(b.bell.tried(), 1, "the next daemon knows of it");

    fs::write(b.record(), "{\"projects\": half a rec").unwrap();
    b.start(Box::new(b.bell.clone()));
    let seen = AFTER + 2 * MINUTE;
    b.settle(seen);
    assert_eq!(b.bell.tried(), 1);
    b.settle(seen + AFTER);
    assert_eq!(b.titles(), [waits(&decision), waits(&decision)]);
}

#[test]
fn a_record_that_cannot_be_written_is_said_in_the_log_and_costs_no_ring_until_the_next_start() {
    let mut b = Bench::new(&["widget"]);
    // Something lies where the record belongs.
    fs::create_dir_all(b.record().join("in the way")).unwrap();
    let decision = b.ask("widget", "Keep the old API?", &["keep", "break"], None);
    let cannot = format!("{} cannot be written: ", b.record().display());

    let lines = b.settle(0);

    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with(&cannot), "{lines:?}");
    let lines = b.settle(AFTER);
    let rang = format!("rang for {decision} of project widget; {cannot}");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with(&rang), "{lines:?}");
    // What the daemon holds in its memory goes on being right.
    for time in [AFTER + MINUTE, REMIND, REMIND + MINUTE, 2 * REMIND] {
        b.settle(time);
    }
    assert_eq!(b.titles(), [waits(&decision), still_waits(&decision)]);
}

// What `bell.toml` says.

/// The least a file may say.
const CHANNEL: &str = "[channel]\nprogram = \"/opt/bell/push\"\n";

fn home(scratch: &Scratch) -> Home {
    let tree = |name: &str| Some(scratch.path().join(name).display().to_string());
    let var = |name: &str| match name {
        CONFIG_ENV => tree("config"),
        STATE_ENV => tree("state"),
        _ => None,
    };
    Home::from_env(var).expect("a home")
}

/// Reads this text as the file of a daemon.
fn read(text: &str) -> Result<Option<BellFile>, FilesError> {
    let scratch = Scratch::new("bell-file");
    let home = home(&scratch);
    fs::create_dir_all(home.config()).unwrap();
    fs::write(home.config().join(BELL), text).unwrap();
    bell::load(&home)
}

/// Why this text is refused as such a file.
fn refused(text: &str) -> String {
    match read(text) {
        Err(FilesError::Invalid { reason, .. }) => reason,
        Err(other) => panic!("{other}"),
        Ok(_) => panic!("it was taken:\n{text}"),
    }
}

#[test]
fn without_the_file_there_is_no_bell() {
    let scratch = Scratch::new("bell-file");
    assert!(bell::load(&home(&scratch)).unwrap().is_none());
}

#[test]
fn a_file_that_names_only_the_program_rings_by_the_times_maykr_ships() {
    let file = read(CHANNEL).unwrap().expect("a file");
    let seconds = Duration::from_secs;
    let quiet = Quiet {
        from: 22 * 60 + 30,
        to: 7 * 60 + 30,
    };
    let plan = Plan {
        after: seconds(900),
        remind: seconds(3600),
        quiet,
    };
    assert_eq!((file.plan, Plan::default()), (plan, plan));
    assert_eq!(file.channel.program, Path::new("/opt/bell/push"));
    assert_eq!(file.channel.args, [""; 0]);
    assert_eq!(file.channel.patience, seconds(60));
}

#[test]
fn what_the_file_says_goes_before_what_maykr_ships() {
    let text = "after = 60\nremind = 120\nquiet = \"01:05-02:00\"\n\
                [channel]\nprogram = \"/opt/bell/push\"\n\
                args = [\"--strict\", \"two words\"]\npatience = 5\n";
    let file = read(text).unwrap().expect("a file");
    let quiet = Quiet { from: 65, to: 120 };
    assert_eq!(file.plan.after, Duration::from_secs(60));
    assert_eq!(file.plan.remind, Duration::from_secs(120));
    assert_eq!(file.plan.quiet, quiet);
    assert_eq!(file.channel.args, ["--strict", "two words"]);
    assert_eq!(file.channel.patience, Duration::from_secs(5));
}

#[test]
fn a_file_that_makes_no_sense_is_refused_and_says_what_is_wrong() {
    for (text, why) in [
        (String::new(), "channel"),
        (CHANNEL.replace("/opt/bell/", ""), "absolute"),
        (format!("{CHANNEL}patience = 0\n"), "patience"),
        (format!("{CHANNEL}token = \"x\"\n"), "token"),
        // The reminder would come before the ring it reminds of.
        (format!("remind = 900\n{CHANNEL}"), "remind"),
        (format!("quiet = \"22:30\"\n{CHANNEL}"), "quiet"),
        (format!("quiet = \"25:00-07:00\"\n{CHANNEL}"), "quiet"),
        (format!("quiet = \"07:00-07:60\"\n{CHANNEL}"), "quiet"),
        (format!("quiet = \"07:00-07:00\"\n{CHANNEL}"), "quiet"),
    ] {
        let reason = refused(&text);
        assert!(reason.contains(why), "{reason} for:\n{text}");
    }
}

#[test]
fn no_error_about_the_file_repeats_the_arguments_of_the_program() {
    for args in [
        "\"--token a-secret\"",
        "[\"--token\", [\"a-secret\"]]",
        "[\"--token\", \"a-secret\", 7]",
        "{ token = \"a-secret\" }",
        "[\"--token\", \"a-secret\"",
    ] {
        let reason = refused(&format!("{CHANNEL}args = {args}\n"));
        assert!(!reason.contains("secret"), "{reason}");
    }
}

#[test]
fn the_system_says_which_minute_of_the_day_it_is_here() {
    let minute = bell::local_minute().expect("a clock");
    assert!(minute < 24 * 60, "{minute}");
}
