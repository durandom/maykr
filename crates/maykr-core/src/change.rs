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

/// What a change did. The last six are facts the daemon records from evidence.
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
    /// The session of a seat ended, with a report or without one.
    SessionEnded {
        /// The seat the session filled.
        seat: SeatAddress,
        end: SessionEnd,
    },
    /// The gate's verdict for a head on a base. A red verdict comes with a
    /// pointer to the evidence, where the gate gave one.
    GateVerdict {
        head: CommitId,
        base: CommitId,
        verdict: Verdict,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        evidence: Option<String>,
    },
    LandingResult {
        result: LandingResult,
    },
    LeaseExpired,
    /// The session on this bead stayed silent past the daemon's deadline: it
    /// is at rest without a report, and a reminder did not make it go on.
    TimerFired,
    /// Nothing is in the way of the bead any more. Without an owner: the last
    /// bead it depended on was closed, or it was assigned without a go and
    /// the Slayer said go. With one: what the owner reported to wait for is
    /// closed.
    BecameReady,
}

/// A fact the daemon records from evidence: what it learned from a mux, a
/// gate, a forge or its clock, not what somebody did to the bead. These are
/// the last six kinds of change, and the only ones `record_fact` writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fact {
    /// The session of a seat ended, with a report or without one.
    SessionEnded {
        /// The seat the session filled.
        seat: SeatAddress,
        end: SessionEnd,
    },
    /// The gate's verdict for a head on a base. A red verdict comes with a
    /// pointer to the evidence, where the gate gave one.
    GateVerdict {
        head: CommitId,
        base: CommitId,
        verdict: Verdict,
        evidence: Option<String>,
    },
    LandingResult {
        result: LandingResult,
    },
    LeaseExpired,
    /// The session on this bead stayed silent past the daemon's deadline: it
    /// is at rest without a report, and a reminder did not make it go on.
    TimerFired,
    /// Nothing is in the way of the bead any more. Without an owner: the last
    /// bead it depended on was closed, or it was assigned without a go and
    /// the Slayer said go. With one: what the owner reported to wait for is
    /// closed.
    BecameReady,
}

impl From<Fact> for ChangeKind {
    fn from(fact: Fact) -> Self {
        match fact {
            Fact::SessionEnded { seat, end } => Self::SessionEnded { seat, end },
            Fact::GateVerdict {
                head,
                base,
                verdict,
                evidence,
            } => Self::GateVerdict {
                head,
                base,
                verdict,
                evidence,
            },
            Fact::LandingResult { result } => Self::LandingResult { result },
            Fact::LeaseExpired => Self::LeaseExpired,
            Fact::TimerFired => Self::TimerFired,
            Fact::BecameReady => Self::BecameReady,
        }
    }
}

text_enum!(
    /// A kind of change without what it carries: the word a Rule names the
    /// change by. It is the `type` of the kind's JSON form.
    ChangeName, "change name" {
        Created => "created",
        FieldSet => "field_set",
        LabelAdded => "label_added",
        LabelRemoved => "label_removed",
        DependencyAdded => "dependency_added",
        DependencyRemoved => "dependency_removed",
        CommentAdded => "comment_added",
        Assigned => "assigned",
        Claimed => "claimed",
        Renewed => "renewed",
        Released => "released",
        Closed => "closed",
        Reopened => "reopened",
        SessionEnded => "session_ended",
        GateVerdict => "gate_verdict",
        LandingResult => "landing_result",
        LeaseExpired => "lease_expired",
        TimerFired => "timer_fired",
        BecameReady => "became_ready",
    }
);

impl ChangeKind {
    /// The kind without what it carries.
    pub const fn name(&self) -> ChangeName {
        match self {
            Self::Created { .. } => ChangeName::Created,
            Self::FieldSet { .. } => ChangeName::FieldSet,
            Self::LabelAdded { .. } => ChangeName::LabelAdded,
            Self::LabelRemoved { .. } => ChangeName::LabelRemoved,
            Self::DependencyAdded { .. } => ChangeName::DependencyAdded,
            Self::DependencyRemoved { .. } => ChangeName::DependencyRemoved,
            Self::CommentAdded { .. } => ChangeName::CommentAdded,
            Self::Assigned { .. } => ChangeName::Assigned,
            Self::Claimed { .. } => ChangeName::Claimed,
            Self::Renewed { .. } => ChangeName::Renewed,
            Self::Released => ChangeName::Released,
            Self::Closed => ChangeName::Closed,
            Self::Reopened => ChangeName::Reopened,
            Self::SessionEnded { .. } => ChangeName::SessionEnded,
            Self::GateVerdict { .. } => ChangeName::GateVerdict,
            Self::LandingResult { .. } => ChangeName::LandingResult,
            Self::LeaseExpired => ChangeName::LeaseExpired,
            Self::TimerFired => ChangeName::TimerFired,
            Self::BecameReady => ChangeName::BecameReady,
        }
    }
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
    /// How a session ended, in one word: without a report, or with which one.
    EndName, "session end" {
        Crashed => "crashed",
        Done => "done",
        Waiting => "waiting",
        GaveUp => "gave_up",
    }
);

impl SessionEnd {
    /// The end without what it carries.
    pub const fn name(&self) -> EndName {
        match self {
            Self::Crashed => EndName::Crashed,
            Self::Reported { report } => match report {
                Report::Done { .. } => EndName::Done,
                Report::Waiting { .. } => EndName::Waiting,
                Report::GaveUp { .. } => EndName::GaveUp,
            },
        }
    }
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

text_enum!(
    /// What came of an attempt to land, without what it carries. It is the
    /// `type` of the result's JSON form.
    LandingName, "landing result" {
        Landed => "landed",
        Conflict => "conflict",
        Refused => "refused",
    }
);

impl LandingResult {
    /// The result without what it carries.
    pub const fn name(&self) -> LandingName {
        match self {
            Self::Landed { .. } => LandingName::Landed,
            Self::Conflict => LandingName::Conflict,
            Self::Refused => LandingName::Refused,
        }
    }
}
