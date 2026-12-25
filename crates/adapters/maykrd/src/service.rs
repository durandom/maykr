//! The daemon as a job of its host's launchd: what the job runs is
//! `maykrd --service`.

use std::fs;
use std::io::{self, LineWriter, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::panic;
use std::path::PathBuf;

use maykr_daemon::Home;
use maykr_daemon::process::{LOCK, stop_on_signals};

use crate::run::stamp;

/// A log above this size is moved aside at the next start.
const LOG_MAX: u64 = 10 * 1024 * 1024;

/// The log of the service.
pub fn log_file(home: &Home) -> PathBuf {
    home.state().join("maykrd.log")
}

/// The log, open for more lines and for its owner alone.
fn open_log(home: &Home) -> Result<fs::File, String> {
    let path = log_file(home);
    let failed = |error: io::Error| format!("{} cannot be written: {error}", path.display());
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(home.state())
        .map_err(failed)?;
    let large = fs::metadata(&path).is_ok_and(|meta| meta.len() > LOG_MAX);
    // A daemon that runs would write on into the file that was moved.
    let runs =
        fs::File::open(home.state().join(LOCK)).is_ok_and(|lock| lock.try_lock_shared().is_err());
    if large && !runs {
        // A log that stays where it is keeps no daemon from its work.
        let _ = fs::rename(&path, path.with_extension("log.1"));
    }
    let log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(&path)
        .map_err(failed)?;
    log.set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(failed)?;
    Ok(log)
}

/// One line about a daemon that failed.
fn log_failure(log: &mut dyn Write, why: &str) {
    let _ = writeln!(log, "{} maykrd: {}", stamp(), why.replace('\n', " "));
}

/// From now on a panic of this process is a line of the log as well.
pub fn log_panics(log: fs::File) {
    let before = panic::take_hook();
    panic::set_hook(Box::new(move |panic| {
        log_failure(&mut LineWriter::new(&log), &panic.to_string());
        before(panic);
    }));
}

/// Runs the daemon as a job of its host. Nobody reads the terminal of a
/// job, so what the daemon says goes to a file of the state tree, and why
/// it did not start or broke goes there too.
pub fn run(home: &Home) -> Result<(), String> {
    let log = open_log(home)?;
    log_panics(log.try_clone().map_err(|error| error.to_string())?);
    // A line goes to the file as one piece: a second daemon that is
    // refused writes there too.
    let mut log = LineWriter::new(log);
    let done = stop_on_signals()
        .map_err(|error| error.to_string())
        .and_then(|stop| crate::run::run(home, &stop, &mut log));
    if let Err(why) = &done {
        log_failure(&mut log, why);
    }
    done
}
