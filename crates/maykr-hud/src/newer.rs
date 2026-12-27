//! Whether another build of this program was put where it came from.
//!
//! The browser says so and does nothing else: somebody may be typing.

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use maykr_core::Timestamp;

/// How often the file is looked at.
const EVERY: Duration = Duration::from_secs(2);

/// What tells one file from another that has its name.
type Which = (u64, u64, i64, i64, u64);

/// How the browser starts anew, which is what the Slayer is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Again {
    /// It stands: whatever started it starts it again after `q`.
    ByItself,
    /// Somebody started it by hand.
    ByHand,
}

/// The file of this program, as it was when the program started.
#[derive(Debug)]
pub struct Newer {
    path: PathBuf,
    pub(crate) again: Again,
    was: Option<Which>,
    last: Option<Which>,
    next: Option<Timestamp>,
    there: bool,
}

impl Newer {
    pub fn new(path: PathBuf, again: Again) -> Self {
        let was = which(&path);
        Self {
            path,
            again,
            was,
            last: was,
            next: None,
            there: false,
        }
    }

    /// Whether another program is there now. It counts when two looks after
    /// each other find the same one: a file that is being copied changes
    /// from look to look.
    pub fn look(&mut self, now: Timestamp) -> bool {
        let early = self.next.is_some_and(|next| {
            let wait = next.unix_millis().saturating_sub(now.unix_millis());
            wait > 0 && u128::from(wait) <= EVERY.as_millis()
        });
        if self.there || early {
            return self.there;
        }
        let next = now.unix_millis().saturating_add(EVERY.as_millis() as u64);
        self.next = Some(Timestamp::from_unix_millis(next));
        let is = which(&self.path);
        self.there = self.was.is_some() && is.is_some() && is != self.was && is == self.last;
        self.last = is;
        self.there
    }
}

/// `None`: no program is there that could be started.
fn which(path: &Path) -> Option<Which> {
    let file = fs::metadata(path).ok()?;
    let runs = file.is_file() && file.permissions().mode() & 0o111 != 0;
    runs.then(|| {
        (
            file.dev(),
            file.ino(),
            file.mtime(),
            file.mtime_nsec(),
            file.len(),
        )
    })
}
