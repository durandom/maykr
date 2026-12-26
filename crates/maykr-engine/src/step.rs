//! What the engine reports about a summon: plain data for whoever called.

use maykr_core::{BeadId, ChangeSeq, RuleId, SeatAddress, SummonId};
use thiserror::Error;

use crate::deliver::NotTyped;

/// What the engine did about one intent, or why it did nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// A session was started under the id of the summon.
    Started,
    /// The seat has a running session. A pointer to the summon was typed
    /// into it, for the first time or again; no second session was started.
    Delivered {
        /// The id the running session was started under.
        to: SummonId,
    },
    /// The seat has a running session, and the pointer was not typed into
    /// it: as the session stands, that is not allowed. It is tried again.
    Held {
        /// The id the running session was started under.
        to: SummonId,
        why: NotTyped,
    },
    /// A session runs for the seat and the receipt is awaited: of a session
    /// started under the id, or of a pointer that stands. Nothing was done.
    Running,
    /// As `Running`, and the receipt did not come in time: the deadline of
    /// a started session has passed, or a pointer was typed as often as
    /// allowed. Still no second session is started, and nothing more is
    /// typed.
    Overdue,
    /// Nothing runs and nothing was started. The intent is kept.
    Pending(Pending),
    /// The summon was kept under a hold, the hold is gone, and the summon
    /// is not wanted any more. It is taken from the ledger.
    Withdrawn(Withdrawn),
    /// An Arena or the work store could not be asked, or nobody can say
    /// which model the session is to run on. Nothing was done: unknown
    /// stops.
    Unknown { reason: String },
}

/// Why an intent stays pending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pending {
    /// As many sessions of the Project run as its cap allows.
    AtCap { running: u32, cap: u32 },
    /// A hold is in effect, from this bead. Hold always wins.
    Held { by: BeadId },
    /// The session of the seat has reported and its program still runs. The
    /// summon is carried out when that is gone.
    Ending,
    /// A session was started for it as often as allowed.
    StartsSpent { starts: u32 },
    /// Nobody can fill its seat as the daemon is configured now.
    NoSeat { why: NoSeat },
}

/// Why a summon that a hold had stopped is not carried out after the hold.
/// Only a summon of a rule that requires go is asked this: mail, an answer
/// and a landing are news, and news is delivered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Withdrawn {
    /// The bead of its change was closed meanwhile.
    Closed { bead: BeadId },
    /// Go is not in effect for the bead of its change any more.
    NoGo { bead: BeadId },
}

/// A summon a rule asked for that no session can be started for. The Slayer
/// is told of it. It is not kept: nothing the engine could do later would
/// change it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Undeliverable {
    /// The change the rule reacted to.
    pub change: ChangeSeq,
    pub rule: RuleId,
    pub seat: SeatAddress,
    pub why: NoSeat,
}

/// Why no session can be started for a seat. Its text goes into a notice.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum NoSeat {
    #[error("the seat belongs to another Project")]
    OtherProject,
    #[error("no such role is configured")]
    UnknownRole,
    #[error("the role has a seat per bead and the address names no bead")]
    BeadMissing,
    #[error("the role has one seat for the Project and the address names a bead")]
    BeadGiven,
    #[error("the work store has no bead {bead}")]
    NoSuchBead { bead: BeadId },
}
