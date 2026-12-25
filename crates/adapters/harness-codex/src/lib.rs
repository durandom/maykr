//! The Harness facade (`maykr_core::Harness`) and the managed
//! configuration (`maykr_core::HarnessConfig`) over codex.
//!
//! A Session of maykr's is one `codex` process: the normal terminal
//! program in a terminal of the mux, started with what the role is told
//! and its first task as the first message. A person may attach to the
//! terminal and type at any time; nothing else is a different start.
//!
//! Read from the help of codex 0.180.0 and from its source at the tag
//! `rust-v0.180.0`, not from memory. No session was started for it: what
//! only a run can show is for the real test (`tests/real.rs`).
//!
//! - `codex [OPTIONS] [PROMPT]` starts the terminal program with a first
//!   message. `codex resume [OPTIONS] [SESSION_ID] [PROMPT]` continues a
//!   conversation and sends the message into it. After `--` nothing is an
//!   option.
//! - No option names a new conversation: the program gives it its name, and
//!   a plan does not know it.
//! - `--no-daemon` keeps the commands of a session in its own process.
//!   Without it a server that all sessions share runs them, and vega 1.0 saw
//!   them get the environment of another session.
//! - No option names a file with settings. They would have to lie in
//!   `CODEX_HOME`, where the login and the transcripts are. So a plan has no
//!   file: every setting is an option (`config`), and what of the user's own
//!   files counts all the same is named (`Plan::leaks`).
//! - Its status the program tells its terminal by itself, from 0.163.0 on
//!   (OSC 7501), whenever the terminal keeps one.
//!
//! What stops a start with a question, and how each is avoided:
//!
//! - whether the directory is trusted: said before the start (`trust`);
//! - whether hooks shall be trusted: they are off (`config`, `hooks`);
//! - a new version of the program: a start with a message does not ask, and
//!   the look for one is off;
//! - a newer model than the chosen one: nothing prevents it. The check of a
//!   version names a model of the profile that has a successor
//!   (`provision`), and the daemon knows the question on the screen.
//!
//! How a file of a host is owned, locked and replaced is shared with the
//! other harnesses (`maykr_harness_files`). Which files, which keys and what
//! they mean is here.

pub mod config;
pub mod toml_text;
mod trust;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use maykr_core::harness::{Ask, Conversation, Plan};
use maykr_core::harness_config::{Applied, ConfigError, Drift, Host, Profile, Rendered, Trusted};
use maykr_core::{Harness, HarnessConfig, HarnessError};
use maykr_harness_files::host::refused;

/// The harness. Every path is one in the Arena.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexHarness {
    /// The `codex` program.
    pub program: PathBuf,
    /// The whole `PATH` of a session, in order. The directory of the
    /// shims comes first and the directory of the `maykr` CLI must be
    /// among them; no directory with shims of another system may be.
    pub path: Vec<PathBuf>,
}

/// The name of the harness, as role files and the configuration tree of
/// the daemon name it.
pub const NAME: &str = "codex";

/// The global layer of its configuration that maykr ships: a start for
/// `<config>/harness/codex.toml`, which only the Slayer changes.
pub const PROFILE: &str = include_str!("../profile.toml");

/// The program looks at the background of its terminal once, at its start,
/// and paints its input box to fit. With this it uses the colours of the
/// terminal itself, so the box can be read after a change between light and
/// dark too. From vega 1.0 (`plugins/mux/help/spawn.md`).
const COLOUR: (&str, &str) = ("FORCE_COLOR", "1");

/// A path as the program is given it.
fn absolute(path: &Path) -> Result<String, ConfigError> {
    match path.to_str() {
        Some(text) if path.is_absolute() => Ok(text.to_owned()),
        _ => Err(refused(format!(
            "{} is not an absolute path in text",
            path.display()
        ))),
    }
}

impl HarnessConfig for CodexHarness {
    fn render(&self, ask: &Ask) -> Result<Rendered, ConfigError> {
        Ok(Rendered {
            // No option names a file: see the head of this file.
            files: Vec::new(),
            args: config::session(self, ask)?,
            env: BTreeMap::from([
                ("PATH".to_owned(), config::path(self)?),
                (COLOUR.0.to_owned(), COLOUR.1.to_owned()),
            ]),
            instructions: ask.profile.instructions(),
            leaks: config::leaks(),
        })
    }

    fn drift(&self, _profile: &Profile, _host: &Host) -> Result<Vec<Drift>, ConfigError> {
        Err(not_yet())
    }

    fn apply(&self, _profile: &Profile, _host: &Host) -> Result<Applied, ConfigError> {
        Err(not_yet())
    }

    fn trust(&self, host: &Host, dir: &Path) -> Result<Trusted, ConfigError> {
        trust::trust(host, dir)
    }
}

/// The settings of a host come in the next step.
fn not_yet() -> ConfigError {
    refused("the settings of a host are not compared yet".to_owned())
}

impl Harness for CodexHarness {
    fn plan(&self, ask: &Ask) -> Result<Plan, HarnessError> {
        let refused = |error: ConfigError| HarnessError::Refused {
            reason: error.to_string(),
        };
        let word = |text: &str| text.to_owned();
        let mut command = vec![absolute(&self.program).map_err(refused)?];
        let earlier = match &ask.conversation {
            Conversation::Fresh => None,
            Conversation::Resume(earlier) => Some(earlier.clone()),
        };
        if earlier.is_some() {
            command.push(word("resume"));
        }
        command.push(word("--no-daemon"));
        if let Some(model) = &ask.model {
            command.extend([word("--model"), model.clone()]);
        }
        let rendered = self.render(ask).map_err(refused)?;
        command.extend(rendered.args);

        let initial_prompt = ask.first_message(&rendered.instructions)?;
        // After `--` nothing is an option, whatever the text begins with.
        command.push(word("--"));
        command.extend(earlier.iter().map(|earlier| earlier.0.clone()));
        command.push(initial_prompt.clone());

        Ok(Plan {
            command,
            env: rendered.env,
            files: rendered.files,
            conversation: earlier,
            initial_prompt,
            leaks: rendered.leaks,
        })
    }
}
