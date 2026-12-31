//! A repository that shall become a Project: the look at a path, and the
//! onboarding session the daemon opens in its checkout.
//!
//! The session holds no seat, so nothing of it is in a ledger and no token
//! is minted for it: what it calls the daemon for is the Slayer's own. The
//! Project comes to be by what the session does with the Slayer's yes, and
//! never by the opening.
//!
//! How the daemon keeps a session that belongs to no Project:
//!
//! - The mux has the session itself, under the id of its key
//!   (`maykr_core::onboarding::summon`), in the mux session that is called
//!   as the key and in a tab called `onboard`. So it is listed, looked at
//!   and gone to like every other session.
//! - One record by the key says what was chosen for it and since when the
//!   mux does not list it. One checkout has one session and one key has
//!   one checkout by the records.
//! - Between two beats the daemon looks after them (`tend_onboardings`): a
//!   session that ended is forgotten with its record, and one that is gone
//!   without a stop of the daemon's goes when the time every such session
//!   gets is over. Nothing of an onboarding session stays when it ends.

use std::collections::BTreeMap;
use std::path::Path;

use maykr_core::checkout::{Checkout, DEFAULT_BASE, Layout, LookError, NoKey, repository_of};
use maykr_core::onboarding::{self, Chosen, NO_BEAD, ONBOARD, Onboarding, is_onboarding};
use maykr_core::{
    ArenaName, LaunchSpec, Mux, MuxError, ProjectKey, Run, Session, SessionState, Started,
    Timestamp,
};
use maykr_engine::HIDDEN_FOR;

use super::{Api, chosen, refuse};
use crate::projects::{MayOpen, OnboardParts, secret_in, without_secret};
use crate::request::OnboardAsk;
use crate::response::{OnboardLookView, OnboardOpenedView, ShownView};
use crate::{ApiError, ErrorCode, Projects, Reply, SlayerProof, Tokens, WhichSession};

/// How a key is to look, for whoever has to name one.
const A_KEY: &str = "short and in lowercase: the beads of the Project are numbered `<key>-1`, \
                     `<key>-2`";

fn unavailable<V>(reason: impl Into<String>) -> Result<V, ApiError> {
    refuse(ErrorCode::Unavailable, reason)
}

/// What is proposed for a checkout that was looked at.
struct Proposal {
    key: Option<ProjectKey>,
    key_problem: Option<String>,
    /// Why no onboarding session can be opened for it.
    refused: Option<String>,
    /// The record of the session that is open for this checkout.
    open: Option<Onboarding>,
}

/// Whether a record is the one of the session in this checkout.
fn works_in(record: &Onboarding, arena: &ArenaName, top: Option<&Path>) -> bool {
    record.arena == *arena && Some(record.path.as_path()) == top
}

/// Why a repository that was found cannot be onboarded by a session.
fn cannot(checkout: &Checkout) -> Option<String> {
    if checkout.layout == Layout::Bare || checkout.top.is_none() {
        return Some(
            "this is a bare repository: it has no files to work in. Name one of its worktrees, \
             or a clone of it"
                .to_owned(),
        );
    }
    if checkout.remotes.is_empty() {
        return Some(
            "this repository has no remote, and a Project needs one: its work lands there. Add \
             one with `git remote add origin <address>` and look again"
                .to_owned(),
        );
    }
    None
}

/// The time since when a session is gone is over.
fn let_go(gone_since: Option<Timestamp>, now: Timestamp) -> bool {
    gone_since.is_some_and(|since| {
        let gone = now.unix_millis().saturating_sub(since.unix_millis());
        u128::from(gone) >= HIDDEN_FOR.as_millis()
    })
}

impl<P: Projects, T: Tokens, V: SlayerProof> Api<P, T, V> {
    /// What onboarding sessions are looked for, opened and kept with.
    fn onboard_parts(&self) -> Result<OnboardParts<P::Mux>, ApiError> {
        let none = |why: &str| format!("this daemon opens no onboarding session: {why}");
        let parts = self.projects.onboarding();
        let parts = parts.map_err(|why| ApiError::new(ErrorCode::Unavailable, none(&why)))?;
        if parts.arenas.is_empty() {
            return unavailable(none("no arena is set up to run one"));
        }
        Ok(parts)
    }

    /// Why a key cannot be the one of a new Project whose checkout is at
    /// `top` on `arena`.
    fn taken(
        &self,
        key: &ProjectKey,
        kept: &[Onboarding],
        arena: &ArenaName,
        top: Option<&Path>,
    ) -> Result<Option<String>, ApiError> {
        if self.projects.list()?.contains(key) {
            return Ok(Some(format!(
                "there is a Project {key} already: choose another key"
            )));
        }
        let other = kept.iter().find(|record| record.key == *key);
        let other = other.filter(|record| !works_in(record, arena, top));
        Ok(other.map(|other| {
            format!(
                "an onboarding session for {key} is open, for {} on the arena {}: choose another \
                 key",
                other.path.display(),
                other.arena
            )
        }))
    }

    /// Looks at a path and says what is proposed for it.
    fn looked(
        &self,
        parts: &OnboardParts<P::Mux>,
        path: &str,
        arena: Option<&ArenaName>,
        key: Option<&ProjectKey>,
    ) -> Result<(ArenaName, MayOpen, Checkout, Proposal), ApiError> {
        let found = match arena {
            None => parts.arenas.first(),
            Some(named) => parts.arenas.iter().find(|(arena, _)| arena == named),
        };
        let Some((arena, may)) = found else {
            let names: Vec<&str> = parts
                .arenas
                .iter()
                .map(|(arena, _)| arena.as_str())
                .collect();
            let named = arena.map(ArenaName::as_str).unwrap_or_default();
            let message = format!(
                "the arena {named} runs no onboarding session: name one of {}",
                names.join(", ")
            );
            return refuse(ErrorCode::BadRequest, message);
        };
        let mut checkout = match parts.checkouts.look(arena, path) {
            Ok(checkout) => checkout,
            Err(LookError::Nothing { reason }) => return refuse(ErrorCode::NoCheckout, reason),
            Err(error @ LookError::Unreachable { .. }) => return unavailable(error.to_string()),
        };
        // A secret in an address goes no further than this.
        for remote in &mut checkout.remotes {
            remote.url = without_secret(&remote.url);
        }
        let kept = parts.kept.list().or_else(unavailable)?;
        let top = checkout.top.as_deref();
        // The key the Slayer named, else the one the checkout proposes.
        let (key, key_problem) = match key.cloned().map_or_else(|| checkout.key(), Ok) {
            Ok(key) => {
                let problem = self.taken(&key, &kept, arena, top)?;
                (Some(key), problem)
            }
            Err(NoKey { name: Some(name) }) => {
                (None, Some(format!("{name:?} is no key: name one, {A_KEY}")))
            }
            Err(NoKey { name: None }) => (
                None,
                Some(format!("nothing names a key: name one, {A_KEY}")),
            ),
        };
        let open = kept.iter().find(|record| works_in(record, arena, top));
        let proposal = Proposal {
            key,
            key_problem,
            refused: cannot(&checkout),
            open: open.cloned(),
        };
        Ok((arena.clone(), may.clone(), checkout, proposal))
    }

    /// What a look at a path found, and what is proposed for it.
    pub(super) fn onboard_look(
        &self,
        path: &str,
        arena: Option<&ArenaName>,
        key: Option<&ProjectKey>,
    ) -> Result<Reply, ApiError> {
        let parts = self.onboard_parts()?;
        let (arena, may, checkout, proposal) = self.looked(&parts, path, arena, key)?;
        let remote = checkout.remote();
        let base = checkout.base.clone();
        Ok(Reply::OnboardLook(Box::new(OnboardLookView {
            arena,
            arenas: parts
                .arenas
                .iter()
                .map(|(arena, _)| arena.clone())
                .collect(),
            key: proposal.key,
            key_problem: proposal.key_problem,
            remote: remote.map(|remote| remote.name.clone()),
            base: base.unwrap_or_else(|| DEFAULT_BASE.to_owned()),
            repository: remote.and_then(|remote| repository_of(&remote.url)),
            harness: may.harness,
            harnesses: may.harnesses,
            yolo: may.yolo,
            refused: proposal.refused,
            open: proposal.open.map(|record| record.key),
            checkout,
        })))
    }

    /// Brings the Slayer to an onboarding session that is open.
    fn go_to(mut mux: P::Mux, record: &Onboarding, from: Option<&str>) -> Result<Reply, ApiError> {
        let key = &record.key;
        match mux.state(&record.arena, &record.id) {
            SessionState::Running => {}
            SessionState::Unknown { reason } => return unavailable(reason),
            SessionState::Absent | SessionState::Ended(_) => {
                let message = format!(
                    "the onboarding session of {key} is open, and its mux does not list it as \
                     running: its tab may have been closed by hand. The daemon lets go of it {} \
                     seconds after it went; open it again then",
                    HIDDEN_FOR.as_secs()
                );
                return refuse(ErrorCode::InUse, message);
            }
        }
        let shown = ShownView::of(mux.switch_to(&record.arena, &record.id, from));
        Ok(Reply::OnboardOpened(Box::new(OnboardOpenedView {
            key: key.clone(),
            summon: record.id.clone(),
            arena: record.arena.clone(),
            path: record.path.display().to_string(),
            started: None,
            shown,
        })))
    }

    /// Opens the onboarding session of a checkout, or brings the Slayer to
    /// the one that is open for it.
    pub(super) fn onboard_open(
        &mut self,
        ask: &OnboardAsk,
        now: Timestamp,
    ) -> Result<Reply, ApiError> {
        let mut parts = self.onboard_parts()?;
        let (arena, key) = (ask.arena.as_ref(), ask.key.as_ref());
        let (arena, may, checkout, proposal) = self.looked(&parts, &ask.path, arena, key)?;
        if let Some(why) = proposal.refused {
            return refuse(ErrorCode::NoCheckout, why);
        }
        let Some(top) = checkout.top.clone() else {
            return refuse(ErrorCode::NoCheckout, "the checkout has no directory");
        };
        let from = ask.asked_from.as_deref();
        // One checkout has one session.
        if let Some(record) = &proposal.open {
            return match &ask.key {
                Some(key) if *key != record.key => refuse(
                    ErrorCode::InUse,
                    format!(
                        "{} is being onboarded as {}: go to that session, or end it with \
                         `maykr onboard close {}`",
                        top.display(),
                        record.key,
                        record.key
                    ),
                ),
                _ => Self::go_to(parts.mux, record, from),
            };
        }
        // One key has one checkout, and no Project has it yet.
        let key = match (proposal.key, proposal.key_problem) {
            (Some(key), None) => key,
            (Some(_), Some(taken)) => return refuse(ErrorCode::InUse, taken),
            (None, problem) => {
                let problem = problem.unwrap_or_else(|| format!("name a key, {A_KEY}"));
                return refuse(ErrorCode::BadRequest, problem);
            }
        };
        let remote = match &ask.remote {
            None => checkout.remote(),
            Some(named) => {
                let is = |remote: &&maykr_core::checkout::Remote| {
                    remote.name == *named || remote.url == *named
                };
                checkout.remotes.iter().find(is)
            }
        };
        let Some(remote) = remote else {
            let names: Vec<&str> = checkout.remotes.iter().map(|r| r.name.as_str()).collect();
            let named = ask.remote.as_deref().unwrap_or_default();
            let message = format!(
                "the checkout has no remote {named}: it has {}",
                names.join(", ")
            );
            return refuse(ErrorCode::BadRequest, message);
        };
        if let Some(why) = secret_in(remote) {
            return refuse(ErrorCode::BadRequest, why);
        }
        let known = checkout.base.clone();
        let base = ask.base.clone().or(known);
        let base = base.unwrap_or_else(|| DEFAULT_BASE.to_owned());
        if base.trim().is_empty() || base.contains(char::is_whitespace) {
            return refuse(
                ErrorCode::BadRequest,
                "the name of the main line is empty or has a blank in it",
            );
        }
        if base.starts_with('-') {
            return refuse(
                ErrorCode::BadRequest,
                "the name of the main line begins with a dash: no branch is called so",
            );
        }
        let old_beads = match (ask.old_beads, &checkout.old) {
            (Some(true), None) => {
                let message = "the checkout has no old store: there are no old beads to bring";
                return refuse(ErrorCode::BadRequest, message);
            }
            (Some(wanted), _) => wanted,
            (None, old) => old.is_some(),
        };
        let seat = onboarding::seat(&key);
        let choice = {
            // The Slayer is asked what the Project shall be: it always talks.
            let how = (ask.harness.as_deref(), ask.yolo, Some(true));
            chosen(&seat.role, &may, how)?
        };
        let Ok(bead) = NO_BEAD.parse() else {
            return unavailable("the word for no bead");
        };

        let id = onboarding::summon(&key);
        let chosen = Chosen {
            key: &key,
            remote: (&remote.name, &remote.url),
            base: &base,
            old_beads,
            checkout: &checkout,
        };
        let old = checkout.old.as_ref().filter(|_| old_beads);
        let record = Onboarding {
            key: key.clone(),
            arena: arena.clone(),
            path: top.clone(),
            remote: remote.url.clone(),
            base: base.clone(),
            old: old.map(|old| old.dir.clone()),
            choice: choice.clone(),
            id: id.clone(),
            since: now,
            gone_since: None,
        };
        let spec = LaunchSpec {
            role: seat.role.clone(),
            seat,
            bead,
            brief: id.clone(),
            run: Run {
                dir: Some(top.clone()),
                opened: Some(choice.clone()),
                first: Some(chosen.first()),
                ..Run::default()
            },
        };
        // The record first: a session without one could be opened twice.
        parts.kept.put(&record).or_else(unavailable)?;
        let started = match parts.mux.start(&arena, &id, &spec) {
            Ok(started) => started,
            Err(error) => {
                // The mux may have started it and could not say so: then the
                // record stays, for the session is there to be gone to.
                if matches!(error, MuxError::Failed { .. })
                    && parts.mux.state(&arena, &id) != SessionState::Absent
                {
                    return unavailable(format!(
                        "whether the onboarding session of {key} runs is not known ({error}): \
                         open it again to go there"
                    ));
                }
                // Whatever was laid out for it goes with a stop.
                let _ = parts.mux.stop(&arena, &id);
                let _ = parts.kept.remove(&key);
                return unavailable(error.to_string());
            }
        };
        let shown = ShownView::of(parts.mux.switch_to(&arena, &id, from));
        Ok(Reply::OnboardOpened(Box::new(OnboardOpenedView {
            key,
            summon: id,
            arena,
            path: top.display().to_string(),
            started: (started == Started::New).then_some(choice),
            shown,
        })))
    }

    /// Ends the onboarding session of a key: its program is stopped, and
    /// its record goes.
    pub(super) fn onboard_close(
        &mut self,
        key: &ProjectKey,
        now: Timestamp,
    ) -> Result<Reply, ApiError> {
        let mut parts = self.onboard_parts()?;
        let closed = |was_open: bool, hidden: bool| {
            Ok(Reply::OnboardClosed {
                key: key.clone(),
                was_open,
                hidden,
            })
        };
        // A record that cannot be read is removed all the same.
        let kept = parts.kept.list().unwrap_or_default();
        let Some(mut record) = kept.into_iter().find(|record| record.key == *key) else {
            // Without a record: whatever runs under the id of the key.
            let id = onboarding::summon(key);
            let mut was_open = false;
            for (arena, _) in &parts.arenas {
                if parts.mux.state(arena, &id) == SessionState::Running {
                    parts.mux.stop(arena, &id).map_err(|error| {
                        ApiError::new(ErrorCode::Unavailable, error.to_string())
                    })?;
                    was_open = true;
                }
            }
            parts.kept.remove(key).or_else(unavailable)?;
            return closed(was_open, false);
        };
        let state = parts.mux.state(&record.arena, &record.id);
        let stopped = parts.mux.stop(&record.arena, &record.id);
        stopped.or_else(|error| unavailable(error.to_string()))?;
        match state {
            // One that ended by itself is listed until it is forgotten.
            SessionState::Ended(_) => {
                let forgotten = parts.mux.forget(&record.arena, &record.id);
                forgotten.or_else(|error| unavailable(error.to_string()))?;
            }
            // Gone without a stop of the daemon's: it may come back, and
            // then it is the one session of this key.
            SessionState::Absent if !let_go(record.gone_since, now) => {
                if record.gone_since.is_none() {
                    record.gone_since = Some(now);
                    parts.kept.put(&record).or_else(unavailable)?;
                }
                return closed(true, true);
            }
            _ => {}
        }
        parts.kept.remove(key).or_else(unavailable)?;
        closed(true, false)
    }

    /// Looks after the onboarding sessions, as the daemon does between two
    /// beats: a session that ended by itself is forgotten with its record,
    /// and one the mux does not list any more goes when the time every
    /// such session gets is over (`HIDDEN_FOR`). An Arena that does not
    /// answer ends nothing. Gives a line for the log when something went.
    pub fn tend_onboardings(&mut self, now: Timestamp) -> Option<String> {
        let mut parts = self.projects.onboarding().ok()?;
        let kept = parts.kept.list().ok()?;
        let mut lists: BTreeMap<ArenaName, Option<Vec<Session>>> = BTreeMap::new();
        let mut lines = Vec::new();
        for mut record in kept {
            let (arena, id, key) = (record.arena.clone(), record.id.clone(), record.key.clone());
            let listed = lists.entry(arena.clone());
            let listed = listed.or_insert_with(|| parts.mux.list(&arena).ok());
            // Nothing is known of an Arena that does not answer.
            let Some(listed) = listed else { continue };
            match listed.iter().find(|session| session.id == id) {
                Some(session) if session.running => {
                    if record.gone_since.take().is_some() {
                        let _ = parts.kept.put(&record);
                    }
                }
                Some(_) => {
                    if parts.mux.forget(&arena, &id).is_ok() && parts.kept.remove(&key).is_ok() {
                        lines.push(format!(
                            "the onboarding session of {key} has ended: nothing of it is kept"
                        ));
                    }
                }
                None => {
                    if record.gone_since.is_none() {
                        record.gone_since = Some(now);
                        let _ = parts.kept.put(&record);
                    } else if let_go(record.gone_since, now) {
                        // Whatever is left of it goes with the stop.
                        let stopped = parts.mux.stop(&arena, &id).is_ok();
                        if stopped && parts.kept.remove(&key).is_ok() {
                            lines.push(format!(
                                "the onboarding session of {key} is gone: nothing of it is kept"
                            ));
                        }
                    }
                }
            }
        }
        (!lines.is_empty()).then(|| lines.join("; "))
    }

    /// The Arenas with an onboarding session that a list of the sessions
    /// has to ask, with the mux that lists them. `only`: of this key alone.
    pub(super) fn onboarding_arenas(
        &self,
        only: Option<&ProjectKey>,
    ) -> Option<(P::Mux, Vec<ArenaName>)> {
        let parts = self.projects.onboarding().ok()?;
        let kept = parts.kept.list().ok()?;
        let asked = |record: &Onboarding| only.is_none_or(|only| record.key == *only);
        let mut arenas: Vec<ArenaName> = kept.into_iter().filter(asked).map(|r| r.arena).collect();
        arenas.sort();
        arenas.dedup();
        (!arenas.is_empty()).then_some((parts.mux, arenas))
    }

    /// The onboarding session that is meant, with its mux, when the
    /// session that is meant is one. `None`: it is a session of a seat.
    pub(super) fn onboarding_session(
        &self,
        which: &WhichSession,
    ) -> Result<Option<(P::Mux, ArenaName, Session)>, ApiError> {
        let seat = which.seat();
        if !is_onboarding(seat) {
            return Ok(None);
        }
        let key = &seat.project;
        let record = match self.projects.onboarding() {
            Ok(parts) => {
                let kept = parts.kept.list().or_else(unavailable)?;
                let record = kept.into_iter().find(|record| record.key == *key);
                record.map(|record| (parts.mux, record))
            }
            Err(_) => None,
        };
        let Some((mux, record)) = record else {
            // A Project may have a role of that name: then it is its seat.
            if self.projects.list().unwrap_or_default().contains(key) {
                return Ok(None);
            }
            let message = format!("there is no onboarding session of {key}");
            return refuse(ErrorCode::NoSuchSession, message);
        };
        let sessions = match mux.list(&record.arena) {
            Ok(sessions) => sessions,
            Err(error) => return unavailable(error.to_string()),
        };
        let Some(session) = sessions.into_iter().find(|session| session.id == record.id) else {
            let message = format!(
                "the arena {} has no onboarding session of {key} any more: {ONBOARD} is not \
                 among its tabs",
                record.arena
            );
            return refuse(ErrorCode::NoSuchSession, message);
        };
        Ok(Some((mux, record.arena, session)))
    }
}
