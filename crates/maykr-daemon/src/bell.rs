//! The bell: rings the Slayer for a decision nobody answers.
//!
//! ```text
//! <config>/bell.toml
//!     after  = 900             seconds a decision waits before it rings,
//!                              from when the daemon first saw it
//!     remind = 3600            seconds from then to the second ring, which
//!                              is the last one
//!     quiet  = "22:30-07:30"   nothing rings then, by the clock of the
//!                              daemon's host
//!
//!     [channel]                the program that rings: see its adapter
//!     program  = "/opt/bell/push"     by its absolute path
//!     args     = ["--strict"]         given to it as they are written
//!     patience = 60                   seconds one ring may take
//! ```
//!
//! Without the file nobody is rung. The arguments may hold a secret: they
//! are in no error, no log and no Inbox.

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use maykr_bounded::Limit;
use serde::Deserialize;

use crate::{FilesError, Home};

/// The name of the file in the configuration tree.
pub const BELL: &str = "bell.toml";

/// How long one ring may take unless the file says otherwise.
const PATIENCE: Duration = Duration::from_secs(60);

/// How long the system may take to say what time it is.
const CLOCK: Duration = Duration::from_secs(5);

/// When the bell rings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    /// How long a decision waits before it rings, from when the daemon
    /// first saw it.
    pub after: Duration,
    /// How long after that same moment it rings for the second and last
    /// time.
    pub remind: Duration,
    pub quiet: Quiet,
}

impl Default for Plan {
    /// What was agreed for vega 1.0. No phone ever rang by these times:
    /// they are a start, and no lesson.
    fn default() -> Self {
        Self {
            after: Duration::from_secs(900),
            remind: Duration::from_secs(3600),
            quiet: Quiet {
                from: 22 * 60 + 30,
                to: 7 * 60 + 30,
            },
        }
    }
}

/// The time of the day in which nothing rings, in minutes since midnight.
/// It may go over midnight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quiet {
    pub from: u16,
    /// The first minute that is not quiet any more.
    pub to: u16,
}

impl Quiet {
    /// Whether nothing rings in this minute of the day. From vega 1.0.
    pub fn holds(&self, minute: u16) -> bool {
        if self.from < self.to {
            minute >= self.from && minute < self.to
        } else {
            minute >= self.from || minute < self.to
        }
    }
}

/// The program that rings. It has no `Debug` form: its arguments may hold a
/// secret.
#[derive(Clone, PartialEq, Eq)]
pub struct Channel {
    pub program: PathBuf,
    pub args: Vec<String>,
    /// How long it may take for one ring.
    pub patience: Duration,
}

/// What `bell.toml` says.
#[derive(Clone, PartialEq, Eq)]
pub struct BellFile {
    pub plan: Plan,
    pub channel: Channel,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    after: Option<u64>,
    remind: Option<u64>,
    quiet: Option<String>,
    channel: ChannelTable,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChannelTable {
    program: PathBuf,
    /// Whatever stands there. Read as what it must be, a complaint about it
    /// would repeat it.
    args: Option<toml::Value>,
    patience: Option<u64>,
}

impl File {
    fn read(self) -> Result<BellFile, String> {
        let default = Plan::default();
        let plan = Plan {
            after: self.after.map_or(default.after, Duration::from_secs),
            remind: self.remind.map_or(default.remind, Duration::from_secs),
            quiet: match &self.quiet {
                None => default.quiet,
                Some(text) => quiet(text).ok_or_else(|| {
                    format!(
                        "quiet is {text:?}: write two times of the day that differ, as in \
                         \"22:30-07:30\""
                    )
                })?,
            },
        };
        if plan.remind <= plan.after {
            return Err(format!(
                "remind is {} and after is {}: both count from when the daemon first saw a \
                 decision, so the second ring would not come after the first",
                plan.remind.as_secs(),
                plan.after.as_secs()
            ));
        }
        let ChannelTable {
            program,
            args,
            patience,
        } = self.channel;
        if !program.is_absolute() {
            return Err("[channel] program is no absolute path".to_owned());
        }
        if patience == Some(0) {
            return Err("[channel] patience is zero: no ring would ever arrive".to_owned());
        }
        let args = args.map_or(Ok(Vec::new()), toml::Value::try_into);
        Ok(BellFile {
            plan,
            channel: Channel {
                program,
                args: args.map_err(|_| "[channel] args is no list of texts".to_owned())?,
                patience: patience.map_or(PATIENCE, Duration::from_secs),
            },
        })
    }
}

/// Reads the file from the daemon's home. `None`: it is not there, and
/// nobody is rung.
pub fn load(home: &Home) -> Result<Option<BellFile>, FilesError> {
    let path = home.config().join(BELL);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            let reason = error.to_string();
            return Err(FilesError::Unreadable { path, reason });
        }
    };
    let file = toml::from_str(&text).map_err(|error| error.message().to_owned());
    match file.and_then(File::read) {
        Ok(file) => Ok(Some(file)),
        Err(reason) => Err(FilesError::Invalid { path, reason }),
    }
}

/// A time of the day (`22:30`) as its minute. From vega 1.0.
fn minutes(text: &str) -> Option<u16> {
    let (hour, minute) = text.trim().split_once(':')?;
    let (hour, minute) = (hour.parse::<u16>().ok()?, minute.parse::<u16>().ok()?);
    (hour < 24 && minute < 60).then_some(hour * 60 + minute)
}

fn quiet(text: &str) -> Option<Quiet> {
    let (from, to) = text.split_once('-')?;
    let (from, to) = (minutes(from)?, minutes(to)?);
    (from != to).then_some(Quiet { from, to })
}

/// The minute of the day where this host stands. `None`: the system does
/// not say. It is asked with a program, because the standard library knows
/// no time zone.
pub fn local_minute() -> Option<u16> {
    let mut date = Command::new("/bin/date");
    date.arg("+%H:%M");
    let ran = maykr_bounded::run(&mut date, None, Limit::InJob(CLOCK)).ok()?;
    (ran.code == Some(0)).then(|| minutes(&ran.stdout))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_of_the_day_is_its_minute() {
        for (text, minute) in [
            ("00:00", Some(0)),
            ("07:30", Some(450)),
            ("22:30\n", Some(1350)),
            ("23:59", Some(1439)),
            ("24:00", None),
            ("12:60", None),
            ("12", None),
            ("noon", None),
            ("", None),
        ] {
            assert_eq!(minutes(text), minute, "{text:?}");
        }
    }

    #[test]
    fn a_quiet_time_begins_with_its_first_minute_and_ends_before_its_last() {
        // Over midnight, the one maykr ships.
        let night = Plan::default().quiet;
        for (time, holds) in [
            ("22:29", false),
            ("22:30", true),
            ("00:00", true),
            ("07:29", true),
            ("07:30", false),
        ] {
            let minute = minutes(time).unwrap();
            assert_eq!(night.holds(minute), holds, "{time}");
        }
        // Within a day.
        let lunch = quiet("12:00-13:00").unwrap();
        for (time, holds) in [
            ("11:59", false),
            ("12:00", true),
            ("12:59", true),
            ("13:00", false),
            ("00:00", false),
        ] {
            let minute = minutes(time).unwrap();
            assert_eq!(lunch.holds(minute), holds, "{time}");
        }
    }
}
