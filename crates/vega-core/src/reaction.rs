use serde::{Deserialize, Serialize};

use crate::{BeadId, CommitId, RuleId, SeatAddress};

/// What the core can do in answer to a change. The set is fixed; which change
/// leads to which reaction is a Rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Reaction {
    /// Wake a seat. The rule is the one that asked for it; with the number of
    /// the change and the seat it gives the id of the Summon. The reason goes
    /// into the brief: why the seat was woken.
    Summon {
        seat: SeatAddress,
        rule: RuleId,
        reason: String,
    },
    RunGate {
        bead: BeadId,
        head: CommitId,
    },
    Land {
        bead: BeadId,
        head: CommitId,
    },
    StopSession {
        bead: BeadId,
    },
    NotifySlayer {
        bead: BeadId,
        kind: InboxKind,
    },
}

text_enum!(
    /// A reaction without what it carries: the word a Rule names it by. It is
    /// the `type` of the reaction's JSON form.
    ReactionName, "reaction name" {
        Summon => "summon",
        RunGate => "run_gate",
        Land => "land",
        StopSession => "stop_session",
        NotifySlayer => "notify_slayer",
    }
);

impl Reaction {
    /// The reaction without what it carries.
    pub const fn name(&self) -> ReactionName {
        match self {
            Self::Summon { .. } => ReactionName::Summon,
            Self::RunGate { .. } => ReactionName::RunGate,
            Self::Land { .. } => ReactionName::Land,
            Self::StopSession { .. } => ReactionName::StopSession,
            Self::NotifySlayer { .. } => ReactionName::NotifySlayer,
        }
    }
}

text_enum!(
    /// What waits for the Slayer in the Inbox.
    InboxKind, "inbox kind" {
        Decision => "decision",
        Reply => "reply",
        Notice => "notice",
    }
);
