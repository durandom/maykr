//! Writing a file of a host that a running program may rewrite at any
//! time: under a lock, as a new file put in place of the old one.
//!
//! Adapted from vega 1.0 (`crates/vega-herdr/src/launch.rs`): the lock is
//! the directory `<file>.lock`. claude's own lock library makes the same
//! one for its state file, so the two keep out of each other's way. A
//! program that takes no lock can still write between our read and our
//! write.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

use maykr_core::harness_config::ConfigError;
use maykr_daemon::ArenaFiles;
use serde_json::{Map, Value};

use crate::json_text::{Change, set, value_of};

/// What the copy of a file is called that is kept before it is written.
pub const BACKUP: &str = ".maykr-bak";

/// A lock older than this was left behind by a program that is gone: the
/// stale time of that library.
const STALE: Duration = Duration::from_secs(10);

/// How long a lock is waited for.
const WAIT: Duration = Duration::from_secs(5);

/// A lock directory: making a directory is atomic.
pub struct Lock(PathBuf);

impl Lock {
    pub fn take(file: &Path) -> Result<Self, ConfigError> {
        Self::take_within(file, WAIT)
    }

    pub fn take_within(file: &Path, wait: Duration) -> Result<Self, ConfigError> {
        let path = with_suffix(file, ".lock");
        let deadline = Instant::now() + wait;
        loop {
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    // One that cannot be taken away is waited for like any
                    // other, and given up on.
                    if stale(&path) && fs::remove_dir(&path).is_ok() {
                        continue;
                    }
                    if Instant::now() > deadline {
                        return Err(not_written(file, "another program holds its lock"));
                    }
                    sleep(Duration::from_millis(50));
                }
                Err(error) => return Err(not_written(file, error)),
            }
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.0);
    }
}

fn stale(path: &Path) -> bool {
    let modified = fs::metadata(path).and_then(|meta| meta.modified()).ok();
    let age = modified.and_then(|at| SystemTime::now().duration_since(at).ok());
    age.is_some_and(|age| age > STALE)
}

pub fn with_suffix(file: &Path, suffix: &str) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

pub fn not_written(path: &Path, reason: impl ToString) -> ConfigError {
    ConfigError::NotWritten {
        path: path.to_owned(),
        reason: reason.to_string(),
    }
}

pub fn unreadable(path: &Path, reason: impl ToString) -> ConfigError {
    ConfigError::Unreadable {
        path: path.to_owned(),
        reason: reason.to_string(),
    }
}

pub fn refused(reason: String) -> ConfigError {
    ConfigError::Refused { reason }
}

/// A new file for its owner alone. It fails when the file is there.
fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true).mode(0o600);
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Puts `text` in place of the file in one step: whoever reads it sees
/// the old text or the new one, never half of either. With `backup`, what
/// the file held before stays beside it as `<file>.maykr-bak`.
pub fn replace(file: &Path, text: &str, backup: bool) -> Result<(), ConfigError> {
    if backup && file.exists() {
        let kept = with_suffix(file, BACKUP);
        // The copy from before has the mode the file had then: it may be
        // one that nobody can write into.
        let _ = fs::remove_file(&kept);
        fs::copy(file, &kept).map_err(|error| not_written(&kept, error))?;
    }
    let new = with_suffix(file, &format!(".tmp.maykr.{}", std::process::id()));
    let _ = fs::remove_file(&new);
    let put = write_new(&new, text.as_bytes()).and_then(|()| fs::rename(&new, file));
    put.map_err(|error| {
        let _ = fs::remove_file(&new);
        not_written(file, error)
    })
}

/// Where the files of a host are read: on this one, or by commands on the
/// Arena that is another.
#[derive(Debug, Clone, Copy)]
pub enum From<'a> {
    Here,
    There(&'a ArenaFiles),
}

impl From<'_> {
    /// What a file holds. `None`: it is not there.
    pub fn text(self, file: &Path) -> Result<Option<String>, ConfigError> {
        let read = match self {
            Self::Here => match fs::read_to_string(file) {
                Ok(text) => Ok(Some(text)),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(error.to_string()),
            },
            Self::There(files) => files.read(file),
        };
        read.map_err(|error| unreadable(file, error))
    }

    pub fn object(self, file: &Path) -> Result<Option<Map<String, Value>>, ConfigError> {
        let text = self.text(file)?;
        text.map(|text| object_of(file, &text)).transpose()
    }

    pub fn is_dir(self, dir: &Path) -> Result<bool, ConfigError> {
        match self {
            Self::Here => Ok(dir.is_dir()),
            Self::There(files) => files.is_dir(dir).map_err(|error| unreadable(dir, error)),
        }
    }
}

/// The harness is set up for the user: its directory is there. Where it
/// is not, nothing is made up.
pub fn set_up(from: From<'_>, dir: &Path) -> Result<(), ConfigError> {
    if from.is_dir(dir)? {
        return Ok(());
    }
    let why = "it is not there: the harness has not been set up for this user";
    Err(unreadable(dir, why))
}

/// The JSON object a file holds. `None`: the file is not there. A file
/// that holds anything else is not what the program writes.
pub fn read_object(file: &Path) -> Result<Option<Map<String, Value>>, ConfigError> {
    From::Here.object(file)
}

/// The JSON object in the text of a file.
pub fn object_of(file: &Path, text: &str) -> Result<Map<String, Value>, ConfigError> {
    match value_of(text).map_err(|why| unreadable(file, why))? {
        Value::Object(object) => Ok(object),
        _ => Err(unreadable(file, "it does not hold a JSON object")),
    }
}

/// The text of a file that is not owned whole, with the changes made and
/// every other byte as it was. `wanted` is what it must hold then. A file
/// that cannot be written into that way is an error, and stays.
pub fn changed(
    file: &Path,
    text: &str,
    changes: &[Change],
    wanted: &Map<String, Value>,
) -> Result<String, ConfigError> {
    let unsafe_to = |why| unreadable(file, format!("it cannot be written into safely: {why}"));
    let new = set(text, changes).map_err(unsafe_to)?;
    if object_of(file, &new)? != *wanted {
        return Err(unsafe_to("the result is not what was wanted".to_owned()));
    }
    Ok(new)
}

/// The text of a JSON object in a file that is written whole: indented,
/// with a new line at the end. Never for a file that was there: it would
/// not come back as it was (see `json_text`).
pub fn text_of(object: &Map<String, Value>) -> String {
    let mut text = serde_json::to_string_pretty(object).expect("JSON of JSON");
    text.push('\n');
    text
}
