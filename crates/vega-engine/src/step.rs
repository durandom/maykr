//! What the engine reports about a summon: plain data for whoever called.

use vega_core::{BeadId, ChangeSeq, RuleId, SeatAddress, SummonId};

/// What the engine did about one intent, or why it did nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// A session was started under the id of the summon.
    Started,
    /// The seat has a running session. It was sent a pointer to the summon;
    /// no second session was started.
    Delivered {
        /// The id the running session was started under.
        to: SummonId,
    },
    /// A session runs for the seat and the receipt is awaited. Nothing was
    /// done.
    Running,
    /// As `Running`, and the receipt deadline has passed. Still no second
    /// session is started.
    Overdue,
    /// Nothing runs and nothing was started. The intent is kept.
    Pending(Pending),
    /// The summon was kept under a hold, the hold is gone, and the summon
    /// is not wanted any more. It is taken from the ledger.
    Withdrawn(Withdrawn),
    /// An Arena or the work store could not be asked. Nothing was done:
    /// unknown stops.
    Unknown { reason: String },
}

/// Why an intent stays pending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pending {
    /// As many sessions of the Project run as its cap allows.
    AtCap { running: u32, cap: u32 },
    /// A hold is in effect, from this bead. Hold always wins.
    Held { by: BeadId },
    /// A session was started for it as often as allowed.
    StartsSpent { starts: u32 },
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

/// A summon a rule asked for that no session can be started for. It is
/// reported, not kept: nothing the engine could do later would change it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Undeliverable {
    /// The change the rule reacted to.
    pub change: ChangeSeq,
    pub rule: RuleId,
    pub seat: SeatAddress,
    pub why: NoSeat,
}

/// Why no session can be started for a seat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoSeat {
    /// The seat belongs to another Project.
    OtherProject,
    /// No role of that name is configured.
    UnknownRole,
    /// The role has a seat per bead and the address names no bead.
    BeadMissing,
    /// The role has one seat for the Project and the address names a bead.
    BeadGiven,
    /// The bead the address names is not in the work store.
    NoSuchBead { bead: BeadId },
}
