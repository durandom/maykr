use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{Actor, BeadId, BeadKind, CommitId, Report, SeatAddress};

/// A point in time: milliseconds since the Unix epoch. The core never reads a
/// clock; whoever has one hands the time in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Timestamp(u64);

impl Timestamp {
    pub const fn from_unix_millis(millis: u64) -> Self {
        Self(millis)
    }

    pub const fn unix_millis(self) -> u64 {
        self.0
    }
}

/// The number of a change. All changes of a work store share one rising sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ChangeSeq(pub u64);

impl fmt::Display for ChangeSeq {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// The number of a claim on a bead. It rises with each new owner, so an old
/// owner can be told apart and refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ClaimNumber(pub u64);

impl fmt::Display for ClaimNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// One numbered change to a bead: who did what, and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub seq: ChangeSeq,
    pub bead: BeadId,
    pub actor: Actor,
    pub at: Timestamp,
    pub what: ChangeKind,
}

/// What a change did. The last five are facts the daemon records from evidence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ChangeKind {
    Created {
        kind: BeadKind,
    },
    /// A field got a value, a new value, or lost its value.
    FieldSet {
        field: String,
        before: Option<String>,
        after: Option<String>,
    },
    LabelAdded {
        label: String,
    },
    LabelRemoved {
        label: String,
    },
    /// The bead now waits for another bead: it is not ready until that one is closed.
    DependencyAdded {
        on: BeadId,
    },
    DependencyRemoved {
        on: BeadId,
    },
    /// A comment. With an addressee it is addressed to that seat.
    CommentAdded {
        to: Option<SeatAddress>,
    },
    /// The bead was handed to a seat. This is an addressed change.
    Assigned {
        seat: SeatAddress,
    },
    /// A seat became the owner, under a new claim number, until the lease runs out.
    Claimed {
        owner: SeatAddress,
        claim: ClaimNumber,
        lease_until: Timestamp,
    },
    /// The owner's lease got a new expiry time.
    Renewed {
        claim: ClaimNumber,
        lease_until: Timestamp,
    },
    /// The bead has no owner any more.
    Released,
    Closed,
    Reopened,
    SessionEnded {
        end: SessionEnd,
    },
    /// The gate's verdict for a head on a base.
    GateVerdict {
        head: CommitId,
        base: CommitId,
        verdict: Verdict,
    },
    LandingResult {
        result: LandingResult,
    },
    LeaseExpired,
    TimerFired,
}

/// How a session ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SessionEnd {
    Reported {
        report: Report,
    },
    /// It ended without a report.
    Crashed,
}

text_enum!(
    /// The landing verdict of the gate. There is no "unknown" verdict: missing
    /// evidence is no verdict at all.
    Verdict, "gate verdict" {
        Green => "green",
        Red => "red",
    }
);

/// What came of an attempt to land.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LandingResult {
    /// Landed; the commit is the one on the main branch.
    Landed {
        commit: CommitId,
    },
    Conflict,
    Refused,
}
