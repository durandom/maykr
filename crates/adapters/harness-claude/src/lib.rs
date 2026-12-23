//! The Harness facade (`vega_core::Harness`) over claude.
//!
//! A session of vega's is one `claude` process. This crate plans how it is
//! started and writes down, in a settings file of the session's own, the
//! three hooks that tie it to the daemon. Nothing under `~/.claude` and
//! nothing in a repository is written or changed.
//!
//! Read from https://code.claude.com/docs (cli-reference, hooks,
//! settings, sessions, permission-modes), not from memory:
//!
//! - `--settings <file>` adds a settings file for this one process.
//! - `--setting-sources ""` loads none of the three file sources (user,
//!   project, local): no `~/.claude/settings.json`, no global or project
//!   `CLAUDE.md`, rules, skills, commands, agents, plugins or hooks, and no
//!   `.claude/` of the repository the session works in.
//! - `--strict-mcp-config` loads no MCP server from `.mcp.json`,
//!   `~/.claude.json` or a plugin.
//! - Not covered by the sources: auto memory (off by the settings key and
//!   the variable below), the connectors of the account (off likewise),
//!   managed policy settings (the host's administrator's, stay), and
//!   `~/.claude.json` with the login. Only `CLAUDE_CONFIG_DIR` moves the
//!   last one, and a directory of its own needs a login of its own: that
//!   is `Isolation::OwnConfigDir`.
//! - `--bare` and `--safe-mode` would be the short way and cannot be used:
//!   both switch hooks off, and the hooks are what this adapter is for.
//! - `-p` runs one prompt to its end and exits: mode `cli`. Without it the
//!   program is the terminal UI a person types into: mode `interactive`.
//! - `--session-id <uuid>` names a new conversation, `--resume <id>`
//!   continues one.
//! - A `command` hook with `args` is started without a shell. With
//!   `onFailure: "block"` a hook that cannot start, times out or fails
//!   blocks the tool call instead of letting it through.

pub mod hook;
pub mod provision;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use vega_core::harness::{
    Ask, CLI, Conversation, ConversationId, Delivery, May, Mode, Plan, PlanFile,
};
use vega_core::{Harness, HarnessError};

/// How far a session is kept from what the Arena user has set up for
/// their own use of claude.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Isolation {
    /// The login of the Arena user, and nothing else of theirs: no file
    /// source, no MCP server, no auto memory, no connectors. What stays
    /// shared is `~/.claude.json` (read, and written by the program for
    /// its own bookkeeping) and the transcripts under
    /// `~/.claude/projects`.
    SharedLogin,
    /// A configuration directory of vega's own (`CLAUDE_CONFIG_DIR`):
    /// nothing is shared. It needs a login of its own in that directory,
    /// which a person makes once.
    OwnConfigDir(PathBuf),
}

/// The harness. Every path is one in the Arena.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaudeHarness {
    /// The `claude` program.
    pub program: PathBuf,
    /// The hook program of this crate, `vega-claude-hook`.
    pub hook: PathBuf,
    /// The whole `PATH` of a session, in order. The directory of the
    /// `vega` CLI must be among them; no directory with shims of another
    /// system may be.
    pub path: Vec<PathBuf>,
    pub isolation: Isolation,
}

/// The names of the files of a plan, in the session's directory.
pub const SETTINGS: &str = "settings.json";
pub const ROLE: &str = "role.md";

/// Seconds a hook may take. The hook asks a daemon on the same host or a
/// near one; past this the answer is "unknown".
const HOOK_TIMEOUT: u32 = 30;

/// Seconds for the hook at the end. claude gives the hooks of that event
/// 1.5 seconds unless one names more.
const END_TIMEOUT: u32 = 10;

impl ClaudeHarness {
    /// The settings of one session.
    fn settings(&self, ask: &Ask) -> Value {
        let hook = |args: &[&str], timeout: u32| {
            json!({
                "type": "command",
                "command": self.hook,
                "args": args,
                "timeout": timeout,
            })
        };
        let mut before = hook(&[hook::BEFORE_TOOL], HOOK_TIMEOUT);
        // The check must not fail open.
        before["onFailure"] = json!("block");
        let turn_end = hook(&[hook::TURN_END, "--mode", ask.mode.as_str()], HOOK_TIMEOUT);
        let end = hook(&[hook::SESSION_END], END_TIMEOUT);

        // The CLI is every role's.
        let mut allow = vec![format!("Bash({CLI})"), format!("Bash({CLI} *)")];
        for may in &ask.may {
            let tools: &[&str] = match may {
                May::Read => &["Read", "Glob", "Grep"],
                May::Write => &["Edit", "Write", "NotebookEdit"],
                May::Shell => &["Bash"],
                May::Web => &["WebFetch", "WebSearch"],
            };
            allow.extend(tools.iter().map(|&tool| tool.to_owned()));
        }
        json!({
            "hooks": {
                // No matcher: every tool.
                "PreToolUse": [{ "hooks": [before] }],
                "Stop": [{ "hooks": [turn_end] }],
                "SessionEnd": [{ "hooks": [end] }],
            },
            "permissions": {
                "allow": allow,
                "defaultMode": permission_mode(ask.mode),
            },
            "autoMemoryEnabled": false,
            "disableClaudeAiConnectors": true,
        })
    }
}

/// With nobody there to ask, what is not allowed is denied; with a person
/// attached, it is asked.
const fn permission_mode(mode: Mode) -> &'static str {
    match mode {
        Mode::Cli => "dontAsk",
        Mode::Interactive => "default",
    }
}

/// The name of a new conversation: a version 4 UUID made of the salt.
fn conversation(salt: u128) -> ConversationId {
    let mut bytes = salt.to_be_bytes();
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    ConversationId(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

fn text(path: &Path) -> Result<String, HarnessError> {
    match path.to_str() {
        Some(text) if path.is_absolute() => Ok(text.to_owned()),
        _ => Err(HarnessError::Refused {
            reason: format!("{} is not an absolute path in text", path.display()),
        }),
    }
}

impl Harness for ClaudeHarness {
    fn plan(&self, ask: &Ask) -> Result<Plan, HarnessError> {
        let settings = ask.session_dir.join(SETTINGS);
        let role = ask.session_dir.join(ROLE);
        text(&self.hook)?;

        let mut command = vec![text(&self.program)?];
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
        command.extend([
            "--settings".to_owned(),
            text(&settings)?,
            // None of the file sources: see the head of this file.
            "--setting-sources".to_owned(),
            String::new(),
            "--strict-mcp-config".to_owned(),
            "--permission-mode".to_owned(),
            permission_mode(ask.mode).to_owned(),
            "--append-system-prompt-file".to_owned(),
            text(&role)?,
        ]);
        if let Some(model) = &ask.model {
            command.extend(["--model".to_owned(), model.clone()]);
        }
        if ask.mode == Mode::Cli {
            command.push("--print".to_owned());
        }
        // The first prompt, as the one positional argument.
        command.extend(["--".to_owned(), ask.opening.clone()]);

        let mut dirs = Vec::new();
        for dir in &self.path {
            dirs.push(text(dir)?);
        }
        let mut env = BTreeMap::from([
            ("PATH".to_owned(), dirs.join(":")),
            ("CLAUDE_CODE_DISABLE_AUTO_MEMORY".to_owned(), "1".to_owned()),
            ("ENABLE_CLAUDEAI_MCP_SERVERS".to_owned(), "false".to_owned()),
            // The daemon installs and upgrades the tools of its adapters.
            ("DISABLE_AUTOUPDATER".to_owned(), "1".to_owned()),
        ]);
        if let Isolation::OwnConfigDir(dir) = &self.isolation {
            env.insert("CLAUDE_CONFIG_DIR".to_owned(), text(dir)?);
        }

        let mut settings_text = self.settings(ask).to_string();
        settings_text.push('\n');
        Ok(Plan {
            command,
            env,
            files: vec![
                PlanFile {
                    path: settings,
                    text: settings_text,
                },
                PlanFile {
                    path: role,
                    text: ask.prompt.clone(),
                },
            ],
            conversation: Some(conversation),
        })
    }

    /// At a turn boundary the `Stop` hook asks the daemon, in either mode.
    /// Nothing is typed into a session: a text typed into the window of a
    /// program that takes no input (mode `cli`) is lost, and one typed
    /// into a window a person types in lands in the middle of their line.
    fn delivery(&self, _mode: Mode) -> Delivery {
        Delivery::Asked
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
