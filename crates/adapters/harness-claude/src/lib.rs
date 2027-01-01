//! The Harness facade (`maykr_core::Harness`) and the managed
//! configuration (`maykr_core::HarnessConfig`) over claude.
//!
//! A Session of maykr's is one `claude` process: the normal terminal
//! program in a terminal of the mux, started with what the role is told
//! and its first task as the first message. A person may attach to the
//! terminal and type at any time; nothing else is a different start.
//!
//! The adapter writes one hook: before every command the program asks the
//! guard (`Ask::guard`), in yolo too, and a guard that fails stops the command
//! (`config`). Everything else needs none. Agents are steered by shims that
//! answer on standard error, the daemon delivers by typing a pointer through
//! the mux, and the mux says when the program has ended.
//!
//! Its status the program reports by itself (terminal-config, "See session
//! status in your terminal"; from 2.1.295): it asks its terminal whether
//! that keeps a status (OSC 7501) and then tells it, without a setting,
//! that it is idle, works, is done, or waits, the trust question before
//! any hook could run included. A hook could not say it: hooks run without
//! a controlling terminal, so nothing they write to `/dev/tty` arrives
//! (hooks, "Emit terminal notifications"), and the program passes on no
//! such report for them. Both were seen in the real test.
//!
//! Read from https://code.claude.com/docs (cli-reference, settings,
//! permission-modes, permissions, sessions), not from memory:
//!
//! - `claude "<prompt>"` starts the terminal program with a first
//!   message. `--session-id <uuid>` names the new conversation;
//!   `--resume <id> "<prompt>"` continues one and sends the message into
//!   it. Without `-p` the program stays and waits for the next message.
//! - `--settings <file>` adds a settings file for this one process, which
//!   wins over every file source. `--setting-sources ""` loads none of
//!   the three file sources (user, project, local): no
//!   `~/.claude/settings.json`, no global or project `CLAUDE.md`, rules,
//!   skills, commands, agents, plugins or hooks, and no `.claude/` of the
//!   repository the session works in. The documentation names the empty
//!   list for the SDK only; the program took it as an argument in the
//!   real runs of step 9.
//! - `--strict-mcp-config` loads no MCP server from `.mcp.json`,
//!   `~/.claude.json` or a plugin, and so asks about none.
//! - `--plugin-dir <dir>` loads one plugin for this one process.
//! - `--permission-mode dontAsk` denies what no rule allows without a
//!   question; `permissions.denyInsteadOfPrompting` does the same for
//!   whatever else would open a question (a plan, a question of the model
//!   to the user).
//! - `--permission-mode bypassPermissions` skips the checks (yolo); the
//!   program calls `--dangerously-skip-permissions` its equivalent. It
//!   wins over `permissions.defaultMode` for one session, and where
//!   `permissions.disableBypassPermissionsMode` switches it off, the
//!   session opens in the mode of that key. The first interactive use
//!   shows a warning; `skipDangerousModePermissionPrompt: true` in a file
//!   `--settings` names counts as its acceptance (cli-reference,
//!   settings-reference, permission-modes; read again on 2026-12-25).
//!   Deny rules and a hook that denies are said to hold in the mode
//!   (permission-modes, hooks-guide; as read for the design on
//!   2026-12-24, not read again).
//! - A `PreToolUse` hook in the file `--settings` names runs before every
//!   tool call its matcher fits, whatever the mode. With `args` the program
//!   is spawned without a shell. Exit code 2 stops the call and gives the
//!   model what is on standard error; `onFailure: "block"` (from 2.1.295)
//!   makes every other failure and a timeout stop it too. The commands of
//!   a skill that run while it loads are no tool calls (hooks; read on
//!   2026-12-26).
//! - `--disallowedTools AskUserQuestion` takes away the tool that opens a
//!   question dialog, in yolo too, where nobody is there to answer.
//! - `--no-chrome` keeps the browser extension out, and the question
//!   about it.
//! - `--bare` and `--safe-mode` would be the short way to a clean start
//!   and are not used. Bare mode is documented for scripted calls: other
//!   tools, and authentication that does not "work normally". Safe mode
//!   is made to switch customizations off, and what the daemon declares
//!   (settings, plugins, the guard) is exactly that. Neither runs a hook, so
//!   the variables that switch them on are set to `0` (`config::NO_HOOKS`).
//!
//! What stops a start with a question, and how each is avoided, is listed
//! in `PLAN.md` under step 9, "Rework 2026-12-23".
//!
//! How a file of a host is owned, locked, replaced and changed is shared
//! with the other harnesses (`maykr_harness_files`). Which files, which
//! keys and what they mean is here.

mod arena;
pub mod config;
pub mod provision;
pub mod trust;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use maykr_core::harness::{Ask, Conversation, ConversationId, Plan, PlanFile};
use maykr_core::harness_config::{Applied, ConfigError, Drift, Host, Profile, Rendered, Trusted};
use maykr_core::{Harness, HarnessConfig, HarnessError};
use maykr_harness_files::{host, instructions};

pub use arena::ArenaHarness;
pub use host::BACKUP;
pub use instructions::FIRST;
pub use maykr_core::harness::FIRST_MESSAGE_LIMIT;

/// The harness. Every path is one in the Arena.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaudeHarness {
    /// The `claude` program.
    pub program: PathBuf,
    /// The whole `PATH` of a session, in order. The directory of the
    /// shims comes first and the directory of the `maykr` CLI must be
    /// among them; no directory with shims of another system may be.
    pub path: Vec<PathBuf>,
}

/// The name of the harness, as role files and the configuration tree of
/// the daemon name it.
pub const NAME: &str = "claude";

/// The key of its settings that says how hard the model thinks.
pub const EFFORT: &str = "effortLevel";

/// The global layer of its configuration that maykr ships: a start for
/// `<config>/harness/claude.toml`, which only the Slayer changes.
pub const PROFILE: &str = include_str!("../profile.toml");

/// The name of the one file of a plan, in the session's directory.
pub const SETTINGS: &str = "settings.json";

/// The variable that, set to `1`, keeps the program from reporting its
/// status to its terminal. It is read from the environment of the process
/// before any settings file: a `0` there does not undo it, so the plan
/// sets it, whatever the Arena gives every program.
const SILENT: &str = "CLAUDE_CODE_DISABLE_TERMINAL_TITLE";

/// The name of a new conversation: the program takes a version 4 UUID.
fn conversation(salt: u128) -> ConversationId {
    ConversationId::from_salt(salt)
}

fn text(path: &Path) -> Result<String, ConfigError> {
    match path.to_str() {
        Some(text) if path.is_absolute() => Ok(text.to_owned()),
        _ => Err(ConfigError::Refused {
            reason: format!("{} is not an absolute path in text", path.display()),
        }),
    }
}

impl HarnessConfig for ClaudeHarness {
    fn render(&self, ask: &Ask) -> Result<Rendered, ConfigError> {
        let file = ask.session_dir.join(SETTINGS);
        let (settings, leaks) = config::session(ask)?;
        let mut args = vec![
            "--settings".to_owned(),
            text(&file)?,
            // None of the file sources: see the head of this file.
            "--setting-sources".to_owned(),
            String::new(),
            "--strict-mcp-config".to_owned(),
            "--permission-mode".to_owned(),
            config::permission_mode(ask).to_owned(),
        ];
        if !ask.asks {
            // The option takes a list: another option has to follow.
            args.extend(["--disallowedTools", "AskUserQuestion"].map(str::to_owned));
        }
        args.push("--no-chrome".to_owned());
        for plugin in ask.profile.plugins() {
            args.extend(["--plugin-dir".to_owned(), text(Path::new(plugin))?]);
        }
        let mut dirs = Vec::new();
        for dir in &self.path {
            dirs.push(text(dir)?);
        }
        let off = [SILENT].into_iter().chain(config::NO_HOOKS);
        let mut env: BTreeMap<String, String> =
            off.map(|name| (name.to_owned(), "0".to_owned())).collect();
        env.insert("PATH".to_owned(), dirs.join(":"));
        Ok(Rendered {
            files: vec![PlanFile {
                path: file,
                text: host::text_of(&settings),
            }],
            args,
            env,
            instructions: ask.profile.instructions(),
            leaks,
        })
    }

    fn drift(&self, profile: &Profile, host: &Host) -> Result<Vec<Drift>, ConfigError> {
        config::drift(host::From::Here, profile, host)
    }

    fn apply(&self, profile: &Profile, host: &Host) -> Result<Applied, ConfigError> {
        config::apply(profile, host)
    }

    fn trust(&self, host: &Host, dir: &Path) -> Result<Trusted, ConfigError> {
        trust::trust(&trust::state_file(host), dir, &host.home)
    }
}

impl Harness for ClaudeHarness {
    fn plan(&self, ask: &Ask) -> Result<Plan, HarnessError> {
        let refused = |error: ConfigError| HarnessError::Refused {
            reason: error.to_string(),
        };
        let mut command = vec![text(&self.program).map_err(refused)?];
        let conversation = match &ask.conversation {
            Conversation::Fresh => {
                let new = conversation(ask.salt);
                command.extend(["--session-id".to_owned(), new.0.clone()]);
                new
            }
            Conversation::Resume(earlier) => {
                command.extend(["--resume".to_owned(), earlier.0.clone()]);
                earlier.clone()
            }
        };
        let rendered = self.render(ask).map_err(refused)?;
        command.extend(rendered.args);
        if let Some(model) = &ask.model {
            command.extend(["--model".to_owned(), model.clone()]);
        }

        let initial_prompt = ask.first_message(&rendered.instructions)?;
        // After `--` nothing is an option, whatever the text begins with.
        command.extend(["--".to_owned(), initial_prompt.clone()]);

        Ok(Plan {
            command,
            env: rendered.env,
            files: rendered.files,
            conversation: Some(conversation),
            initial_prompt,
            leaks: rendered.leaks,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_a_conversation_is_a_version_4_uuid_of_the_salt() {
        let id = conversation(0x0123_4567_89ab_cdef_0123_4567_89ab_cdef);
        assert_eq!(id.0, "01234567-89ab-4def-8123-456789abcdef");
        assert_eq!(conversation(0).0, "00000000-0000-4000-8000-000000000000");
        assert_eq!(
            conversation(u128::MAX).0,
            "ffffffff-ffff-4fff-bfff-ffffffffffff"
        );
    }
}
