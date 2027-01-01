//! The daemon's core: it reads the changes of the work store, matches the
//! rules and summons seats.
//!
//! Everything here is plain code over the facades of `maykr-core`. The engine
//! does no IO of its own, starts no thread and reads no clock: every entry
//! point is handed the time. It keeps nothing in memory between two calls.
//! What it must not forget is in the ledger, so an engine that is dropped
//! and built anew over the same work store, mux and ledger goes on where the
//! old one stopped. See `MANIFEST.md`, "The daemon" and "Summoning".

mod alarms;
mod arrival;
mod brief;
mod config;
mod deliver;
mod engine;
mod forget;
mod hidden;
mod hold;
mod inbox;
mod landing;
mod pace;
mod parent;
mod post;
mod seated;
mod session;
mod silence;
mod step;
mod tick;
mod waits;
mod worktrees;

pub use alarms::Alarmed;
pub use arrival::{
    DEFAULT_NOT_ARRIVED, FAULT_AFTER, GATE_FAULT_RULE, NOT_ARRIVED_PROMPTS, NOT_ARRIVED_RULE, WHAT,
};
pub use brief::{Brief, BriefError, EVIDENCE_IN_BRIEF};
pub use config::{
    Config, ConfigError, DEFAULT_HOLD_DEADLINE, DEFAULT_MAX_HOPS, DEFAULT_SILENT_AFTER,
    ModelChoice, RoleConfig, Tiers,
};
pub use deliver::{COMMAND, DEFAULT_NEW_SUMMON, NotTyped, pointer};
pub use engine::{Engine, EngineError, Pumped};
pub use forget::ENDED_KEPT;
pub use hidden::{HIDDEN_FOR, stop_session};
pub use hold::HOLD_TEXT;
pub use inbox::{INBOX, INBOX_ENTRY, InboxItem, OPTIONS, RECOMMENDATION, REPLY_TO};
pub use landing::MAY_LAND_RULE;
pub use pace::{Cut, Pace};
pub use post::{MAIL_RULE, Mail};
pub use seated::{HeldBy, Opened, SeatError};
pub use session::{NoWork, REPORT_GRACE, Reported, WAITING_ON, WAITING_ON_SLAYER};
pub use silence::SILENT_TEXT;
pub use step::{NoSeat, Pending, Step, Undeliverable, Withdrawn};
pub use tick::Ticked;
pub use waits::{Wait, Waits};
pub use worktrees::{Cleared, DiscardError, LANDED_KEPT, UNCLAIMED_KEPT, UNLANDED_KEPT};

// The tools the adapters drive.
mod tools;

pub use tools::{
    Closed, HeldWork, ManagedTool, MuxSessions, NoSuchTool, Running, Sessions, ToolCheck,
    ToolState, ToolStatus, ToolUpgrade, Tools, Upgrade, Upgrading,
};
