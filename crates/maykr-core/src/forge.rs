//! The Forge facade: the repository and the landing, as maykr needs them.
//!
//! The daemon asks where the main line stands and what became of a head
//! (`Forge`). It puts nothing there: a landing is made in the session of the
//! coordinating role, with the login of its user (`Lander`). Worktrees, the
//! publishing of a branch and the CI status of a head are further verbs of
//! the adapter, and nothing here stands in their way.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{BeadId, CommitId};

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

/// What may be put on the main line: this head on this base, and nothing
/// else. The daemon says it, and a `Lander` does it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MayLand {
    pub bead: BeadId,
    pub head: CommitId,
    /// Where the main line must stand: the base the gate judged the head on.
    pub onto: CommitId,
    /// The id of the tree the main line has afterwards: the one the gate
    /// judged, whether the main line goes forward or gets a merge.
    pub tree: String,
    /// The address of the remote. It names no credential.
    pub remote: String,
    /// The name of the main line there.
    pub branch: String,
}

/// How a head stands to the main line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    /// It landed: this commit of the main line brought it.
    Landed { commit: CommitId },
    /// It does not go onto the base as it is.
    Conflict,
    /// It is not there yet and goes onto the base.
    Ready(MayLand),
}

/// The Forge facade: the main line of the Project's repository, as the
/// daemon sees it. It changes nothing there.
///
/// The forge holds no policy: whether a head may land is decided by who
/// asks.
pub trait Forge {
    /// The current base: the tip of the main line.
    fn base(&self) -> Result<CommitId, ForgeError>;

    /// How the head of a bead stands to the main line, which must stand at
    /// `onto`: otherwise the answer is `BaseMoved`.
    ///
    /// A head that has landed is `Landed` wherever the main line stands now,
    /// whoever put it there, and with the same commit each time.
    fn standing(
        &self,
        bead: &BeadId,
        head: &CommitId,
        onto: &CommitId,
    ) -> Result<Standing, ForgeError>;
}

/// What came of putting a commit on the remote's main line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Put {
    /// The main line of the remote has it now.
    Done,
    /// The main line of the remote does not stand where the caller said, or
    /// the caller took it back. Nothing was changed.
    Moved,
    /// The remote will not take it. Nothing was changed.
    Refused { reason: String },
}

/// What a session lands with: the way to the main line with the login of
/// the user it runs as.
pub trait Lander {
    /// Puts on the main line what may land, and nothing else: the head, or
    /// the merge of it with the tree that was judged, and only when the main
    /// line stands at `onto`. The remote itself compares and swaps.
    ///
    /// `still` is asked when everything is ready, right before the push. At
    /// a no nothing is pushed.
    ///
    /// Safe to repeat: a head the main line has already is `Done`. An error
    /// says what stood in the way; whether a push that was under way went
    /// through is then for the forge to say.
    fn land(&mut self, may: &MayLand, still: &mut dyn FnMut() -> bool) -> Result<Put, ForgeError>;
}

/// How it stands with a landing that was asked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Landing {
    /// This may be put on the main line now, and nothing else.
    May(MayLand),
    /// The head landed as this commit.
    Landed { head: CommitId, commit: CommitId },
    /// It may not land, or not yet, for this reason.
    Waits { head: CommitId, why: String },
}

/// Why the session that was to land did not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotLanded {
    /// The head it was about.
    pub head: CommitId,
    /// The remote will not take it. `false`: it was not got as far.
    pub refused: bool,
    /// What git or the remote said.
    pub reason: String,
}
