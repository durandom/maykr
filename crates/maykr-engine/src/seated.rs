//! A seat the Slayer filled with a session he sits at.
//!
//! He does it in one of two ways. By hand: he opens a session himself, in
//! a terminal of his own, and makes it the session of the coordinating
//! role's seat (`take_seat`). Or he has the daemon open one for him
//! (`open_seat`), which starts it through the mux as it starts every
//! session. That goes for every role with one seat for the Project: which
//! of them he may open, their role files say, and who calls has asked. The
//! ledger holds either (`LedgerState::seated`), and the mux of the Project
//! lists the session as the running session of the seat. So everything
//! else stays as it is: a summon for the seat finds a running session and
//! is typed into it as a pointer, and no second session is started.
//!
//! What differs from a session the daemon started by itself:
//!
//! ```text
//! a report  finishes the summons, and ends neither the session nor the
//!           seat
//! the cap   does not count it
//! work      the session may work between two summons, as the Slayer may
//! typing    a pointer goes into an input box that was seen empty, never
//!           blindly: the session may stand at a question for the Slayer
//! the end   the seat is free again when the Slayer leaves it, takes it
//!           again, or the session is gone. What the session had received
//!           and not reported is a crash then: the rule for a seat whose
//!           session crashed wakes the seat
//! ```
//!
//! And what differs between the two: a terminal the Slayer opened is his,
//! and nothing stops it. A session the daemon opened is the daemon's to
//! end: when the Slayer leaves the seat its program is stopped, after the
//! time a session has after its report.
//!
//! While the ledger holds a seat as filled, no session the daemon starts
//! by itself runs for it: a seat is not filled while one does, and none is
//! started before the session that is gone has given the seat back.

use std::fmt;

use maykr_core::harness::Choice;
use maykr_core::{
    ArenaName, BeadError, BeadStore, Forge, Gate, LaunchSpec, Ledger, LedgerError, LedgerState,
    Mux, SeatAddress, Seated, Secret, SessionEnd, Started, SummonId, Timestamp,
};
use thiserror::Error;

use crate::Engine;
use crate::hidden::may_run_on;

/// Why a seat was not filled, or not left. Nothing runs that did not run
/// before.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SeatError {
    /// The Slayer fills only a seat there is one of in the Project, in the
    /// Arena of its role. By hand he takes only that of the coordinating
    /// role.
    #[error(
        "only a seat of the Project without a bead is opened, in the Arena of its role, and only \
         that of the coordinating role is taken by hand"
    )]
    NoSuchSeat,
    /// The seat is filled.
    #[error("the seat is in use: {0}")]
    InUse(HeldBy),
    /// The Arena or the work store could not be asked, or the session was
    /// not started. Unknown stops.
    #[error("it cannot be known whether the seat is free: {reason}")]
    Unknown { reason: String },
    /// The Slayer did not fill the seat: there is nothing to leave.
    #[error("the seat is neither taken by hand nor opened")]
    NotTaken,
    #[error(transparent)]
    Ledger(#[from] LedgerError),
}

/// What fills a seat that was to be filled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeldBy {
    /// A session the daemon started by itself runs for it, under this id.
    Session { id: SummonId },
    /// Its session is over, and the daemon has not seen its program gone
    /// yet: it reported, the Slayer left it, or its start failed.
    Ending,
    /// A session received a summon for it and has not reported. Whether it
    /// is gone, the daemon has not found yet.
    Unfinished,
    /// Another terminal holds it, and is there.
    Terminal { name: String },
    /// A session the daemon opened for the Slayer fills it, under this id,
    /// until he leaves the seat.
    Opened { id: SummonId },
}

impl fmt::Display for HeldBy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Session { id } => write!(f, "the session {id} of the daemon runs for it"),
            Self::Ending => f.write_str("its session is over and its program is not gone yet"),
            Self::Unfinished => {
                f.write_str("a session had a summon for it and has not reported yet")
            }
            Self::Terminal { name } => write!(f, "the terminal {name} holds it"),
            Self::Opened { id } => {
                write!(
                    f,
                    "the session {id} was opened for it: leave the seat first"
                )
            }
        }
    }
}

/// What became of an opening.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opened {
    /// A session was started for the seat.
    New,
    /// One the daemon opened before fills the seat, and runs: nothing was
    /// started. This is what the ledger holds of it.
    Already(Box<Seated>),
    /// One the daemon started by itself runs for the seat, under this id:
    /// nothing was started, and the ledger is as it was. It is not made one
    /// of the Slayer's: it ends with its report, as every session of the
    /// daemon's own does.
    Runs { id: SummonId },
}

impl<S: BeadStore, M: Mux, L: Ledger, G: Gate, F: Forge> Engine<S, M, L, G, F> {
    /// The Arena a seat is filled in by the Slayer: the one of its role,
    /// for a seat this Project has one of, when the session is to be there.
    fn slayers(&self, seat: &SeatAddress, filled: &Seated) -> Result<ArenaName, SeatError> {
        // A seat without a bead that fits is one of a role with one seat for
        // the Project.
        let fits = seat.bead.is_none() && self.configured(seat).is_ok();
        let arena = self.role(seat).map(|role| role.arena.clone());
        arena
            .filter(|arena| fits && *arena == filled.arena)
            .ok_or(SeatError::NoSuchSeat)
    }

    /// Whether a session other than the one the ledger holds for the seat
    /// received a summon for it and has not reported.
    fn unfinished(state: &LedgerState, seat: &SeatAddress) -> bool {
        let theirs = state.seated.get(seat).map(|held| &held.session);
        state.intents.iter().any(|(id, intent)| {
            let receipt = intent.receipt.as_ref();
            id.seat() == seat && receipt.is_some_and(|receipt| Some(&receipt.session) != theirs)
        })
    }

    /// Makes a session the Slayer opened the session of a seat: writes down
    /// what fills the seat from now on. Whoever calls has found the
    /// terminal and made the token of the session. Only the seat of the
    /// coordinating role is taken so.
    ///
    /// A seat is not taken while anything else fills it: a session of the
    /// daemon, one that reported and is not gone, one that has a summon
    /// and has not reported, or another terminal that is there. When that
    /// cannot be known, it is not taken either. A session the daemon
    /// opened for the Slayer holds its seat until he leaves it.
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
        if seat.role != *self.rules.coordinator() {
            return Err(SeatError::NoSuchSeat);
        }
        let arena = self.slayers(seat, &taken)?;
        let unknown = |reason: String| SeatError::Unknown { reason };
        let mut state = self.ledger.load()?;
        if state.ending.contains_key(seat) {
            return Err(SeatError::InUse(HeldBy::Ending));
        }
        let before = state.seated.get(seat).cloned();
        let sessions = self.mux.list(&arena);
        let sessions = sessions.map_err(|error| unknown(error.to_string()))?;
        let of_seat =
            |session: &&maykr_core::Session| session.running && session.spec.seat == *seat;
        let asks = taken.terminal.as_ref().map(|terminal| &terminal.name);
        for session in sessions.iter().filter(of_seat) {
            let held = before.as_ref().filter(|held| held.id == session.id);
            let held = match held.map(|held| &held.terminal) {
                // The terminal that asks is the one that holds the seat.
                Some(Some(holds)) if Some(&holds.name) == asks => continue,
                Some(Some(holds)) => HeldBy::Terminal {
                    name: holds.name.clone(),
                },
                Some(None) => HeldBy::Opened {
                    id: session.id.clone(),
                },
                None => HeldBy::Session {
                    id: session.id.clone(),
                },
            };
            return Err(SeatError::InUse(held));
        }
        if let Some(why) = may_run_on(&state, seat, &arena, &sessions) {
            return Err(unknown(why));
        }
        if Self::unfinished(&state, seat) {
            return Err(SeatError::InUse(HeldBy::Unfinished));
        }
        (self.vacate(&mut state, seat, now)).map_err(|error| unknown(error.to_string()))?;
        state.seated.insert(seat.clone(), taken);
        self.ledger.save(&state)?;
        let _ = self.settle(&mut state);
        Ok(before)
    }

    /// Opens a session for a seat, for the Slayer to sit at: writes down
    /// what fills the seat from now on, and starts the session through the
    /// mux, with the token whoever calls has made for it. The seat is one
    /// the Project has one of, whatever its role. That the Slayer opened it,
    /// and what they chose for it, goes with it to whoever plans its program
    /// (`Run::opened`), and is kept beside the seat. It runs on the model
    /// its role names, as a session the daemon starts for the seat by itself
    /// does, or on what that comes to on the harness they chose
    /// (`RoleConfig::model_for`): the seat has no bead, so no label is asked.
    ///
    /// A seat is not opened while anything else fills it, as it is not
    /// taken then. One that is open already, and runs, is not opened
    /// twice: the answer is what the ledger holds of it, so the Slayer can
    /// ask where it is after an answer that was lost. And where a session
    /// the daemon started by itself is at work, that is the session of the
    /// seat: none is started beside it, and the answer names it, so that he
    /// can go there. It stays what it was: how it runs and when it ends was
    /// settled at its start.
    ///
    /// A session of the seat that ended by itself keeps its terminal, with
    /// what it showed last. Once the new one runs, that has served its time
    /// and is forgotten: else two terminals of one name stood side by side.
    ///
    /// The ledger is written before the start. A daemon that dies in
    /// between leaves a seat without a session, which the next tick gives
    /// back, or a session that holds its seat. A start that did not start a
    /// session takes the seat out again and leaves it to the ticks to see
    /// that nothing runs for it (`make_way`): until then the seat gets no
    /// session.
    pub fn open_seat(
        &mut self,
        seat: &SeatAddress,
        opened: Seated,
        choice: Choice,
        token: Secret,
        now: Timestamp,
    ) -> Result<Opened, SeatError> {
        let arena = self.slayers(seat, &opened)?;
        let unknown = |reason: String| SeatError::Unknown { reason };
        let mut state = self.ledger.load()?;
        if state.ending.contains_key(seat) {
            return Err(SeatError::InUse(HeldBy::Ending));
        }
        let sessions = self.mux.list(&arena);
        let mut sessions = sessions.map_err(|error| unknown(error.to_string()))?;
        sessions.retain(|session| session.spec.seat == *seat);
        if let Some(session) = sessions.iter().find(|session| session.running) {
            let held = state.seated.get(seat);
            let held = held.filter(|held| held.id == session.id);
            return match held.map(|held| (held, &held.terminal)) {
                Some((open, None)) => Ok(Opened::Already(Box::new(open.clone()))),
                Some((_, Some(holds))) => Err(SeatError::InUse(HeldBy::Terminal {
                    name: holds.name.clone(),
                })),
                None => Ok(Opened::Runs {
                    id: session.id.clone(),
                }),
            };
        }
        if let Some(why) = may_run_on(&state, seat, &arena, &sessions) {
            return Err(unknown(why));
        }
        if Self::unfinished(&state, seat) {
            return Err(SeatError::InUse(HeldBy::Unfinished));
        }
        // Asked before anything is written: where nobody can tell the
        // model, the seat stays as it was.
        let model = self.model(seat, Some(&choice.harness));
        let model = model.map_err(|why| unknown(format!("the session was not started: {why}")))?;
        (self.vacate(&mut state, seat, now)).map_err(|error| unknown(error.to_string()))?;
        let kept = Seated {
            choice: Some(choice.clone()),
            ..opened.clone()
        };
        state.seated.insert(seat.clone(), kept);
        let started_as = self.started_as(seat, Some(&choice.harness), model.clone(), now);
        state.started.insert(opened.id.clone(), started_as);
        self.ledger.save(&state)?;
        let mut spec = LaunchSpec::for_summon(&opened.id, &opened.tracker);
        spec.run.token = Some(token);
        spec.run.opened = Some(choice);
        spec.run.model = model;
        let why = match self.mux.start(&arena, &opened.id, &spec) {
            Ok(Started::New) => {
                // It runs, and those before it have ended. What does not get
                // into the ledger now, the next tick sees.
                state
                    .ran
                    .retain(|id, _| !sessions.iter().any(|old| old.id == *id));
                state.ran.insert(opened.id.clone(), None);
                let _ = self.ledger.save(&state);
                let _ = self.settle(&mut state);
                // The new one may run under the id of the last: that one is
                // gone then, and the id is not to be forgotten. What cannot
                // be forgotten now, the tick does (`tidy`).
                for old in sessions.iter().filter(|old| old.id != opened.id) {
                    let _ = self.mux.forget(&arena, &old.id);
                }
                return Ok(Opened::New);
            }
            // The look just now showed none: whose it is, nobody knows.
            Ok(Started::AlreadyExists) => {
                format!("a session runs under the id {} already", opened.id)
            }
            Err(error) => error.to_string(),
        };
        // No session the Slayer sits at. Whether a program runs under the
        // id after all, the ticks find out before the seat is free.
        state.seated.remove(seat);
        state.ending.insert(seat.clone(), now);
        self.ledger.save(&state)?;
        let _ = self.settle(&mut state);
        Err(unknown(format!("the session was not started: {why}")))
    }

    /// Gives a seat back that the Slayer filled, and says what the ledger
    /// held of it. What its session had received and not reported is a
    /// crash.
    ///
    /// A terminal the Slayer opened is his: nothing is stopped. A session
    /// the daemon opened is ended as one that reported is: its seat gets no
    /// other until its program is gone, and the ticks stop it when its time
    /// is over (`make_way`).
    pub fn leave_seat(&mut self, seat: &SeatAddress, now: Timestamp) -> Result<Seated, SeatError> {
        let mut state = self.ledger.load()?;
        let left = self.vacate(&mut state, seat, now);
        let left = left.map_err(|error| SeatError::Unknown {
            reason: error.to_string(),
        })?;
        let Some((left, _)) = left else {
            return Err(SeatError::NotTaken);
        };
        if left.terminal.is_none() {
            state.ending.insert(seat.clone(), now);
        }
        self.ledger.save(&state)?;
        let _ = self.settle(&mut state);
        Ok(left)
    }

    /// Takes a seat away from the session the Slayer filled it with, in
    /// the state: what that session had received and not reported is a
    /// crash, put down for the tracker bead. Gives what the ledger held of
    /// the seat, and whether that was a crash; nothing when the Slayer had
    /// not filled it.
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
