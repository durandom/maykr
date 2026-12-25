//! The backups of the work: made on a rhythm, kept for so many
//! generations, and shipped off the daemon's host.
//!
//! ```text
//! <state>/backups/<project>/<copy>/     one proven copy of a Project's work
//! <state>/backups/record.json           what was made and shipped, and when
//! ```
//!
//! - A copy is made of one Project at a time, in pieces that are jobs of
//!   their own between the beats. It is written beside its place, restored once and compared by
//!   whoever makes it (`Copies`), and only then moved to its name: what
//!   has a name here is a backup.
//! - A copy is named by the time it was made (`20261224T101500123Z`), so a
//!   daemon with a new state tree never names a copy as an old one did.
//! - Shipping is behind `maykr_core::Shipping`, and on a thread of its own
//!   (`Carry`): a mount that hangs holds up no beat and no request.
//! - What fails is written into the record, told to the Slayer once, and
//!   tried again on the rhythm. It never stops the daemon. When it has
//!   gone well again, the next failure is told anew.
//! - Before the tool that holds the work is changed, every Project is
//!   copied and shipped at once (`make_all`), and there it does stop
//!   something: without a backup that left the host the tool is not
//!   changed.
//!
//! At the target only copies are removed that this record says were
//! shipped from here.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use maykr_core::{Backup, BackupError, ProjectKey, Shipping, Timestamp};
use serde::{Deserialize, Serialize};

use crate::private;
use crate::ship_dir::{clear, copies, make_dir, retire, sync_tree};
use crate::utc;

/// The name of the record beside the copies.
pub const RECORD: &str = "record.json";

const FORMAT: u32 = 1;

/// How long a copy may be on its way before the target counts as one that
/// cannot be reached.
pub const ON_ITS_WAY: Duration = Duration::from_secs(600);

/// How long an upgrade waits for one copy to reach the target.
pub const BEFORE_AN_UPGRADE: Duration = Duration::from_secs(120);

/// How long one piece of an upgrade waits for a copy to arrive before the
/// requests get their turn.
const LOOK: Duration = Duration::from_millis(100);

/// How often a copy of each Project is made, and how many are kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    pub every: Duration,
    /// The generations kept of each Project, here and at the target.
    pub keep: usize,
}

impl Default for Plan {
    /// Four a day, kept for a week.
    fn default() -> Self {
        Self {
            every: Duration::from_secs(6 * 3600),
            keep: 28,
        }
    }
}

/// Makes the copies: what the adapter of the work store does.
pub trait Copies {
    /// The Projects that have work to copy.
    fn projects(&self) -> Result<Vec<ProjectKey>, String>;

    /// Copies the work of a Project into `to`, where nothing is yet, then
    /// restores the copy into a throwaway place and compares it with the
    /// work. Only a copy that restores to the same work is well made.
    fn copy(&mut self, project: &ProjectKey, to: &Path) -> Result<(), String>;

    /// The same in pieces, for a daemon others wait for: does one and says
    /// whether it was the last. The copy holds the work as it was at the
    /// first piece, whatever is written to it afterwards. After an error,
    /// or for another place, the next call begins anew. Where nothing says
    /// otherwise there is one piece.
    fn copy_piece(&mut self, project: &ProjectKey, to: &Path) -> Result<bool, String> {
        self.copy(project, to).map(|()| true)
    }
}

// The record.

/// One copy, and when it got to where it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Copy {
    pub name: String,
    pub at: Timestamp,
}

/// Something that goes wrong since a while.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trouble {
    pub since: Timestamp,
    pub text: String,
    /// Whether it lies in the Slayer's Inbox.
    pub told: bool,
}

/// What is known of the backups of one Project.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    /// The last good copy on the daemon's host.
    pub made: Option<Copy>,
    /// The last copy that arrived at the target.
    pub shipped: Option<Copy>,
    /// When a copy was last tried, whatever came of it.
    pub tried: Option<Timestamp>,
    /// Every copy at the target that was shipped from here.
    #[serde(default)]
    pub at_target: BTreeSet<String>,
    /// Why no copy can be made, while none can.
    pub trouble: Option<Trouble>,
}

/// The record of the backups.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    format: u32,
    pub projects: BTreeMap<ProjectKey, Kept>,
    /// Why copies do not reach the target, while they do not. One target,
    /// one trouble, however many Projects it holds up.
    pub target: Option<Trouble>,
    /// The Projects whose last copy did not reach it.
    #[serde(default)]
    pub held_up: BTreeSet<ProjectKey>,
    /// What else the Slayer must hear and has not been told yet.
    #[serde(default)]
    pub news: Vec<String>,
}

impl Default for Record {
    fn default() -> Self {
        Self {
            format: FORMAT,
            projects: BTreeMap::new(),
            target: None,
            held_up: BTreeSet::new(),
            news: Vec::new(),
        }
    }
}

impl Record {
    /// Reads the record in a directory of backups. Without one nothing was
    /// ever made. One that cannot be read is an error with the reason.
    pub fn read(dir: &Path) -> Result<Self, String> {
        let path = dir.join(RECORD);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(format!("{} cannot be read: {error}", path.display())),
        };
        let record: Self = serde_json::from_str(&text)
            .map_err(|error| format!("{} is no record of backups: {error}", path.display()))?;
        if record.format != FORMAT {
            return Err(format!(
                "{} has the form {}, this daemon reads {FORMAT}",
                path.display(),
                record.format
            ));
        }
        Ok(record)
    }
}

// The way to the target.

/// One copy to bring to the target, and the older ones to remove there
/// afterwards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub project: ProjectKey,
    pub name: String,
    pub from: PathBuf,
    pub remove: Vec<String>,
}

/// What came of a job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    pub project: ProjectKey,
    pub name: String,
    pub shipped: Result<(), String>,
    /// The older copies that are gone from the target.
    pub removed: Vec<String>,
}

impl Job {
    /// Does it. `step` is told after every change of the target. An older
    /// copy is removed only once the new one is there; one that cannot be
    /// removed is left for the next job.
    pub fn carry(self, target: &mut dyn Shipping, step: &mut dyn FnMut()) -> Done {
        let shipped = target.ship(&self.project, &self.name, &self.from);
        let mut removed = Vec::new();
        if shipped.is_ok() {
            step();
            for name in self.remove {
                if target.remove(&self.project, &name).is_ok() {
                    step();
                    removed.push(name);
                }
            }
        }
        Done {
            project: self.project,
            name: self.name,
            shipped: shipped.map_err(|error| error.to_string()),
            removed,
        }
    }
}

/// Who carries the jobs to the target. One at a time: the next is started
/// only after the one before was reported done.
pub trait Carry {
    fn target(&self) -> String;

    fn start(&mut self, job: Job);

    /// What came of the job that was started, waiting for it at most this
    /// long. `None`: it is not done.
    fn done(&mut self, wait: Duration) -> Option<Done>;
}

/// Carries on the thread of whoever asks: for a target that answers at
/// once, as the one of a test does.
pub struct Inline {
    target: Box<dyn Shipping>,
    done: Option<Done>,
}

impl fmt::Debug for Inline {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Inline({})", self.target.target())
    }
}

impl Inline {
    pub fn new(target: Box<dyn Shipping>) -> Self {
        Self { target, done: None }
    }
}

impl Carry for Inline {
    fn target(&self) -> String {
        self.target.target()
    }

    fn start(&mut self, job: Job) {
        self.done = Some(job.carry(&mut *self.target, &mut || {}));
    }

    fn done(&mut self, _: Duration) -> Option<Done> {
        self.done.take()
    }
}

/// Carries on a thread of its own, which ends when this value goes and its
/// last job is done.
#[derive(Debug)]
pub struct Courier {
    target: String,
    jobs: mpsc::Sender<Job>,
    done: mpsc::Receiver<Done>,
}

impl Courier {
    pub fn new(mut target: Box<dyn Shipping>) -> Self {
        let name = target.target();
        let (jobs, queue) = mpsc::channel::<Job>();
        let (tell, done) = mpsc::channel();
        thread::spawn(move || {
            for job in queue {
                if tell.send(job.carry(&mut *target, &mut || {})).is_err() {
                    return;
                }
            }
        });
        Self {
            target: name,
            jobs,
            done,
        }
    }
}

impl Carry for Courier {
    fn target(&self) -> String {
        self.target.clone()
    }

    fn start(&mut self, job: Job) {
        // A thread that is gone reports nothing: the job counts as one
        // that never arrives.
        let _ = self.jobs.send(job);
    }

    fn done(&mut self, wait: Duration) -> Option<Done> {
        self.done.recv_timeout(wait).ok()
    }
}

// The backups.

/// A job on its way.
#[derive(Debug)]
struct OnItsWay {
    project: ProjectKey,
    name: String,
    since: Timestamp,
    /// It was reported as one that does not arrive.
    late: bool,
}

/// A copy that is being made, in pieces.
#[derive(Debug)]
struct Making {
    project: ProjectKey,
    name: String,
}

/// The copies before an upgrade, as far as they are.
#[derive(Debug)]
struct BeforeIt {
    left: VecDeque<ProjectKey>,
    names: Vec<String>,
    /// How long the copy on its way was waited for.
    waited: Duration,
}

/// What the Slayer has to be told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub about: About,
    pub text: String,
}

/// What a notice is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum About {
    /// The copies of one Project.
    Project(ProjectKey),
    /// The target.
    Target,
    /// Something else that happened.
    News,
}

/// See the head of this file.
pub struct Backups {
    dir: PathBuf,
    plan: Plan,
    copies: Box<dyn Copies>,
    carrier: Option<Box<dyn Carry>>,
    /// Told after every change this makes on the disk: a test dies there.
    step: Rc<dyn Fn()>,
    to_disk: bool,
    record: Record,
    on_its_way: Option<OnItsWay>,
    making: Option<Making>,
    before_it: Option<BeforeIt>,
    /// The copy of each Project that last failed to arrive, and when. A
    /// daemon that is started again tries at once.
    not_arrived: BTreeMap<ProjectKey, Copy>,
    now: Timestamp,
}

impl fmt::Debug for Backups {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Backups")
            .field("dir", &self.dir)
            .field("plan", &self.plan)
            .field("target", &self.target())
            .finish_non_exhaustive()
    }
}

/// Whether so much time has passed. A clock that was set back makes
/// nothing wait for it.
pub(crate) fn passed(since: Timestamp, now: Timestamp, span: Duration) -> bool {
    let gone = now.unix_millis().checked_sub(since.unix_millis());
    gone.is_none_or(|gone| u128::from(gone) >= span.as_millis())
}

/// The name of a copy made at a time.
fn name_at(at: Timestamp) -> String {
    let millis = at.unix_millis();
    let plain: String = utc(millis)
        .chars()
        .filter(|c| !"-:Z".contains(*c))
        .collect();
    format!("{plain}{:03}Z", millis % 1000)
}

impl Backups {
    /// The backups in this directory. What was recorded before is taken
    /// up; a record that cannot be read is put aside, and the Slayer is
    /// told: that the copies are made goes before what is known of them.
    pub fn new(dir: impl Into<PathBuf>, plan: Plan, copies: Box<dyn Copies>) -> Self {
        let dir = dir.into();
        let record = Record::read(&dir).unwrap_or_else(|reason| {
            let aside = dir.join(format!("{RECORD}.unreadable"));
            let _ = fs::rename(dir.join(RECORD), &aside);
            Record {
                news: vec![format!(
                    "The record of the backups was not used and lies in {} now: {reason}. The \
                     backups go on; copies at the target from before are not removed by the \
                     daemon any more.",
                    aside.display()
                )],
                ..Record::default()
            }
        });
        Self {
            dir,
            plan,
            copies,
            carrier: None,
            step: Rc::new(|| {}),
            to_disk: true,
            record,
            on_its_way: None,
            making: None,
            before_it: None,
            not_arrived: BTreeMap::new(),
            now: Timestamp::from_unix_millis(0),
        }
    }

    /// The same, shipping every copy to a target.
    #[must_use]
    pub fn shipping(mut self, carrier: Box<dyn Carry>) -> Self {
        self.carrier = Some(carrier);
        self
    }

    /// The same, telling `step` after every change on the disk.
    #[must_use]
    pub fn telling(mut self, step: Rc<dyn Fn()>) -> Self {
        self.step = step;
        self
    }

    /// The same, whose writes do not wait for the disk: for the tests,
    /// which kill the daemon and never the machine.
    #[must_use]
    pub fn not_waiting_for_the_disk(mut self) -> Self {
        self.to_disk = false;
        self
    }

    pub const fn record(&self) -> &Record {
        &self.record
    }

    pub fn target(&self) -> Option<String> {
        self.carrier.as_ref().map(|carrier| carrier.target())
    }

    /// Where a copy lies.
    pub fn place(&self, project: &ProjectKey, name: &str) -> PathBuf {
        self.home(project).join(name)
    }

    fn home(&self, project: &ProjectKey) -> PathBuf {
        self.dir.join(project.as_str())
    }

    /// The daemon's clock, for what is made without being given a time.
    pub const fn at(&mut self, now: Timestamp) {
        self.now = now;
    }

    fn save(&self) -> Result<(), String> {
        let text = serde_json::to_vec(&self.record).map_err(|error| error.to_string())?;
        private::replace(&self.dir.join(RECORD), &text, self.to_disk)
            .map_err(|error| format!("the record of the backups cannot be written: {error}"))?;
        (self.step)();
        Ok(())
    }

    /// Saves, and says why not in the line of the log. What is held in
    /// memory goes on being right.
    fn saved(&self, line: String) -> String {
        match self.save() {
            Ok(()) => line,
            Err(error) => format!("{line}; {error}"),
        }
    }

    /// One job at most: looks after the copy that is on its way, or sends
    /// one, or does one piece of the copy that is due longest. Gives a line for the
    /// log, or `None` when there was nothing to do.
    pub fn turn(&mut self, now: Timestamp, projects: &[ProjectKey]) -> Option<String> {
        self.now = now;
        if let Some(done) = self.arrived(Duration::ZERO) {
            return Some(self.settle(done));
        }
        if let Some(line) = self.late() {
            return Some(line);
        }
        if self.on_its_way.is_none()
            && let Some(project) = projects.iter().find(|project| self.must_ship(project))
        {
            let project = project.clone();
            return Some(self.send(&project));
        }
        if let Some(making) = &self.making {
            let project = making.project.clone();
            return Some(self.line_of(&project));
        }
        let due = projects
            .iter()
            .filter_map(|project| {
                let tried = self
                    .record
                    .projects
                    .get(project)
                    .and_then(|kept| kept.tried);
                let due = tried.is_none_or(|tried| passed(tried, now, self.plan.every));
                due.then_some((tried, project))
            })
            .min()?;
        let project = due.1.clone();
        Some(self.line_of(&project))
    }

    /// Does one piece of a copy and says so.
    fn line_of(&mut self, project: &ProjectKey) -> String {
        match self.make_piece(project) {
            None => format!("project {project}: a backup is being made"),
            Some(Ok(name)) => {
                format!("project {project}: the backup {name} was made and restored once")
            }
            Some(Err(reason)) => format!("project {project}: no backup: {reason}"),
        }
    }

    /// Does one piece of a copy of a Project's work; with the last one the
    /// oldest copies go. `None`: there is more to do.
    fn make_piece(&mut self, project: &ProjectKey) -> Option<Result<String, String>> {
        let made = self.copy_piece(project).transpose()?;
        self.making = None;
        Some(self.made(project, made))
    }

    /// Records what came of a copy.
    fn made(
        &mut self,
        project: &ProjectKey,
        made: Result<String, String>,
    ) -> Result<String, String> {
        let now = self.now;
        let kept = self.record.projects.entry(project.clone()).or_default();
        kept.tried = Some(now);
        match made {
            Ok(name) => {
                kept.made = Some(Copy {
                    name: name.clone(),
                    at: now,
                });
                kept.trouble = None;
                self.save()?;
                self.let_go(project, &name);
                Ok(name)
            }
            Err(reason) => {
                let last = kept.made.as_ref().map_or_else(
                    || "There is none yet.".to_owned(),
                    |last| format!("The last good one is from {}.", utc(last.at.unix_millis())),
                );
                if kept.trouble.is_none() {
                    kept.trouble = Some(Trouble {
                        since: now,
                        text: format!(
                            "The work of project {project} cannot be backed up: {reason}. {last} \
                             It is tried again on the rhythm."
                        ),
                        told: false,
                    });
                }
                let _ = self.save();
                Err(reason)
            }
        }
    }

    /// Begins a copy, or goes on with the one in hand. Gives its name when
    /// it has its place.
    fn copy_piece(&mut self, project: &ProjectKey) -> Result<Option<String>, String> {
        let home = self.home(project);
        let failed =
            |error: std::io::Error| format!("{} cannot be written: {error}", home.display());
        let name = match self.making.take() {
            Some(making) if making.project == *project => making.name,
            _ => self.begin_copy(&home).map_err(failed)?,
        };
        let part = home.join(format!(".{name}.part"));
        let made = self.copies.copy_piece(project, &part).and_then(|done| {
            if !done {
                return Ok(false);
            }
            (self.step)();
            if self.to_disk {
                sync_tree(&part).map_err(failed)?;
            }
            fs::rename(&part, home.join(&name)).map_err(failed)?;
            Ok(true)
        });
        match made {
            Ok(true) => {
                (self.step)();
                Ok(Some(name))
            }
            Ok(false) => {
                let project = project.clone();
                self.making = Some(Making { project, name });
                Ok(None)
            }
            Err(reason) => {
                let _ = clear(&part);
                Err(reason)
            }
        }
    }

    /// The place of a new copy, and its name.
    fn begin_copy(&self, home: &Path) -> std::io::Result<String> {
        make_dir(home)?;
        // What a daemon that died left half made, or an upgrade that did
        // not wait for the copy in hand.
        for entry in fs::read_dir(home)?.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') && (name.ends_with(".part") || name.ends_with(".gone")) {
                clear(&entry.path())?;
            }
        }
        // Two copies in one thousandth of a second, or a clock that was
        // set back onto one: the next free name.
        let mut at = self.now.unix_millis();
        while home.join(name_at(Timestamp::from_unix_millis(at))).exists() {
            at += 1;
        }
        Ok(name_at(Timestamp::from_unix_millis(at)))
    }

    /// Removes the oldest copies of a Project beyond the number kept. The
    /// last good one and the one on its way stay, whatever their names.
    fn let_go(&self, project: &ProjectKey, last: &str) {
        let home = self.home(project);
        let held = copies(&home).unwrap_or_default();
        let over = held.len().saturating_sub(self.plan.keep.max(1));
        let on_its_way = |name: &str| {
            self.on_its_way
                .as_ref()
                .is_some_and(|sent| sent.project == *project && sent.name == name)
        };
        let old = held
            .iter()
            .filter(|name| *name != last && !on_its_way(name));
        for name in old.take(over) {
            // One that cannot be removed now is among the oldest next time.
            if retire(&home, name).is_ok() {
                (self.step)();
            }
        }
    }

    /// Whether the last good copy of a Project is still to be sent, and
    /// was not tried a short time ago.
    fn must_ship(&self, project: &ProjectKey) -> bool {
        if self.carrier.is_none() {
            return false;
        }
        let Some(kept) = self.record.projects.get(project) else {
            return false;
        };
        let Some(made) = &kept.made else {
            return false;
        };
        let there = kept
            .shipped
            .as_ref()
            .is_some_and(|there| there.name == made.name);
        let failed = self.not_arrived.get(project);
        !there
            && failed.is_none_or(|failed| {
                failed.name != made.name || passed(failed.at, self.now, self.plan.every)
            })
    }

    /// Sends the last good copy of a Project on its way.
    fn send(&mut self, project: &ProjectKey) -> String {
        let place = self.home(project);
        let made = self
            .record
            .projects
            .get(project)
            .and_then(|kept| kept.made.as_ref());
        let (Some(carrier), Some(made)) = (&mut self.carrier, made) else {
            return format!("project {project}: nothing to ship");
        };
        let name = made.name.clone();
        let mut there = self.record.projects[project].at_target.clone();
        there.remove(&name);
        let over = (there.len() + 1).saturating_sub(self.plan.keep.max(1));
        let job = Job {
            project: project.clone(),
            from: place.join(&name),
            name: name.clone(),
            remove: there.into_iter().take(over).collect(),
        };
        self.on_its_way = Some(OnItsWay {
            project: project.clone(),
            name: name.clone(),
            since: self.now,
            late: false,
        });
        let line = format!(
            "project {project}: the backup {name} is on its way to {}",
            carrier.target()
        );
        carrier.start(job);
        line
    }

    fn arrived(&mut self, wait: Duration) -> Option<Done> {
        self.on_its_way.as_ref()?;
        let done = self.carrier.as_mut()?.done(wait)?;
        self.on_its_way = None;
        Some(done)
    }

    /// Reports a copy that has been on its way for too long, once.
    fn late(&mut self) -> Option<String> {
        let sent = self.on_its_way.as_mut()?;
        if sent.late || !passed(sent.since, self.now, ON_ITS_WAY) {
            return None;
        }
        sent.late = true;
        let project = sent.project.clone();
        let reason = format!(
            "a copy is on its way for {} s and does not arrive",
            ON_ITS_WAY.as_secs()
        );
        Some(self.held_up(&project, &reason))
    }

    /// Records that a Project's copy did not reach the target.
    fn held_up(&mut self, project: &ProjectKey, reason: &str) -> String {
        let target = self.target().unwrap_or_default();
        self.record.held_up.insert(project.clone());
        if self.record.target.is_none() {
            self.record.target = Some(Trouble {
                since: self.now,
                text: format!(
                    "The backups do not reach their target {target}: {reason}. They are made on \
                     the daemon's own host and go nowhere else until it is reached; that is tried \
                     again on the rhythm. `maykrd check` says how old the last one there is."
                ),
                told: false,
            });
        }
        self.saved(format!(
            "project {project}: the backup did not reach {target}: {reason}"
        ))
    }

    fn settle(&mut self, done: Done) -> String {
        let Done {
            project,
            name,
            shipped,
            removed,
        } = done;
        if let Err(reason) = shipped {
            let failed = Copy { name, at: self.now };
            self.not_arrived.insert(project.clone(), failed);
            return self.held_up(&project, &reason);
        }
        self.not_arrived.remove(&project);
        let kept = self.record.projects.entry(project.clone()).or_default();
        kept.at_target.insert(name.clone());
        for old in &removed {
            kept.at_target.remove(old);
        }
        kept.shipped = Some(Copy {
            name: name.clone(),
            at: self.now,
        });
        self.record.held_up.remove(&project);
        if self.record.held_up.is_empty() {
            self.record.target = None;
        }
        let target = self.target().unwrap_or_default();
        self.saved(format!(
            "project {project}: the backup {name} is at {target}"
        ))
    }

    /// Copies the work of every Project now, ships every copy and waits
    /// for it. Gives the backup in words, or why there is none: one
    /// Project that cannot be copied, or a target that does not take a
    /// copy, is no backup.
    pub fn make_all(&mut self) -> Result<String, String> {
        self.before_it = None;
        loop {
            if let Some(name) = self.make_all_piece()? {
                return Ok(name);
            }
        }
    }

    /// The same in pieces: does one, and gives the backup with the last.
    /// After an error the next call begins anew.
    pub fn make_all_piece(&mut self) -> Result<Option<String>, String> {
        let mut at = match self.before_it.take() {
            Some(at) => at,
            None => {
                // A copy on the rhythm that is half made holds older work.
                self.making = None;
                BeforeIt {
                    left: self.copies.projects()?.into(),
                    names: Vec::new(),
                    waited: Duration::ZERO,
                }
            }
        };
        let more = self.towards_all(&mut at)?;
        if more {
            self.before_it = Some(at);
            return Ok(None);
        }
        let shipped = self
            .target()
            .map_or_else(String::new, |target| format!(", shipped to {target}"));
        Ok(Some(format!("{}{shipped}", at.names.join(" "))))
    }

    /// One piece of `make_all`. Gives whether there is more to do.
    fn towards_all(&mut self, at: &mut BeforeIt) -> Result<bool, String> {
        if let Some(sent) = &self.on_its_way {
            let project = sent.project.clone();
            // One of an earlier round, or one of these.
            let ours = at.names.last() == Some(&format!("{project}/{}", sent.name));
            let Some(done) = self.arrived(LOOK) else {
                at.waited += LOOK;
                if at.waited < BEFORE_AN_UPGRADE {
                    return Ok(true);
                }
                if !ours {
                    return Err("the target still has an earlier copy in hand".to_owned());
                }
                let reason = format!("it did not answer within {} s", BEFORE_AN_UPGRADE.as_secs());
                return Err(self.held_up(&project, &reason));
            };
            at.waited = Duration::ZERO;
            let failed = done.shipped.is_err();
            let line = self.settle(done);
            if failed && ours {
                return Err(line);
            }
            return Ok(!at.left.is_empty());
        }
        let Some(project) = at.left.front().cloned() else {
            return Ok(false);
        };
        let Some(made) = self.make_piece(&project) else {
            return Ok(true);
        };
        let name = made.map_err(|reason| format!("project {project}: {reason}"))?;
        at.left.pop_front();
        at.names.push(format!("{project}/{name}"));
        if self.carrier.is_some() {
            self.send(&project);
            return Ok(true);
        }
        Ok(!at.left.is_empty())
    }

    // What the Slayer hears.

    /// Keeps something the Slayer must hear until it was told.
    pub fn add_news(&mut self, text: impl Into<String>) -> Result<(), String> {
        let text = text.into();
        if self.record.news.contains(&text) {
            return Ok(());
        }
        self.record.news.push(text);
        self.save()
    }

    /// Everything the Slayer has not been told yet.
    pub fn untold(&self) -> Vec<Notice> {
        let new = |trouble: &&Trouble| !trouble.told;
        let mut notices = Vec::new();
        for (project, kept) in &self.record.projects {
            if let Some(trouble) = kept.trouble.as_ref().filter(new) {
                notices.push(Notice {
                    about: About::Project(project.clone()),
                    text: trouble.text.clone(),
                });
            }
        }
        if let Some(trouble) = self.record.target.as_ref().filter(new) {
            notices.push(Notice {
                about: About::Target,
                text: trouble.text.clone(),
            });
        }
        notices.extend(self.record.news.iter().map(|text| Notice {
            about: About::News,
            text: text.clone(),
        }));
        notices
    }

    /// The notice lies in the Slayer's Inbox: it is not given again.
    pub fn told(&mut self, notice: &Notice) -> Result<(), String> {
        let tell = |trouble: &mut Option<Trouble>| {
            if let Some(trouble) = trouble.as_mut().filter(|t| t.text == notice.text) {
                trouble.told = true;
            }
        };
        match &notice.about {
            About::Project(project) => {
                if let Some(kept) = self.record.projects.get_mut(project) {
                    tell(&mut kept.trouble);
                }
            }
            About::Target => tell(&mut self.record.target),
            About::News => self.record.news.retain(|text| *text != notice.text),
        }
        self.save()
    }
}

/// The backups as the tool manager asks for one before it changes the tool
/// that holds the work: every Project copied, proven and shipped.
#[derive(Debug, Clone)]
pub struct BeforeAnUpgrade {
    backups: Rc<RefCell<Backups>>,
    last: Option<String>,
}

impl BeforeAnUpgrade {
    pub const fn new(backups: Rc<RefCell<Backups>>) -> Self {
        Self {
            backups,
            last: None,
        }
    }
}

impl Backup for BeforeAnUpgrade {
    fn take(&mut self) -> Result<String, BackupError> {
        self.last = None;
        let made = self.backups.borrow_mut().make_all();
        let name = made.map_err(|reason| BackupError::Failed { reason })?;
        self.last = Some(name.clone());
        Ok(name)
    }

    fn take_piece(&mut self) -> Result<Option<String>, BackupError> {
        self.last = None;
        let made = self.backups.borrow_mut().make_all_piece();
        self.last = made.map_err(|reason| BackupError::Failed { reason })?;
        Ok(self.last.clone())
    }

    /// Every copy was restored and compared when it was made, and nothing
    /// was written since: only the one just taken is known to be good.
    fn verify(&self, backup: &str) -> Result<(), BackupError> {
        if self.last.as_deref() == Some(backup) {
            return Ok(());
        }
        Err(BackupError::NotRestorable {
            backup: backup.to_owned(),
            reason: "it is not the one that was just made".to_owned(),
        })
    }
}
