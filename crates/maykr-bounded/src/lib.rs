//! One program with a time limit.
//!
//! The daemon's core waits for every program it runs, so each has a limit,
//! and one that reaches it is ended with everything it started: given up
//! on means gone. Whatever runs on would work on in a directory the next
//! try works in.
//!
//! # The limit of a job
//!
//! Besides its own limit, a program can be held to the limit of the job it
//! is run for (`Limit::InJob`). The core does one job at a time, on one
//! thread; it says when a job begins and how long its programs may take
//! together (`Job::begin`), and every program after that gets what is left.
//! The limit belongs to the thread, so a thread that does other work, such
//! as the shipping of backups, knows nothing of it.

use std::cell::Cell;
use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

/// What a program that ran to its end left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ran {
    /// The exit code; `None` when a signal ended it.
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// Why a program left nothing.
#[derive(Debug)]
pub enum Failure {
    /// It was never started.
    NotRun(std::io::Error),
    /// It took longer than this and is gone, with all it started. How far
    /// it got is not known.
    GaveUp(Duration),
    /// The system does not say how it ended. It is gone too.
    Lost(std::io::Error),
}

/// How long a program may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    /// So long, whatever job it is run for.
    Own(Duration),
    /// So long, and no longer than what is left of the job.
    InJob(Duration),
}

thread_local! {
    /// When the job of this thread began, and when it ends.
    static JOB: Cell<Option<(Instant, Instant)>> = const { Cell::new(None) };
}

/// The time the programs of a job may take together. It ends when this is
/// dropped.
#[derive(Debug)]
pub struct Job {
    before: Option<(Instant, Instant)>,
}

impl Job {
    /// A job begins on this thread. One inside another ends no later than
    /// the outer one.
    #[must_use]
    pub fn begin(limit: Duration) -> Self {
        let before = JOB.get();
        let now = Instant::now();
        let ends = now + limit;
        JOB.set(Some(
            before.map_or((now, ends), |(began, outer)| (began, outer.min(ends))),
        ));
        Self { before }
    }

    /// What is left of the job of this thread; `None` when there is none.
    pub fn left() -> Option<Duration> {
        let (_, ends) = JOB.get()?;
        Some(ends.saturating_duration_since(Instant::now()))
    }

    /// How long the job of this thread has taken until now; nothing when
    /// there is none.
    pub fn elapsed() -> Duration {
        JOB.get()
            .map_or(Duration::ZERO, |(began, _)| began.elapsed())
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        JOB.set(self.before);
    }
}

impl Limit {
    fn now(self) -> Duration {
        match self {
            Self::Own(limit) => limit,
            Self::InJob(limit) => Job::left().map_or(limit, |left| left.min(limit)),
        }
    }
}

fn read_all(mut from: impl Read + Send + 'static) -> mpsc::Receiver<String> {
    let (read, done) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = from.read_to_end(&mut bytes);
        let _ = read.send(String::from_utf8_lossy(&bytes).into_owned());
    });
    done
}

/// Runs a program to its end, with `input` at its standard input, or ends
/// it when it takes longer than the limit. An exit code that says "no" is
/// an answer, not a failure.
///
/// A program counts as running until its output is at its end too: one that
/// ended and left something behind that holds the output open is given up
/// on like any other.
pub fn run(command: &mut Command, input: Option<Vec<u8>>, limit: Limit) -> Result<Ran, Failure> {
    let limit = limit.now();
    if limit.is_zero() {
        return Err(Failure::GaveUp(limit));
    }
    let stdin = match input {
        Some(_) => Stdio::piped(),
        None => Stdio::null(),
    };
    command
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // A group of its own, so that what it starts can be ended with it.
        .process_group(0);
    let mut child = command.spawn().map_err(Failure::NotRun)?;
    // From a thread of its own: the text may be larger than a pipe takes at
    // once, and the program need not read it.
    if let (Some(mut pipe), Some(input)) = (child.stdin.take(), input) {
        thread::spawn(move || {
            let _ = pipe.write_all(&input);
        });
    }
    let stdout = child.stdout.take().map(read_all);
    let stderr = child.stderr.take().map(read_all);

    let begun = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if begun.elapsed() < limit => thread::sleep(Duration::from_millis(2)),
            Ok(None) => {
                end(&mut child);
                return Err(Failure::GaveUp(limit));
            }
            Err(error) => {
                end(&mut child);
                return Err(Failure::Lost(error));
            }
        }
    };
    let read = |output: Option<mpsc::Receiver<String>>| {
        let Some(output) = output else {
            return Some(String::new());
        };
        // One that ended at the last moment still has its output taken.
        let left = limit.saturating_sub(begun.elapsed());
        let left = left.max(Duration::from_millis(200));
        output.recv_timeout(left).ok()
    };
    let (Some(stdout), Some(stderr)) = (read(stdout), read(stderr)) else {
        end_group(child.id());
        return Err(Failure::GaveUp(limit));
    };
    Ok(Ran {
        code: status.code(),
        stdout,
        stderr,
    })
}

/// Ends a program that leads a group, and its group.
fn end(child: &mut Child) {
    // First while the program is not waited for: its number is its own
    // until then.
    signal(child.id(), "KILL");
    let _ = child.kill();
    let _ = child.wait();
    end_group(child.id());
}

/// Sends a signal to a process group. Says whether a process was there to
/// take it.
pub fn signal(group: u32, signal: &str) -> bool {
    // 0 and 1 are no group of ours: the caller's own, and everybody's.
    if group <= 1 {
        return false;
    }
    let asked = Command::new("/bin/sh")
        .args(["-c", "kill -s \"$2\" -- \"-$1\" 2>/dev/null", "sh"])
        .args([&group.to_string(), signal])
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    asked.is_ok_and(|status| status.success())
}

/// How long the processes of a killed group may take to be gone. One the
/// system cannot end at all must not hold up the caller for good.
pub const DYING: Duration = Duration::from_secs(5);

/// Kills a process group until nothing of it is left. One signal is not
/// enough: macOS sends it to the processes that are in the group when it
/// looks, and a process that one of them is starting at that moment joins
/// the group after the look and lives on.
pub fn end_group(group: u32) {
    let begun = Instant::now();
    while signal(group, "KILL") && begun.elapsed() < DYING {
        thread::sleep(Duration::from_millis(5));
    }
}
