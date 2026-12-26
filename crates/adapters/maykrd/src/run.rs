//! The process: one daemon over one home, until it is told to stop.

use std::collections::BTreeMap;
use std::io::Write;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use std::time::{SystemTime, UNIX_EPOCH};

use maykr_core::{ProjectKey, Timestamp};
use maykr_daemon::serve::{self, Event};
use maykr_daemon::{Home, Lock};

use crate::compose::compose;

/// The time of the system, as the daemon hands it to everything.
pub fn clock() -> Timestamp {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    let millis = since.map_or(0, |since| since.as_millis());
    Timestamp::from_unix_millis(u64::try_from(millis).unwrap_or(u64::MAX))
}

pub(crate) fn stamp() -> u64 {
    clock().unix_millis()
}

/// Runs the daemon over `home` until `stop` is set. Its log goes to
/// `log`, one line per event, each with the time in milliseconds first.
/// No line holds a token, a proof or a text of the work.
pub fn run(home: &Home, stop: &AtomicBool, log: &mut dyn Write) -> Result<(), String> {
    // One daemon over one home: the lock first, before anything of the
    // home is touched. With it held, a socket that lies there is nobody's.
    let lock = Lock::take(home.state()).map_err(|error| error.to_string())?;
    let composed = compose(home)?;
    let mut daemon = composed.daemon;
    let listeners = composed
        .config
        .listeners(home)
        .map_err(|error| format!("the daemon cannot listen: {error}"))?;
    let mut places = Vec::new();
    for listener in &listeners {
        if let Ok(place) = listener.local() {
            places.push(place.to_string());
        }
    }
    let (calls, queue) = mpsc::channel();
    serve::listen(listeners, &calls);
    // The core keeps no sender: when every listener is gone, it ends.
    drop(calls);

    let mut say = |line: &str| {
        let _ = writeln!(log, "{} {line}", stamp());
        let _ = log.flush();
    };
    for note in &composed.notes {
        say(&format!("note: {note}"));
    }
    say(&format!(
        "maykrd {} listens on {} (process {})",
        env!("CARGO_PKG_VERSION"),
        places.join(" and "),
        std::process::id()
    ));

    let log_calls = composed.config.log_calls;
    // What was last said of each Project: a Project that stays unavailable
    // says so once, not at every beat.
    let mut said: BTreeMap<ProjectKey, String> = BTreeMap::new();
    serve::run(&mut daemon, &queue, clock, stop, |event| match event {
        Event::Answered {
            verb,
            waited,
            took,
            behind,
        } if log_calls => {
            let behind = behind.as_ref().map_or_else(String::new, |behind| {
                format!(
                    " behind={:?} for_ms={}",
                    behind.job,
                    behind.took.as_millis()
                )
            });
            say(&format!(
                "call verb={} waited_ms={} took_ms={}{behind}",
                verb.unwrap_or("none"),
                waited.as_millis(),
                took.as_millis()
            ));
        }
        Event::Answered { .. } => {}
        Event::Kept { line, took } => {
            let others = ["upgrade ", "arena ", "pager: ", "bell: "];
            let what = if others.iter().any(|other| line.starts_with(other)) {
                ""
            } else {
                "backup "
            };
            say(&format!("{what}{line} took_ms={}", took.as_millis()));
        }
        Event::Tidied { line, took } => say(&format!("{line} took_ms={}", took.as_millis())),
        Event::Turned { turn, took } => {
            let line = turn.line();
            let changed = match &line {
                Some(line) => said.get(&turn.project) != Some(line),
                None => said.contains_key(&turn.project),
            };
            match line {
                Some(line) if changed => {
                    say(&format!("beat {line} took_ms={}", took.as_millis()));
                    said.insert(turn.project.clone(), line);
                }
                Some(_) => {}
                None => {
                    said.remove(&turn.project);
                }
            }
        }
    });

    // Told to stop, with nothing in hand. The socket goes, so that the
    // next client hears at once that nobody is there; then the lock.
    let _ = std::fs::remove_file(home.socket());
    say("maykrd stops");
    drop(lock);
    Ok(())
}
