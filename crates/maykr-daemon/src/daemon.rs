//! The daemon, one turn at a time: it answers a request, or it gives one
//! Project its beat.
//!
//! This is the whole of what the process does between two looks at its
//! queue, generic over the facades and handed the time. It holds the API
//! and, beside it, only when each Project was last beaten, which ones a
//! request has written to since, and what the Slayer is still to be told
//! or was. None of it matters after a restart: a daemon that is built anew
//! beats every Project at once, and the engine below finds in the ledger
//! and the work store where it stood.
//!
//! One Project is beaten per turn. So a request never waits for more
//! than the turn in hand, whichever Project that turn is for, and a
//! Project that cannot be opened costs its own turn and no other's.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::Duration;

use maykr_api::{
    Answer, Api, Beaten, Credentials, ErrorCode, JOB, Projects, Request, SlayerProof, Tokens, Verb,
};
use maykr_bounded::Job;
use maykr_core::{ArenaName, Incident, ProjectKey, Timestamp};
use maykr_engine::{Alarmed, Step};

use crate::alarms::{Alarms, Next};
use crate::away::Contacts;
use crate::backups::{About, Backups};
use crate::bell::{Ringing, Rung};
use crate::refusals::Refusals;

/// How long a Project waits for its next beat when nobody writes to it,
/// unless the daemon's own file says otherwise.
pub const DEFAULT_RHYTHM: Duration = Duration::from_secs(2);

/// Work of the house: it looks for itself whether something is due.
pub trait Chore: std::fmt::Debug {
    /// Does at most one piece of it, and gives a line for the log when
    /// there is something to say.
    fn turn(&mut self, now: Timestamp) -> Option<String>;
}

/// See the head of this file.
#[derive(Debug)]
pub struct Daemon<P, T, V> {
    api: Api<P, T, V>,
    rhythm: Duration,
    /// When each Project was last beaten by this process.
    beaten: BTreeMap<ProjectKey, Timestamp>,
    /// The Projects a request has written to since their last beat.
    stirred: BTreeSet<ProjectKey>,
    /// The backups of the work, when they are kept.
    backups: Option<Rc<RefCell<Backups>>>,
    /// The Arenas on other hosts, as far as they are watched.
    contacts: Option<Contacts>,
    /// The Arenas that do not list their sessions.
    refusals: Refusals,
    /// When the Slayer was last to be told something and could not be.
    not_told: Option<Timestamp>,
    chores: Vec<Box<dyn Chore>>,
    /// When the onboarding sessions were last looked after.
    tended: Option<Timestamp>,
    /// The intake of the pager, when one is asked.
    alarms: Option<Alarms>,
    /// What rings the Slayer, when something does.
    bell: Option<Ringing>,
}

/// How long the daemon waits before it tries again to tell the Slayer
/// something no Project took.
const TELL_AGAIN: Duration = Duration::from_secs(60);

/// What one turn did: the beat of one Project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub project: ProjectKey,
    /// What its pump and its tick did, or why neither ran.
    pub beaten: Beaten,
    /// How many session tokens died because their session is gone.
    pub tokens_killed: u32,
    /// Its time was over before it was through: the next one goes on.
    pub cut: bool,
}

/// What the daemon did about the incidents at the pager in one turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heeded {
    /// Nothing is due.
    Nothing,
    /// The pager is asked and has not answered yet.
    Waits,
    /// One piece was done, with a line for the log when there is something
    /// to say. No line holds a text of the pager.
    Did(Option<String>),
}

impl<P: Projects, T: Tokens, V: SlayerProof> Daemon<P, T, V> {
    /// A daemon over this API that beats every Project once per `rhythm`,
    /// and at once after a request wrote to it.
    pub fn new(api: Api<P, T, V>, rhythm: Duration) -> Self {
        Self {
            api,
            rhythm,
            beaten: BTreeMap::new(),
            stirred: BTreeSet::new(),
            backups: None,
            contacts: None,
            refusals: Refusals::default(),
            not_told: None,
            chores: Vec::new(),
            tended: None,
            alarms: None,
            bell: None,
        }
    }

    /// The same daemon, keeping these backups. Whoever changes the tool
    /// that holds the work has a hand on them too (`BeforeAnUpgrade`).
    #[must_use]
    pub fn with_backups(mut self, backups: Rc<RefCell<Backups>>) -> Self {
        self.backups = Some(backups);
        self
    }

    /// The same daemon, doing this chore, too, between two beats.
    #[must_use]
    pub fn with_chore(mut self, chore: Box<dyn Chore>) -> Self {
        self.chores.push(chore);
        self
    }

    /// What the daemon does between two beats: once per rhythm a look
    /// after the onboarding sessions, which belong to no Project and so to
    /// no beat, and one piece of the first chore that has something to say.
    pub fn tidy(&mut self, now: Timestamp) -> Option<String> {
        let _job = Job::begin(JOB);
        let due = self.tended.is_none_or(|last| {
            let since = now.unix_millis().saturating_sub(last.unix_millis());
            u128::from(since) >= self.rhythm.as_millis()
        });
        if due {
            self.tended = Some(now);
            if let Some(line) = self.api.tend_onboardings(now) {
                return Some(line);
            }
        }
        self.chores.iter_mut().find_map(|chore| chore.turn(now))
    }

    /// The same daemon, looking after these Arenas on other hosts.
    #[must_use]
    pub fn with_contacts(mut self, contacts: Contacts) -> Self {
        self.contacts = Some(contacts);
        self
    }

    /// Whether the Slayer could not be told something a short time ago.
    fn tells_later(&self, now: Timestamp) -> bool {
        self.not_told.is_some_and(|at| {
            let gone = now.unix_millis().checked_sub(at.unix_millis());
            gone.is_some_and(|gone| u128::from(gone) < TELL_AGAIN.as_millis())
        })
    }

    /// One look at the Arenas on other hosts, if one is due
    /// (`Contacts::turn`), and what the Slayer has to hear of every Arena:
    /// that it is away, or why it lists no sessions. Gives a line for the
    /// log.
    pub fn look(&mut self, now: Timestamp) -> Option<String> {
        let _job = Job::begin(JOB);
        let contacts = self.contacts.clone();
        let mut lines: Vec<String> = contacts.iter().filter_map(Contacts::turn).collect();
        if !self.tells_later(now) {
            if let Some(contacts) = contacts {
                for (arena, text) in contacts.untold() {
                    if self.tells(&arena, &text, now, &mut lines) {
                        contacts.told(&arena);
                    }
                }
            }
            for refusal in self.refusals.untold(now) {
                if self.tells(&refusal.arena, &refusal.notice(), now, &mut lines) {
                    self.refusals.told(refusal);
                }
            }
        }
        (!lines.is_empty()).then(|| lines.join("; "))
    }

    /// Tells the Slayer something of an Arena, and the log whether he has
    /// it. Gives that, too.
    fn tells(
        &mut self,
        arena: &ArenaName,
        text: &str,
        now: Timestamp,
        lines: &mut Vec<String>,
    ) -> bool {
        let told = self.api.tell(None, text, now);
        lines.push(match &told {
            Ok(()) => format!("arena {arena}: the Slayer was told"),
            Err(error) => {
                self.not_told = Some(now);
                let why = &error.message;
                format!("arena {arena}: the Slayer cannot be told: {why}")
            }
        });
        told.is_ok()
    }

    /// One job of the backups, if one is due (`Backups::turn`), and what
    /// the Slayer has to hear of them into their Inbox. Gives a line for
    /// the log, or `None` when nothing was done. Nothing that goes wrong
    /// here stops the daemon or a beat.
    pub fn keep(&mut self, now: Timestamp) -> Option<String> {
        let _job = Job::begin(JOB);
        let backups = Rc::clone(self.backups.as_ref()?);
        let mut backups = backups.borrow_mut();
        // Projects that cannot be listed now are listed the next time.
        let projects = self.api.projects().unwrap_or_default();
        let done = backups.turn(now, &projects);
        let untold = if self.tells_later(now) {
            Vec::new()
        } else {
            backups.untold()
        };
        let mut lines: Vec<String> = done.into_iter().collect();
        for notice in untold {
            let about = match &notice.about {
                About::Project(project) => Some(project),
                About::Target | About::News => None,
            };
            let told = self.api.tell(about, &notice.text, now);
            match told.map_err(|error| error.message) {
                Ok(()) => {
                    self.not_told = None;
                    lines.push(format!("the Slayer was told: {}", notice.text));
                    // One that is not marked is told again, and the Inbox
                    // does not take the same text twice.
                    lines.extend(backups.told(&notice).err());
                }
                Err(reason) => {
                    self.not_told = Some(now);
                    lines.push(format!(
                        "the Slayer cannot be told: {reason}: {}",
                        notice.text
                    ));
                    break;
                }
            }
        }
        (!lines.is_empty()).then(|| lines.join("; "))
    }

    /// The same daemon, writing down the incidents at a pager.
    #[must_use]
    pub fn with_alarms(mut self, alarms: Alarms) -> Self {
        self.alarms = Some(alarms);
        self
    }

    /// One piece of the intake, if one is due: a word to the Slayer, the
    /// read of one Project before a look, or one incident after it. Nothing
    /// that goes wrong here stops the daemon or a beat.
    pub fn heed(&mut self, now: Timestamp) -> Heeded {
        let tells = !self.tells_later(now);
        let Some(alarms) = &mut self.alarms else {
            return Heeded::Nothing;
        };
        let _job = Job::begin(JOB);
        if tells && let Some(text) = alarms.untold() {
            return Heeded::Did(Some(match self.api.tell(None, &text, now) {
                Ok(()) => {
                    alarms.told(&text);
                    format!("the Slayer was told: {text}")
                }
                Err(error) => {
                    self.not_told = Some(now);
                    format!("the Slayer cannot be told: {}: {text}", error.message)
                }
            }));
        }
        match alarms.next(now) {
            Next::Nothing => Heeded::Nothing,
            Next::Waits => Heeded::Waits,
            Next::Say(line) => Heeded::Did(Some(line)),
            Next::Read(project) => Heeded::Did(match self.api.open_alarms(&project) {
                Ok(open) => {
                    alarms.known(&project, open);
                    None
                }
                Err(error) => {
                    let why = error.code;
                    Some(format!(
                        "project {project}: its alarms cannot be read: {why}"
                    ))
                }
            }),
            Next::File(project, incident) => Heeded::Did(self.file(&project, &incident, now)),
        }
    }

    /// Writes one incident down. What a refusal says may repeat a text of
    /// the pager: only its code goes into the line.
    fn file(
        &mut self,
        project: &ProjectKey,
        incident: &Incident,
        now: Timestamp,
    ) -> Option<String> {
        let (bead, what) = match self.api.alarm(project, incident, now) {
            Ok(Alarmed::Unchanged) => return None,
            Ok(Alarmed::Rang { bead }) => (bead, "rings"),
            Ok(Alarmed::Noted { bead }) => (bead, "changed"),
            Ok(Alarmed::Closed { bead }) => (bead, "is over"),
            Err(error) => {
                if error.code == ErrorCode::NoProject
                    && let Some(alarms) = &mut self.alarms
                {
                    alarms.without_a_project(&incident.service);
                }
                let (id, why) = (&incident.id, error.code);
                return Some(format!(
                    "project {project}: incident {id} is not filed: {why}"
                ));
            }
        };
        self.stirred.insert(project.clone());
        Some(format!("project {project}: the incident of {bead} {what}"))
    }

    /// The same daemon, ringing the Slayer for the decisions that wait.
    #[must_use]
    pub fn with_bell(mut self, bell: Ringing) -> Self {
        self.bell = Some(bell);
        self
    }

    /// One piece of the ringing, if one is due (`Ringing`): a word to the
    /// Slayer that nothing rings, a look into one Inbox, or whether a ring
    /// arrived. Nothing that goes wrong here stops the daemon or a beat.
    pub fn ring(&mut self, now: Timestamp) -> Rung {
        let tells = !self.tells_later(now);
        let Some(bell) = &mut self.bell else {
            return Rung::Nothing;
        };
        let _job = Job::begin(JOB);
        if tells && let Some(text) = bell.untold() {
            return Rung::Did(match self.api.tell(None, &text, now) {
                Ok(()) => bell.told(format!("the Slayer was told: {text}")),
                Err(error) => {
                    self.not_told = Some(now);
                    let why = error.message;
                    Some(format!("the Slayer cannot be told: {why}: {text}"))
                }
            });
        }
        // Projects that cannot be listed now are listed the next time.
        let projects = self.api.projects().unwrap_or_default();
        bell.turn(now, &projects, |project| self.api.waiting(project))
    }

    /// Begins the upgrade a request asks for, when it is one and whoever
    /// asks may: done in pieces then (`upgrade`). `false`: `answer` has the
    /// answer.
    pub fn begin_upgrade(&mut self, request: &Request, credentials: &Credentials) -> bool {
        self.api.begin_upgrade(request, credentials).is_some()
    }

    /// One piece of the upgrade that was begun. Gives a line for the log,
    /// and the answer to whoever asked for it with the last piece.
    pub fn upgrade(&mut self, now: Timestamp) -> (String, Option<Answer>) {
        let _job = Job::begin(JOB);
        if let Some(backups) = &self.backups {
            backups.borrow_mut().at(now);
        }
        let step = self.api.upgrading().unwrap_or_default();
        let done = self.api.upgrade_piece(now).map(Answer::from);
        (format!("upgrade {step}"), done)
    }

    pub fn api(&self) -> &Api<P, T, V> {
        &self.api
    }

    /// Answers one request, with the hints for the Session that asked. A
    /// request that may have written makes the beat of its Project due.
    pub fn answer(
        &mut self,
        request: &Request,
        credentials: &Credentials,
        now: Timestamp,
    ) -> Answer {
        let _job = Job::begin(JOB);
        // Asked before the request is carried out: a report ends the
        // session, and its token says nothing afterwards.
        let about = match &request.verb {
            Verb::ProjectAdd { project }
            | Verb::ProjectDeclare { project, .. }
            | Verb::ProjectAdopt { project, .. } => Some(project.clone()),
            verb if verb.writes() => self.api.project_about(request, credentials),
            _ => None,
        };
        if let Some(backups) = &self.backups {
            // An upgrade makes copies of its own: it gives them this time.
            backups.borrow_mut().at(now);
        }
        let answer = self.api.answer(request, credentials, now);
        self.stirred.extend(about);
        answer
    }

    /// Whether the beat of a Project is due, and since when it waits: the
    /// time of its last beat, or nothing when this process never beat it.
    fn waits(&self, project: &ProjectKey, now: Timestamp) -> Option<Option<Timestamp>> {
        let Some(last) = self.beaten.get(project).copied() else {
            return Some(None);
        };
        let since = now.unix_millis().checked_sub(last.unix_millis());
        // A clock that was set back makes no Project wait for it.
        let due = self.stirred.contains(project)
            || since.is_none_or(|since| u128::from(since) >= self.rhythm.as_millis());
        due.then_some(Some(last))
    }

    /// The Project whose beat is due and has waited longest, if any is due.
    fn due(&self, now: Timestamp) -> Option<ProjectKey> {
        let projects = self.api.projects().unwrap_or_default();
        let waiting = projects
            .into_iter()
            .filter_map(|project| Some((self.waits(&project, now)?, project)));
        waiting.min().map(|(_, project)| project)
    }

    /// One turn of the clock: the beat of the one Project that is due and
    /// has waited longest. `None`: no beat is due.
    pub fn turn(&mut self, now: Timestamp) -> Option<Turn> {
        let project = self.due(now)?;
        // Marked before the beat: a Project whose beat fails waits for the
        // rhythm like every other, and is not tried in a tight loop.
        self.stirred.remove(&project);
        self.beaten.insert(project.clone(), now);
        let _job = Job::begin(JOB);
        let (beaten, tokens_killed) = self.api.beat_project(&project, now);
        // A Project that could not be beaten asked no Arena.
        let nobody = BTreeMap::new();
        let refused = (beaten.as_ref()).map_or(&nobody, |(_, ticked)| &ticked.refused);
        self.refusals.hear(&project, refused, now);
        // The next one goes on with the rhythm. It counts from when this one
        // began, so after a beat that long it is due already, behind the
        // Projects that wait longer.
        let cut = self.api.was_cut(&project);
        Some(Turn {
            project,
            beaten,
            tokens_killed,
            cut,
        })
    }

    /// How long from `now` until the next beat is due. Nothing when one is
    /// due now; the rhythm when there is no Project.
    pub fn rest(&self, now: Timestamp) -> Duration {
        if self.due(now).is_some() {
            return Duration::ZERO;
        }
        let next = self.beaten.values().min().map_or(self.rhythm, |last| {
            let since = now.unix_millis().saturating_sub(last.unix_millis());
            self.rhythm.saturating_sub(Duration::from_millis(since))
        });
        next.min(self.rhythm)
    }
}

impl Turn {
    /// What of the turn is worth a line in the daemon's log: a Project
    /// that could not be beaten, a save that failed, an Arena that could
    /// not be asked or lists no sessions, what was started or found, and why
    /// a session was not started. `None`: a quiet beat.
    /// No line holds a token or the text of a bead.
    pub fn line(&self) -> Option<String> {
        let (pumped, ticked) = match &self.beaten {
            Ok(done) => done,
            Err(error) => {
                return Some(format!(
                    "project {}: not beaten: {}",
                    self.project, error.message
                ));
            }
        };
        let mut said = Vec::new();
        if !pumped.summons.is_empty() {
            said.push(format!("{} summons", pumped.summons.len()));
        }
        let on_one_line = |reason: &str| reason.split_whitespace().collect::<Vec<_>>().join(" ");
        // The pump and the tick may both have tried.
        let mut why = BTreeSet::new();
        for (summon, step) in pumped.summons.iter().chain(&ticked.summons) {
            if let Step::Unknown { reason } = step {
                why.insert(format!("{summon}: {}", on_one_line(reason)));
            }
        }
        said.extend(why);
        if !pumped.reactions.is_empty() {
            said.push(format!("{} reactions", pumped.reactions.len()));
        }
        if !pumped.undeliverable.is_empty() {
            said.push(format!(
                "{} summons for no seat",
                pumped.undeliverable.len()
            ));
        }
        if !ticked.crashed.is_empty() {
            let seats: Vec<String> = ticked.crashed.iter().map(ToString::to_string).collect();
            said.push(format!("ended without a report: {}", seats.join(", ")));
        }
        if !ticked.silent.is_empty() {
            let seats: Vec<String> = ticked.silent.iter().map(ToString::to_string).collect();
            said.push(format!("silent: {}", seats.join(", ")));
        }
        if !ticked.expired.is_empty() {
            said.push(format!("{} leases ran out", ticked.expired.len()));
        }
        if !ticked.unreachable.is_empty() {
            let arenas: Vec<&str> = ticked.unreachable.iter().map(|a| a.as_str()).collect();
            said.push(format!("cannot ask {}", arenas.join(", ")));
        }
        for (arena, reason) in &ticked.refused {
            let reason = on_one_line(reason);
            said.push(format!("{arena} does not list its sessions: {reason}"));
        }
        for (summon, stall) in &ticked.stalled {
            said.push(format!("{summon} stalled: {stall:?}"));
        }
        if let Some(error) = pumped.not_saved.as_ref().or(ticked.not_saved.as_ref()) {
            said.push(format!("not saved: {error}"));
        }
        if self.cut {
            said.push("its time was over, the next beat goes on".to_owned());
        }
        if self.tokens_killed > 0 {
            said.push(format!("{} session tokens ended", self.tokens_killed));
        }
        (!said.is_empty()).then(|| format!("project {}: {}", self.project, said.join("; ")))
    }
}
