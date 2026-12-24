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
//! Requests that wait are answered before the next beat begins.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use vega_api::wire::answer_line;
use vega_api::{Credentials, Projects, Request, SlayerProof, Tokens};
use vega_core::Timestamp;

use crate::{Daemon, Listener, Turn};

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
    },
    /// A piece of the chore was done: a line that says what.
    Tidied { line: String, took: Duration },
    /// A Project had its beat.
    Turned { turn: Box<Turn>, took: Duration },
    /// The backups were looked after: what was done, or what went wrong.
    Kept { line: String, took: Duration },
}

/// Reads the sockets: every client of every listener gets a thread that
/// carries its lines to the core through `calls`. The threads end with the
/// process; nothing waits for them.
pub fn listen(listeners: Vec<Listener>, calls: &mpsc::Sender<Call>) {
    let clients = Arc::new(AtomicUsize::new(0));
    for listener in listeners {
        let calls = calls.clone();
        let clients = Arc::clone(&clients);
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

/// Answers one call and says what it was.
fn answer<P: Projects, T: Tokens, V: SlayerProof>(
    daemon: &mut Daemon<P, T, V>,
    call: Call,
    now: Timestamp,
) -> Event {
    let began = Instant::now();
    let mut verb = None;
    let line = answer_line(
        &call.line,
        |request: &Request, credentials: &Credentials| {
            verb = Some(request.verb.name());
            daemon.answer(request, credentials, now)
        },
    );
    // A client that went away gets no answer; what it asked for is done.
    let _ = call.reply.send(line);
    Event::Answered {
        verb,
        waited: began.saturating_duration_since(call.arrived),
        took: began.elapsed(),
    }
}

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
    while !stop.load(Ordering::SeqCst) {
        // Every request that waits goes before the next beat.
        for _ in 0..REQUESTS_PER_TURN {
            let Ok(call) = calls.try_recv() else {
                break;
            };
            log(&answer(daemon, call, clock()));
            if stop.load(Ordering::SeqCst) {
                return;
            }
        }
        let began = Instant::now();
        let now = clock();
        // A backup is a job like a beat: what waits goes before the next.
        if let Some(line) = daemon.keep(now) {
            let took = began.elapsed();
            log(&Event::Kept { line, took });
            continue;
        }
        if let Some(line) = daemon.tidy(now) {
            let took = began.elapsed();
            log(&Event::Tidied { line, took });
            continue;
        }
        if let Some(turn) = daemon.turn(now) {
            let took = began.elapsed();
            let turn = Box::new(turn);
            log(&Event::Turned { turn, took });
            continue;
        }
        match calls.recv_timeout(daemon.rest(now).min(LOOK_UP)) {
            Ok(call) => log(&answer(daemon, call, clock())),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}
