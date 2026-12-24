//! The process around the turns: one core that does one job at a time,
//! and threads that only carry lines.

mod scratch;

use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use scratch::Scratch;
use vega_api::wire::{answer_of, request_line};
use vega_api::{
    Added, Api, Envelope, Parts, ProjectError, Projects, Reply, Request, Response, Settings,
    Transport, Verb,
};
use vega_core::rule::SeatScope;
use vega_core::{ArenaName, Ledger, LedgerError, LedgerState, ProjectKey, Timestamp, Worktrees};
use vega_daemon::process::{LOCK, Lock, LockError};
use vega_daemon::serve::{self, Call, Event, REQUESTS_PER_TURN};
use vega_daemon::{Daemon, Endpoint, Listener, MAX_LINE, SocketTransport};
use vega_engine::{Config, RoleConfig};
use vega_testkit::{FakeProjects, FakeProof, FakeTokens};

/// What every job is seen through: how many are under way at once, and
/// how many there were.
#[derive(Debug, Default)]
struct Probe {
    under_way: AtomicUsize,
    peak: AtomicUsize,
    calls: AtomicUsize,
}

impl Probe {
    fn enter(&self) {
        let now = self.under_way.fetch_add(1, Ordering::SeqCst) + 1;
        self.peak.fetch_max(now, Ordering::SeqCst);
        self.calls.fetch_add(1, Ordering::SeqCst);
    }

    fn leave(&self) {
        self.under_way.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A ledger that takes its time, as a work store's tool does, and tells
/// the probe of every call.
struct SlowLedger<L> {
    inner: L,
    by: Duration,
    probe: Arc<Probe>,
}

impl<L: Ledger> Ledger for SlowLedger<L> {
    fn load(&self) -> Result<LedgerState, LedgerError> {
        self.probe.enter();
        thread::sleep(self.by);
        let loaded = self.inner.load();
        self.probe.leave();
        loaded
    }

    fn save(&mut self, state: &LedgerState) -> Result<(), LedgerError> {
        self.probe.enter();
        let saved = self.inner.save(state);
        self.probe.leave();
        saved
    }
}

/// Projects of which some are slow.
struct Slowed {
    inner: FakeProjects,
    slow: Vec<ProjectKey>,
    by: Duration,
    probe: Arc<Probe>,
}

impl Projects for Slowed {
    type Store = <FakeProjects as Projects>::Store;
    type Mux = <FakeProjects as Projects>::Mux;
    type Ledger = SlowLedger<<FakeProjects as Projects>::Ledger>;
    type Gate = <FakeProjects as Projects>::Gate;
    type Forge = <FakeProjects as Projects>::Forge;

    fn add(&mut self, project: &ProjectKey) -> Result<Added, ProjectError> {
        self.inner.add(project)
    }

    fn list(&self) -> Result<Vec<ProjectKey>, ProjectError> {
        self.inner.list()
    }

    fn open(
        &self,
        project: &ProjectKey,
    ) -> Result<Parts<Self::Store, Self::Mux, Self::Ledger, Self::Gate, Self::Forge>, ProjectError>
    {
        let parts = self.inner.open(project)?;
        let by = if self.slow.contains(project) {
            self.by
        } else {
            Duration::ZERO
        };
        Ok(Parts {
            store: parts.store,
            mux: parts.mux,
            ledger: SlowLedger {
                inner: parts.ledger,
                by,
                probe: Arc::clone(&self.probe),
            },
            gate: parts.gate,
            forge: parts.forge,
            rules: parts.rules,
            config: parts.config,
            steering: parts.steering,
        })
    }

    fn worktrees(&self, project: &ProjectKey, arena: &ArenaName) -> Option<Box<dyn Worktrees>> {
        self.inner.worktrees(project, arena)
    }
}

fn key(name: &str) -> ProjectKey {
    name.parse().unwrap()
}

fn config() -> Config {
    let role = |scope| RoleConfig {
        arena: "ganymede".parse().unwrap(),
        scope,
        claims: false,
    };
    Config {
        project: key("vega"),
        roles: [("uac".parse().unwrap(), role(SeatScope::Project))].into(),
        cap: 2,
        receipt_deadline: Duration::from_secs(120),
        lease: Duration::from_secs(600),
        max_starts: 3,
        max_hops: 4,
        hold_deadline: Duration::from_secs(600),
    }
}

type TestDaemon = Daemon<Slowed, FakeTokens, FakeProof>;

/// A daemon over the Projects `all`, of which `slow` take `by` for every
/// read of their ledger. Built where it is used: it does not move between
/// threads, and that is the point.
fn daemon(all: &[&str], slow: &[&str], by: Duration, probe: &Arc<Probe>) -> TestDaemon {
    let mut inner = FakeProjects::new(config());
    for name in all {
        inner.add(&key(name)).unwrap();
    }
    let projects = Slowed {
        inner,
        slow: slow.iter().map(|name| key(name)).collect(),
        by,
        probe: Arc::clone(probe),
    };
    let proof = FakeProof::new("the Slayer's key");
    let api = Api::new(projects, FakeTokens::new(), proof, Settings::default());
    // Every Project is due again at once: the core never rests.
    Daemon::new(api, Duration::ZERO)
}

fn clock() -> Timestamp {
    Timestamp::from_unix_millis(1_000_000)
}

fn health() -> String {
    request_line(&Envelope {
        request: Request::new(Verb::Health {}),
        token: None,
    })
}

/// A request that reads the ledger of a Project: nobody may, so it is
/// refused, and still it is a job the core did.
fn call(line: String) -> (Call, mpsc::Receiver<String>) {
    let (reply, answer) = mpsc::channel();
    let call = Call {
        line,
        arrived: Instant::now(),
        reply,
    };
    (call, answer)
}

// The order of the jobs.

#[test]
fn requests_that_wait_are_answered_before_the_next_beat() {
    let probe = Arc::default();
    let mut daemon = daemon(&["vega", "orrery"], &[], Duration::ZERO, &probe);
    let (calls, queue) = mpsc::channel();
    let mut answers = Vec::new();
    for _ in 0..3 {
        let (call, answer) = call(health());
        calls.send(call).unwrap();
        answers.push(answer);
    }
    let stop = AtomicBool::new(false);
    let mut events = Vec::new();
    serve::run(&mut daemon, &queue, clock, &stop, |event| {
        events.push(event.clone());
        if events.len() == 5 {
            stop.store(true, Ordering::SeqCst);
        }
    });
    let kinds: Vec<&str> = events
        .iter()
        .map(|event| match event {
            Event::Answered { verb, .. } => verb.unwrap_or("?"),
            Event::Turned { .. } => "beat",
            Event::Kept { .. } => "backup",
            Event::Tidied { .. } => "chore",
        })
        .collect();
    assert_eq!(kinds, ["health", "health", "health", "beat", "beat"]);
    for answer in answers {
        let answer = answer_of(&answer.recv().unwrap()).unwrap();
        assert!(matches!(
            answer.response,
            Response::Done(Reply::Health { .. })
        ));
    }
}

#[test]
fn clients_that_never_stop_asking_do_not_keep_the_clock_from_ticking() {
    let probe = Arc::default();
    let mut daemon = daemon(&["vega"], &[], Duration::ZERO, &probe);
    let (calls, queue) = mpsc::channel();
    let more = REQUESTS_PER_TURN + 10;
    let mut answers = Vec::new();
    for _ in 0..more {
        let (call, answer) = call(health());
        calls.send(call).unwrap();
        answers.push(answer);
    }
    let stop = AtomicBool::new(false);
    let mut events = Vec::new();
    serve::run(&mut daemon, &queue, clock, &stop, |event| {
        events.push(matches!(event, Event::Turned { .. }));
        if events.len() == more + 1 {
            stop.store(true, Ordering::SeqCst);
        }
    });
    let first_beat = events.iter().position(|beat| *beat).unwrap();
    assert_eq!(
        first_beat, REQUESTS_PER_TURN,
        "the beat came after a full round"
    );
}

#[test]
fn a_line_that_is_no_request_is_answered_and_named_as_none() {
    let probe = Arc::default();
    let mut daemon = daemon(&[], &[], Duration::ZERO, &probe);
    let (calls, queue) = mpsc::channel();
    let (call, answer) = call("this is no request".to_owned());
    calls.send(call).unwrap();
    let stop = AtomicBool::new(false);
    let mut seen = None;
    serve::run(&mut daemon, &queue, clock, &stop, |event| {
        seen = Some(event.clone());
        stop.store(true, Ordering::SeqCst);
    });
    assert!(matches!(seen, Some(Event::Answered { verb: None, .. })));
    let answer = answer_of(&answer.recv().unwrap()).unwrap();
    assert!(answer.response.into_result().is_err());
}

// How long a request waits.

#[test]
fn a_request_waits_for_one_slow_beat_at_most_however_many_projects_are_slow() {
    let probe = Arc::default();
    let by = Duration::from_millis(60);
    // Two slow Projects are always due. A request for nobody's Project
    // comes while the core beats one of them.
    let mut daemon = daemon(&["orrery", "vega", "zeta"], &["orrery", "zeta"], by, &probe);
    let (calls, queue) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let asker = {
        let stop = Arc::clone(&stop);
        thread::spawn(move || {
            let mut answered = 0;
            for _ in 0..12 {
                thread::sleep(Duration::from_millis(45));
                let (call, answer) = call(health());
                calls.send(call).unwrap();
                answered += usize::from(answer.recv().is_ok());
            }
            stop.store(true, Ordering::SeqCst);
            answered
        })
    };
    // When each request came and was answered, and when each beat began.
    let (mut requests, mut beats) = (Vec::new(), Vec::new());
    serve::run(&mut daemon, &queue, clock, &stop, |event| {
        let now = Instant::now();
        match event {
            Event::Answered { waited, took, .. } => requests.push((now - *took - *waited, now)),
            Event::Turned { took, .. } => beats.push((now - *took, *took)),
            Event::Kept { .. } => panic!("this daemon keeps no backups"),
            Event::Tidied { .. } => panic!("this daemon has no chore"),
        }
    });
    assert_eq!(asker.join().unwrap(), 12);
    let slowest = beats.iter().map(|(_, took)| *took).max().unwrap();
    assert!(slowest >= by, "a slow beat takes its time: {slowest:?}");
    let longest = requests
        .iter()
        .map(|(came, answered)| *answered - *came)
        .max();
    assert!(
        longest.unwrap() >= by / 4,
        "no request ever waited: the test shows nothing ({longest:?})"
    );
    // One job in hand, never two: no beat begins while a request waits.
    // (The request counts as come a moment after it was made: its sender
    // notes the time before it sends.)
    let moment = Duration::from_millis(20);
    for (came, answered) in &requests {
        let begun_meanwhile = beats
            .iter()
            .filter(|(began, _)| *began > *came + moment && *began < *answered)
            .count();
        assert_eq!(begun_meanwhile, 0, "a beat began while a request waited");
    }
}

// One job at a time.

#[test]
fn no_two_jobs_are_ever_under_way_at_once() {
    let scratch = Scratch::new("serve-one");
    let path = scratch.path().join("d.sock");
    let listener = Listener::bind(&Endpoint::Unix(path.clone())).unwrap();
    let (calls, queue) = mpsc::channel();
    serve::listen(vec![listener], &calls);
    drop(calls);

    let probe: Arc<Probe> = Arc::default();
    let stop = Arc::new(AtomicBool::new(false));
    let core = {
        let (probe, stop) = (Arc::clone(&probe), Arc::clone(&stop));
        thread::spawn(move || {
            let by = Duration::from_millis(3);
            let mut daemon = daemon(&["orrery", "vega"], &["orrery", "vega"], by, &probe);
            let mut answered = 0;
            serve::run(&mut daemon, &queue, clock, &stop, |event| {
                answered += usize::from(matches!(event, Event::Answered { .. }));
            });
            answered
        })
    };
    // Eight clients at once, each asking for the changes of a Project:
    // refused, since they are nobody, and still a job with a look at the
    // tokens. The beats read the slow ledgers meanwhile.
    let clients: Vec<_> = (0..8)
        .map(|_| {
            let path = path.clone();
            thread::spawn(move || {
                let mut transport = SocketTransport::new(Endpoint::Unix(path));
                for _ in 0..20 {
                    let envelope = Envelope {
                        request: Request::new(Verb::Health {}),
                        token: None,
                    };
                    let response = transport.call(&envelope).unwrap();
                    assert!(matches!(response, Response::Done(Reply::Health { .. })));
                }
            })
        })
        .collect();
    for client in clients {
        client.join().unwrap();
    }
    stop.store(true, Ordering::SeqCst);
    assert_eq!(core.join().unwrap(), 160);
    assert!(
        probe.calls.load(Ordering::SeqCst) > 10,
        "the ledgers were read"
    );
    assert_eq!(probe.peak.load(Ordering::SeqCst), 1);
}

// The sockets.

#[test]
fn a_client_that_says_nothing_holds_up_nobody() {
    let scratch = Scratch::new("serve-silent");
    let path = scratch.path().join("d.sock");
    let listener = Listener::bind(&Endpoint::Unix(path.clone())).unwrap();
    let (calls, queue) = mpsc::channel();
    serve::listen(vec![listener], &calls);
    let stop = Arc::new(AtomicBool::new(false));
    let core = {
        let stop = Arc::clone(&stop);
        thread::spawn(move || {
            let mut daemon = daemon(&[], &[], Duration::ZERO, &Arc::default());
            serve::run(&mut daemon, &queue, clock, &stop, |_| {});
        })
    };
    // Three clients connect and say nothing.
    let silent: Vec<UnixStream> = (0..3)
        .map(|_| UnixStream::connect(&path).unwrap())
        .collect();
    let began = Instant::now();
    let endpoint = Endpoint::Unix(path);
    let mut transport = SocketTransport::new(endpoint).with_timeout(Duration::from_secs(5));
    let envelope = Envelope {
        request: Request::new(Verb::Health {}),
        token: None,
    };
    let response = transport.call(&envelope).unwrap();
    assert!(matches!(response, Response::Done(Reply::Health { .. })));
    assert!(began.elapsed() < Duration::from_secs(2));
    drop(silent);
    stop.store(true, Ordering::SeqCst);
    core.join().unwrap();
}

#[test]
fn a_line_longer_than_any_request_ends_the_connection_unanswered() {
    let scratch = Scratch::new("serve-long");
    let path = scratch.path().join("d.sock");
    let listener = Listener::bind(&Endpoint::Unix(path.clone())).unwrap();
    let asked = Arc::new(Mutex::new(0));
    let server = {
        let asked = Arc::clone(&asked);
        thread::spawn(move || {
            let client = listener.accept().unwrap();
            client.serve(|_| {
                *asked.lock().unwrap() += 1;
                Some("answered".to_owned())
            })
        })
    };
    let mut stream = UnixStream::connect(&path).unwrap();
    let chunk = vec![b'x'; 64 * 1024];
    let mut sent = 0;
    // The server may hang up while the line is still being sent.
    while sent <= MAX_LINE + 1 && stream.write_all(&chunk).is_ok() {
        sent += chunk.len() as u64;
    }
    let _ = stream.write_all(b"\n");
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    assert_eq!(answer, "");
    assert!(server.join().unwrap().is_err());
    assert_eq!(*asked.lock().unwrap(), 0);
}

// The end.

#[test]
fn a_core_that_is_told_to_stop_finishes_the_job_it_has_in_hand() {
    let probe: Arc<Probe> = Arc::default();
    let by = Duration::from_millis(80);
    let mut daemon = daemon(&["vega"], &["vega"], by, &probe);
    let (_calls, queue) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let teller = {
        let stop = Arc::clone(&stop);
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(20));
            stop.store(true, Ordering::SeqCst);
        })
    };
    let mut beats = Vec::new();
    serve::run(&mut daemon, &queue, clock, &stop, |event| {
        if let Event::Turned { took, .. } = event {
            beats.push(*took);
        }
    });
    teller.join().unwrap();
    // It was told in the middle of the first beat, which it finished.
    assert_eq!(beats.len(), 1);
    assert!(beats[0] >= by);
    assert_eq!(probe.under_way.load(Ordering::SeqCst), 0);
}

#[test]
fn a_core_nobody_can_reach_any_more_ends() {
    let mut daemon = daemon(&[], &[], Duration::ZERO, &Arc::default());
    let (calls, queue) = mpsc::channel::<Call>();
    drop(calls);
    let stop = AtomicBool::new(false);
    serve::run(&mut daemon, &queue, clock, &stop, |_| {});
}

// One daemon over one home.

#[test]
fn a_second_daemon_over_the_same_home_is_refused_and_told_who_runs() {
    let scratch = Scratch::new("serve-lock");
    let state = scratch.path().join("state");
    let lock = Lock::take(&state).unwrap();
    assert_eq!(lock.path(), state.join(LOCK));
    match Lock::take(&state) {
        Err(LockError::Held { pid }) => assert_eq!(pid, Some(std::process::id())),
        other => panic!("the second lock: {other:?}"),
    }
    let mode = std::fs::metadata(lock.path()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    // A daemon that is gone, however it went, holds nothing.
    drop(lock);
    Lock::take(&state).unwrap();
}

#[test]
fn a_lock_file_left_by_a_daemon_that_was_killed_stops_nobody() {
    let scratch = Scratch::new("serve-stale");
    let state = scratch.path().join("state");
    std::fs::create_dir_all(&state).unwrap();
    // The number of a process that is long gone, and no lock on the file.
    std::fs::write(state.join(LOCK), "4194000\n").unwrap();
    let lock = Lock::take(&state).unwrap();
    let held = std::fs::read_to_string(lock.path()).unwrap();
    assert_eq!(held.trim(), std::process::id().to_string());
}
