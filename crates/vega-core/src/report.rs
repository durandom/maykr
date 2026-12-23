use serde::{Deserialize, Serialize};

use crate::{BeadId, CommitId, SeatAddress};

/// How a session ends, said through the CLI. A session that ends without a
/// report has crashed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Report {
    /// The work is done. The head is the commit offered for landing, if any.
    Done { head: Option<CommitId> },
    /// The seat waits. It has no session and is not dead.
    Waiting { on: WaitingOn },
    /// The seat cannot do it, and says why.
    GaveUp { reason: String },
}

/// What a waiting seat waits on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WaitingOn {
    Bead { bead: BeadId },
    Seat { seat: SeatAddress },
    Slayer,
}
