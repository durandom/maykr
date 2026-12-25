//! A seat the Slayer took by hand.
//!
//! The Slayer opens a session himself, in a terminal of his own, and makes
//! it the session of the coordinating role's seat. The ledger holds that
//! (`LedgerState::seated`), and the mux of the Project lists the terminal
//! as the running session of the seat from then on. So everything else
//! stays as it is: a summon for the seat finds a running session and is
//! typed into it as a pointer, and no second session is started.
//!
//! What differs from a session the daemon started:
//!
//! ```text
//! a report  finishes the summons, and ends neither the terminal nor the
//!           seat: the terminal is the Slayer's, and nothing stops it
//! the cap   does not count it
//! work      the session may work between two summons, as the Slayer may
//! the end   the seat is free again when the Slayer leaves it, takes it
//!           again or closes the terminal. What the session had received
//!           and not reported is a crash then: the rule for a seat whose
//!           session crashed wakes the seat
//! ```
//!
//! While the ledger holds a seat as taken, no session of the daemon runs
//! for it: a seat is not taken while one does, and none is started before
//! a closed terminal has given the seat back.

use std::fmt;

use maykr_core::{
    BeadError, BeadStore, Forge, Gate, Ledger, LedgerError, LedgerState, Mux, SeatAddress, Seated,
    SessionEnd, Timestamp,
};
use thiserror::Error;

use crate::Engine;

/// Why a seat was not taken, or not left. The ledger is as it was.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SeatError {
    /// Only the seat of the coordinating role of the Project is taken by
    /// hand, in the Arena of that role.
    #[error("only the seat of the coordinating role of the Project is taken by hand")]
    NoSuchSeat,
    /// The seat is filled.
    #[error("the seat is in use: {0}")]
    InUse(HeldBy),
    /// The Arena or the work store could not be asked. Unknown stops.
    #[error("it cannot be known whether the seat is free: {reason}")]
    Unknown { reason: String },
    /// Nobody took the seat by hand: there is nothing to leave.
    #[error("the seat is not taken by hand")]
    NotTaken,
    #[error(transparent)]
    Ledger(#[from] LedgerError),
}

/// What fills a seat that was to be taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeldBy {
    /// A session the daemon started runs for it.
    Session,
    /// Its session reported, and the daemon has not seen its program gone
    /// yet.
    Reported,
    /// A session received a summon for it and has not reported. Whether it
    /// is gone, the daemon has not found yet.
    Unfinished,
    /// Another terminal holds it, and is there.
    Terminal { name: String },
}

impl fmt::Display for HeldBy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Session => f.write_str("a session of the daemon runs for it"),
            Self::Reported => f.write_str("its session reported and is not gone yet"),
            Self::Unfinished => {
                f.write_str("a session had a summon for it and has not reported yet")
            }
            Self::Terminal { name } => write!(f, "the terminal {name} holds it"),
        }
    }
}

impl<S: BeadStore, M: Mux, L: Ledger, G: Gate, F: Forge> Engine<S, M, L, G, F> {
    /// Makes a session the Slayer opened the session of a seat: writes down
    /// what fills the seat from now on. Whoever calls has found the
    /// terminal and made the token of the session.
    ///
    /// A seat is not taken while anything else fills it: a session of the
    /// daemon, one that reported and is not gone, one that has a summon
    /// and has not reported, or another terminal that is there. When that
    /// cannot be known, it is not taken either.
    ///
    /// The terminal that holds the seat may take it again: the answer to
    /// the first time can be lost. And a terminal that is gone is replaced.
    /// The answer then is what the ledger held before, so that the token of
    /// that session can be ended. To the daemon it is another session: what
    /// the one before had received and not reported is a crash.
    pub fn take_seat(
        &mut self,
        seat: &SeatAddress,
        taken: Seated,
        now: Timestamp,
    ) -> Result<Option<Seated>, SeatError> {
        let coordinates = seat.role == *self.rules.coordinator()
            && seat.project == self.config.project
            && seat.bead.is_none();
        let arena = self.role(seat).map(|role| role.arena.clone());
        let Some(arena) = arena.filter(|arena| coordinates && *arena == taken.arena) else {
            return Err(SeatError::NoSuchSeat);
        };
        let unknown = |reason: String| SeatError::Unknown { reason };
        let mut state = self.ledger.load()?;
        if state.ending.contains_key(seat) {
            return Err(SeatError::InUse(HeldBy::Reported));
        }
        let before = state.seated.get(seat).cloned();
        let sessions = self.mux.list(&arena);
        let sessions = sessions.map_err(|error| unknown(error.to_string()))?;
        let of_seat =
            |session: &&maykr_core::Session| session.running && session.spec.seat == *seat;
        for session in sessions.iter().filter(of_seat) {
            let held = match &before {
                // The terminal that asks is the one that holds the seat.
                Some(held) if held.id == session.id => {
                    if held.terminal.name == taken.terminal.name {
                        continue;
                    }
                    let name = held.terminal.name.clone();
                    HeldBy::Terminal { name }
                }
                _ => HeldBy::Session,
            };
            return Err(SeatError::InUse(held));
        }
        let theirs = before.as_ref().map(|held| &held.session);
        let unfinished = state.intents.iter().any(|(id, intent)| {
            let receipt = intent.receipt.as_ref();
            id.seat() == seat && receipt.is_some_and(|receipt| Some(&receipt.session) != theirs)
        });
        if unfinished {
            return Err(SeatError::InUse(HeldBy::Unfinished));
        }
        (self.vacate(&mut state, seat, now)).map_err(|error| unknown(error.to_string()))?;
        state.seated.insert(seat.clone(), taken);
        self.ledger.save(&state)?;
        let _ = self.settle(&mut state);
        Ok(before)
    }

    /// Gives a seat back that was taken by hand, and says what the ledger
    /// held of it. Nothing is stopped: the terminal is the Slayer's. What
    /// its session had received and not reported is a crash.
    pub fn leave_seat(&mut self, seat: &SeatAddress, now: Timestamp) -> Result<Seated, SeatError> {
        let mut state = self.ledger.load()?;
        let left = self.vacate(&mut state, seat, now);
        let left = left.map_err(|error| SeatError::Unknown {
            reason: error.to_string(),
        })?;
        let Some((left, _)) = left else {
            return Err(SeatError::NotTaken);
        };
        self.ledger.save(&state)?;
        let _ = self.settle(&mut state);
        Ok(left)
    }

    /// Takes a seat out of the hands that held it, in the state: what
    /// their session had received and not reported is a crash, put down
    /// for the tracker bead. Gives what the ledger held of the seat, and
    /// whether that was a crash; nothing when nobody had taken it.
    ///
    /// Nothing is saved here. When the work store cannot say where the
    /// fact belongs, the state is as it was.
    pub(crate) fn vacate(
        &self,
        state: &mut LedgerState,
        seat: &SeatAddress,
        now: Timestamp,
    ) -> Result<Option<(Seated, bool)>, BeadError> {
        let Some(held) = state.seated.get(seat).cloned() else {
            return Ok(None);
        };
        let received = state.intents.iter().any(|(id, intent)| {
            let receipt = intent.receipt.as_ref();
            id.seat() == seat && receipt.is_some_and(|receipt| receipt.session == held.session)
        });
        if received {
            let home = self.home(seat)?;
            self.end_session(state, seat, None, SessionEnd::Crashed, home, now);
        }
        state.seated.remove(seat);
        Ok(Some((held, received)))
    }
}
