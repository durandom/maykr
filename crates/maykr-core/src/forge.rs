//! The Forge facade: the repository and the landing, as maykr needs them.
//!
//! Only the verbs the daemon's core needs are here: the base and the
//! landing. Worktrees, the publishing of a branch and the CI status of a
//! head come with the adapter; they are further verbs, and nothing here
//! stands in their way.

use thiserror::Error;

use crate::{BeadId, CommitId, LandingResult};

/// Why the forge did not do what it was asked. Nothing was landed.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ForgeError {
    /// The forge could not be reached. Whether a landing that was under way
    /// took place is not known: asking again tells.
    #[error("the forge is not available: {reason}")]
    Unavailable { reason: String },

    /// The main line does not stand where the caller said: its tip is
    /// `base`. A verdict for the head on the base the caller named is no
    /// verdict for this one.
    #[error("the main line moved: its tip is {base}")]
    BaseMoved { base: CommitId },
}

/// The Forge facade: the main line of the Project's repository.
///
/// The forge holds no policy: whether a head may land is decided before it
/// is asked. What it guards is the main line itself: a head lands on the
/// base the caller names or not at all, and it lands once.
pub trait Forge {
    /// The current base: the tip of the main line.
    fn base(&self) -> Result<CommitId, ForgeError>;

    /// Lands the head of a bead on the main line, which must stand at
    /// `onto`: otherwise nothing lands and the answer is `BaseMoved`.
    ///
    /// Landed: the main line now ends in the commit given. Conflict: the
    /// head does not go onto the base as it is; nothing landed. Refused:
    /// the forge will not take it; nothing landed.
    ///
    /// Safe to repeat: a head that has landed for the bead is not landed
    /// again. The answer is then the commit of the first time, wherever the
    /// main line stands now, so a caller that never got the first answer
    /// can ask again.
    fn land(
        &mut self,
        bead: &BeadId,
        head: &CommitId,
        onto: &CommitId,
    ) -> Result<LandingResult, ForgeError>;
}
