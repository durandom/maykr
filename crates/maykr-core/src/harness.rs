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
//! - Before every command its shell runs, the program asks the guard
//!   (`Ask::guard`, see `guard`), whatever the Role and in yolo too. The
//!   answer is given on the Arena, without the daemon, and no answer is a
//!   no.
//!
//! Nothing else is asked of a harness before a tool call, and nothing at the
//! end of a turn. Agents are steered by shims and by the answers of the CLI;
//! the daemon delivers by typing a pointer through the mux; and that the
//! program of a Session is over is what the mux reports.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::guard::GuardCall;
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

impl ConversationId {
    /// The name of a new conversation, for a harness that lets a caller
    /// name it (`Ask::salt`): a version 4 UUID made of the salt.
    pub fn from_salt(salt: u128) -> Self {
        let mut bytes = salt.to_be_bytes();
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        Self(format!(
            "{}-{}-{}-{}-{}",
            &hex[..8],
            &hex[8..12],
            &hex[12..16],
            &hex[16..20],
            &hex[20..]
        ))
    }
}

/// Which conversation a session has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Conversation {
    /// A new one.
    Fresh,
    /// The one an earlier session of the seat had.
    Resume(ConversationId),
}

/// What the Slayer chose for a Session they opened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    /// The harness that runs it, by the name of its adapter.
    pub harness: String,
    /// The checks of the harness are off (yolo): the Session does what it
    /// wants without a question. Else it asks the Slayer before what its
    /// role may not do, or is refused it where it is not interactive.
    pub yolo: bool,
    /// The Slayer talks with it at its window, and it may open a dialog
    /// there. Else it works alone and never waits at the window: what it
    /// asks goes on a bead. A choice from before this was one is `true`.
    #[serde(default = "yes")]
    pub interactive: bool,
}

const fn yes() -> bool {
    true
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
    /// The session holds no seat, and what it runs of the CLI it runs with
    /// the rights of the Slayer. So the CLI is not allowed as it is to a
    /// role, whose token says what it may: but for the guides, a command
    /// of it is what every other command is.
    pub as_slayer: bool,
    /// The checks of the harness are off (yolo): every tool call is made
    /// without a question, whatever `may` says. The Slayer chose it when
    /// they opened the Session, or the role file lists this harness for the
    /// Sessions the daemon starts by itself.
    pub yolo: bool,
    /// What the program runs before every command of its shell, in yolo
    /// too. There is no Session without one.
    pub guard: GuardCall,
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

/// The most bytes the first message may have. It is one argument of a
/// program, and Linux gives one argument 128 KiB.
pub const FIRST_MESSAGE_LIMIT: usize = 100_000;

impl Ask {
    /// The first message: the standing instructions
    /// (`Rendered::instructions`; there may be none), what the role is
    /// told, the first task. It is a message and no system prompt: it
    /// stands in the transcript, and a person who attaches reads what the
    /// session was told. One that is too long is refused, never cut.
    pub fn first_message(&self, instructions: &str) -> Result<String, HarnessError> {
        let mut message = instructions.to_owned();
        if !message.is_empty() {
            message.push('\n');
        }
        message.push_str(&format!("{}\n{}", self.prompt, self.opening));
        if message.len() > FIRST_MESSAGE_LIMIT {
            return Err(HarnessError::Refused {
                reason: format!(
                    "the first message has {} bytes, and one argument of a program holds \
                     {FIRST_MESSAGE_LIMIT}: shorten the instructions or the role file",
                    message.len()
                ),
            });
        }
        Ok(message)
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A question for a new session with these two texts, and nothing
    /// declared.
    fn ask(prompt: &str, opening: &str) -> Ask {
        let brief: SummonId = "42:r4-assign:sentinel@maykr/maykr-12"
            .parse()
            .expect("a summon id");
        Ask {
            role: brief.seat().role.clone(),
            seat: brief.seat().clone(),
            bead: "maykr-12".parse().expect("a bead id"),
            brief,
            prompt: prompt.to_owned(),
            opening: opening.to_owned(),
            may: Vec::new(),
            asks: false,
            as_slayer: false,
            yolo: false,
            guard: GuardCall {
                command: vec!["/bin/guard".to_owned()],
            },
            model: None,
            conversation: Conversation::Fresh,
            profile: Profile::default(),
            session_dir: "/state/sessions/42".into(),
            work_dir: "/work".into(),
            salt: 0,
        }
    }

    #[test]
    fn the_name_of_a_new_conversation_is_a_version_4_uuid_of_the_salt() {
        for (salt, name) in [
            (
                0x0123_4567_89ab_cdef_0123_4567_89ab_cdef,
                "01234567-89ab-4def-8123-456789abcdef",
            ),
            (0, "00000000-0000-4000-8000-000000000000"),
            (u128::MAX, "ffffffff-ffff-4fff-bfff-ffffffffffff"),
        ] {
            assert_eq!(ConversationId::from_salt(salt).0, name);
        }
    }

    #[test]
    fn the_first_message_is_the_standing_instructions_then_the_role_then_the_first_task() {
        let ask = ask("You build.", "Run it.");

        let message = ask.first_message("Write English.\n").unwrap();
        assert_eq!(message, "Write English.\n\nYou build.\nRun it.");

        // Without instructions nothing stands before the role.
        assert_eq!(ask.first_message("").unwrap(), "You build.\nRun it.");
    }

    #[test]
    fn a_first_message_that_is_too_long_for_one_argument_is_refused_and_not_cut() {
        // The two texts of the role, with a line end between them.
        let role = "r".repeat(FIRST_MESSAGE_LIMIT - 5);
        let longest = ask(&role, "task");
        let message = longest.first_message("").unwrap();
        assert_eq!(message.len(), FIRST_MESSAGE_LIMIT);

        // The instructions count too, with the blank line after them.
        let HarnessError::Refused { reason } = longest.first_message("i").unwrap_err();
        assert!(reason.contains("has 100002 bytes"), "{reason}");
        assert!(reason.contains("holds 100000"), "{reason}");

        // Bytes count, not characters: each of these has two.
        let wide = ask(&"\u{fc}".repeat(FIRST_MESSAGE_LIMIT / 2), "");
        assert!(wide.first_message("").is_err());
    }
}
