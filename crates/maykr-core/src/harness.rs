//! The Harness facade: what maykr needs from a model and its program.
//!
//! A harness does not start anything. It answers how a Session is started
//! (program, arguments, environment, files), and a mux carries that out.
//! There is one shape for every Session: the harness's normal terminal
//! program, as a person would start it, with what the Role is told and
//! its first instruction as the initial prompt, the first message of the
//! conversation. So a Session can be watched and typed into at any time,
//! and "interactive" is not a separate way to start it.
//!
//! What a plan must make the program do, the contract in the testkit
//! checks:
//!
//! - The Role and the first instruction are the first message: not a
//!   system prompt, not a setting, not a file the program is pointed to.
//! - The program reads the configuration the daemon declares for the
//!   Session (`Ask::profile`, see `harness_config`) and what of the host
//!   still reaches it is named (`Plan::leaks`).
//! - No secret is in a plan. No token is in what a harness is asked or
//!   answers: a mux hands the token to the program in its environment
//!   (`LaunchSpec::environment`).
//!
//! A harness is not asked before a tool call and not at the end of a
//! turn. Agents are steered by shims and by the answers of the CLI; the
//! daemon delivers by typing a pointer through the mux; and that the
//! program of a Session is over is what the mux reports.

use std::collections::BTreeMap;
use std::path::PathBuf;

use thiserror::Error;

use crate::harness_config::{Leak, Profile};
use crate::{BeadId, RoleName, SeatAddress, SummonId};

text_enum!(
    /// One thing a role may do with the tools of its harness, beside
    /// calling the CLI, which every role may.
    May, "permission of a role" {
        /// Read files and search them.
        Read => "read",
        /// Change files.
        Write => "write",
        /// Run commands.
        Shell => "shell",
        /// Fetch from the web.
        Web => "web",
    }
);

/// The name a harness knows a conversation by. maykr does not read it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ConversationId(pub String);

/// Which conversation a session has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Conversation {
    /// A new one.
    Fresh,
    /// The one an earlier session of the seat had.
    Resume(ConversationId),
}

/// What a harness is asked to plan a session for.
#[derive(Debug, Clone, PartialEq)]
pub struct Ask {
    pub role: RoleName,
    pub seat: SeatAddress,
    /// The bead the session is woken for.
    pub bead: BeadId,
    /// The summon whose brief is its first call.
    pub brief: SummonId,
    /// What the role is told about itself: the prompt of its role file.
    pub prompt: String,
    /// The first thing the session is told to do.
    pub opening: String,
    /// What the role may do with its tools.
    pub may: Vec<May>,
    /// What becomes of a tool call the role may not make. `false`: it is
    /// denied without a question, since as a rule nobody sits at the
    /// window. `true`: the person at the window is asked, and the Session
    /// waits for them.
    pub asks: bool,
    /// The checks of the harness are off (yolo): every tool call is made
    /// without a question, whatever `may` says. Only a Session the Slayer
    /// opened is asked for so, and only when its role file says so.
    pub yolo: bool,
    /// The model, as the harness names it. `None` is the harness's own
    /// choice.
    pub model: Option<String>,
    pub conversation: Conversation,
    /// The configuration the daemon declares for this Session: the layers
    /// global, Project and Role, laid over one another.
    pub profile: Profile,
    /// The session's own directory in the daemon's state tree. Every file
    /// of the plan lies in it.
    pub session_dir: PathBuf,
    /// The directory the program works in. The plan writes nothing there.
    pub work_dir: PathBuf,
    /// A number no other start has. A harness that lets a caller name a
    /// new conversation derives the name from it.
    pub salt: u128,
}

/// A file a session needs before its program starts. It is written for
/// the user of the daemon alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanFile {
    pub path: PathBuf,
    pub text: String,
}

/// How a session is started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// The program and its arguments, started without a shell.
    pub command: Vec<String>,
    /// Variables for the program. They replace what the Arena would give
    /// it under the same name.
    pub env: BTreeMap<String, String>,
    /// Written before the program starts, each below the session's
    /// directory.
    pub files: Vec<PlanFile>,
    /// The conversation the session has: the one resumed, or the new one
    /// when the harness lets a caller name it. `None` when a new one gets
    /// its name from the program.
    pub conversation: Option<ConversationId>,
    /// The first message of the conversation, as the program is handed
    /// it: what the Role is told, then the first instruction. It is one
    /// argument of `command`.
    pub initial_prompt: String,
    /// What of the host still reaches the Session though the daemon did
    /// not declare it, each by its name.
    pub leaks: Vec<Leak>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum HarnessError {
    /// What was asked cannot be planned. Nothing is started.
    #[error("the harness cannot plan this session: {reason}")]
    Refused { reason: String },
}

pub trait Harness {
    /// How a session for `ask` is started. The same question gives the
    /// same plan.
    fn plan(&self, ask: &Ask) -> Result<Plan, HarnessError>;
}

/// The name of the CLI, as a session calls it.
pub const CLI: &str = "maykr";
