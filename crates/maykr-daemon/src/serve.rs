//! The process around the turns: who reads the sockets, and who does
//! everything else.
//!
//! One thread, the core, owns the daemon: every work store, ledger, mux,
//! gate and forge, and the token store. It takes one job at a time, a
//! request or the beat of one Project, so at most one call of a work
//! store's tool runs at any moment, in the whole daemon and so in every
//! Project, by construction: nothing else holds a store.
//!
//! The sockets are read by threads of their own, one per client, that do
//! nothing but carry a line to the core and the answer back. So a client
//! that says nothing holds up nobody, and a request waits only for the
//! one job the core has in hand and for the requests that came before it.
//! Requests that wait are answered before the next beat begins. How long a
//! job may take is said in `maykr_api::bounds`; what takes longer as a
//! whole, a backup or an upgrade, is done in pieces, each a job.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use maykr_api::wire::{read_line, written};
use maykr_api::{CameFrom, Projects, Response, SlayerProof, Tokens, Verb};
use maykr_core::Timestamp;

use crate::bell::Rung;
use crate::{Daemon, Heeded, Listener, Turn};

/// How many clients are served at once. One more is turned away: it finds
/// the connection closed and says that the daemon cannot be reached.
pub const MAX_CLIENTS: usize = 64;

/// How many requests the core answers between two beats at most, so that
/// clients that never stop asking do not keep the clock from ticking.
pub const REQUESTS_PER_TURN: usize = 64;

/// How long the core sleeps at most before it looks whether it was told
/// to stop.
pub const LOOK_UP: Duration = Duration::from_millis(100);

/// One request line on its way to the core, and the way back.
#[derive(Debug)]
pub struct Call {
    pub line: String,
    /// Which way it came: said by the listener that took it.
    pub from: CameFrom,
    /// When the line was read from its socket.
    pub arrived: Instant,
    pub reply: mpsc::Sender<String>,
}

/// What the core did, for the daemon's log and for whoever measures it.
/// Nothing here holds a token or a text of the work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// A request was answered.
    Answered {
        /// The name of its verb; `None` for a line that was no request.
        verb: Option<&'static str>,
        /// How long it waited for the core.
        waited: Duration,
        /// How long the core took to answer it.
        took: Duration,
        /// The longest of the jobs it waited for, when it waited for one.
        behind: Option<Behind>,
    },
    /// A piece of the chore was done: a line that says what.
    Tidied { line: String, took: Duration },
    /// A Project had its beat.
    Turned { turn: Box<Turn>, took: Duration },
    /// The backups, an upgrade, an Arena, the pager or the bell were looked after:
    /// what was done, or what went wrong.
    Kept { line: String, took: Duration },
}

/// A job a request waited for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Behind {
    pub job: String,
    pub took: Duration,
}

/// The jobs of late, to say what a request waited for.
#[derive(Debug, Default)]
struct Jobs(VecDeque<(Instant, String, Duration)>);

impl Jobs {
    /// A job that began then is done now.
    fn done(&mut self, job: String, began: Instant) {
        // More than one round of the loop: what waits longer than that has
        // waited for requests.
        if self.0.len() > REQUESTS_PER_TURN * 2 {
            self.0.pop_front();
        }
        self.0.push_back((began, job, began.elapsed()));
    }

    /// The longest job that was not over when a request arrived.
    fn since(&self, arrived: Instant) -> Option<Behind> {
        let mut over = self.0.iter();
        let waited_for = over
            .by_ref()
            .filter(|(began, _, took)| *began + *took > arrived);
        let longest = waited_for.max_by_key(|(_, _, took)| *took)?;
        Some(Behind {
            job: longest.1.clone(),
            took: longest.2,
        })
    }
}

/// Whoever asked for the upgrade that is in hand: answered at its end.
struct Asked {
    reply: mpsc::Sender<String>,
    waited: Duration,
    began: Instant,
    behind: Option<Behind>,
}

/// Reads the sockets: every client of every listener gets a thread that
/// carries its lines to the core through `calls`. The threads end with the
/// process; nothing waits for them.
pub fn listen(listeners: Vec<Listener>, calls: &mpsc::Sender<Call>) {
    let clients = Arc::new(AtomicUsize::new(0));
    for listener in listeners {
        let calls = calls.clone();
        let clients = Arc::clone(&clients);
        let from = listener.came_from();
        thread::spawn(move || {
            loop {
                let Ok(client) = listener.accept() else {
                    // The listener is gone, or the system has no more
                    // connections to give: not in a tight loop.
                    thread::sleep(LOOK_UP);
                    continue;
                };
                if clients.fetch_add(1, Ordering::SeqCst) >= MAX_CLIENTS {
                    clients.fetch_sub(1, Ordering::SeqCst);
                    continue;
                }
                let calls = calls.clone();
                let clients = Arc::clone(&clients);
                thread::spawn(move || {
                    let _ = client.serve(|line| {
                        let (reply, answer) = mpsc::channel();
                        let call = Call {
                            line: line.to_owned(),
                            from,
                            arrived: Instant::now(),
                            reply,
                        };
                        // A core that is gone answers nobody: the client
                        // finds the connection closed.
                        calls.send(call).ok()?;
                        answer.recv().ok()
                    });
                    clients.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
    }
}

/// The core with what it has in hand between two jobs.
struct Core<'a, P, T, V> {
    daemon: &'a mut Daemon<P, T, V>,
    jobs: Jobs,
    upgrade: Option<Asked>,
}

impl<P: Projects, T: Tokens, V: SlayerProof> Core<'_, P, T, V> {
    /// Answers one call and says what it was. An upgrade is only begun
    /// here: its pieces are jobs of their own.
    fn answer(&mut self, call: Call, now: Timestamp) -> Option<Event> {
        let began = Instant::now();
        let waited = began.saturating_duration_since(call.arrived);
        let behind = self.jobs.since(call.arrived);
        let mut verb = None;
        let answer = match read_line(&call.line) {
            Err(refused) => Response::Refused(refused).into(),
            Ok((request, mut credentials)) => {
                credentials.from = call.from;
                verb = Some(request.verb.name());
                if matches!(request.verb, Verb::ToolUpgrade { .. })
                    && self.daemon.begin_upgrade(&request, &credentials)
                {
                    self.upgrade = Some(Asked {
                        reply: call.reply,
                        waited,
                        began,
                        behind,
                    });
                    return None;
                }
                self.daemon.answer(&request, &credentials, now)
            }
        };
        // A client that went away gets no answer; what it asked for is done.
        let _ = call.reply.send(written(&answer));
        self.jobs
            .done(format!("call {}", verb.unwrap_or("none")), began);
        Some(Event::Answered {
            verb,
            waited,
            took: began.elapsed(),
            behind,
        })
    }

    /// Does one piece of the upgrade in hand.
    fn upgrade(&mut self, now: Timestamp, log: &mut impl FnMut(&Event)) {
        let began = Instant::now();
        let (line, answer) = self.daemon.upgrade(now);
        let took = began.elapsed();
        self.jobs.done(line.clone(), began);
        log(&Event::Kept { line, took });
        let Some(answer) = answer else { return };
        if let Some(asked) = self.upgrade.take() {
            let _ = asked.reply.send(written(&answer));
            log(&Event::Answered {
                verb: Some(UPGRADE),
                waited: asked.waited,
                took: asked.began.elapsed(),
                behind: asked.behind,
            });
        }
    }
}

/// The name of the verb that is done in pieces.
const UPGRADE: &str = "tool_upgrade";

/// The core: answers the requests that wait, then gives one Project its
/// beat, and sleeps when neither is due, until `stop` is set or nobody
/// can send a request any more. The job in hand is always finished: a
/// daemon that is told to stop answers what it has begun.
///
/// `clock` is the daemon's clock, read once per job. `log` is told of
/// every job.
pub fn run<P: Projects, T: Tokens, V: SlayerProof>(
    daemon: &mut Daemon<P, T, V>,
    calls: &mpsc::Receiver<Call>,
    clock: impl Fn() -> Timestamp,
    stop: &AtomicBool,
    mut log: impl FnMut(&Event),
) {
    let mut core = Core {
        daemon,
        jobs: Jobs::default(),
        upgrade: None,
    };
    let answer = |core: &mut Core<'_, P, T, V>, call, log: &mut dyn FnMut(&Event)| {
        if let Some(event) = core.answer(call, clock()) {
            log(&event);
        }
    };
    // Whether the last job was none of a request or a Project: a beat goes
    // next, so that a backup in many pieces holds up no Project.
    let mut kept = false;
    while !stop.load(Ordering::SeqCst) {
        // Every request that waits goes before the next beat.
        for _ in 0..REQUESTS_PER_TURN {
            let Ok(call) = calls.try_recv() else {
                break;
            };
            answer(&mut core, call, &mut log);
            if stop.load(Ordering::SeqCst) {
                break;
            }
        }
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let began = Instant::now();
        let now = clock();
        // While a tool changes nothing else is begun: no beat may start a
        // session or write into a store that is being copied.
        if core.upgrade.is_some() {
            core.upgrade(now, &mut log);
            continue;
        }
        if !kept && let Some(line) = core.daemon.look(now) {
            kept = true;
            let took = began.elapsed();
            core.jobs.done("a look at an arena".to_owned(), began);
            log(&Event::Kept { line, took });
            continue;
        }
        // An incident goes before a backup.
        if !kept && let Heeded::Did(line) = core.daemon.heed(now) {
            kept = true;
            let took = began.elapsed();
            core.jobs.done("the pager".to_owned(), began);
            if let Some(line) = line {
                let line = format!("pager: {line}");
                log(&Event::Kept { line, took });
            }
            continue;
        }
        // A decision that waits goes before a backup.
        if !kept && let Rung::Did(line) = core.daemon.ring(now) {
            kept = true;
            let took = began.elapsed();
            core.jobs.done("the bell".to_owned(), began);
            if let Some(line) = line {
                let line = format!("bell: {line}");
                log(&Event::Kept { line, took });
            }
            continue;
        }
        // A backup is a job like a beat: what waits goes before the next.
        if !kept && let Some(line) = core.daemon.keep(now) {
            kept = true;
            let took = began.elapsed();
            core.jobs.done("backup".to_owned(), began);
            log(&Event::Kept { line, took });
            continue;
        }
        if !kept && let Some(line) = core.daemon.tidy(now) {
            kept = true;
            let took = began.elapsed();
            core.jobs.done("tidying".to_owned(), began);
            log(&Event::Tidied { line, took });
            continue;
        }
        if let Some(turn) = core.daemon.turn(now) {
            kept = false;
            let took = began.elapsed();
            core.jobs.done(format!("beat {}", turn.project), began);
            let turn = Box::new(turn);
            log(&Event::Turned { turn, took });
            continue;
        }
        if std::mem::take(&mut kept) {
            continue;
        }
        match calls.recv_timeout(core.daemon.rest(now).min(LOOK_UP)) {
            Ok(call) => answer(&mut core, call, &mut log),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    // An upgrade that was begun is brought to its end, as every job is.
    while core.upgrade.is_some() {
        core.upgrade(clock(), &mut log);
    }
}
