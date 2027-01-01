//! The intake of the pager over the fakes, one piece at a time: when the
//! pager is asked, what a look that failed changes, what the Slayer hears,
//! and that none of it holds up a request or a beat.

mod scratch;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use maykr_api::wire::request_line;
use maykr_api::{
    Api, CameFrom, Credentials, Envelope, Reply, Request, Response, Settings, Tokens, Verb,
};
use maykr_core::protocol::ALARM;
use maykr_core::rule::SeatScope;
use maykr_core::{
    Bead, BeadFilter, BeadState, BeadStore, Change, ChangeSeq, Incident, IncidentId,
    IncidentStatus, Mux, Pager, PagerError, ParseError, ProjectKey, ServiceId, Timestamp,
};
use maykr_daemon::alarms::{self, ALARMS, Alarms, Plan};
use maykr_daemon::serve::{self, Call};
use maykr_daemon::{CONFIG_ENV, Daemon, FilesError, Heeded, Home, STATE_ENV};
use maykr_engine::{Config, DEFAULT_MAX_HOPS, RoleConfig};
use maykr_testkit::{FakePager, FakeProjects, FakeProof, FakeTokens};
use scratch::Scratch;

const T0: u64 = 1_798_000_000_000;

/// How often the pager is asked, in seconds.
const EVERY: u64 = 300;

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
    let role = || RoleConfig {
        arena: parsed("workshop"),
        scope: SeatScope::Project,
        claims: false,
        model: Default::default(),
        tiers: None,
    };
    Config {
        project: parsed("maykr"),
        roles: BTreeMap::from([(parsed("pm"), role()), (parsed("uac"), role())]),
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

/// The services the bench has a Project for.
fn services() -> BTreeMap<ServiceId, ProjectKey> {
    BTreeMap::from([
        (parsed("PTEST01"), parsed("widget")),
        (parsed("PTEST02"), parsed("gadget")),
        (parsed("PTEST03"), parsed("no-such-project")),
    ])
}

/// A daemon that asks a pager for two Projects, `gadget` and `widget`. The
/// Inbox is the one of a third, `factory`: the first of them all.
struct Bench {
    projects: FakeProjects,
    daemon: TestDaemon,
    slayer: Credentials,
}

impl Bench {
    fn asking(pager: Box<dyn Pager>, projects: &[&str]) -> Self {
        let mut tokens = FakeTokens::new();
        let slayer = Credentials::token(tokens.mint_slayer("test", t(0)).unwrap());
        let fakes = FakeProjects::new(config());
        let proof = FakeProof::new("the Slayer's key");
        let api = Api::new(fakes.clone(), tokens, proof, Settings::default());
        let daemon =
            Daemon::new(api, Duration::from_secs(2)).with_alarms(Alarms::new(pager, services()));
        let mut bench = Self {
            projects: fakes,
            daemon,
            slayer,
        };
        for project in projects {
            bench.add(project);
        }
        bench
    }

    fn new(pager: &FakePager) -> Self {
        Self::asking(Box::new(pager.clone()), &["factory", "gadget", "widget"])
    }

    fn add(&mut self, project: &str) {
        let project = parsed(project);
        self.call(Request::new(Verb::ProjectAdd { project }));
    }

    fn call(&mut self, request: Request) -> Reply {
        let answer = self.daemon.answer(&request, &self.slayer, t(0));
        match answer.response {
            Response::Done(reply) => reply,
            Response::Refused(error) => panic!("refused: {error:?}"),
        }
    }

    /// Everything the intake has to do now, one piece after the other: the
    /// lines for the log.
    fn settle(&mut self, now: Timestamp) -> Vec<String> {
        let mut lines = Vec::new();
        let begun = Instant::now();
        loop {
            assert!(begun.elapsed() < Duration::from_secs(20), "{lines:?}");
            match self.daemon.heed(now) {
                Heeded::Nothing => return lines,
                Heeded::Waits => thread::sleep(Duration::from_millis(1)),
                Heeded::Did(line) => lines.extend(line),
            }
        }
    }

    fn changes(&self, project: &str) -> Vec<Change> {
        let store = self.projects.store(&parsed(project));
        store.changes_since(ChangeSeq(0)).unwrap()
    }

    /// The beads of incidents in a Project.
    fn alarms(&self, project: &str) -> Vec<Bead> {
        let filter = BeadFilter {
            label: Some(ALARM.to_owned()),
            ..BeadFilter::default()
        };
        self.projects.store(&parsed(project)).list(&filter).unwrap()
    }

    /// The incidents with an open bead in a Project.
    fn open(&self, project: &str) -> Vec<String> {
        let alarms = self.alarms(project).into_iter();
        let open = alarms.filter(|bead| bead.state != BeadState::Closed);
        open.map(|bead| bead.metadata["alarm.id"].clone()).collect()
    }

    /// What lies in the Slayer's Inbox. They read it and dismiss it.
    fn told(&mut self) -> Vec<String> {
        let Reply::Inbox { items } = self.call(Request::new(Verb::Inbox {})) else {
            panic!("no inbox");
        };
        let mut texts = Vec::new();
        for item in items {
            let dismiss = Request::new(Verb::Dismiss { bead: item.bead });
            self.call(dismiss.in_project(item.project));
            texts.push(item.text);
        }
        texts
    }
}

fn rings(id: &str) -> Incident {
    FakePager::sample(id, IncidentStatus::Triggered)
}

fn over(id: &str) -> Incident {
    FakePager::sample(id, IncidentStatus::Resolved)
}

fn of_service(incident: Incident, service: &str) -> Incident {
    let service = parsed(service);
    Incident {
        service,
        ..incident
    }
}

fn silent() -> PagerError {
    let reason = "the test cut it off".to_owned();
    PagerError::Unreachable { reason }
}

fn key_refused() -> PagerError {
    let reason = "the test has another key".to_owned();
    PagerError::KeyRefused { reason }
}

fn cut_short() -> PagerError {
    let reason = "the test broke it off".to_owned();
    PagerError::Incomplete { reason }
}

// The looks, and what they find.

#[test]
fn the_pager_is_asked_at_the_start_and_every_five_minutes_after_that() {
    let pager = FakePager::new();
    let mut b = Bench::new(&pager);
    b.settle(t(0));
    assert_eq!(pager.looks(), 1);
    b.settle(t(EVERY - 1));
    assert_eq!(pager.looks(), 1);
    b.settle(t(EVERY));
    assert_eq!(pager.looks(), 2);
    // A clock that was set back makes nothing wait for it.
    b.settle(t(10));
    assert_eq!(pager.looks(), 3);
}

#[test]
fn an_incident_is_filed_in_the_project_of_its_service_and_the_next_beat_wakes_its_uac() {
    let pager = FakePager::new();
    let mut b = Bench::new(&pager);
    while b.daemon.turn(t(0)).is_some() {}
    pager.put(rings("QTEST01"));
    pager.put(of_service(rings("QTEST02"), "PTEST02"));

    b.settle(t(1));

    assert_eq!(b.open("widget"), ["QTEST01"]);
    assert_eq!(b.open("gadget"), ["QTEST02"]);
    // No request wrote there and the rhythm is not over: the beats are due
    // because of the incidents, and only where there is one.
    let beats: Vec<_> = std::iter::from_fn(|| b.daemon.turn(t(1))).collect();
    let beaten: Vec<&str> = beats.iter().map(|beat| beat.project.as_str()).collect();
    assert_eq!(beaten, ["gadget", "widget"]);
    let sessions = b.projects.mux().list(&parsed("workshop")).unwrap();
    let woken = sessions
        .iter()
        .map(|session| (session.spec.seat.to_string(), session.id.rule().to_string()));
    let uac = |project: &str| (format!("uac@{project}"), "alarm".to_owned());
    assert_eq!(
        woken.collect::<BTreeSet<_>>(),
        BTreeSet::from([uac("gadget"), uac("widget")])
    );
}

#[test]
fn a_look_that_failed_changes_no_bead() {
    let pager = FakePager::new();
    let mut b = Bench::new(&pager);
    pager.put(rings("QTEST01"));
    b.settle(t(0));
    let before = b.changes("widget");
    assert_eq!(b.open("widget"), ["QTEST01"]);

    for (n, trouble) in (1..).zip([silent(), cut_short(), key_refused()]) {
        pager.fail_with(Some(trouble));
        b.settle(t(n * EVERY));
        assert_eq!(b.changes("widget"), before);
    }
    assert_eq!(pager.asked(), [], "no list, no question about one incident");
}

#[test]
fn an_incident_missing_from_the_list_is_open_until_the_pager_says_it_is_over() {
    let pager = FakePager::new();
    let mut b = Bench::new(&pager);
    for id in ["QTEST01", "QTEST02", "QTEST03", "QTEST04"] {
        pager.put(rings(id));
    }
    b.settle(t(0));
    assert_eq!(pager.asked(), [], "all of them are on the list");

    // One the pager knows nothing of any more, one it gives no answer
    // about, and one that is over. The fourth goes on.
    let gone: IncidentId = parsed("QTEST01");
    pager.forget(&gone);
    pager.put(over("QTEST02"));
    pager.fail_for(&parsed("QTEST02"));
    pager.put(over("QTEST03"));
    let lines = b.settle(t(EVERY));
    let asked: Vec<String> = pager.asked().iter().map(ToString::to_string).collect();
    assert_eq!(asked, ["QTEST01", "QTEST02", "QTEST03"]);
    assert_eq!(b.open("widget"), ["QTEST01", "QTEST02", "QTEST04"]);
    assert!(
        lines.iter().any(|line| line.contains("2 incidents")),
        "{lines:?}"
    );

    pager.put(over("QTEST01"));
    b.settle(t(2 * EVERY));
    assert_eq!(b.open("widget"), ["QTEST02", "QTEST04"]);
}

#[test]
fn a_project_that_cannot_be_opened_holds_up_no_incident_of_another() {
    let pager = FakePager::new();
    let mut b = Bench::new(&pager);
    b.projects.make_unavailable(&parsed("gadget"));
    pager.put(of_service(rings("QTEST01"), "PTEST02"));
    pager.put(rings("QTEST02"));
    let lines = b.settle(t(0));
    assert_eq!(b.open("widget"), ["QTEST02"]);
    let lost = lines.iter().find(|line| line.contains("QTEST01"));
    let lost = lost.unwrap_or_else(|| panic!("no word of it: {lines:?}"));
    assert!(lost.contains("gadget"), "{lost}");
    // It is tried again with every look, and nobody has to hear of it.
    assert!(!lines.iter().any(|l| l.contains("told")), "{lines:?}");
}

// What the Slayer hears.

#[test]
fn a_pager_that_does_not_answer_is_told_after_the_third_look_and_once() {
    let pager = FakePager::new();
    let mut b = Bench::new(&pager);
    let mut looks = (0..).map(|n| t(n * EVERY));
    let mut look = |b: &mut Bench| b.settle(looks.next().unwrap());

    pager.fail_with(Some(silent()));
    look(&mut b);
    pager.fail_with(Some(cut_short()));
    look(&mut b);
    assert_eq!(b.told(), [""; 0]);
    look(&mut b);
    let told = b.told();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("pager"), "{told:?}");
    // They read it and dismissed it. It is not over, and nothing is new.
    for _ in 0..4 {
        look(&mut b);
    }
    assert_eq!(b.told(), [""; 0]);

    // It answered in between: three in a row are counted anew.
    pager.fail_with(None);
    look(&mut b);
    pager.fail_with(Some(silent()));
    look(&mut b);
    look(&mut b);
    assert_eq!(b.told(), [""; 0]);
    look(&mut b);
    assert_eq!(b.told(), told);
}

#[test]
fn a_key_the_pager_refuses_is_told_at_once_and_once() {
    let pager = FakePager::new();
    let mut b = Bench::new(&pager);
    pager.fail_with(Some(key_refused()));
    let lines = b.settle(t(0));
    // The log says why, the Slayer what to do.
    let why = lines.iter().any(|line| line.contains("another key"));
    assert!(why, "{lines:?}");
    let told = b.told();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("key"), "{told:?}");
    for n in 1..5 {
        b.settle(t(n * EVERY));
    }
    assert_eq!(b.told(), [""; 0]);
    // Another key was put there, and is refused one day.
    pager.fail_with(None);
    b.settle(t(5 * EVERY));
    pager.fail_with(Some(key_refused()));
    b.settle(t(6 * EVERY));
    assert_eq!(b.told(), told);
}

#[test]
fn a_refused_key_ends_the_row_of_looks_without_an_answer() {
    let pager = FakePager::new();
    let mut b = Bench::new(&pager);
    let mut looks = (0..).map(|n| t(n * EVERY));
    let mut look = |b: &mut Bench| b.settle(looks.next().unwrap());

    pager.fail_with(Some(silent()));
    look(&mut b);
    look(&mut b);
    pager.fail_with(Some(key_refused()));
    look(&mut b);
    let told = b.told();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("key"), "{told:?}");

    // The pager said something then: three in a row are counted anew.
    pager.fail_with(Some(silent()));
    look(&mut b);
    look(&mut b);
    assert_eq!(b.told(), [""; 0]);
    look(&mut b);
    assert_eq!(b.told().len(), 1);
}

#[test]
fn an_incident_of_a_service_without_a_project_is_told_once() {
    let pager = FakePager::new();
    let mut b = Bench::new(&pager);
    // Two of a service nobody named a Project for, and one of a service
    // whose Project is not there.
    pager.put(of_service(rings("QTEST01"), "PTEST09"));
    pager.put(of_service(rings("QTEST02"), "PTEST09"));
    pager.put(of_service(rings("QTEST03"), "PTEST03"));
    b.settle(t(0));
    let told = b.told();
    assert_eq!(told.len(), 2, "{told:?}");
    for service in ["PTEST09", "PTEST03"] {
        let about = told.iter().filter(|text| text.contains(service));
        assert_eq!(about.count(), 1, "{told:?}");
    }
    // What helps depends on which of the two it is.
    let helps = |text: &String| text.contains(ALARMS) && text.contains("maykr project add");
    assert!(told.iter().all(helps), "{told:?}");
    // Which incident it was is not said: the same text twice is no news.
    assert!(!told.iter().any(|text| text.contains("QTEST")), "{told:?}");
    for project in ["factory", "gadget", "widget"] {
        assert_eq!(b.alarms(project), []);
    }

    pager.put(of_service(rings("QTEST04"), "PTEST09"));
    b.settle(t(EVERY));
    assert_eq!(b.told(), [""; 0]);
}

#[test]
fn what_no_project_takes_is_told_later() {
    let pager = FakePager::new();
    let mut b = Bench::asking(Box::new(pager.clone()), &[]);
    pager.fail_with(Some(key_refused()));
    let lines = b.settle(t(0));
    let tried = |lines: &[String]| {
        lines
            .iter()
            .filter(|l| l.contains("cannot be told"))
            .count()
    };
    assert_eq!(tried(&lines), 1, "{lines:?}");
    // Not in a tight loop.
    assert_eq!(b.settle(t(59)), [""; 0]);
    b.add("factory");
    b.settle(t(60));
    assert_eq!(b.told().len(), 1);
}

// What it costs the rest.

#[test]
fn a_storm_of_incidents_is_filed_one_per_turn() {
    let pager = FakePager::new();
    let mut b = Bench::new(&pager);
    for n in 0..30 {
        pager.put(rings(&format!("QSTORM{n:02}")));
    }
    let mut filed = 0;
    while filed < 30 {
        match b.daemon.heed(t(0)) {
            Heeded::Nothing => panic!("only {filed} are filed"),
            Heeded::Waits => thread::sleep(Duration::from_millis(1)),
            Heeded::Did(_) => {}
        }
        let now = b.alarms("widget").len();
        assert!(now <= filed + 1, "{filed} and then {now}");
        filed = now;
    }
}

type Listed = Result<Vec<Incident>, PagerError>;

/// A pager that says when it is asked, and answers what it is given.
#[derive(Debug)]
struct Hanging {
    asked: mpsc::Sender<()>,
    answers: Mutex<mpsc::Receiver<Listed>>,
}

impl Hanging {
    fn new() -> (Self, mpsc::Receiver<()>, mpsc::Sender<Listed>) {
        let (asked, hears) = mpsc::channel();
        let (says, answers) = mpsc::channel();
        let answers = Mutex::new(answers);
        (Self { asked, answers }, hears, says)
    }
}

impl Pager for Hanging {
    fn open(&self) -> Listed {
        let _ = self.asked.send(());
        // A test that goes wrong ends all the same.
        let answers = self.answers.lock().unwrap();
        let answer = answers.recv_timeout(Duration::from_secs(20));
        answer.unwrap_or_else(|_| Err(silent()))
    }

    fn incident(&self, _: &IncidentId) -> Result<Option<Incident>, PagerError> {
        Ok(None)
    }
}

#[test]
fn a_pager_that_hangs_holds_up_no_request() {
    let (pager, asked, _says) = Hanging::new();
    let mut b = Bench::asking(Box::new(pager), &["factory", "widget"]);
    let (calls, queue) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let client = {
        let stop = Arc::clone(&stop);
        thread::spawn(move || {
            asked.recv_timeout(Duration::from_secs(10)).unwrap();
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
            let answered = answer.recv_timeout(Duration::from_secs(5)).is_ok();
            stop.store(true, Ordering::SeqCst);
            answered
        })
    };
    serve::run(&mut b.daemon, &queue, || t(0), &stop, |_| {});
    assert!(client.join().unwrap(), "answered while the pager hangs");
}

/// Everything there is to do beside waiting: the lines for the log.
fn heed(b: &mut Bench, now: Timestamp) -> Vec<String> {
    let mut lines = Vec::new();
    while let Heeded::Did(line) = b.daemon.heed(now) {
        lines.extend(line);
    }
    lines
}

#[test]
fn a_pager_that_hangs_counts_as_one_that_does_not_answer_and_is_not_asked_again() {
    let (pager, asked, says) = Hanging::new();
    let mut b = Bench::asking(Box::new(pager), &["factory", "widget"]);
    heed(&mut b, t(0));
    asked.recv_timeout(Duration::from_secs(10)).unwrap();
    // Missed after a minute, and with every look that would be due.
    assert_eq!(heed(&mut b, t(59)), [""; 0]);
    assert_eq!(heed(&mut b, t(60)), ["the pager has not answered yet"]);
    heed(&mut b, t(EVERY));
    assert_eq!(b.told(), [""; 0]);
    heed(&mut b, t(2 * EVERY));
    let told = b.told();
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(asked.try_iter().count(), 0, "one look is out, never two");

    // It answers after all: late is better than never.
    says.send(Ok(vec![rings("QTEST01")])).unwrap();
    b.settle(t(2 * EVERY + 1));
    assert_eq!(b.open("widget"), ["QTEST01"]);
}

#[test]
fn a_look_that_fails_late_counts_once() {
    let (pager, _asked, says) = Hanging::new();
    let mut b = Bench::asking(Box::new(pager), &["factory", "widget"]);
    heed(&mut b, t(0));
    heed(&mut b, t(60));
    says.send(Err(silent())).unwrap();
    b.settle(t(61));
    says.send(Err(silent())).unwrap();
    b.settle(t(EVERY));
    assert_eq!(b.told(), [""; 0], "two looks brought nothing");
    says.send(Err(silent())).unwrap();
    b.settle(t(2 * EVERY));
    assert_eq!(b.told().len(), 1);
}

#[test]
fn a_line_for_the_log_holds_no_text_of_the_pager() {
    let pager = FakePager::new();
    let mut b = Bench::new(&pager);
    b.projects.make_unavailable(&parsed("gadget"));
    let written = |incident: Incident| Incident {
        title: "a title from outside".to_owned(),
        service_name: "a name from outside".to_owned(),
        urgency: "an urgency from outside".to_owned(),
        address: "https://pager.example/from-outside".to_owned(),
        ..incident
    };
    // Filed, not filed for want of a store, and of no Project.
    pager.put(written(rings("QTEST01")));
    pager.put(written(of_service(rings("QTEST02"), "PTEST02")));
    pager.put(written(of_service(rings("QTEST03"), "PTEST09")));
    let mut lines = b.settle(t(0));
    pager.put(written(over("QTEST01")));
    lines.extend(b.settle(t(EVERY)));
    for word in ["QTEST02", "PTEST09", "widget"] {
        assert!(lines.iter().any(|line| line.contains(word)), "{lines:?}");
    }
    for line in &lines {
        assert!(!line.contains("outside"), "{line}");
    }
    // What a refusal says may repeat such a text: a line has its code alone.
    let gadget = |line: &&String| line.starts_with("project gadget: ");
    let refused: BTreeSet<&str> = lines.iter().filter(gadget).map(String::as_str).collect();
    let only_the_code = [
        "project gadget: incident QTEST02 is not filed: unavailable",
        "project gadget: its alarms cannot be read: unavailable",
    ];
    assert_eq!(refused, BTreeSet::from(only_the_code));
}

// The file.

fn home(scratch: &Scratch, text: Option<&str>) -> Home {
    let config = scratch.path().join("config");
    fs::create_dir_all(&config).unwrap();
    if let Some(text) = text {
        fs::write(config.join(ALARMS), text).unwrap();
    }
    let state = scratch.path().join("state");
    Home::from_env(|name| match name {
        CONFIG_ENV => Some(config.display().to_string()),
        STATE_ENV => Some(state.display().to_string()),
        _ => None,
    })
    .unwrap()
}

const WHOLE: &str = r#"
api = "https://api.pager.example"
key = "/srv/maykr/keys/pager.key"

[services.PTEST01]
project = "widget"

[services.PTEST02]
project = "gadget"
"#;

#[test]
fn an_alarm_file_names_the_pager_its_key_and_the_project_of_each_service() {
    let scratch = Scratch::new("alarm-file");
    let plan = alarms::load(&home(&scratch, Some(WHOLE))).unwrap();
    let services = [("PTEST01", "widget"), ("PTEST02", "gadget")];
    let expected = Plan {
        api: "https://api.pager.example".to_owned(),
        key: "/srv/maykr/keys/pager.key".into(),
        services: services
            .map(|(service, project)| (parsed(service), parsed(project)))
            .into(),
    };
    assert_eq!(plan, Some(expected));

    let without = Scratch::new("no-alarm-file");
    assert_eq!(alarms::load(&home(&without, None)), Ok(None));
}

#[test]
fn an_alarm_file_without_an_address_is_refused() {
    for (gone, there, named) in [
        // An account lives at one of several addresses: none is a guess.
        ("api = \"https://api.pager.example\"\n", "", "api"),
        ("key = \"/srv/maykr/keys/pager.key\"\n", "", "key"),
        ("\"/srv/maykr/keys/pager.key\"", "\"pager.key\"", "key"),
        ("project = \"widget\"", "", "project"),
        ("project = \"widget\"", "project = \"no key\"", "project"),
        ("PTEST01", "\"P/../1\"", "service"),
        ("key =", "every = 60\nkey =", "every"),
    ] {
        let scratch = Scratch::new("bad-alarm-file");
        assert!(WHOLE.contains(gone), "{gone}");
        let text = WHOLE.replacen(gone, there, 1);
        match alarms::load(&home(&scratch, Some(&text))) {
            Err(FilesError::Invalid { path, reason }) => {
                assert!(path.ends_with(ALARMS), "{path:?}");
                assert!(reason.contains(named), "{named}: {reason}");
            }
            other => panic!("{text}\nis taken: {other:?}"),
        }
    }
}
