//! The Gate facade: the evidence that a change may land, as maykr needs it
//! from whatever runs the checks.

use thiserror::Error;

use crate::{BeadId, CommitId};

/// One run of the gate: a head on a base, on the branch of a bead. This is
/// what a verdict is for. The same head on another base is another run, and
/// its verdict says nothing about this one.
///
/// A verdict also counts only for the configuration of the gate it was made
/// with. Under another one the gate has no such run: the caller need not
/// know, and starts it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GateRun {
    /// The bead whose branch is gated.
    pub bead: BeadId,
    /// The commit offered for landing.
    pub head: CommitId,
    /// The tip of the main line the head is judged on.
    pub base: CommitId,
}

/// What `start` found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateStarted {
    /// The run was started.
    New,
    /// The gate knows this run already, running or over. Nothing was done.
    AlreadyExists,
}

/// What a gate can say about one run. There is no verdict "unknown":
/// missing evidence is no verdict at all, and unknown stops.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateStatus {
    /// The run is not over.
    Running,
    /// The head may land on the base.
    Green,
    /// The head may not land on the base. The evidence is a pointer to why:
    /// a path or a link, not the log itself.
    Red { evidence: String },
    /// The check could not run: no verdict, and no fault of the head. The
    /// reason is one line. `start` tries it again when the gate thinks the
    /// time has come, and until that ended this stays the answer.
    NotRun { reason: String },
    /// The gate knows no such run, or could not be asked.
    Unknown { reason: String },
}

/// Why the gate did not do what it was asked.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum GateError {
    /// The gate could not be reached. Nothing was started.
    #[error("the gate is not available: {reason}")]
    Unavailable { reason: String },
    /// The gate looked for the head where heads arrive, and it is not
    /// there: that is for whoever reported it to mend. The reason names the
    /// head. Nothing was started. A gate that could not look, or that
    /// misses anything else, is `Unavailable`.
    #[error("{reason}")]
    HeadMissing { reason: String },
}

/// The Gate facade: runs and their verdicts.
///
/// A run is known by what it is for: the bead, the head and the base. So
/// the daemon can repeat a start after a restart without a second run, and
/// ask for a verdict without having kept anything the gate gave it. The gate
/// holds no policy and reads no clock: who may ask for a run, and what
/// follows from a verdict, is decided elsewhere.
pub trait Gate {
    /// Starts the run. When the gate knows a run for this head on this base
    /// of this bead already, nothing happens and the answer says so: a run
    /// that is over keeps its verdict. One that could not run has none.
    fn start(&mut self, run: &GateRun) -> Result<GateStarted, GateError>;

    /// What is known about a run. A verdict, once given, stays.
    fn status(&self, run: &GateRun) -> GateStatus;

    /// What the evidence of a red run says, by the pointer its verdict gave:
    /// its end, in at most `most` bytes. `None`: it cannot be read, or this
    /// gate gave no such pointer.
    fn read_evidence(&self, pointer: &str, most: usize) -> Option<String>;
}

/// The end of a text in at most `most` bytes, cut between two characters.
pub fn end_of(text: &str, most: usize) -> &str {
    let mut from = text.len().saturating_sub(most);
    while !text.is_char_boundary(from) {
        from += 1;
    }
    &text[from..]
}
