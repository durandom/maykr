use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{SeatAddress, SessionId};

text_enum!(
    /// The kind every change carries with its actor.
    ActorKind, "actor kind" {
        Human => "human",
        System => "system",
        Agent => "agent",
    }
);

/// Who did it. The daemon stamps the actor on every write.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Actor {
    /// The one human.
    Slayer,
    /// The daemon, recording a fact from evidence.
    #[serde(rename = "maykrd")]
    Daemon,
    /// A role in its seat. The session is detail: which run it was.
    Seat {
        seat: SeatAddress,
        session: Option<SessionId>,
    },
}

impl Actor {
    pub fn kind(&self) -> ActorKind {
        match self {
            Self::Slayer => ActorKind::Human,
            Self::Daemon => ActorKind::System,
            Self::Seat { .. } => ActorKind::Agent,
        }
    }
}

/// `slayer`, `maykrd` or the seat address. The session is left out, so this is
/// for people to read; the JSON form is the one that reads back.
impl fmt::Display for Actor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Slayer => f.write_str("slayer"),
            Self::Daemon => f.write_str("maykrd"),
            Self::Seat { seat, .. } => seat.fmt(f),
        }
    }
}
