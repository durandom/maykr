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
//!
//! - A bead does not say when it was made. So the time of a decision begins
//!   when the daemon first sees it in the Inbox: a ring may come late, and
//!   never early.
//! - The Inbox of every Project is read once a minute, one per turn of the
//!   daemon, and again before every ring. Only decisions ring: an agent can
//!   write a notice and a reply as it likes.
//! - Quiet hours hold a ring. At their end a decision rings once, however
//!   many of its two rings they held.
//! - What rings does so on a thread of its own: a channel that hangs costs
//!   nobody else a moment.
//! - A ring that did not arrive is no ring. It is tried again with every
//!   look, and the Slayer is told once, until a ring arrives or none is due
//!   any more.
//! - An unknown state answers nothing: an Inbox that cannot be read is no
//!   empty one, and while nobody says what time it is, it is quiet.
//!
//! When a decision was first seen and when it rang is written down in
//! `<state>/bell.json`. The Inbox alone says what waits. So the file may be
//! lost at any time: every decision that waits is new then.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;
use std::sync::mpsc::{self, TryRecvError};
use std::thread;
use std::time::Duration;

use maykr_api::{ApiError, InboxView};
use maykr_bounded::Limit;
use maykr_core::{BeadId, Bell, BellError, InboxKind, ProjectKey, Ring, Timestamp};
use serde::{Deserialize, Serialize};

use crate::backups::{Trouble, passed};
use crate::{FilesError, Home, private};

/// The name of the file in the configuration tree.
pub const BELL: &str = "bell.toml";

/// The name of the file in the state tree.
pub const RECORD: &str = "bell.json";

/// How long after a look into every Inbox the next one begins.
const EVERY: Duration = Duration::from_secs(60);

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

/// What is known of a decision that waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Seen {
    /// When the daemon first saw it.
    first: Timestamp,
    /// When it rang last.
    rang: Option<Timestamp>,
}

impl Plan {
    /// Whether a decision rings now, quiet or not. One that rang when its
    /// second ring was due already has had its last one.
    fn is_due(&self, seen: &Seen, now: Timestamp) -> bool {
        let since = |at: Timestamp| {
            let gone = at.unix_millis().saturating_sub(seen.first.unix_millis());
            Duration::from_millis(gone)
        };
        match seen.rang {
            None => since(now) >= self.after,
            Some(last) => since(last) < self.remind && since(now) >= self.remind,
        }
    }
}

/// A time, so many milliseconds before.
fn earlier(at: Timestamp, by: u64) -> Timestamp {
    Timestamp::from_unix_millis(at.unix_millis().saturating_sub(by))
}

/// The decisions that wait in one Project.
type Waiting = BTreeMap<BeadId, Seen>;

/// `<state>/bell.json`.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Record {
    projects: BTreeMap<ProjectKey, Waiting>,
    /// Why nothing rings, from the first ring that did not arrive until one
    /// does or none is due any more.
    trouble: Option<Trouble>,
}

/// What the daemon did about the bell in one turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rung {
    /// Nothing is due.
    Nothing,
    /// A ring is out, and whether it arrived is not known yet.
    Waits,
    /// One piece was done, with a line for the log when there is something
    /// to say. No line holds a text of the work.
    Did(Option<String>),
}

/// The bell, and what it has to ring for. See the head of this file.
pub struct Ringing {
    path: PathBuf,
    plan: Plan,
    minute: Box<dyn Fn() -> Option<u16>>,
    channel: String,
    rings: mpsc::Sender<Ring>,
    answers: mpsc::Receiver<Result<(), BellError>>,
    record: Record,
    /// When the last look into every Inbox was over.
    looked: Option<Timestamp>,
    /// The Projects this look still has to read, the one in hand first.
    left: VecDeque<ProjectKey>,
    /// The Projects whose Inbox could not be read the last time: the log
    /// says so once.
    unread: BTreeSet<ProjectKey>,
    /// The decisions of the one in hand whose ring did not arrive in this
    /// look.
    missed: BTreeSet<BeadId>,
    /// The decision a ring is out for.
    out: Option<(ProjectKey, BeadId)>,
    /// Told after every change on the disk.
    step: Rc<dyn Fn()>,
}

impl fmt::Debug for Ringing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ringing")
            .field("channel", &self.channel)
            .field("plan", &self.plan)
            .finish_non_exhaustive()
    }
}

impl Ringing {
    /// Rings `bell` by this plan, on a thread that ends when this value goes
    /// and the ring in hand is over. `minute` says which minute of the day
    /// it is here (`local_minute`): it is asked when a ring is due.
    pub fn new(
        home: &Home,
        plan: Plan,
        mut bell: Box<dyn Bell>,
        minute: Box<dyn Fn() -> Option<u16>>,
    ) -> Self {
        let path = home.state().join(RECORD);
        let held = fs::read_to_string(&path).ok();
        let record = held.and_then(|text| serde_json::from_str(&text).ok());
        let channel = bell.channel();
        let (rings, queue) = mpsc::channel::<Ring>();
        let (tell, answers) = mpsc::channel();
        thread::spawn(move || {
            for ring in queue {
                if tell.send(bell.ring(&ring)).is_err() {
                    return;
                }
            }
        });
        Self {
            path,
            plan,
            minute,
            channel,
            rings,
            answers,
            record: record.unwrap_or_default(),
            looked: None,
            left: VecDeque::new(),
            unread: BTreeSet::new(),
            missed: BTreeSet::new(),
            out: None,
            step: Rc::new(|| {}),
        }
    }

    /// The same, telling `step` after every change on the disk.
    #[must_use]
    pub fn telling(mut self, step: Rc<dyn Fn()>) -> Self {
        self.step = step;
        self
    }

    /// Writes the record, and says why not in the line of the log. What is
    /// held in memory goes on being right.
    fn saved(&self, line: Option<String>) -> Option<String> {
        let text = serde_json::to_vec(&self.record).map_err(std::io::Error::from);
        // A loss of the machine may cost the last ring: it rings once more.
        let written = text.and_then(|text| private::replace(&self.path, &text, false));
        (self.step)();
        let Err(error) = written else {
            return line;
        };
        let why = format!("{} cannot be written: {error}", self.path.display());
        Some(match line {
            Some(line) => format!("{line}; {why}"),
            None => why,
        })
    }

    /// Does one piece, if one is due: takes in whether a ring arrived, or
    /// reads one Inbox (`read`) and rings for the first decision in it that
    /// is due.
    pub(crate) fn turn(
        &mut self,
        now: Timestamp,
        projects: &[ProjectKey],
        read: impl FnOnce(&ProjectKey) -> Result<Vec<InboxView>, ApiError>,
    ) -> Rung {
        if let Some(out) = self.out.take() {
            let answer = match self.answers.try_recv() {
                Ok(answer) => answer,
                Err(TryRecvError::Empty) => {
                    self.out = Some(out);
                    return Rung::Waits;
                }
                Err(TryRecvError::Disconnected) => Err(BellError::Unreachable {
                    reason: "what rings has died: start the daemon again".to_owned(),
                }),
            };
            return Rung::Did(self.came_back(out, answer, now));
        }
        if self.left.is_empty() {
            if self.looked.is_some_and(|at| !passed(at, now, EVERY)) {
                return Rung::Nothing;
            }
            self.left.extend(projects.iter().cloned());
        }
        let Some(project) = self.left.front().cloned() else {
            self.looked = Some(now);
            return Rung::Nothing;
        };
        let mut line = match read(&project) {
            Ok(items) => {
                self.unread.remove(&project);
                self.take_in(&project, &items, now)
            }
            Err(error) => self.unread.insert(project.clone()).then(|| {
                let why = error.message;
                format!("the inbox of project {project} cannot be read: {why}")
            }),
        };
        // While a ring is out the Project stays in hand: its Inbox is read
        // again before the next one.
        if self.out.is_none() {
            self.left.pop_front();
            self.missed.clear();
            if self.left.is_empty() {
                self.looked = Some(now);
                line = line.or(self.end_trouble(now));
            }
        }
        Rung::Did(line)
    }

    /// Notes which decisions wait in a Project, forgets those that do not
    /// any more, and sends the ring of the first one that is due.
    fn take_in(
        &mut self,
        project: &ProjectKey,
        items: &[InboxView],
        now: Timestamp,
    ) -> Option<String> {
        let decides = |item: &&InboxView| item.kind == InboxKind::Decision;
        let before = self.record.projects.remove(project).unwrap_or_default();
        let mut waiting = Waiting::new();
        for item in items.iter().filter(decides) {
            let new = Seen {
                first: now,
                rang: None,
            };
            let mut seen = before.get(&item.bead).copied().unwrap_or(new);
            // A time to come is a clock that was set back. When it rang
            // goes back as far: what the decision has still to come, it
            // keeps.
            let back = seen.first.unix_millis().saturating_sub(now.unix_millis());
            seen.first = earlier(seen.first, back);
            seen.rang = seen.rang.map(|rang| earlier(rang, back));
            waiting.insert(item.bead.clone(), seen);
        }
        let due = items.iter().filter(decides).find(|item| {
            !self.missed.contains(&item.bead) && self.plan.is_due(&waiting[&item.bead], now)
        });
        let ring = due.map(|item| (item.bead.clone(), wording(item, waiting[&item.bead].rang)));
        let changed = waiting != before;
        if !waiting.is_empty() {
            self.record.projects.insert(project.clone(), waiting);
        }
        let line = if changed { self.saved(None) } else { None };
        let Some((bead, ring)) = ring else {
            return line;
        };
        match (self.minute)() {
            Some(minute) if self.plan.quiet.holds(minute) => line,
            Some(_) => {
                // A thread that is gone says so when it is asked.
                let _ = self.rings.send(ring);
                self.out = Some((project.clone(), bead));
                line
            }
            None => {
                let why = "the system does not say what time it is".to_owned();
                self.trouble("no ring", why, now).or(line)
            }
        }
    }

    /// Takes in what came of the ring for a decision.
    fn came_back(
        &mut self,
        (project, bead): (ProjectKey, BeadId),
        answer: Result<(), BellError>,
        now: Timestamp,
    ) -> Option<String> {
        match answer {
            Ok(()) => {
                let held = self.record.projects.get_mut(&project);
                let seen = held.and_then(|held| held.get_mut(&bead));
                let again = seen.and_then(|seen| seen.rang.replace(now)).is_some();
                self.record.trouble = None;
                let rang = if again { "rang again" } else { "rang" };
                self.saved(Some(format!("{rang} for {bead} of project {project}")))
            }
            Err(error) => {
                let what = format!("no ring for {bead} of project {project}");
                self.missed.insert(bead);
                self.trouble(&what, format!("{}: {error}", self.channel), now)
            }
        }
    }

    /// Notes why nothing rings. Gives a line for the log when that is news.
    fn trouble(&mut self, what: &str, why: String, now: Timestamp) -> Option<String> {
        let line = format!("{what}: {why}");
        match &mut self.record.trouble {
            Some(trouble) if trouble.text == why => return None,
            Some(trouble) => trouble.text = why,
            none => {
                *none = Some(Trouble {
                    since: now,
                    text: why,
                    told: false,
                });
            }
        }
        self.saved(Some(line))
    }

    /// With no ring due any more, a trouble the Slayer was told of is over:
    /// the next one is news again.
    fn end_trouble(&mut self, now: Timestamp) -> Option<String> {
        let trouble = self.record.trouble.as_ref();
        let mut waiting = self.record.projects.values().flat_map(BTreeMap::values);
        if !trouble.is_some_and(|trouble| trouble.told)
            || waiting.any(|seen| self.plan.is_due(seen, now))
        {
            return None;
        }
        self.record.trouble = None;
        self.saved(None)
    }

    /// What the Slayer has to hear and did not yet.
    pub(crate) fn untold(&self) -> Option<String> {
        let trouble = self.record.trouble.as_ref();
        let why = &trouble.filter(|trouble| !trouble.told)?.text;
        Some(format!(
            "The bell does not ring: {why}. Until it does, decisions wait here and nobody calls \
             you. The daemon tries again every minute. `maykrd ring` on its host tries the bell \
             by hand."
        ))
    }

    /// The Slayer was told. Gives the line for the log.
    pub(crate) fn told(&mut self, line: String) -> Option<String> {
        if let Some(trouble) = &mut self.record.trouble {
            trouble.told = true;
        }
        self.saved(Some(line))
    }
}

/// How much of a question a ring holds, in characters.
const QUESTION: usize = 500;

/// How much of one option, and of a recommendation.
const OPTION: usize = 100;

/// How many options it lists.
const OPTIONS: usize = 9;

/// What the Slayer reads of a decision. What an agent wrote stays on the
/// line it is put on: no line of its own can look like one of the daemon's.
/// The text says everything without the command, which is the last line.
///
/// The command carries what is recommended, when the daemon would take that
/// for an answer and the Slayer sees all of it above. Else it carries no
/// option, in the way the help of the CLI writes it: a shell does not run
/// that by mistake.
fn wording(item: &InboxView, rang: Option<Timestamp>) -> Ring {
    let bead = &item.bead;
    let mut lines = vec![format!("{bead}: {}", line_of(&item.text, QUESTION))];
    for (n, option) in (1..).zip(item.options.iter().take(OPTIONS)) {
        lines.push(format!("{n}. {}", line_of(option, OPTION)));
    }
    if let Some(more) = item.options.len().checked_sub(OPTIONS + 1) {
        lines.push(format!("and {} more", more + 1));
    }
    let recommended = item.recommendation.as_deref();
    if let Some(text) = recommended {
        lines.push(format!("Recommended: {}", line_of(text, OPTION)));
    }
    if let Some(seat) = &item.asked_by {
        lines.push(format!("Asked by {seat}."));
    }
    let ready = recommended.filter(|text| {
        let options = &item.options;
        options.iter().any(|option| option == text) && line_of(text, OPTION) == *text
    });
    let answer = match ready {
        Some(option) => format!("--option {}", word(option)),
        None if item.options.is_empty() => "--text <text>".to_owned(),
        None => "--option <option>".to_owned(),
    };
    // An id is what the work store makes of it: a word of the command all
    // the same. The key of a Project is one by its type.
    let (id, project) = (word(bead.as_str()), &item.project);
    lines.push(String::new());
    lines.push(format!("maykr answer {id} --project {project} {answer}\n"));
    let still = if rang.is_some() { "still " } else { "" };
    Ring {
        title: format!("A decision {still}waits: {bead}"),
        text: lines.join("\n"),
    }
}

/// A text of the work as part of one line, cut when it is longer than that
/// many characters.
fn line_of(text: &str, most: usize) -> String {
    let clean = strip_controls(text);
    let line = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= most {
        return line;
    }
    let cut: String = line.chars().take(most - 1).collect();
    format!("{cut}…")
}

/// A word as a POSIX shell reads it back unchanged.
fn word(text: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_./:@=+,".contains(c);
    if !text.is_empty() && text.chars().all(plain) {
        return text.to_owned();
    }
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// Whether a character turns the direction of the text around it: a command
/// with one in it is not shown as it is run.
fn turns(c: char) -> bool {
    let marks = ['\u{61c}', '\u{200e}', '\u{200f}'];
    marks.contains(&c) || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Strips what a terminal would act on: escape sequences whole, and every
/// other control character. A line break becomes a blank. From vega 1.0,
/// which let through what turns the direction.
fn strip_controls(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            match chars.next() {
                Some('[') => {
                    for x in chars.by_ref() {
                        if ('@'..='~').contains(&x) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    while let Some(x) = chars.next() {
                        if x == '\u{7}' || (x == '\u{1b}' && chars.peek() == Some(&'\\')) {
                            if x == '\u{1b}' {
                                chars.next();
                            }
                            break;
                        }
                    }
                }
                _ => {}
            }
        } else if c.is_whitespace() {
            out.push(' ');
        } else if !c.is_control() && !turns(c) {
            out.push(c);
        }
    }
    out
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

    #[test]
    fn what_a_terminal_would_act_on_is_taken_out_of_a_text() {
        for (text, clean) in [
            ("a\u{1b}[31mred\u{1b}[0m\n\u{1b}]0;title\u{7}b", "ared b"),
            (
                "a\u{1b}]8;;https://x.example\u{1b}\\link\u{1b}]8;;\u{1b}\\b",
                "alinkb",
            ),
            ("a\u{7}\u{8}\u{9b}\tb\r\nc", "a b  c"),
            // What turns the direction of a text around.
            ("a\u{202e}cb\u{202c}\u{2067}d\u{2069}\u{200f}", "acbd"),
            // Cut off in the middle of a sequence.
            ("a\u{1b}[31", "a"),
            ("a\u{1b}", "a"),
        ] {
            assert_eq!(strip_controls(text), clean, "{text:?}");
        }
    }

    #[test]
    fn an_id_with_a_mark_a_shell_acts_on_is_one_word_of_the_command() {
        // No work store of today gives such an id. The type of an id lets it
        // through.
        let item = InboxView {
            project: "widget".parse().unwrap(),
            bead: "#12;$(id)".parse().unwrap(),
            kind: InboxKind::Decision,
            text: "Keep the old API?".to_owned(),
            about: None,
            options: vec!["keep".to_owned(), "break".to_owned()],
            recommendation: Some("keep".to_owned()),
            asked_by: None,
        };
        let ring = wording(&item, None);
        let command = ring.text.lines().last().unwrap();
        assert_eq!(
            command,
            "maykr answer '#12;$(id)' --project widget --option keep"
        );
    }
}
