//! The life of a session: it ends with a report or without one, its seat
//! keeps the bead, and the daemon keeps the lease while the session runs.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use maykr_core::steering::ANSWER;
use maykr_core::{
    Actor, Bead, BeadError, BeadFilter, BeadId, BeadKind, BeadState, BeadStore, BeadUpdate,
    ChangeKind, CommitId, Fact, FactIntent, Forge, Gate, Ledger, LedgerError, LedgerState, Mux,
    Report, SeatAddress, SessionEnd, SessionId, Timestamp, WaitingOn, field,
};
use thiserror::Error;

use crate::brief::hold;
use crate::engine::{later, tell};
use crate::inbox::{NOTED_BY, REPLY_TO};
use crate::pace::Stage;
use crate::post::{WHAT_TO_DO, post_command};
use crate::{Engine, EngineError, Ticked};

pub use maykr_core::protocol::WAITING_ON;

/// What `waiting-on` says when the owner waits on the Slayer.
pub const WAITING_ON_SLAYER: &str = "slayer";

/// How long the program of a session stays after its report. The report is
/// answered at once and the token is dead from then on, so the program can
/// do nothing more; the time is for the answer to get to it and be shown.
pub const REPORT_GRACE: Duration = Duration::from_secs(5);

/// What became of a report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reported {
    /// The seat whose session reported.
    pub seat: SeatAddress,
    /// The bead the fact is recorded on: the bead of the seat when the seat
    /// owns it, else the tracker bead of the Project. `None` when the
    /// Project has no tracker bead: then no fact is recorded.
    pub recorded_on: Option<BeadId>,
    /// "Done" without a head was reported, and the bead stays open: this
    /// head was reported done before and has not landed. It closes when
    /// that head lands. `None`: nothing of the kind.
    pub not_landed: Option<(BeadId, CommitId)>,
}

/// Why a session may not work. No work without a claim.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum NoWork {
    /// The session has fetched no brief, or its work has ended: it reported,
    /// its bead was closed, or another session took its seat.
    #[error("session {session} has no brief to work on")]
    NoBrief { session: SessionId },

    /// The bead of its seat is closed.
    #[error("bead {bead} is closed")]
    Closed { bead: BeadId },

    /// Its seat is not the owner of its bead any more.
    #[error("the seat does not own bead {bead} any more")]
    NotOwner {
        bead: BeadId,
        /// Who owns it now, if anyone.
        owner: Option<SeatAddress>,
    },

    /// A hold is in effect, from this bead. Hold always wins: no continuing.
    #[error("a hold is in effect, from bead {by}")]
    Held { by: BeadId },

    /// The work store or the ledger could not be asked. Unknown stops.
    #[error("it cannot be known: {reason}")]
    Unknown { reason: String },
}

/// The text of `waiting-on` for what a seat waits on.
fn waiting_on(on: &WaitingOn) -> String {
    match on {
        WaitingOn::Bead { bead } => bead.to_string(),
        WaitingOn::Seat { seat } => seat.to_string(),
        WaitingOn::Slayer => WAITING_ON_SLAYER.to_owned(),
    }
}

/// What the owner of a bead reported to wait on: `waiting-on` read back.
pub(crate) fn waits_on(bead: &Bead) -> Option<WaitingOn> {
    let text = bead.metadata.get(WAITING_ON)?;
    if text == WAITING_ON_SLAYER {
        return Some(WaitingOn::Slayer);
    }
    let seat = text.parse().map(|seat| WaitingOn::Seat { seat });
    let bead = |_| text.parse().map(|bead| WaitingOn::Bead { bead });
    seat.or_else(bead).ok()
}

/// The bead whose close ends a wait: the one waited for, or that of the
/// seat waited for. A seat of the Project has none.
pub(crate) fn ended_by(on: &WaitingOn) -> Option<&BeadId> {
    match on {
        WaitingOn::Bead { bead } => Some(bead),
        WaitingOn::Seat { seat } => seat.bead.as_ref(),
        WaitingOn::Slayer => None,
    }
}

/// The seat a session fills, as the receipts in the ledger say.
fn seat_of(state: &LedgerState, session: &SessionId) -> Option<SeatAddress> {
    let mut received = state.intents.iter().filter(|(_, intent)| {
        let receipt = intent.receipt.as_ref();
        receipt.is_some_and(|receipt| receipt.session == *session)
    });
    received.next().map(|(id, _)| id.seat().clone())
}

impl<S: BeadStore, M: Mux, L: Ledger, G: Gate, F: Forge> Engine<S, M, L, G, F> {
    /// Takes the report a session ends its work with.
    ///
    /// The report is recorded as a fact on the bead of the seat, so the
    /// rules can react to it, and the summons the session had received are
    /// finished. Nothing is released: the seat stays the owner of its bead
    /// until the bead is closed or handed to another seat. A seat that
    /// reports waiting has what it waits on written to its bead, as the
    /// seat; that suspends its lease.
    ///
    /// "Done" without a head has nothing to land. The daemon closes on it:
    /// the bead of the owner that reports, or, when the coordinating role
    /// reports, the unowned work its summons were about whose beads below
    /// are all closed. See `finished`. A head the bead was reported done
    /// with before still counts: it has landed or was given up before a
    /// report without one closes the bead.
    ///
    /// A wait that could never end is refused, and the session goes on: see
    /// `check_wait`. A wait on the Slayer with nothing of the seat in the
    /// Inbox gives a notice there, once.
    ///
    /// The program of the session is not stopped here: whoever reports is to
    /// see the answer. The first tick after `REPORT_GRACE` stops it, unless
    /// the Slayer opened the session by hand (`seated`).
    ///
    /// A session the ledger knows no receipt of has nothing to report; that
    /// is also the answer to a report made twice.
    pub fn report(
        &mut self,
        session: &SessionId,
        report: Report,
        now: Timestamp,
    ) -> Result<Reported, EngineError> {
        let mut state = self.ledger.load()?;
        let Some(seat) = seat_of(&state, session) else {
            return Err(EngineError::NoSession {
                session: session.clone(),
            });
        };
        if let Report::Waiting { on } = &report {
            self.check_wait(&state, &seat, on)?;
        }
        let home = self.home(&seat)?;
        let on_slayer = Report::Waiting {
            on: WaitingOn::Slayer,
        };
        if report == on_slayer
            && let Some(home) = &home
            && self.nobody_knows(&seat, home)?
        {
            let told = format!(
                "{seat} reported that it waits for the Slayer, and nothing of it is in the \
                 Inbox. `{}` wakes it.",
                post_command(&seat, WHAT_TO_DO, home)
            );
            let last = state.cursor;
            tell(&mut state, last, home, told, now);
        }
        if let (Report::Waiting { on }, Some(bead)) = (&report, &seat.bead)
            && home.as_ref() == Some(bead)
        {
            let actor = Actor::Seat {
                seat: seat.clone(),
                session: Some(session.clone()),
            };
            let update = BeadUpdate::new().set_metadata(WAITING_ON, waiting_on(on));
            self.store.update(&actor, bead, update, now)?;
        }
        // What the owner says about a head to land, in the same save as the
        // report: from here on until it landed or was given up, no report
        // closes the bead.
        if let Some(bead) = seat
            .bead
            .as_ref()
            .filter(|bead| home.as_ref() == Some(*bead))
        {
            match &report {
                Report::Done { head: Some(head) } => {
                    state.offered.insert(bead.clone(), head.clone());
                    state.closing.retain(|closing| closing != bead);
                }
                Report::GaveUp { .. } => {
                    state.offered.remove(bead);
                }
                Report::Done { head: None } | Report::Waiting { .. } => {}
            }
        }
        let mut not_landed = None;
        if let (Report::Done { head: None }, Some(bead)) = (&report, &seat.bead)
            && home.as_ref() == Some(bead)
        {
            let head = state.offered.get(bead);
            not_landed = head.map(|head| (bead.clone(), head.clone()));
        }
        // Done, and nothing to land: what the report finishes is closed.
        if report == (Report::Done { head: None }) {
            for bead in self.finished(&state, &seat, session)? {
                if !state.closing.contains(&bead) {
                    state.closing.push(bead);
                }
            }
        }
        let end = SessionEnd::Reported { report };
        self.end_session(&mut state, &seat, None, end, home.clone(), now);
        // A session the Slayer opened by hand stays where it is, in its
        // seat: the terminal is his.
        if state.seat_taken_by(session) != Some(&seat) {
            state.ending.insert(seat.clone(), now);
        }
        self.ledger.save(&state)?;
        // The report is taken. Should the fact not get onto the bead now,
        // or a bead not get closed, it is in the ledger and the next tick
        // sees to it.
        if self.settle(&mut state).is_ok() {
            let _ = self.close_out(&mut state, now);
        }
        Ok(Reported {
            seat,
            recorded_on: home,
            not_landed,
        })
    }

    /// Refuses a wait nothing would ever end: for the seat itself or its own
    /// bead, for a bead that is closed or that is not there, for a seat whose
    /// bead is closed, and for a seat nobody can fill.
    ///
    /// A question of the seat that the Slayer has answered is closed too,
    /// and that wait ends all the same while the answer is on its way to
    /// the seat (`answer_to_come`): it is taken.
    ///
    /// It is no promise that every other wait ends. Two owners that wait for
    /// each other never do, and a wait on a seat of the Project ends only
    /// when that seat posts.
    fn check_wait(
        &self,
        state: &LedgerState,
        seat: &SeatAddress,
        on: &WaitingOn,
    ) -> Result<(), EngineError> {
        let itself = match on {
            WaitingOn::Bead { bead } => seat.bead.as_ref() == Some(bead),
            WaitingOn::Seat { seat: other } => other == seat,
            WaitingOn::Slayer => false,
        };
        if itself {
            return Err(EngineError::WaitsForItself { seat: seat.clone() });
        }
        if let WaitingOn::Seat { seat: other } = on
            && let Err(why) = self.fits(other)?
        {
            let seat = other.clone();
            return Err(EngineError::NoSuchSeat { seat, why });
        }
        if let Some(bead) = ended_by(on) {
            let awaited = self.store.show(bead)?;
            if awaited.state == BeadState::Closed && !self.answer_to_come(state, seat, &awaited)? {
                return Err(BeadError::Closed { id: bead.clone() }.into());
            }
        }
        Ok(())
    }

    /// Whether a closed bead is a question of this seat whose answer has not
    /// reached it yet: the Slayer answered the decision, and no session of
    /// the seat has fetched the brief of the summon that follows from the
    /// answer. Either the daemon has not read the answer, or that summon
    /// waits for the seat.
    ///
    /// The Slayer answers when he likes, also between the question and the
    /// report of who asked. The session that then reports that it waits for
    /// the answer is not wrong: the answer wakes its seat as soon as the
    /// session is gone, as it does when it comes after the report.
    fn answer_to_come(
        &self,
        state: &LedgerState,
        seat: &SeatAddress,
        closed: &Bead,
    ) -> Result<bool, BeadError> {
        let asked_by = closed.metadata.get(REPLY_TO);
        let asked_by = asked_by.and_then(|by| by.parse::<SeatAddress>().ok());
        // One an agent wrote down wakes nobody by itself: who asked wrote it,
        // or has it by mail.
        let answered = closed.kind == BeadKind::Decision
            && closed.metadata.contains_key(ANSWER)
            && !closed.metadata.contains_key(NOTED_BY);
        if !answered || asked_by.as_ref() != Some(seat) {
            return Ok(false);
        }
        let waits = state.intents.iter().any(|(id, intent)| {
            id.seat() == seat && intent.bead == closed.id && !intent.is_settled()
        });
        if waits {
            return Ok(true);
        }
        let answer = field::metadata(ANSWER);
        let unread = self.store.changes_since(state.cursor)?;
        Ok(unread.iter().any(|change| {
            let set = matches!(&change.what, ChangeKind::FieldSet { field, after: Some(_), .. }
                if *field == answer);
            change.bead == closed.id && set
        }))
    }

    /// Whether a seat that waits for the Slayer waits unseen: nothing of it
    /// is in the Inbox. Under a hold the Slayer made it stop, and knows.
    fn nobody_knows(&self, seat: &SeatAddress, home: &BeadId) -> Result<bool, EngineError> {
        let asked = self.inbox_slayer()?.iter().any(|item| item.is_of(seat));
        Ok(!asked && hold(&self.store, home, seat)?.is_none())
    }

    /// Whether a session may go on working: the check a shim makes at the
    /// few moments that matter (a commit, a push), and the daemon itself
    /// before it takes a landing. It reads the ledger and a few beads, and
    /// writes nothing.
    ///
    /// A session may work when it has fetched a brief that is not finished,
    /// the bead its seat claims is open and still its seat's, and no hold is
    /// in effect for that bead or for the bead of a summon it received. A
    /// session the Slayer opened by hand may work between two summons too:
    /// it fills its seat until he leaves it.
    pub fn may_work(&self, session: &SessionId, _now: Timestamp) -> Result<(), NoWork> {
        let unknown = |reason: String| NoWork::Unknown { reason };
        let state = self.ledger.load().map_err(|e| unknown(e.to_string()))?;
        let seat = seat_of(&state, session).or_else(|| state.seat_taken_by(session).cloned());
        let Some(seat) = seat else {
            return Err(NoWork::NoBrief {
                session: session.clone(),
            });
        };
        let claims = self.role(&seat).is_some_and(|role| role.claims);
        if let Some(bead) = seat.bead.as_ref().filter(|_| claims) {
            let held = self.store.show(bead).map_err(|e| unknown(e.to_string()))?;
            if held.state == BeadState::Closed {
                return Err(NoWork::Closed { bead: bead.clone() });
            }
            let owner = held.owner.map(|owner| owner.seat);
            if owner.as_ref() != Some(&seat) {
                return Err(NoWork::NotOwner {
                    bead: bead.clone(),
                    owner,
                });
            }
        }
        let mine = state.intents.iter().filter(|(id, intent)| {
            let receipt = intent.receipt.as_ref();
            id.seat() == &seat && receipt.is_some_and(|receipt| receipt.session == *session)
        });
        for (_, intent) in mine {
            match hold(&self.store, &intent.bead, &seat) {
                Ok(None) => {}
                Ok(Some(by)) => return Err(NoWork::Held { by }),
                Err(error) => return Err(unknown(error.to_string())),
            }
        }
        Ok(())
    }

    /// Whether nothing of a session that reported is left at a seat, so
    /// the seat can have another one. Stops the program of the session when
    /// its time is over.
    ///
    /// The program is the harness's terminal program and does not end by
    /// itself. It is given `REPORT_GRACE` after its report, so the answer
    /// to the report reaches it. Until it is gone, for certain, the seat is
    /// neither pointed to a summon nor given a second session. A mux that
    /// cannot be reached now, or does not stop it, is asked again at the
    /// next pass.
    pub(crate) fn make_way(
        &mut self,
        state: &mut LedgerState,
        seat: &SeatAddress,
        now: Timestamp,
    ) -> Result<bool, LedgerError> {
        let Some(reported) = state.ending.get(seat).copied() else {
            return Ok(true);
        };
        let gone = match self.session_of(state, seat) {
            Err(_) => false,
            Ok((_, None)) => true,
            Ok((arena, Some(session))) => {
                now >= later(reported, REPORT_GRACE)
                    && self.stop_session(state, &arena, &session.id)?
                    && matches!(self.session_of(state, seat), Ok((_, None)))
            }
        };
        if gone {
            state.ending.remove(seat);
            self.ledger.save(state)?;
        }
        Ok(gone)
    }

    /// Ends the programs of the sessions that reported.
    pub(crate) fn endings(
        &mut self,
        state: &mut LedgerState,
        now: Timestamp,
    ) -> Result<(), LedgerError> {
        let seats: Vec<SeatAddress> = state.ending.keys().cloned().collect();
        for seat in self.left(Stage::Endings, seats, ToString::to_string) {
            if self.enough(Stage::Endings, || seat.to_string()) {
                break;
            }
            self.make_way(state, &seat, now)?;
        }
        Ok(())
    }

    /// The tracker bead of the Project: the first bead of that kind.
    pub(crate) fn tracker(&self) -> Result<Option<BeadId>, BeadError> {
        let filter = BeadFilter {
            kind: Some(BeadKind::Tracker),
            ..BeadFilter::default()
        };
        let trackers = self.store.list(&filter)?;
        Ok(trackers.into_iter().next().map(|bead| bead.id))
    }

    /// The bead a fact about the session of a seat is recorded on: the bead
    /// of the seat when the seat owns it, else the tracker bead.
    ///
    /// A fact on a bead may wake its owner, so the end of a session is
    /// never recorded on a bead that another seat owns.
    pub(crate) fn home(&self, seat: &SeatAddress) -> Result<Option<BeadId>, BeadError> {
        if let Some(bead) = &seat.bead {
            match self.store.show(bead) {
                Ok(held) if held.owner.as_ref().is_some_and(|owner| owner.seat == *seat) => {
                    return Ok(Some(bead.clone()));
                }
                Ok(_) | Err(BeadError::NotFound { .. }) => {}
                Err(error) => return Err(error),
            }
        }
        self.tracker()
    }

    /// Ends the session of a seat in the state: the summons it had received
    /// are finished, and the fact that it ended is put down to be recorded
    /// on `home`. With `keep`, the summons that session received stay: it
    /// is the session that took the seat over.
    pub(crate) fn end_session(
        &self,
        state: &mut LedgerState,
        seat: &SeatAddress,
        keep: Option<&SessionId>,
        end: SessionEnd,
        home: Option<BeadId>,
        now: Timestamp,
    ) {
        state.intents.retain(|id, intent| {
            let Some(receipt) = &intent.receipt else {
                return true;
            };
            id.seat() != seat || keep == Some(&receipt.session)
        });
        if let Some(bead) = home {
            let fact = FactIntent {
                bead,
                fact: Fact::SessionEnded {
                    seat: seat.clone(),
                    end,
                },
                at: now,
                after: state.cursor,
            };
            if !state.facts.contains(&fact) {
                state.facts.push(fact);
            }
        }
        // The seat has no session now. Mail it has not handled must not
        // wait for a wake that never comes.
        if keep.is_none() {
            self.wake_for_mail(state, seat, now);
        }
    }

    /// Records the facts the ledger holds, oldest first, each once: a fact
    /// that is on its bead already, from before a crash, is not recorded
    /// again. When the work store cannot be asked the facts stay where they
    /// are.
    pub(crate) fn settle(&mut self, state: &mut LedgerState) -> Result<(), LedgerError> {
        while let Some(intent) = state.facts.first().cloned() {
            if self.enough(Stage::Endings, String::new) {
                break;
            }
            let what = ChangeKind::from(intent.fact.clone());
            let Ok(changes) = self.store.changes_since(intent.after) else {
                return Ok(());
            };
            let recorded = changes.iter().any(|change| {
                change.bead == intent.bead
                    && change.actor == Actor::Daemon
                    && change.at == intent.at
                    && change.what == what
            });
            if !recorded {
                let daemon = Actor::Daemon;
                let done = (self.store).record_fact(&daemon, &intent.bead, intent.fact, intent.at);
                match done {
                    // A bead that is gone takes no fact.
                    Ok(()) | Err(BeadError::NotFound { .. }) => {}
                    Err(_) => return Ok(()),
                }
            }
            state.facts.remove(0);
            self.ledger.save(state)?;
        }
        Ok(())
    }

    /// Asks the mux about every seat with a session in work, and about
    /// every seat taken by hand. A session that is certainly gone and has
    /// not reported has crashed: its summons are finished and the fact is
    /// put down. A seat whose terminal is certainly closed is free again.
    /// A session that runs is watched (`silence`). One nobody can ask about
    /// is left alone.
    pub(crate) fn sessions(
        &mut self,
        state: &mut LedgerState,
        now: Timestamp,
        ticked: &mut Ticked,
    ) -> Result<(), LedgerError> {
        let mut in_work = BTreeSet::new();
        let mut refused = BTreeSet::new();
        for (id, intent) in &state.intents {
            if intent.receipt.is_some() {
                in_work.insert(id.seat().clone());
            } else if intent.refused.is_some() {
                refused.insert(id.seat().clone());
            }
        }
        // What was seen of a session goes with it.
        let before = state.watched.len();
        state.watched.retain(|seat, _| in_work.contains(seat));
        let mut changed = state.watched.len() != before;
        let mut seats: BTreeSet<SeatAddress> = in_work.union(&refused).cloned().collect();
        seats.extend(state.seated.keys().cloned());
        let seats: Vec<SeatAddress> = seats.into_iter().collect();
        for seat in &self.left(Stage::Sessions, seats, ToString::to_string) {
            if self.enough(Stage::Sessions, || seat.to_string()) {
                break;
            }
            match self.session_of(state, seat) {
                Ok((_, None)) => {}
                Ok((arena, Some(session))) => {
                    self.watch(state, seat, (&arena, &session.id), now, ticked)?;
                    continue;
                }
                Err(_) => continue,
            }
            // The session that was refused its brief has ended, as told.
            let before = state.intents.len();
            state
                .intents
                .retain(|id, intent| id.seat() != seat || intent.refused.is_none());
            changed |= state.intents.len() != before;
            // The terminal of a seat taken by hand is closed.
            match self.vacate(state, seat, now) {
                Ok(None) => {}
                Ok(Some((_, crashed))) => {
                    if crashed {
                        ticked.crashed.push(seat.clone());
                    }
                    changed = true;
                    continue;
                }
                Err(_) => continue,
            }
            if in_work.contains(seat) {
                let Ok(home) = self.home(seat) else {
                    continue;
                };
                self.end_session(state, seat, None, SessionEnd::Crashed, home, now);
                ticked.crashed.push(seat.clone());
                changed = true;
            }
        }
        if changed {
            self.ledger.save(state)?;
        }
        Ok(())
    }

    /// Keeps the leases: renews the lease of an owned bead while the mux
    /// says the session of its owner runs, and puts down the fact when a
    /// lease has run out.
    ///
    /// When the mux cannot say, nothing is renewed. An owner that waits, as
    /// its bead says, has no session and its lease is suspended: no fact.
    /// A lease that ran out is recorded once.
    pub(crate) fn leases(
        &mut self,
        state: &mut LedgerState,
        now: Timestamp,
        ticked: &mut Ticked,
    ) -> Result<(), LedgerError> {
        let filter = BeadFilter {
            state: Some(BeadState::InProgress),
            ..BeadFilter::default()
        };
        let Ok(owned) = self.store.list(&filter) else {
            return Ok(());
        };
        let owners = owned.iter().filter_map(|bead| {
            let owner = bead.owner.as_ref()?;
            Some((bead.id.clone(), owner.seat.clone()))
        });
        let owners: BTreeMap<BeadId, SeatAddress> = owners.collect();
        let lease =
            |bead: &maykr_core::Bead| Some((bead.id.clone(), bead.owner.as_ref()?.lease_until));
        let mut leases: BTreeMap<BeadId, Timestamp> = owned.iter().filter_map(lease).collect();
        let mut changed = false;
        // The last tick had come as far as the worktrees.
        let owned = if self.was_cut_in(Stage::Trees) {
            Vec::new()
        } else {
            self.left(Stage::Leases, owned, |bead| bead.id.to_string())
        };
        for bead in owned {
            if self.enough(Stage::Leases, || bead.id.to_string()) {
                break;
            }
            let Some(owner) = bead.owner else {
                continue;
            };
            if owner.seat.project != self.config.project {
                continue;
            }
            if let Ok((_, Some(_))) = self.session_of(state, &owner.seat) {
                if owner.lease_until < later(now, self.config.lease / 2) {
                    let until = later(now, self.config.lease);
                    let daemon = Actor::Daemon;
                    let renewed = (self.store).renew(&daemon, &bead.id, owner.claim, until, now);
                    if renewed.is_ok() {
                        leases.insert(bead.id.clone(), until);
                    }
                }
                continue;
            }
            let waiting = bead.metadata.contains_key(WAITING_ON);
            let known = state.expired.get(&bead.id) == Some(&owner.lease_until);
            // Held work keeps its owner for as long as the hold lasts. When
            // the store cannot say, nothing is recorded.
            let steering = self.store.steering();
            let held = steering.effective(&self.store, &bead.id);
            let held = held.map_or(true, |effective| effective.hold_in_effect());
            if owner.lease_until < now && !waiting && !known && !held {
                state.expired.insert(bead.id.clone(), owner.lease_until);
                state.facts.push(FactIntent {
                    bead: bead.id.clone(),
                    fact: Fact::LeaseExpired,
                    at: now,
                    after: state.cursor,
                });
                ticked.expired.push(bead.id);
                changed = true;
            }
        }
        // A lease that was renewed, released or taken over is not the one
        // that was recorded.
        let before = state.expired.len();
        state
            .expired
            .retain(|bead, until| leases.get(bead) == Some(until));
        if changed || state.expired.len() != before {
            self.ledger.save(state)?;
        }
        self.forget_offers(state, &leases)?;
        self.retire(state, &owners, now)
    }
}
