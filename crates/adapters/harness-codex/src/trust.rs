//! Folder trust: the program asks, before the first message, whether the
//! directory it is started in is trusted, and waits for the answer. A
//! Session of maykr's must not wait, so the daemon gives the answer before
//! the start.
//!
//! Read from the source of codex 0.180.0 (`config/src/loader/mod.rs`,
//! `core/src/config/mod.rs`, `tui/src/config_update.rs`), not from memory:
//!
//! - The answer is an entry of the settings of the user:
//!   `[projects."<path>"]` with `trust_level = "trusted"`, or
//!   `"untrusted"`. The path has its links followed.
//! - Of three entries the first that says something counts: the one of the
//!   directory itself, the one of the top of its working tree, and the one
//!   of the main checkout when that is a worktree. No other directory above
//!   counts.
//! - When a person says yes, the program writes the entry of the main
//!   checkout. It covers the clone and every worktree of it, and it is the
//!   one written here too.
//! - Where a person said no, the program asks again at every start. That
//!   word is kept, and nothing starts there.
//!
//! The writer is adapted from vega 1.0 (`crates/vega-herdr/src/launch.rs`,
//! `trust_codex`): under a lock of its own, on a fresh read, the entry goes
//! to the end of the file. No byte that is there changes, so what the
//! program or a person writes at the same time is not undone. Not adapted:
//! the file is read again afterwards. An entry that got lost is written
//! once more, and one that somebody else wrote at the same moment does not
//! stay there twice: the program would not read such a file at all.

use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use maykr_core::harness_config::{ConfigError, Host, Table, Trusted, Value};
use maykr_harness_files::checkout::Spot;
use maykr_harness_files::host::{From, not_written, refused, rewrite, set_up, unreadable};

use crate::absolute;
use crate::config::{DIR, lock, settings_file, table_in};
use crate::toml_text::{at, gap, line_end, quoted, table_of};

/// The table with an entry for each directory.
const PROJECTS: &str = "projects";

/// What an entry says about its directory.
const LEVEL: &str = "trust_level";

/// How often a file that changes under the daemon's hands is tried again.
const TRIES: usize = 3;

/// The directory whose entry is missing, so that a start in `spot` would
/// ask. `None`: a start there does not ask.
fn missing(file: &Path, found: &Table, spot: &Spot) -> Result<Option<String>, ConfigError> {
    let (dir, top, home) = (&*spot.dir, &*spot.top, &*spot.home);
    if dir == home || top == home {
        let why = "a whole home is not trusted: a session works in a directory below it";
        return Err(refused(format!("{}: {why}", dir.display())));
    }
    let main = spot.main.as_deref().filter(|main| *main != home);
    for place in [Some(dir), Some(top), main].into_iter().flatten() {
        let place = absolute(place)?;
        let entry = [PROJECTS, &place, LEVEL].map(str::to_owned);
        match at(found, &entry) {
            Ok(None) => {}
            Ok(Some(Value::String(level))) if level == "trusted" => return Ok(None),
            Ok(Some(Value::String(level))) if level == "untrusted" => {
                return Err(refused(format!(
                    "{place} is called untrusted in {}: whoever said so has to take it back",
                    file.display()
                )));
            }
            _ => {
                let why = "its projects are not shaped as the harness writes them";
                return Err(unreadable(file, why));
            }
        }
    }
    let path = absolute(main.unwrap_or(top))?;
    // A second table of the same name would break the file.
    let entry = [PROJECTS, &path].map(str::to_owned);
    if at(found, &entry).is_ok_and(|entry| entry.is_some()) {
        return Err(refused(format!(
            "the entry of {path} in {} does not say whether it is trusted",
            file.display()
        )));
    }
    Ok(Some(path))
}

/// The lines that trust a directory, for the end of a file that holds
/// `was`.
fn entry(file: &Path, was: &str, path: &str) -> Result<String, ConfigError> {
    let (gap, end, path) = (gap(was), line_end(was), quoted(path));
    let entry = format!("{gap}[{PROJECTS}.{path}]{end}{LEVEL} = \"trusted\"{end}");
    match table_of(&format!("{was}{entry}")) {
        Ok(_) => Ok(entry),
        Err(_) => Err(unreadable(
            file,
            "its projects stand in one line, and no entry can be added to that",
        )),
    }
}

/// The settings of a user.
trait Settings {
    /// Where the directory lies, and what the file holds now, byte for
    /// byte. `None`: it is not there.
    fn look(&self) -> Result<(Spot, Option<String>), ConfigError>;

    /// Writes `entry` at the end of a file that holds `was`. Where it holds
    /// something else by now, nothing is written.
    fn append(&self, was: &str, entry: &str) -> Result<(), ConfigError>;

    /// Takes `entry` from the end of the file again. Where it does not end
    /// with that by now, nothing is written.
    fn take_back(&self, entry: &str) -> Result<(), ConfigError>;
}

/// Writes the entry a start would ask for, and looks whether it stayed.
fn settle(file: &Path, settings: &impl Settings) -> Result<Trusted, ConfigError> {
    let mut ours = String::new();
    for tried in 0..=TRIES {
        let (spot, text) = settings.look()?;
        let was = text.unwrap_or_default();
        let found = match table_in(file, Some(&was)) {
            Ok(found) => found,
            // It was TOML until our entry came: somebody else wrote the same
            // one between our look and our writing.
            Err(_) if !ours.is_empty() && was.ends_with(&ours) => {
                settings.take_back(&ours)?;
                continue;
            }
            Err(error) => return Err(error),
        };
        let Some(path) = missing(file, &found, &spot)? else {
            return Ok(if tried == 0 {
                Trusted::Already
            } else {
                Trusted::New
            });
        };
        if tried < TRIES {
            ours = entry(file, &was, &path)?;
            settings.append(&was, &ours)?;
        }
    }
    let why = "another program keeps writing it, and the trust was lost each time";
    Err(not_written(file, why))
}

/// The settings of a user of this host.
struct Here<'a> {
    file: &'a Path,
    spot: Spot,
}

impl Settings for Here<'_> {
    fn look(&self) -> Result<(Spot, Option<String>), ConfigError> {
        Ok((self.spot.clone(), From::Here.text(self.file)?))
    }

    fn append(&self, was: &str, entry: &str) -> Result<(), ConfigError> {
        let write = || {
            let mut options = OpenOptions::new();
            // A new one is for its owner alone: it may hold a login one day.
            options.read(true).append(true).create(true).mode(0o600);
            let mut file = options.open(self.file)?;
            let mut now = Vec::new();
            file.read_to_end(&mut now)?;
            if now == was.as_bytes() {
                // In one call: nobody sees half of it.
                file.write_all(entry.as_bytes())?;
            }
            Ok(())
        };
        write().map_err(|error: std::io::Error| not_written(self.file, error))
    }

    fn take_back(&self, entry: &str) -> Result<(), ConfigError> {
        rewrite(self.file, false, |text| {
            let without = text.map(|text| text.strip_suffix(entry).unwrap_or(text));
            Ok((without.map(str::to_owned), ()))
        })
    }
}

/// Makes the program of the user of this host trust `dir`. Nothing is
/// written when it does already.
pub(crate) fn trust(host: &Host, dir: &Path) -> Result<Trusted, ConfigError> {
    absolute(dir)?;
    set_up(From::Here, &host.home.join(DIR))?;
    let file = &settings_file(host);
    let spot = Spot::here(dir, &host.home);
    let here = Here { file, spot };
    let text = From::Here.text(file)?;
    if missing(file, &table_in(file, text.as_deref())?, &here.spot)?.is_none() {
        return Ok(Trusted::Already);
    }
    let _lock = lock(file)?;
    settle(file, &here)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    /// A settings file with this text, and a directory to trust.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(text: &str) -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let nth = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("v2h-codex-trust-{}-{nth}", std::process::id());
            let dir = std::env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(dir.join("work")).unwrap();
            let scratch = Self(dir.canonicalize().unwrap());
            fs::write(scratch.file(), text).unwrap();
            scratch
        }

        fn file(&self) -> PathBuf {
            self.0.join("config.toml")
        }

        fn text(&self) -> String {
            fs::read_to_string(self.file()).unwrap()
        }

        /// What the program writes when a person says yes in its window.
        fn entry(&self) -> String {
            let dir = self.0.join("work");
            format!(
                "[projects.\"{}\"]\ntrust_level = \"trusted\"\n",
                dir.display()
            )
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// What somebody else does with the file at the worst moment.
    enum Moment {
        /// Between the last look at it and our writing.
        Before(String),
        /// Right after our writing: ours is gone again.
        After(String),
    }

    struct Busy<'a> {
        here: Here<'a>,
        moment: Moment,
        /// How often it happens.
        times: Cell<usize>,
        taken_back: Cell<usize>,
    }

    impl Settings for Busy<'_> {
        fn look(&self) -> Result<(Spot, Option<String>), ConfigError> {
            self.here.look()
        }

        fn append(&self, was: &str, entry: &str) -> Result<(), ConfigError> {
            if self.times.get() == 0 {
                return self.here.append(was, entry);
            }
            self.times.set(self.times.get() - 1);
            match &self.moment {
                Moment::Before(text) => {
                    fs::write(self.here.file, text).unwrap();
                    self.here.append(text, entry)
                }
                Moment::After(text) => {
                    self.here.append(was, entry)?;
                    fs::write(self.here.file, text).unwrap();
                    Ok(())
                }
            }
        }

        fn take_back(&self, entry: &str) -> Result<(), ConfigError> {
            self.taken_back.set(self.taken_back.get() + 1);
            self.here.take_back(entry)
        }
    }

    /// Trusts `work` while somebody else writes. How often an entry was
    /// taken back is told too.
    fn settled(
        scratch: &Scratch,
        moment: Moment,
        times: usize,
    ) -> (Result<Trusted, ConfigError>, usize) {
        let file = &scratch.file();
        let spot = Spot::here(&scratch.0.join("work"), &scratch.0.join("home"));
        let busy = Busy {
            here: Here { file, spot },
            moment,
            times: times.into(),
            taken_back: 0.into(),
        };
        let said = settle(file, &busy);
        (said, busy.taken_back.get())
    }

    #[test]
    fn an_entry_somebody_writes_at_the_same_moment_does_not_stay_twice() {
        let scratch = Scratch::new("a = 1\n");
        let theirs = format!("a = 2\n\n{}", scratch.entry());

        let (said, taken_back) = settled(&scratch, Moment::Before(theirs.clone()), 1);

        assert_eq!((said, taken_back), (Ok(Trusted::New), 1));
        assert_eq!(scratch.text(), theirs);
    }

    #[test]
    fn a_no_that_comes_at_the_same_moment_is_kept() {
        let scratch = Scratch::new("a = 1\n");
        let theirs = scratch.entry().replace("trusted", "untrusted");

        let (said, taken_back) = settled(&scratch, Moment::Before(theirs.clone()), 1);

        assert!(matches!(said, Err(ConfigError::Refused { .. })), "{said:?}");
        assert_eq!(taken_back, 1);
        assert_eq!(scratch.text(), theirs);
    }

    #[test]
    fn a_file_somebody_else_broke_is_left_as_it_is() {
        let scratch = Scratch::new("a = 1\n");

        let (said, taken_back) = settled(&scratch, Moment::After("a = \n".to_owned()), 1);

        assert!(
            matches!(said, Err(ConfigError::Unreadable { .. })),
            "{said:?}"
        );
        assert_eq!(taken_back, 0);
        assert_eq!(scratch.text(), "a = \n");
    }

    #[test]
    fn an_entry_that_is_lost_is_written_again_and_given_up_on_in_the_end() {
        let scratch = Scratch::new("a = 1\n");
        let lost = || Moment::After("a = 2\n".to_owned());

        let (said, _) = settled(&scratch, lost(), TRIES - 1);
        assert_eq!(said, Ok(Trusted::New));
        assert_eq!(scratch.text(), format!("a = 2\n\n{}", scratch.entry()));

        let scratch = Scratch::new("a = 1\n");
        let (said, _) = settled(&scratch, lost(), usize::MAX);
        let Err(ConfigError::NotWritten { reason, .. }) = &said else {
            panic!("{said:?}");
        };
        assert!(reason.contains("keeps writing"), "{reason}");
        assert_eq!(scratch.text(), "a = 2\n");
    }

    #[test]
    fn a_file_that_changed_since_the_look_gets_nothing() {
        let scratch = Scratch::new("a = 2\n");
        let file = &scratch.file();
        let spot = Spot::here(&scratch.0, &scratch.0);
        let here = Here { file, spot };

        here.append("a = 1\n", "b = 1\n").unwrap();
        assert_eq!(scratch.text(), "a = 2\n");
        here.append("a = 2\n", "b = 1\n").unwrap();
        assert_eq!(scratch.text(), "a = 2\nb = 1\n");
        // What stands behind the entry by now is not taken along.
        here.take_back("a = 2\n").unwrap();
        assert_eq!(scratch.text(), "a = 2\nb = 1\n");
        here.take_back("b = 1\n").unwrap();
        assert_eq!(scratch.text(), "a = 2\n");
        // A file that went is not made again to take something out of it.
        fs::remove_file(file).unwrap();
        here.take_back("a = 2\n").unwrap();
        assert!(!file.exists());
    }
}
