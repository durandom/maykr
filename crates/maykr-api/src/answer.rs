//! What the daemon adds to an answer: the hints of a Session.
//!
//! A Session is steered by what its own commands tell it. Whatever it asks
//! the daemon, the answer carries at most two hints about what matters to
//! it now: that it may not work, that its claim runs out, that mail
//! waits. They are found in the same call, for the caller the token
//! stands for, and they change nothing of the response: a client that
//! does not show them loses nothing it asked for.

use maykr_core::{BeadId, ClaimNumber, Timestamp};
use serde::{Deserialize, Serialize};

use crate::{ApiError, Response};

/// How many hints an answer carries at most.
pub const MAX_HINTS: usize = 2;

/// One thing that matters now to the Session that asked. Plain data: how
/// it is said is for the client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "hint", rename_all = "snake_case")]
pub enum Hint {
    /// The Session has fetched no brief: it has no claim, and no work.
    NoBrief {},
    /// The Session may not work: a hold is in effect, or its bead is
    /// closed or another seat's.
    Stopped { why: ApiError },
    /// The lease of its claim ends soon.
    LeaseEnds {
        bead: BeadId,
        claim: ClaimNumber,
        until: Timestamp,
    },
    /// Mail waits for its seat.
    Mail { waiting: u32 },
    /// The Slayer sits at this Session, and it may be that no tool is held
    /// back from it: what it never does all the same. Said with every
    /// brief, since the text of its role may be long gone from its view.
    Limits {},
}

/// What goes back over the wire for one call: the response, and the hints
/// for the Session that asked. Without hints its line is the line of the
/// response alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    #[serde(flatten)]
    pub response: Response,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hints: Vec<Hint>,
}

impl From<Response> for Answer {
    fn from(response: Response) -> Self {
        Self {
            response,
            hints: Vec::new(),
        }
    }
}
