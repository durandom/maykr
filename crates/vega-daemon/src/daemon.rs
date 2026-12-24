//! The daemon, one turn at a time: it answers a request, or it gives one
//! Project its beat.
//!
//! This is the whole of what the process does between two looks at its
//! queue, generic over the facades and handed the time. It holds the API
//! and, beside it, only when each Project was last beaten and which ones a
//! request has written to since. Neither matters after a restart: a
//! daemon that is built anew beats every Project at once, and the engine
//! below finds in the ledger and the work store where it stood.
//!
//! One Project is beaten per turn. So a request never waits for more
//! than the turn in hand, whichever Project that turn is for, and a
//! Project that cannot be opened costs its own turn and no other's.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use vega_api::{Answer, Api, Beaten, Credentials, Projects, Request, SlayerProof, Tokens, Verb};
use vega_core::{ProjectKey, Timestamp};

/// How long a Project waits for its next beat when nobody writes to it,
/// unless the daemon's own file says otherwise.
pub const DEFAULT_RHYTHM: Duration = Duration::from_secs(2);

/// See the head of this file.
#[derive(Debug)]
pub struct Daemon<P, T, V> {
    api: Api<P, T, V>,
    rhythm: Duration,
    /// When each Project was last beaten by this process.
    beaten: BTreeMap<ProjectKey, Timestamp>,
    /// The Projects a request has written to since their last beat.
    stirred: BTreeSet<ProjectKey>,
}

/// What one turn did: the beat of one Project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub project: ProjectKey,
    /// What its pump and its tick did, or why neither ran.
    pub beaten: Beaten,
    /// How many session tokens died because their session is gone.
    pub tokens_killed: u32,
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
        }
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
        // Asked before the request is carried out: a report ends the
        // session, and its token says nothing afterwards.
        let about = match &request.verb {
            Verb::ProjectAdd { project } => Some(project.clone()),
            verb if verb.writes() => self.api.project_about(request, credentials),
            _ => None,
        };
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
        let (beaten, tokens_killed) = self.api.beat_project(&project, now);
        Some(Turn {
            project,
            beaten,
            tokens_killed,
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
    /// not be asked, and what was started or found. `None`: a quiet beat.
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
        if !ticked.expired.is_empty() {
            said.push(format!("{} leases ran out", ticked.expired.len()));
        }
        if !ticked.unreachable.is_empty() {
            let arenas: Vec<&str> = ticked.unreachable.iter().map(|a| a.as_str()).collect();
            said.push(format!("cannot ask {}", arenas.join(", ")));
        }
        for (summon, stall) in &ticked.stalled {
            said.push(format!("{summon} stalled: {stall:?}"));
        }
        if let Some(error) = pumped.not_saved.as_ref().or(ticked.not_saved.as_ref()) {
            said.push(format!("not saved: {error}"));
        }
        if self.tokens_killed > 0 {
            said.push(format!("{} session tokens ended", self.tokens_killed));
        }
        (!said.is_empty()).then(|| format!("project {}: {}", self.project, said.join("; ")))
    }
}
