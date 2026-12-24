//! The Forge facade, the side of an Arena: the Arena's clone of the
//! Project's repository, with a worktree per seat.
//!
//! The main line and the landing are `Forge`. This is what a seat works in:
//! a worktree on a branch of its own, and the way that branch gets to the
//! remote, where every other Arena finds it. Git is the sync: nothing here
//! shares a directory between two Arenas.

use std::path::PathBuf;

use thiserror::Error;

use crate::{CommitId, SeatAddress};

/// The worktree of a seat: a directory of its own on a branch of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    /// Where it is, in the Arena. Never the main checkout of the clone, and
    /// never inside one.
    pub path: PathBuf,
    /// The branch of the seat. No other seat has it.
    pub branch: String,
    /// The commit the branch stands at.
    pub head: CommitId,
}

/// Why the clone did not do what it was asked.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum WorktreeError {
    /// The clone or its remote could not be reached. Nothing was done.
    #[error("the repository is not available: {reason}")]
    Unavailable { reason: String },

    /// The seat has no worktree here.
    #[error("{seat} has no worktree")]
    NoWorktree { seat: SeatAddress },

    /// The worktree holds work the remote does not have: a change that is
    /// not committed, or a commit that is not published. Removing it would
    /// lose that work.
    #[error("the worktree of {seat} holds work that is not published")]
    NotPublished { seat: SeatAddress },

    /// The clone or the remote will not do it: a seat whose branch cannot
    /// be named, or a branch the remote does not take as it is.
    #[error("refused: {reason}")]
    Refused { reason: String },
}

/// The worktrees of one clone, and its way to the remote.
///
/// A seat has at most one worktree in a clone, on the branch of the seat.
/// What a seat committed is durable once it is published: the worktree and
/// the clone may be lost, the branch on the remote is where the work goes
/// on. The facade holds no policy and reads no clock.
pub trait Worktrees {
    /// The worktree of a seat. When the seat has one, that one, with
    /// everything in it. Otherwise a new one: on the branch of the seat
    /// where the clone knows it (it was published, here or from another
    /// Arena), else on a new branch at the base as last synced. The remote
    /// is not asked.
    fn worktree(&mut self, seat: &SeatAddress) -> Result<Worktree, WorktreeError>;

    /// Removes the worktree of a seat and its branch in the clone, when no
    /// work is lost by it: everything in it is committed, and every commit
    /// is on the remote as last synced. Otherwise nothing is removed and
    /// the answer is `NotPublished`. Safe to repeat: a seat without a
    /// worktree has nothing to remove, and a removal that was cut off is
    /// finished. A worktree that is asked for after one was cut off is a
    /// whole one again.
    fn remove(&mut self, seat: &SeatAddress) -> Result<(), WorktreeError>;

    /// Removes the worktree of a seat and its branch in the clone, whatever
    /// is in it. What was published stays on the remote. Safe to repeat.
    fn discard(&mut self, seat: &SeatAddress) -> Result<(), WorktreeError>;

    /// Brings the clone up to date with the remote: the base and every
    /// published branch as they are now. No worktree is changed by it.
    fn sync(&mut self) -> Result<(), WorktreeError>;

    /// Publishes the branch of the seat: its commits go to the remote,
    /// under the name of the branch. Gives the head that is published. A
    /// change that is not committed is not published.
    fn publish(&mut self, seat: &SeatAddress) -> Result<CommitId, WorktreeError>;

    /// The head of the seat's branch on the remote, as last synced or
    /// published from here. `None` when the branch is not there.
    fn published(&self, seat: &SeatAddress) -> Result<Option<CommitId>, WorktreeError>;

    /// The commits of the seat's worktree that the base as last synced does
    /// not have, oldest first: what is ahead.
    fn ahead(&self, seat: &SeatAddress) -> Result<Vec<CommitId>, WorktreeError>;
}
