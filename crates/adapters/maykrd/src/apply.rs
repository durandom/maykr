//! `maykrd apply`: puts the harness files of the hosts right.
//!
//! It writes what `drift` shows in its first table, and nothing else. It
//! never runs by itself: a person starts it, and no part of the daemon
//! calls it. What is refused in the configuration stops it before anybody
//! looks at a host. Of the harnesses each is written for itself, so one
//! that cannot be written keeps no other from it, and at the end the hosts
//! are looked at again: what is left to do is what is found then, and not
//! what was meant to be written.
//!
//! How a file is replaced, and what is kept of it, is the adapters'
//! (`maykr_harness_files`).

use std::fmt;
use std::path::PathBuf;

use maykr_core::ArenaName;
use maykr_core::harness_config::{Applied, ConfigError, Host};
use maykr_daemon::Home;
use maykr_harness_files::host::BACKUP;
use maykr_harness_files::instructions::FIRST;

use crate::drift::{Declared, Drifts, Kind, shown, table};

/// What was done, and how the hosts stand after it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Done {
    /// The files that were written.
    pub written: Vec<(ArenaName, Kind, PathBuf)>,
    /// The keys that were written in them: `set`, or `default` for one that
    /// is left alone from now on.
    pub keys: Vec<(ArenaName, Kind, String, &'static str)>,
    /// The harnesses that could not be written, and why. A file of them may
    /// have been written before that.
    pub failed: Vec<(ArenaName, Kind, String)>,
    pub after: Drifts,
}

impl Done {
    /// Whether every host that was meant is as declared now.
    pub fn whole(&self) -> bool {
        self.after.as_declared()
    }

    /// Takes down what was written of one harness, or why it was not.
    fn note(&mut self, arena: &ArenaName, kind: Kind, applied: Result<Applied, ConfigError>) {
        let applied = match applied {
            Ok(applied) => applied,
            Err(why) => {
                self.failed.push((arena.clone(), kind, why.to_string()));
                return;
            }
        };
        for file in applied.written {
            self.written.push((arena.clone(), kind, file));
        }
        for (keys, how) in [(applied.set, "set"), (applied.defaulted, "default")] {
            for key in keys {
                self.keys.push((arena.clone(), kind, key, how));
            }
        }
    }
}

/// Writes what differs, on every declared Arena that is this host or on
/// one. An error is a configuration that cannot be used: nothing was
/// written.
pub fn apply(home: &Home, only: Option<&ArenaName>) -> Result<Done, String> {
    let declared = Declared::read(home, only);
    let declared = declared.map_err(|error| format!("{error}\nnothing was written"))?;
    let to_write = declared.look().drift;
    let mut done = Done::default();
    for arena in &declared.arenas {
        for (kind, wanted) in &declared.harnesses {
            // Without a row nobody touches the harness there. With one it is
            // on this host: of another one nothing stands in that table.
            let mut rows = to_write.iter();
            if !rows.any(|row| row.arena == arena.name && row.harness == *kind) {
                continue;
            }
            // Whoever names no home was not looked at.
            if let Some(home) = arena.home.clone() {
                let applied = kind.here().apply(&wanted.profile, &Host { home });
                done.note(&arena.name, *kind, applied);
            }
        }
    }
    done.after = declared.look();
    Ok(done)
}

impl fmt::Display for Done {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let row = |(arena, harness, file): &(ArenaName, Kind, PathBuf)| {
            vec![arena.to_string(), harness.name().to_owned(), shown(file)]
        };
        let rows = self.written.iter().map(row);
        f.write_str(&table("written", &["arena", "harness", "file"], rows))?;
        let row = |(arena, harness, key, how): &(ArenaName, Kind, String, &str)| {
            vec![
                arena.to_string(),
                harness.name().to_owned(),
                key.clone(),
                (*how).to_owned(),
            ]
        };
        let rows = self.keys.iter().map(row);
        f.write_str(&table("keys", &["arena", "harness", "key", "how"], rows))?;
        if !self.failed.is_empty() {
            let row = |(arena, harness, why): &(ArenaName, Kind, String)| {
                vec![arena.to_string(), harness.name().to_owned(), why.clone()]
            };
            let rows = self.failed.iter().map(row);
            f.write_str(&table("failed", &["arena", "harness", "reason"], rows))?;
        }
        f.write_str(&self.after.open())?;
        if !self.failed.is_empty() {
            writeln!(
                f,
                "of a harness that failed a file may be written already: what still differs stands in `drift`"
            )?;
        }
        if !self.written.is_empty() || !self.failed.is_empty() {
            writeln!(
                f,
                "what a file held before lies beside it as <file>{BACKUP}, until the next write. What an \
                 instruction file held before the first one stays as <file>{FIRST}, which is empty where \
                 there was no file"
            )?;
        }
        match (self.whole(), self.written.is_empty()) {
            (true, true) => write!(f, "nothing was written: every file is as declared"),
            (true, false) => write!(f, "every file is as declared now"),
            (false, _) => write!(
                f,
                "not every file is as declared: what is left stands above"
            ),
        }
    }
}
