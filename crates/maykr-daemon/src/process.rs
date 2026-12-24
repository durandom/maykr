//! What makes the daemon one process: the lock that lets only one run
//! over a home, and the signals that tell it to stop.

use std::fs;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use thiserror::Error;

/// The name of the lock file in the state tree.
pub const LOCK: &str = "maykrd.lock";

/// The lock of the daemon over its state tree, held for as long as the
/// value lives. The system takes it back when the process ends, however
/// it ends: a daemon that was killed leaves nothing to clear away.
#[derive(Debug)]
pub struct Lock {
    file: fs::File,
    path: PathBuf,
}

/// Why the lock was not taken.
#[derive(Debug, Error)]
pub enum LockError {
    /// Another daemon runs over this home. Two would both write the work.
    #[error("a daemon runs over this home already{}: stop it first", holder(*.pid))]
    Held { pid: Option<u32> },

    #[error("{path:?} cannot be locked: {reason}")]
    Failed { path: PathBuf, reason: String },
}

fn holder(pid: Option<u32>) -> String {
    pid.map_or_else(String::new, |pid| format!(" (process {pid})"))
}

impl Lock {
    /// Takes the lock in the state tree, or says who holds it. The file
    /// holds the process id of the holder, for a person to read: the lock
    /// decides, never the number.
    pub fn take(state: &Path) -> Result<Self, LockError> {
        let path = state.join(LOCK);
        let failed = |error: io::Error| LockError::Failed {
            path: path.clone(),
            reason: error.to_string(),
        };
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(state)
            .map_err(failed)?;
        let mut file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(&path)
            .map_err(failed)?;
        match file.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => {
                let mut text = String::new();
                let _ = file.read_to_string(&mut text);
                return Err(LockError::Held {
                    pid: text.trim().parse().ok(),
                });
            }
            Err(fs::TryLockError::Error(error)) => return Err(failed(error)),
        }
        file.set_len(0).map_err(failed)?;
        file.seek(SeekFrom::Start(0)).map_err(failed)?;
        writeln!(file, "{}", std::process::id()).map_err(failed)?;
        Ok(Self { file, path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

/// A flag that is set when the process is told to end: by a supervisor
/// (`SIGTERM`), by a person at its terminal (`SIGINT`) or by a terminal
/// that went away (`SIGHUP`). The daemon finishes the job it has in hand
/// and goes; it reads no configuration anew on a signal.
pub fn stop_on_signals() -> io::Result<Arc<AtomicBool>> {
    let stop = Arc::new(AtomicBool::new(false));
    for signal in [
        signal_hook::consts::SIGTERM,
        signal_hook::consts::SIGINT,
        signal_hook::consts::SIGHUP,
    ] {
        signal_hook::flag::register(signal, Arc::clone(&stop))?;
    }
    Ok(stop)
}
