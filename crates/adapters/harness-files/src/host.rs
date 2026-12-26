//! Writing a file of a host that a running program may rewrite at any
//! time: under a lock, as a new file put in place of the old one.
//!
//! Adapted from vega 1.0 (`crates/vega-herdr/src/launch.rs`): the lock is
//! the directory `<file>.lock`. claude's own lock library makes the same
//! one for its state file, so the two keep out of each other's way. Other
//! programs take no lock: what they write while a change is worked out is
//! seen, and the change is worked out again (`rewrite`).
//!
//! Also from there (`plugins/config/src/lib.rs`): a link in place of a file
//! that is owned whole is replaced by a file, and one in place of a file
//! that others write into as well stays. A file that is replaced keeps its
//! mode.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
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
pub(crate) fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true).mode(0o600);
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// A new file with what another one holds, and with its mode. Nothing else
/// comes along: a flag that keeps the file from being changed would keep
/// the copy from being taken away.
pub(crate) fn copy(file: &Path, to: &Path) -> io::Result<()> {
    let mode = fs::metadata(file)?.permissions();
    write_new(to, &fs::read(file)?)?;
    fs::set_permissions(to, mode)
}

/// What is new belongs to whoever writes. So nothing is put in place of a
/// file of another user, or into a directory of one: that user, and the
/// harness that runs as them, could not write it any more. A link in place
/// of the file counts by itself, wherever it leads.
fn of_one_owner(file: &Path, new: &Path) -> io::Result<()> {
    let dir = file.parent().unwrap_or(file);
    let there = fs::symlink_metadata(file).or_else(|_| fs::metadata(dir))?;
    if there.uid() == fs::metadata(new)?.uid() {
        return Ok(());
    }
    let why = "what is there belongs to another user, who could not write it any more";
    Err(io::Error::other(why))
}

/// How many new files this process made.
static MADE: AtomicU64 = AtomicU64::new(0);

/// Makes a new file beside `file` with `make`, and `place` gives it the name
/// it is for: so nobody sees half of it. Until then it has a name that no
/// other writer uses, one of this process neither, and that name goes.
pub(crate) fn beside<T>(
    file: &Path,
    make: impl FnOnce(&Path) -> io::Result<()>,
    place: impl FnOnce(&Path) -> io::Result<T>,
) -> io::Result<T> {
    let (writer, nth) = (std::process::id(), MADE.fetch_add(1, Ordering::Relaxed));
    let new = with_suffix(file, &format!(".tmp.maykr.{writer}.{nth}"));
    // A process with the same number may have been cut off there.
    let _ = fs::remove_file(&new);
    let made = make(&new).and_then(|()| of_one_owner(file, &new));
    let placed = made.and_then(|()| place(&new));
    let _ = fs::remove_file(&new);
    placed
}

/// Keeps what the file holds beside it, in place of the copy from before.
fn keep(file: &Path) -> Result<(), ConfigError> {
    let kept = with_suffix(file, BACKUP);
    let copied = beside(&kept, |new| copy(file, new), |new| fs::rename(new, &kept));
    copied.map_err(|error| not_written(&kept, error))
}

/// Puts `text` in place of the file in one step, when `still` says so at
/// the last moment: whoever reads the file sees the old text or the new
/// one, never half of either. False: it did not say so, and the file is as
/// it was. Who may do what with the file stays as it was too, and one that
/// was not there is its owner's alone.
fn put(file: &Path, text: &str, still: impl Fn() -> bool) -> io::Result<bool> {
    let mode = fs::metadata(file).ok().map(|there| there.permissions());
    let make = |new: &Path| {
        write_new(new, text.as_bytes())?;
        mode.map_or(Ok(()), |mode| fs::set_permissions(new, mode))
    };
    beside(file, make, |new| {
        let still = still();
        if still {
            fs::rename(new, file)?;
        }
        Ok(still)
    })
}

/// Replaces a file that is ours whole, in one step. With `backup`, what it
/// held before stays beside it as `<file>.maykr-bak`. A link is replaced by
/// a file, and what it leads to stays.
pub fn replace(file: &Path, text: &str, backup: bool) -> Result<(), ConfigError> {
    if backup && file.exists() {
        keep(file)?;
    }
    let put = put(file, text, || true).map_err(|error| not_written(file, error));
    put.map(|_| ())
}

/// How often a change is worked out again when another program writes the
/// file meanwhile.
const TRIES: usize = 3;

/// Changes a file that others write into as well. `change` gets what the
/// file holds, `None` when it is not there, and gives what it shall hold,
/// or `None` when it need not be there. The new text is put there in one
/// step, and only while the file holds what `change` was given: else
/// `change` is asked again. What it said the last time is the answer. A
/// file that holds the new text already is not touched.
///
/// A link stays, and the file it leads to is replaced. With `backup`, what
/// the file held before stays beside it as `<file>.maykr-bak`.
pub fn rewrite<T>(
    file: &Path,
    backup: bool,
    mut change: impl FnMut(Option<&str>) -> Result<(Option<String>, T), ConfigError>,
) -> Result<T, ConfigError> {
    for _ in 0..TRIES {
        let was = From::Here.text(file)?;
        let (new, said) = change(was.as_deref())?;
        let Some(new) = new.filter(|new| was.as_ref() != Some(new)) else {
            return Ok(said);
        };
        if backup && was.is_some() {
            keep(file)?;
        }
        let place = file.canonicalize().unwrap_or_else(|_| file.to_owned());
        let still = || From::Here.text(file).as_ref() == Ok(&was);
        if put(&place, &new, still).map_err(|error| not_written(file, error))? {
            return Ok(said);
        }
    }
    Err(not_written(file, "another program keeps writing it"))
}

/// Where the files of a host are read: on this one, or by commands on the
/// Arena that is another.
#[derive(Debug, Clone, Copy)]
pub enum From<'a> {
    Here,
    There(&'a ArenaFiles),
}

impl From<'_> {
    /// What a file holds. `None`: it is not there. A link that leads nowhere
    /// is an error, and so is what is no file: a pipe would be waited for
    /// without an end.
    pub fn text(self, file: &Path) -> Result<Option<String>, ConfigError> {
        let read = match self {
            Self::Here if fs::metadata(file).is_ok_and(|there| !there.is_file()) => {
                Err("it is no file".to_owned())
            }
            Self::Here => match fs::read_to_string(file) {
                Ok(text) => Ok(Some(text)),
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.to_string()),
                // Something has the name, and nobody can say what it held.
                Err(_) if file.is_symlink() => Err("it is a link that leads nowhere".to_owned()),
                Err(_) => Ok(None),
            },
            Self::There(files) => files.read(file),
        };
        read.map_err(|error| unreadable(file, error))
    }

    pub fn object(self, file: &Path) -> Result<Option<Map<String, Value>>, ConfigError> {
        let text = self.text(file)?;
        text.map(|text| object_of(file, &text)).transpose()
    }

    /// Whether a directory is there. An error is one that nobody may look
    /// for: it may be there.
    pub fn is_dir(self, dir: &Path) -> Result<bool, ConfigError> {
        match self {
            Self::Here => match fs::metadata(dir) {
                Ok(there) => Ok(there.is_dir()),
                Err(error) if is_nothing(&error) => Ok(false),
                Err(error) => Err(unreadable(dir, error)),
            },
            Self::There(files) => files.is_dir(dir).map_err(|error| unreadable(dir, error)),
        }
    }

    /// Whether nothing at all has the name of a directory. On another host
    /// something else that has it is taken for nothing.
    pub fn lacks(self, dir: &Path) -> Result<bool, ConfigError> {
        let is_dir = self.is_dir(dir)?;
        Ok(!is_dir && (matches!(self, Self::There(_)) || instead_of(dir) == NOTHING))
    }
}

/// Whether an error says that nothing has the name.
fn is_nothing(error: &io::Error) -> bool {
    use io::ErrorKind::{NotADirectory, NotFound};
    matches!(error.kind(), NotFound | NotADirectory)
}

const NOTHING: &str = "it is not there";

/// What there is on this host where a directory should be.
fn instead_of(dir: &Path) -> &'static str {
    match fs::symlink_metadata(dir) {
        Ok(there) if there.is_symlink() && !dir.exists() => "it is a link that leads nowhere",
        Err(error) if error.kind() == io::ErrorKind::NotFound => NOTHING,
        // The name is that of a file, or one lies above it.
        _ => "it is no directory",
    }
}

/// The harness is set up for the user: its directory is there. Where it
/// is not, nothing is made up.
pub fn set_up(from: From<'_>, dir: &Path) -> Result<(), ConfigError> {
    if from.is_dir(dir)? {
        return Ok(());
    }
    let there = match from {
        From::Here => instead_of(dir),
        From::There(_) => NOTHING,
    };
    let why = format!("{there}: the harness has not been set up for this user");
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

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    /// The number of a process comes again, in a container at every start.
    #[test]
    fn what_a_writer_with_our_number_left_half_done_is_in_nobodys_way() {
        let (writer, nth) = (std::process::id(), MADE.load(Ordering::Relaxed));
        let dir = std::env::temp_dir().join(format!("maykr-files-cut-off-{writer}"));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings");
        // It has the mode of the file it was to be a copy of.
        let left = dir.join(format!("settings.tmp.maykr.{writer}.{nth}"));
        fs::write(&left, "half").unwrap();
        fs::set_permissions(&left, PermissionsExt::from_mode(0o444)).unwrap();

        let replaced = replace(&file, "new", false);

        let (text, names) = (fs::read_to_string(&file), fs::read_dir(&dir));
        let count = names.unwrap().count();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(replaced, Ok(()));
        assert_eq!((&*text.unwrap(), count), ("new", 1));
    }
}
