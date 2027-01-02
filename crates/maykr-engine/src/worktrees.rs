//! The worktree of a seat goes when the seat has nothing more to do in it.
//!
//! Only the seats of beads are looked after: a seat of the Project works in
//! the same worktree for as long as there is the Project.
//!
//! A seat is noted in the ledger in the same save that counts the start of
//! a session for it, before there is a worktree. It is noted until the
//! worktree was removed for certain, and `Worktrees::remove` finishes what
//! an earlier call left half done. So a daemon that dies anywhere leaves
//! nothing that a later beat does not finish.
//!
//! Nothing is ever lost by it: `remove` refuses a worktree with work the
//! remote does not have. That one is kept, and the Slayer is told once.

use std::collections::BTreeMap;
use std::time::Duration;

use maykr_core::{
    Actor, ArenaName, BeadError, BeadId, BeadState, BeadStore, ChangeKind, ChangeSeq, Forge, Gate,
    InboxKind, KeptWorktree, LandingResult, Ledger, LedgerError, LedgerState, Mux, Reaction,
    ReactionIntent, SeatAddress, Stall, Timestamp, WorktreeError, Worktrees,
};
use thiserror::Error;

use crate::engine::later;
use crate::pace::Stage;
use crate::{Engine, EngineError};

const HOUR: Duration = Duration::from_secs(60 * 60);

/// How long the worktree of a bead that landed and is closed is kept. Its
/// work is on the main line; what is left to look at is what was not
/// committed because git ignores it: build output, logs of the tests. That
/// is gigabytes for each bead, so it does not stay for long: a few of them
/// fill the disk of an Arena.
pub const LANDED_KEPT: Duration = HOUR;

/// How long a worktree is kept whose seat had claimed the bead and lost it
/// or saw it closed without a landing: given up, closed by the Slayer,
/// handed to another seat. This is the one a person wants to look at, and
/// a weekend may lie in between.
pub const UNLANDED_KEPT: Duration = HOUR.saturating_mul(7 * 24);

/// How long a worktree is kept in which nobody ever worked: the session
/// ended before it claimed the bead.
pub const UNCLAIMED_KEPT: Duration = HOUR;

/// When a worktree that holds unpublished work is tried again.
const REFUSED_AGAIN: Duration = HOUR.saturating_mul(24);

/// When the clone or its remote is asked again after it did not answer.
const UNAVAILABLE_AGAIN: Duration = Duration::from_secs(10 * 60);

/// What became of the removal of a worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cleared {
    /// It is gone, or there was none.
    Removed,
    /// It is still there, and tried again later.
    Kept { why: WorktreeError },
    /// Its time has not come, or its seat has something to do again.
    NotDue,
}

/// Why the worktree of a seat was not discarded. Nothing was changed.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DiscardError {
    /// A session works in it, or one may be started for the seat.
    #[error("{seat} has a session or may get one: its worktree is in use")]
    InUse { seat: SeatAddress },
    /// The seat still has its work: an open bead, or, for a seat of the
    /// Project, the Project.
    #[error("{seat} still has its work: its worktree is not left over")]
    Owned { seat: SeatAddress },
    #[error("whether {seat} has a session cannot be known: its arena cannot be asked")]
    Unknown { seat: SeatAddress },
    /// What would be lost is not what was shown.
    #[error("what the worktree of {seat} holds has changed since it was shown")]
    Stale { seat: SeatAddress },
    #[error(transparent)]
    Worktree(#[from] WorktreeError),
    #[error(transparent)]
    Engine(#[from] EngineError),
}

impl<S: BeadStore, M: Mux, L: Ledger, G: Gate, F: Forge> Engine<S, M, L, G, F> {
    /// Discards the worktree of a seat with everything in it, published or
    /// not: the one removal that loses work, so nothing but a word of the
    /// Slayer leads here. `token` is `Unpublished::token` of the list the
    /// Slayer saw; when the worktree holds anything else by now, it stays.
    /// One that is in use stays too, whatever the token.
    pub fn discard_worktree(
        &mut self,
        seat: &SeatAddress,
        token: &str,
        trees: &mut dyn Worktrees,
    ) -> Result<(), DiscardError> {
        let mut state = self.ledger.load().map_err(EngineError::from)?;
        match self.at_use(&state, seat) {
            Some(false) => {}
            Some(true) => return Err(DiscardError::InUse { seat: seat.clone() }),
            None => return Err(DiscardError::Unknown { seat: seat.clone() }),
        }
        if self.owns(seat).map_err(EngineError::from)? {
            return Err(DiscardError::Owned { seat: seat.clone() });
        }
        if trees.unpublished(seat)?.token(seat) != token {
            return Err(DiscardError::Stale { seat: seat.clone() });
        }
        trees.discard(seat)?;
        if state.worktrees.remove(seat).is_some() {
            self.ledger.save(&state).map_err(EngineError::from)?;
        }
        Ok(())
    }

    /// Whether a seat has a session or may get one for what the ledger
    /// holds. `None`: its Arena cannot be asked.
    fn at_use(&self, state: &LedgerState, seat: &SeatAddress) -> Option<bool> {
        let comes = state.intents.iter().any(|(id, intent)| {
            let stalled = intent.stalled.as_ref();
            // One whose starts are spent gets no session any more.
            id.seat() == seat && stalled.is_none_or(|stalled| stalled.why != Stall::StartsSpent)
        });
        if comes || state.ending.contains_key(seat) {
            return Some(true);
        }
        let (_, session) = self.session_of(state, seat).ok()?;
        Some(session.is_some())
    }

    /// Notes which worktrees nobody needs any more and until when each is
    /// kept, and takes the note back when its seat has something to do
    /// again. `owned`: every bead with an owner. The work store is asked
    /// only about a worktree that has just come out of use.
    pub(crate) fn retire(
        &mut self,
        state: &mut LedgerState,
        owned: &BTreeMap<BeadId, SeatAddress>,
        now: Timestamp,
    ) -> Result<(), LedgerError> {
        let before = state.worktrees.clone();
        let seats: Vec<_> = before.iter().collect();
        for (seat, kept) in self.left(Stage::Trees, seats, |(seat, _)| seat.to_string()) {
            if self.enough(Stage::Trees, || seat.to_string()) {
                break;
            }
            let Some(bead) = &seat.bead else { continue };
            let Some(at_use) = self.at_use(state, seat) else {
                continue;
            };
            let after = if at_use || owned.get(bead) == Some(seat) {
                KeptWorktree::default()
            } else if kept.until.is_none() {
                let Ok(time) = self.kept_for(seat, bead) else {
                    continue;
                };
                KeptWorktree {
                    until: Some(later(now, time)),
                    told: false,
                }
            } else {
                continue;
            };
            state.worktrees.insert(seat.clone(), after);
        }
        if state.worktrees != before {
            self.ledger.save(state)?;
        }
        Ok(())
    }

    /// How long the worktree of a seat is kept, by what became of its work.
    fn kept_for(&self, seat: &SeatAddress, bead: &BeadId) -> Result<Duration, BeadError> {
        let changes = self.store.changes_since(ChangeSeq(0))?;
        // The last word counts: work claimed again after a landing has not
        // landed.
        let last = changes.iter().rev().filter(|change| change.bead == *bead);
        let mut last = last.filter_map(|change| match &change.what {
            ChangeKind::Claimed { owner, .. } if owner == seat => Some(UNLANDED_KEPT),
            ChangeKind::LandingResult {
                result: LandingResult::Landed { .. },
            } if change.actor == Actor::Daemon => Some(LANDED_KEPT),
            _ => None,
        });
        Ok(last.next().unwrap_or(UNCLAIMED_KEPT))
    }

    /// The seats whose worktree is to be removed now, each with its Arena.
    pub fn worktrees_due(
        &self,
        now: Timestamp,
    ) -> Result<Vec<(ArenaName, SeatAddress)>, EngineError> {
        let state = self.ledger.load()?;
        let due = state.worktrees.iter().filter_map(|(seat, kept)| {
            let arena = self.role(seat)?.arena.clone();
            let over = kept.until.is_some_and(|until| until <= now);
            over.then(|| (arena, seat.clone()))
        });
        Ok(due.collect())
    }

    /// Removes the worktree of a seat from the clone of its Arena when its
    /// time is over and nobody needs it: what `worktrees_due` gave is
    /// looked at once more, because this cannot be taken back.
    ///
    /// The clone is synced first, so that it knows what is published. A
    /// worktree with work that is not on the remote is not removed; the
    /// Slayer is told once and it is tried again a day later.
    pub fn clear_worktree(
        &mut self,
        seat: &SeatAddress,
        trees: &mut dyn Worktrees,
        now: Timestamp,
    ) -> Result<Cleared, EngineError> {
        let mut state = self.ledger.load()?;
        let Some(kept) = state.worktrees.get(seat).cloned() else {
            return Ok(Cleared::NotDue);
        };
        let over = kept.until.is_some_and(|until| until <= now);
        if !over || self.at_use(&state, seat) != Some(false) || self.owns(seat)? {
            return Ok(Cleared::NotDue);
        }
        let why = match trees.sync().and_then(|()| trees.remove(seat)) {
            Ok(()) | Err(WorktreeError::NoWorktree { .. }) => {
                state.worktrees.remove(seat);
                self.ledger.save(&state)?;
                return Ok(Cleared::Removed);
            }
            Err(why) => why,
        };
        let unavailable = matches!(why, WorktreeError::Unavailable { .. });
        let again = if unavailable {
            UNAVAILABLE_AGAIN
        } else {
            REFUSED_AGAIN
        };
        if let Some(bead) = seat.bead.as_ref().filter(|_| !unavailable && !kept.told) {
            let notice = Reaction::NotifySlayer {
                bead: bead.clone(),
                kind: InboxKind::Notice,
            };
            let told = format!(
                "The worktree of {seat} is not removed: {why}. Nobody works in it any more. \
                 It goes by itself once its work is published or taken out of it. \
                 `maykr worktree show {seat}` shows what is in it, and how to discard it."
            );
            let notice = ReactionIntent::new(state.cursor, notice, told, now);
            state.reactions.push(notice);
        }
        let after = KeptWorktree {
            until: Some(later(now, again)),
            told: kept.told || !unavailable,
        };
        state.worktrees.insert(seat.clone(), after);
        self.ledger.save(&state)?;
        Ok(Cleared::Kept { why })
    }

    /// Whether a seat owns its bead, and the bead is open.
    fn owns(&self, seat: &SeatAddress) -> Result<bool, BeadError> {
        let Some(bead) = &seat.bead else {
            return Ok(true);
        };
        match self.store.show(bead) {
            Ok(held) => {
                let owner = held.owner.as_ref();
                Ok(held.state != BeadState::Closed && owner.is_some_and(|o| o.seat == *seat))
            }
            Err(BeadError::NotFound { .. }) => Ok(false),
            Err(error) => Err(error),
        }
    }
}
