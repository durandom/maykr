//! Ended sessions do not pile up.
//!
//! A mux lists a session that ended by itself until it is forgotten, and
//! holds only so many sessions in all: every ended one takes a place a new
//! one may need. The engine asks a mux about a session only while it runs
//! (`list` and `running`), so an ended one is kept for the Slayer to look
//! at, not for the daemon. The tick keeps the newest few of the Project in
//! every Arena and forgets the rest.
//!
//! Nothing of this is in the ledger: what is to be forgotten is read from
//! the mux at every tick, so a daemon that died in the middle goes on with
//! what is left, and forgetting twice is forgetting once.

use std::collections::BTreeSet;

use maykr_core::{ArenaName, BeadStore, Forge, Gate, Ledger, Mux, Session};

use crate::Engine;
use crate::pace::Stage;

/// How many ended sessions of a Project are kept in an Arena for a look.
/// Each is a dead tab beside those the Slayer works in, so they are few.
pub const ENDED_KEPT: usize = 3;

impl<S: BeadStore, M: Mux, L: Ledger, G: Gate, F: Forge> Engine<S, M, L, G, F> {
    /// Forgets the ended sessions of the Project but the newest
    /// `ENDED_KEPT` in each of its Arenas. A session that runs is never
    /// touched, nor one of another Project. An Arena that cannot be asked,
    /// and a session that cannot be forgotten, is left for the next tick.
    pub(crate) fn tidy(&mut self) {
        let arenas: BTreeSet<ArenaName> = (self.config.roles.values())
            .map(|role| role.arena.clone())
            .collect();
        for arena in arenas {
            let Ok(sessions) = self.mux.list(&arena) else {
                continue;
            };
            let ours = |session: &Session| {
                !session.running && session.spec.seat.project == self.config.project
            };
            let mut ended: Vec<Session> = sessions.into_iter().filter(ours).collect();
            // The number of the change that led to a summon orders them.
            ended.sort_by_key(|session| session.id.seq());
            let too_many = ended.len().saturating_sub(ENDED_KEPT);
            for old in ended.into_iter().take(too_many) {
                if self.enough(Stage::Tidy, String::new) {
                    return;
                }
                let _ = self.mux.forget(&arena, &old.id);
            }
        }
    }
}
