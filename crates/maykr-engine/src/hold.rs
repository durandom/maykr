//! The hold flow. A hold stops running work: the session of every owned
//! bead it covers is told to checkpoint and stop, and is stopped when it
//! still runs at the deadline. Clearing a hold wakes the owners again.

use maykr_core::steering::{STEER_HOLD, below};
use maykr_core::{
    Actor, Bead, BeadError, BeadFilter, BeadId, BeadStore, Change, ChangeKind, Forge, Gate, Ledger,
    LedgerError, LedgerState, Mux, MuxError, Reaction, ReactionIntent, Sent, SummonId, Timestamp,
    field,
};

use crate::Engine;
use crate::deliver::{How, decide};
use crate::engine::{Pumped, later};

/// What a session is told when a hold covers its bead. It has until the
/// deadline to commit what it has, report and end.
pub const HOLD_TEXT: &str = "hold: checkpoint and stop";

/// Why a session is stopped on a hold. It is what the reaction says.
pub(crate) const HOLD_REASON: &str = "The Slayer applied a hold.";

/// What became of a stop.
pub(crate) enum Stop {
    /// Nothing is left to do: no hold, no owner, no session, or the
    /// session was stopped.
    Done,
    /// The session has time left, or the Arena cannot be asked.
    Wait,
}

/// Puts down the stop of the session on a bead that came under a hold by
/// this change, once.
fn stop_it(
    state: &mut LedgerState,
    change: &Change,
    bead: BeadId,
    now: Timestamp,
    pumped: &mut Pumped,
) {
    let stop = Reaction::StopSession { bead };
    let known = |held: &ReactionIntent| held.change == change.seq && held.reaction == stop;
    if !state.reactions.iter().any(known) {
        let intent = ReactionIntent::new(change.seq, stop.clone(), HOLD_REASON, now);
        state.reactions.push(intent);
    }
    pumped.reactions.push((change.seq, stop));
}

impl<S: BeadStore, M: Mux, L: Ledger, G: Gate, F: Forge> Engine<S, M, L, G, F> {
    /// Carries a change of a hold by the Slayer to the owned beads below
    /// the bead it was made on. The rule matcher sees one bead at a time.
    ///
    /// A hold applied: one stop for every owned bead below. A hold cleared:
    /// the change is matched again for every owned bead below, as if it had
    /// been made there, so the rule for a cleared hold wakes each owner,
    /// unless another hold still covers the bead.
    ///
    /// A bead moved by the Slayer comes under a hold or leaves one with all
    /// that lies below it: that is the same as a hold applied or cleared.
    pub(crate) fn spread(
        &mut self,
        state: &mut LedgerState,
        change: &Change,
        now: Timestamp,
        pumped: &mut Pumped,
        new: &mut Vec<SummonId>,
    ) -> Result<(), BeadError> {
        if change.actor != Actor::Slayer {
            return Ok(());
        }
        match &change.what {
            ChangeKind::LabelAdded { label } if label == STEER_HOLD => {
                let steering = self.store.steering();
                let stopped = steering.stopped_by_hold(&self.store, &change.bead)?;
                // The core gave the stop for the bead itself.
                let below = stopped.into_iter().filter(|held| held.id != change.bead);
                for held in below {
                    stop_it(state, change, held.id, now, pumped);
                }
            }
            ChangeKind::LabelRemoved { label } if label == STEER_HOLD => {
                for owned in self.owned_below(&change.bead)? {
                    let there = Change {
                        bead: owned.id.clone(),
                        ..change.clone()
                    };
                    self.react(state, &there, &owned, now, pumped, new)?;
                }
            }
            ChangeKind::FieldSet { field, before, .. } if field == field::PARENT => {
                let steering = self.store.steering();
                let before = before.as_deref().and_then(|id| id.parse().ok());
                let was_held = match &before {
                    Some(before) => steering.effective(&self.store, before)?.hold_in_effect(),
                    None => false,
                };
                let mut moved = self.owned_below(&change.bead)?;
                let own = self.store.show(&change.bead)?;
                moved.extend(Some(own).filter(|own| own.owner.is_some()));
                for owned in moved {
                    let steering = self.store.steering();
                    if steering.effective(&self.store, &owned.id)?.hold_in_effect() {
                        stop_it(state, change, owned.id, now, pumped);
                    } else if was_held {
                        let label = STEER_HOLD.to_owned();
                        let there = Change {
                            bead: owned.id.clone(),
                            what: ChangeKind::LabelRemoved { label },
                            ..change.clone()
                        };
                        self.react(state, &there, &owned, now, pumped, new)?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// The beads below a bead, at any depth, that have an owner, in the
    /// order of creation.
    fn owned_below(&self, top: &BeadId) -> Result<Vec<Bead>, BeadError> {
        let all = self.store.list(&BeadFilter::default())?;
        let owned = |bead: &&Bead| bead.id != *top && bead.owner.is_some();
        let below = below(&all, top).into_iter();
        Ok(below.filter(owned).cloned().collect())
    }

    /// Carries out the stop of the session on a held bead, as far as it can
    /// be carried out now.
    ///
    /// The session of the owner is told once to checkpoint and stop, under
    /// the rules a pointer is typed under (`deliver`): never into a blocked
    /// session, a dialog or a draft, and unknown is not taken for free. A
    /// session that cannot be told now is looked at again at every pass.
    ///
    /// Its time runs from the first look, told or not: a hold always wins,
    /// and no draft holds it up. At the deadline the mux stops the session.
    /// What was not committed by then stays in its worktree. The owner keeps
    /// the bead either way. A hold that was cleared meanwhile stops nothing.
    /// Its screen need not be readable for that: the mux has just listed it
    /// as running. While the Arena cannot be asked, no time begins.
    pub(crate) fn stop(
        &mut self,
        state: &mut LedgerState,
        at: usize,
        bead: &BeadId,
        now: Timestamp,
    ) -> Result<Stop, LedgerError> {
        let held = match self.store.show(bead) {
            Ok(held) => held,
            Err(BeadError::NotFound { .. }) => return Ok(Stop::Done),
            Err(_) => return Ok(Stop::Wait),
        };
        let Some(owner) = held.owner else {
            return Ok(Stop::Done);
        };
        match self.store.steering().effective(&self.store, bead) {
            Ok(effective) if effective.hold_in_effect() => {}
            Ok(_) => return Ok(Stop::Done),
            Err(_) => return Ok(Stop::Wait),
        }
        if self.role(&owner.seat).is_none() {
            // Not a seat of this Project's daemon: it has no session here.
            return Ok(Stop::Done);
        }
        if state.ending.contains_key(&owner.seat) {
            // It has reported: it works no more and is stopped anyway.
            return Ok(Stop::Done);
        }
        let (arena, session) = match self.session_of(state, &owner.seat) {
            Ok((arena, Some(session))) => (arena, session),
            Ok((_, None)) => return Ok(Stop::Done),
            // Unknown stops: the Arena is asked again at the next tick.
            Err(_) => return Ok(Stop::Wait),
        };
        let deadline = state.reactions[at].deadline;
        if deadline.is_some_and(|deadline| now >= deadline) {
            return Ok(if self.stop_session(state, &arena, &session.id)? {
                Stop::Done
            } else {
                Stop::Wait
            });
        }
        if state.reactions[at].told {
            return Ok(Stop::Wait);
        }
        let view = self.mux.view(&arena, &session.id);
        if deadline.is_none() {
            state.reactions[at].deadline = Some(later(now, self.config.hold_deadline));
            self.ledger.save(state)?;
        }
        let sent = match decide(&view) {
            Err(_) => return Ok(Stop::Wait),
            Ok(How::Freely) => {
                (self.mux.send(&arena, &session.id, HOLD_TEXT)).map(|()| Sent::Typed)
            }
            Ok(How::IntoTheBox(seen)) => {
                (self.mux).send_if_unchanged(&arena, &session.id, HOLD_TEXT, &seen)
            }
        };
        match sent {
            // Written down after the typing: a daemon that dies in between
            // tells it twice, which does no harm; the other way round it
            // might never be told. A mux that cannot say how far it got may
            // have typed it, and would be asked at every pass: once is
            // enough.
            Ok(Sent::Typed) | Err(MuxError::Failed { .. }) => {
                state.reactions[at].told = true;
                self.ledger.save(state)?;
            }
            // Nothing was typed, for certain.
            Ok(Sent::Changed) | Err(MuxError::NotRunning { .. } | MuxError::Unreachable { .. }) => {
            }
        }
        Ok(Stop::Wait)
    }
}
