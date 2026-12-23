//! The Harness facade: what vega needs from a model and its program.
//!
//! A harness does not start anything. It answers how a session is started
//! (program, arguments, environment, files), and a mux carries that out.
//! What it plans must make the program keep three promises, which the
//! contract in the testkit checks by playing the program:
//!
//! - Before each tool call the daemon is asked whether the session may
//!   still work (`may_work`). A "no" stops the call and the agent is told
//!   why; so does a daemon that cannot be asked. The session's own calls
//!   of the CLI are let through unasked: the daemon checks each of them
//!   itself, and the first of them, the brief, is what makes the claim.
//! - When the session's turn ends, the daemon is asked whether it may
//!   (`may_stop`). A "no" keeps the session going with what it was told:
//!   that is how a summon or mail reaches a running session at a turn
//!   boundary.
//! - When the program ends, the daemon is told (`ended`). A session that
//!   ended without a report is a crash.
//!
//! No token is in what a harness is asked or answers: a mux hands the
//! token to the program in its environment (`LaunchSpec::environment`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use thiserror::Error;

use crate::{BeadId, RoleName, SeatAddress, SummonId};

text_enum!(
    /// How a session is driven. `cli`: nobody types, the session works its
    /// brief and ends. `interactive`: a person is attached and types.
    Mode, "session mode" {
        Cli => "cli",
        Interactive => "interactive",
    }
);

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

/// The name a harness knows a conversation by. vega does not read it.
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
#[derive(Debug, Clone, PartialEq, Eq)]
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
    pub mode: Mode,
    /// The model, as the harness names it. `None` is the harness's own
    /// choice.
    pub model: Option<String>,
    pub conversation: Conversation,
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
}

/// How a summon or mail reaches a session that runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// The session asks the daemon at each turn boundary. Nothing is sent
    /// into it.
    Asked,
    /// The pointer is typed into the session through the mux.
    Typed,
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

    /// How a summon or mail reaches a running session of that mode.
    fn delivery(&self, mode: Mode) -> Delivery;
}

/// The name of the CLI, as a session calls it.
pub const CLI: &str = "vega";

/// Whether a shell command is one call of the CLI and nothing else: the
/// word `vega`, its arguments, and no sign a shell would read as a second
/// command, a pipe, a redirection or a substitution. Such a call is let
/// through before a tool call without asking the daemon.
///
/// It errs to "no": a quoted text with one of the signs is refused too.
pub fn own_call(command: &str) -> bool {
    let command = command.trim();
    let mut words = command.split_whitespace();
    if words.next() != Some(CLI) {
        return false;
    }
    !command.contains([
        ';', '|', '&', '<', '>', '$', '`', '(', ')', '\n', '\r', '\\',
    ])
}
