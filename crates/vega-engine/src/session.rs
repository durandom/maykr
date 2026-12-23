//! The life of a session: it ends with a report or without one, its seat
//! keeps the bead, and the daemon keeps the lease while the session runs.

use std::collections::{BTreeMap, BTreeSet};

use thiserror::Error;
use vega_core::{
    Actor, BeadError, BeadFilter, BeadId, BeadKind, BeadState, BeadStore, BeadUpdate, ChangeKind,
    Fact, FactIntent, Forge, Gate, Ledger, LedgerError, LedgerState, Mux, Report, SeatAddress,
    SessionEnd, SessionId, SummonId, Timestamp, WaitingOn,
};

use crate::brief::hold;
use crate::engine::later;
use crate::{Engine, EngineError, Ticked};

pub use vega_core::protocol::WAITING_ON;

/// What `waiting-on` says when the owner waits on the Slayer.
pub const WAITING_ON_SLAYER: &str = "slayer";

/// What became of a report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reported {
    /// The seat whose session reported.
    pub seat: SeatAddress,
    /// The bead the fact is recorded on: the bead of the seat when the seat
    /// owns it, else the tracker bead of the Project. `None` when the
    /// Project has no tracker bead: then no fact is recorded.
    pub recorded_on: Option<BeadId>,
}

/// What stands against a session ending its turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stop {
    /// The summons of its seat that were carried out and whose brief
    /// nobody fetched: the one it was started under, or ones it was
    /// pointed to since. Oldest first.
    pub waiting: Vec<SummonId>,
    /// The session has work it did not report on.
    pub report_due: bool,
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
    /// are all closed. See `finished`.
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
        let home = self.home(&seat)?;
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
        })
    }

    /// Whether a session may go on working: the check a harness hook makes
    /// before each tool call. It reads the ledger and a few beads, and
    /// writes nothing.
    ///
    /// A session may work when it has fetched a brief that is not finished,
    /// the bead its seat claims is open and still its seat's, and no hold is
    /// in effect for that bead or for the bead of a summon it received.
    pub fn may_work(&self, session: &SessionId, _now: Timestamp) -> Result<(), NoWork> {
        let unknown = |reason: String| NoWork::Unknown { reason };
        let state = self.ledger.load().map_err(|e| unknown(e.to_string()))?;
        let Some(seat) = seat_of(&state, session) else {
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

    /// What stands against the session of a seat ending its turn: the
    /// question a harness asks at each turn boundary. This is how a summon
    /// reaches a session that runs. It writes nothing.
    pub fn may_stop(&self, seat: &SeatAddress, session: &SessionId) -> Result<Stop, EngineError> {
        let state = self.ledger.load()?;
        let of_seat = || state.intents.iter().filter(|(id, _)| id.seat() == seat);
        let mut waiting: Vec<_> = of_seat()
            .filter(|(_, intent)| {
                intent.fired_at.is_some() && intent.receipt.is_none() && intent.refused.is_none()
            })
            .map(|(id, intent)| (intent.intended_at, id.clone()))
            .collect();
        waiting.sort();
        let report_due = of_seat().any(|(_, intent)| {
            let receipt = intent.receipt.as_ref();
            receipt.is_some_and(|receipt| receipt.session == *session)
        });
        Ok(Stop {
            waiting: waiting.into_iter().map(|(_, id)| id).collect(),
            report_due,
        })
    }

    /// Takes the word of a session's program that it is ending. `summon`
    /// is the one the session was started under: the name the mux knows
    /// it by.
    ///
    /// A session that has work and did not report has crashed: its summons
    /// are finished and the fact is put down, as the beat would do once
    /// the mux says the session is gone. A session with nothing in work
    /// (it fetched no brief, or it reported) leaves nothing to record:
    /// `None`.
    ///
    /// Either way the mux is told to stop the session. A program that says
    /// it is ending may take a moment to be gone, and a seat whose mux
    /// still says "running" would be pointed to its next summon instead of
    /// being started for it.
    pub fn ended(
        &mut self,
        seat: &SeatAddress,
        session: &SessionId,
        summon: &SummonId,
        now: Timestamp,
    ) -> Result<Option<Reported>, EngineError> {
        let mut state = self.ledger.load()?;
        let crashed = seat_of(&state, session).is_some();
        let home = if crashed { self.home(seat)? } else { None };
        if crashed {
            self.end_session(
                &mut state,
                seat,
                None,
                SessionEnd::Crashed,
                home.clone(),
                now,
            );
            self.ledger.save(&state)?;
        }
        // A mux that cannot be reached now is asked again by the beat.
        if let Some(role) = self.role(seat) {
            let arena = role.arena.clone();
            let _ = self.mux.stop(&arena, summon);
        }
        if !crashed {
            return Ok(None);
        }
        // Should the fact not get onto the bead now, it is in the ledger
        // and the next tick sees to it.
        let _ = self.settle(&mut state);
        Ok(Some(Reported {
            seat: seat.clone(),
            recorded_on: home,
        }))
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

    /// Asks the mux about every seat with a session in work. A session that
    /// is certainly gone and has not reported has crashed: its summons are
    /// finished and the fact is put down. A session that runs, or one
    /// nobody can ask about, is left alone.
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
        let mut changed = false;
        for seat in in_work.union(&refused) {
            let Ok((_, None)) = self.session_of(seat) else {
                continue;
            };
            // The session that was refused its brief has ended, as told.
            let before = state.intents.len();
            state
                .intents
                .retain(|id, intent| id.seat() != seat || intent.refused.is_none());
            changed |= state.intents.len() != before;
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
        let mut leases = BTreeMap::new();
        let mut changed = false;
        for bead in owned {
            let Some(owner) = bead.owner else {
                continue;
            };
            leases.insert(bead.id.clone(), owner.lease_until);
            if owner.seat.project != self.config.project {
                continue;
            }
            if let Ok((_, Some(_))) = self.session_of(&owner.seat) {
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
        Ok(())
    }
}
