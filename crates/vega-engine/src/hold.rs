//! The hold flow. A hold stops running work: the session of every owned
//! bead it covers is told to checkpoint and stop, and is stopped when it
//! still runs at the deadline. Clearing a hold wakes the owners again.

use vega_core::steering::STEER_HOLD;
use vega_core::{
    Actor, Bead, BeadError, BeadFilter, BeadId, BeadStore, Change, ChangeKind, Forge, Gate, Ledger,
    LedgerState, Mux, Reaction, ReactionIntent, SummonId, Timestamp,
};

use crate::Engine;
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
    /// The session was told. It has until then.
    Told { until: Timestamp },
    /// The session has time left, or the Arena cannot be asked.
    Wait,
}

impl<S: BeadStore, M: Mux, L: Ledger, G: Gate, F: Forge> Engine<S, M, L, G, F> {
    /// Carries a change of a hold by the Slayer to the owned beads below
    /// the bead it was made on. The rule matcher sees one bead at a time.
    ///
    /// A hold applied: one stop for every owned bead below. A hold cleared:
    /// the change is matched again for every owned bead below, as if it had
    /// been made there, so the rule for a cleared hold wakes each owner,
    /// unless another hold still covers the bead.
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
                for held in stopped {
                    if held.id == change.bead {
                        // The core gave the stop for the bead itself.
                        continue;
                    }
                    let stop = Reaction::StopSession { bead: held.id };
                    let known =
                        |held: &ReactionIntent| held.change == change.seq && held.reaction == stop;
                    if !state.reactions.iter().any(known) {
                        let intent =
                            ReactionIntent::new(change.seq, stop.clone(), HOLD_REASON, now);
                        state.reactions.push(intent);
                    }
                    pumped.reactions.push((change.seq, stop));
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
            _ => {}
        }
        Ok(())
    }

    /// The beads below a bead, at any depth, that have an owner, in the
    /// order of creation.
    fn owned_below(&self, top: &BeadId) -> Result<Vec<Bead>, BeadError> {
        let all = self.store.list(&BeadFilter::default())?;
        let is_below = |bead: &Bead| {
            let mut at = bead.parent.as_ref();
            // A bead has fewer beads above it than there are beads.
            for _ in 0..all.len() {
                match at {
                    Some(parent) if parent == top => return true,
                    Some(parent) => {
                        let above = all.iter().find(|bead| bead.id == *parent);
                        at = above.and_then(|bead| bead.parent.as_ref());
                    }
                    None => return false,
                }
            }
            false
        };
        let owned = all.iter().filter(|bead| bead.owner.is_some());
        Ok(owned.filter(|bead| is_below(bead)).cloned().collect())
    }

    /// Carries out the stop of the session on a held bead, as far as it can
    /// be carried out now.
    ///
    /// The session of the owner is told once to checkpoint and stop. When
    /// it still runs at the deadline, the mux stops it. The owner keeps the
    /// bead either way. A hold that was cleared meanwhile stops nothing.
    pub(crate) fn stop(
        &mut self,
        state: &LedgerState,
        intent: &ReactionIntent,
        bead: &BeadId,
        now: Timestamp,
    ) -> Stop {
        let held = match self.store.show(bead) {
            Ok(held) => held,
            Err(BeadError::NotFound { .. }) => return Stop::Done,
            Err(_) => return Stop::Wait,
        };
        let Some(owner) = held.owner else {
            return Stop::Done;
        };
        match self.store.steering().effective(&self.store, bead) {
            Ok(effective) if effective.hold_in_effect() => {}
            Ok(_) => return Stop::Done,
            Err(_) => return Stop::Wait,
        }
        if self.role(&owner.seat).is_none() {
            // Not a seat of this Project's daemon: it has no session here.
            return Stop::Done;
        }
        if state.ending.contains_key(&owner.seat) {
            // It has reported: it works no more and is stopped anyway.
            return Stop::Done;
        }
        let (arena, session) = match self.session_of(&owner.seat) {
            Ok((arena, Some(session))) => (arena, session),
            Ok((_, None)) => return Stop::Done,
            // Unknown stops: the Arena is asked again at the next tick.
            Err(_) => return Stop::Wait,
        };
        match intent.deadline {
            None => match self.mux.send(&arena, &session.id, HOLD_TEXT) {
                Ok(()) => Stop::Told {
                    until: later(now, self.config.hold_deadline),
                },
                Err(_) => Stop::Wait,
            },
            Some(deadline) if now >= deadline => match self.mux.stop(&arena, &session.id) {
                Ok(()) => Stop::Done,
                Err(_) => Stop::Wait,
            },
            Some(_) => Stop::Wait,
        }
    }
}
