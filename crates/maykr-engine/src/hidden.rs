//! A session that is gone, and that the daemon did not stop.
//!
//! "Absent" is what a mux says when it has nothing under an id. When the
//! daemon stopped the session itself, that is the end of it. When it did
//! not, a person may have closed the terminal in an app, and the server of
//! the mux may keep it for a while so that the close can be undone. Its
//! program works on, no request finds it, a stop has nothing to stop, and a
//! start would make a second agent beside the first, in one worktree.
//!
//! So the ledger holds the sessions that ran (`LedgerState::ran`). One is
//! put there when it was started, or when a tick sees it running. It leaves
//! when it is listed as ended, and before the daemon stops it. What is there
//! and is gone from its Arena is not over: nobody can tell, and unknown
//! stops as ever (`session_of`). Its seat gets no other session, it is no
//! crash, and its place under the cap is not free.
//!
//! When its time is over (`HIDDEN_FOR`) and it is still missing, it is
//! stopped once more, for whatever may be left of it, and from then on it is
//! over. When the person undid the close, it is listed again, and nothing
//! has happened.
//!
//! A terminal the Slayer took a seat in by hand is not among them. The
//! daemon did not start what runs there and never stops it: a seat whose
//! terminal is closed is free at once.

use std::time::Duration;

use maykr_core::{
    ArenaName, BY_HAND, BeadStore, Forge, Gate, Ledger, LedgerError, LedgerState, Mux, SeatAddress,
    Session, SessionState, SummonId, Timestamp,
};

use crate::Engine;
use crate::engine::later;
use crate::pace::Stage;

/// How long a session may run on that is gone without a stop of the
/// daemon's, counted from the first look that missed it.
///
/// The server in use keeps a terminal that was closed so for a minute: its
/// program was measured to end 61 seconds after the close. The rest is room
/// for a program that takes its time to end. The time runs from a look and
/// not from the close, so it is never too short by that.
///
/// A later version of that server can be told to keep one for up to ten
/// minutes. That long is not taken here: after a restart of a host all its
/// sessions are gone in the same way, and every seat there would stand empty
/// for it. Whoever brings such a version in has to look at this again.
pub const HIDDEN_FOR: Duration = Duration::from_secs(90);

/// The sessions that ran, that the daemon did not stop, and that are not
/// among `sessions`, the list of their Arena: they may run on. Of the ones in
/// other Arenas this list says nothing.
fn missing<'a>(
    state: &'a LedgerState,
    sessions: &'a [Session],
) -> impl Iterator<Item = &'a SummonId> {
    let listed = |id: &SummonId| sessions.iter().any(|session| session.id == *id);
    state.ran.keys().filter(move |id| !listed(id))
}

/// Why nobody can tell whether a session runs for a seat, though its Arena
/// has listed its `sessions` and none of them does. `None`: none runs.
pub(crate) fn may_run_on(
    state: &LedgerState,
    seat: &SeatAddress,
    arena: &ArenaName,
    sessions: &[Session],
) -> Option<String> {
    let id = missing(state, sessions).find(|id| id.seat() == seat)?;
    Some(format!(
        "the session {id} is gone from the arena {arena}, and the daemon did not stop it. An app \
         that closed its terminal may keep it for a while, so that the close can be undone, and \
         its program works on meanwhile. The seat gets no other session before {} seconds are \
         over",
        HIDDEN_FOR.as_secs()
    ))
}

impl<S: BeadStore, M: Mux, L: Ledger, G: Gate, F: Forge> Engine<S, M, L, G, F> {
    /// The same engine, told that the clock it is handed the time of ran
    /// ahead by so much since the last tick: more time is gone on it than
    /// has passed. A host that slept does that, and one whose time is put
    /// right. Whoever keeps a closed terminal counts on as before, so its
    /// time is not over for that.
    #[must_use]
    pub fn after_a_jump_ahead(mut self, by: Duration) -> Self {
        self.ahead = by;
        self
    }

    /// Takes a jump of the clock out of the time the sessions are gone.
    pub(crate) fn keep_the_time(&self, state: &mut LedgerState, now: Timestamp) {
        if self.ahead.is_zero() {
            return;
        }
        for since in state.ran.values_mut().flatten() {
            *since = later(*since, self.ahead).min(now);
        }
    }

    /// Whether a seat is one of this Project whose sessions run in the Arena.
    fn is_in(&self, seat: &SeatAddress, arena: &ArenaName) -> bool {
        let role = self.role(seat);
        seat.project == self.config.project && role.is_some_and(|role| role.arena == *arena)
    }

    /// Notes what the list of an Arena says of the sessions there: which
    /// run, which have ended, and since when one is gone.
    pub(crate) fn note_sessions(
        &self,
        state: &mut LedgerState,
        arena: &ArenaName,
        sessions: &[Session],
        now: Timestamp,
    ) {
        for session in sessions {
            if !session.running {
                state.ran.remove(&session.id);
            } else if self.is_in(&session.spec.seat, arena) && !is_by_hand(&session.id) {
                state.ran.insert(session.id.clone(), None);
            }
        }
        let gone: Vec<SummonId> = missing(state, sessions)
            .filter(|id| self.is_in(id.seat(), arena))
            .cloned()
            .collect();
        for id in gone {
            let since = state.ran.entry(id).or_default();
            // A clock that was set back makes no seat wait longer.
            *since = Some(since.map_or(now, |since| since.min(now)));
        }
        // How a session was started goes with the last of it: one that
        // ended is still listed, and one that is gone may come back.
        let LedgerState { started, ran, .. } = state;
        started.retain(|id, _| {
            !self.is_in(id.seat(), arena)
                || ran.contains_key(id)
                || sessions.iter().any(|session| session.id == *id)
        });
    }

    /// How many sessions the daemon started may run on in an Arena without
    /// being listed. One the Slayer had opened is not counted, as it is not
    /// while it is there.
    pub(crate) fn hidden(
        &self,
        state: &LedgerState,
        arena: &ArenaName,
        sessions: &[Session],
    ) -> usize {
        let opened = |id: &SummonId| state.seated.values().any(|seated| seated.id == *id);
        missing(state, sessions)
            .filter(|id| self.is_in(id.seat(), arena) && !opened(id))
            .count()
    }

    /// Stops the sessions once more that have been gone for so long that
    /// nothing keeps them any longer. From then on each is over. One whose
    /// stop does not go through is tried again at the next tick, and its
    /// seat waits.
    ///
    /// The look of this very tick has to have missed it, too. While an Arena
    /// does not list its sessions, the person may undo the close, and the
    /// stop would end a session that is at work again. And it is asked about
    /// once more right before the stop: what else a tick does may lie
    /// between the two.
    pub(crate) fn stop_what_is_gone(
        &mut self,
        state: &mut LedgerState,
        now: Timestamp,
    ) -> Result<(), LedgerError> {
        let over = |since: &Option<Timestamp>| since.is_some_and(|s| now >= later(s, HIDDEN_FOR));
        let listed = |arena: &ArenaName| {
            !state.unreachable.contains(arena) && !state.refused.contains_key(arena)
        };
        let gone = state.ran.iter().filter(|(_, since)| over(since));
        let gone = gone.filter_map(|(id, _)| {
            let arena = &self.role(id.seat())?.arena;
            listed(arena).then(|| (arena.clone(), id.clone()))
        });
        let gone: Vec<(ArenaName, SummonId)> = gone.collect();
        for (arena, id) in self.left(Stage::Endings, gone, |(_, id)| id.to_string()) {
            if self.enough(Stage::Endings, || id.to_string()) {
                break;
            }
            // Back, or nobody can tell: the next look says which.
            if self.mux.state(&arena, &id) != SessionState::Absent {
                continue;
            }
            if self.mux.stop(&arena, &id).is_ok() {
                state.ran.remove(&id);
                self.ledger.save(state)?;
            }
        }
        Ok(())
    }

    /// Stops a session and says whether that went through (`stop_session`).
    pub(crate) fn stop_session(
        &mut self,
        state: &mut LedgerState,
        arena: &ArenaName,
        id: &SummonId,
    ) -> Result<bool, LedgerError> {
        stop_session((&mut self.mux, &mut self.ledger), state, arena, id)
    }
}

/// Stops a session and says whether that went through. That it is the daemon
/// that does it is written down first: what is gone after that is over, also
/// for a daemon that begins anew. What cannot be written down is not done.
pub fn stop_session(
    (mux, ledger): (&mut impl Mux, &mut impl Ledger),
    state: &mut LedgerState,
    arena: &ArenaName,
    id: &SummonId,
) -> Result<bool, LedgerError> {
    if let Some(since) = state.ran.remove(id)
        && let Err(error) = ledger.save(state)
    {
        state.ran.insert(id.clone(), since);
        return Err(error);
    }
    Ok(mux.stop(arena, id).is_ok())
}

/// Whether a session is one the Slayer opened himself, in a terminal of his
/// own.
fn is_by_hand(id: &SummonId) -> bool {
    id.rule().as_str() == BY_HAND
}
