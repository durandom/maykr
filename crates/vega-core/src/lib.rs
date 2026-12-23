//! vega's vocabulary: the types and facade traits the core speaks.
//!
//! No IO, no async and no backend names live here. Nothing in this crate reads
//! a clock or rolls dice: the same input always gives the same output. Texts
//! are checked once, where they enter, and are values of their own type from
//! then on. See `MANIFEST.md`.

#[macro_use]
mod text;

mod actor;
mod bead;
mod bead_store;
mod change;
mod error;
mod forge;
mod forge_token;
mod gate;
mod id;
mod ledger;
mod mux;
pub mod protocol;
mod reaction;
mod report;
pub mod rule;
mod seat;
pub mod steering;
mod summon;
mod worktree;

pub use actor::{Actor, ActorKind};
pub use bead::{BeadKind, BeadState};
pub use bead_store::{
    Bead, BeadError, BeadFilter, BeadStore, BeadUpdate, Comment, NewBead, Owner, field,
};
pub use change::{
    Change, ChangeKind, ChangeName, ChangeSeq, ClaimNumber, EndName, Fact, LandingName,
    LandingResult, SessionEnd, Timestamp, Verdict,
};
pub use error::ParseError;
pub use forge::{Forge, ForgeError};
pub use forge_token::{FORGE_TOKEN_MAX_LIFE, ForgeToken, ForgeTokenError, ForgeTokens, Repository};
pub use gate::{Gate, GateError, GateRun, GateStarted, GateStatus};
pub use id::{ArenaName, BeadId, CommitId, ProjectKey, RoleName, RuleId, SessionId};
pub use ledger::{
    FactIntent, Intent, Ledger, LedgerError, LedgerState, ReactionIntent, Receipt, Refused, Stall,
    Stalled,
};
pub use mux::{Ending, LaunchSpec, Mux, MuxError, Session, SessionState, Started};
pub use reaction::{InboxKind, Reaction, ReactionName};
pub use report::{Report, WaitingOn};
pub use seat::SeatAddress;
pub use summon::SummonId;
pub use worktree::{Worktree, WorktreeError, Worktrees};
