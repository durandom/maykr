//! maykr's vocabulary: the types and facade traits the core speaks.
//!
//! No IO, no async and no backend names live here. Nothing in this crate reads
//! a clock or rolls dice: the same input always gives the same output. Texts
//! are checked once, where they enter, and are values of their own type from
//! then on. See `MANIFEST.md`.

#[macro_use]
mod text;

mod actor;
pub mod agreed;
mod bead;
mod bead_store;
mod change;
pub mod checkout;
pub mod env;
mod error;
mod forge;
mod forge_token;
mod gate;
pub mod harness;
pub mod harness_config;
mod id;
mod ledger;
mod moving;
mod mux;
mod old_bead;
pub mod onboarding;
pub mod pieces;
pub mod protocol;
mod reaction;
mod report;
pub mod rule;
mod seat;
pub mod steering;
mod summon;
mod terminals;
pub mod tier;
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
pub use checkout::{Checkout, Checkouts, LookError};
pub use error::ParseError;
pub use forge::{Forge, ForgeError, Lander, Landing, MayLand, NotLanded, Put, Standing};
pub use forge_token::{FORGE_TOKEN_MAX_LIFE, ForgeToken, ForgeTokenError, ForgeTokens, Repository};
pub use gate::{Gate, GateError, GateRun, GateStarted, GateStatus, end_of};
pub use harness::{Harness, HarnessError};
pub use harness_config::{ConfigError, HarnessConfig};
pub use id::{ArenaName, BeadId, CommitId, ProjectKey, RoleName, RuleId, SessionId};
pub use ledger::{
    BY_HAND, FactIntent, Intent, KeptWorktree, Ledger, LedgerError, LedgerState, OPENED, Pointer,
    ReactionIntent, Receipt, Refused, Rest, Seated, Stall, Stalled, StartedAs, Stuck,
    ToldOfSilence, Watched,
};
pub use moving::can_lie_below;
pub use mux::{
    Attached, Beside, BlockedOn, Changed, Dialog, DialogKind, Ending, Following, InputBox,
    LaunchSpec, Mux, MuxError, ProgramStatus, Run, Screen, Secret, Seen, Sent, Session,
    SessionChange, SessionState, SessionView, Source, Started, Switched, Told,
};
pub use old_bead::{Adopted, Adoption, Backlog, LeftOut, Link, OldBead, OldComment};
pub use onboarding::{Onboarding, Onboardings};
pub use reaction::{InboxKind, Reaction, ReactionName};
pub use report::{Report, WaitingOn};
pub use seat::SeatAddress;
pub use summon::SummonId;
pub use terminals::{Program, TerminalError, TerminalId, Terminals};
pub use tier::{Models, Tier};
pub use worktree::{LoneCommit, Unpublished, Worktree, WorktreeError, Worktrees};

// The tools an adapter drives, and the commands that put them on a host.
mod arena_exec;
mod tool;

pub use arena_exec::{ArenaExec, Call, ExecError, Ran};
pub use tool::{
    Backup, BackupError, CheckCase, CheckReport, Installed, Tool, ToolError, ToolName, ToolVersion,
    Wanted,
};

// Where a copy of the work goes that must outlive the host.
mod shipping;

pub use shipping::{ShipError, Shipping, is_copy_name};

// The keys of the tools a Session calls.
mod secrets;

pub use secrets::{
    Asker, Declared, Given, Purpose, SecretEntry, SecretName, SecretState, Secrets, SecretsError,
    VariableName, secrets_for,
};

// Whether a command may run that a harness is about to run.
pub mod guard;

pub use guard::{Guard, GuardCall, GuardRules};

// Which incidents there are outside, as the pager knows them.
mod pager;

pub use pager::{Incident, IncidentId, IncidentStatus, Pager, PagerError, ServiceId};

// What rings the Slayer when something waits for them.
mod bell;

pub use bell::{Bell, BellError, Ring};
