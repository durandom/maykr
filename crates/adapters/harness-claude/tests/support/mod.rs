//! A stand-in for the `claude` program: it reads the settings file a plan
//! names and runs the hooks of an event the way the documentation says
//! claude does (https://code.claude.com/docs/en/hooks), with the input
//! JSON of that event on standard input. No model is involved.
//!
//! What it knows of the protocol:
//!
//! - a `command` hook with `args` is started without a shell, in the
//!   working directory, with the environment of the program;
//! - `PreToolUse`: exit 0 lets the call run unless standard output is a
//!   JSON object whose `hookSpecificOutput.permissionDecision` is `deny`;
//!   exit 2 blocks it and standard error goes to the model; any other
//!   exit code, a hook that cannot be started and one that takes longer
//!   than its `timeout` let the call run, unless the hook says
//!   `"onFailure": "block"`;
//! - `Stop`: exit 0 with `{"decision":"block","reason":…}` keeps the model
//!   working with the reason; so does exit 2, with standard error;
//! - `SessionEnd`: the hooks run, nothing is decided.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use vega_core::harness::Plan;

/// A throwaway directory, removed when the value is dropped.
pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new(what: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let nth = NEXT.fetch_add(1, Ordering::Relaxed);
        // Short: a socket path has little room.
        let name = format!("v2h-{}-{nth}-{what}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a scratch directory");
        Self(path.canonicalize().expect("a real path"))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Writes the files of a plan where the plan says.
pub fn write_files(plan: &Plan) {
    for file in &plan.files {
        let dir = file.path.parent().expect("a file in a directory");
        std::fs::create_dir_all(dir).expect("the session's directory");
        std::fs::write(&file.path, &file.text).expect("a file of the plan");
    }
}

/// What a hook did.
#[derive(Debug)]
struct Ran {
    /// `None`: it could not be started, or was killed past its timeout.
    code: Option<i32>,
    stdout: String,
    stderr: String,
    /// The hook says its failure blocks.
    blocks_on_failure: bool,
}

/// What became of a tool call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tool {
    Runs,
    Blocked(String),
}

/// What became of the end of a turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Turn {
    Stops,
    GoesOn(String),
}

/// The stand-in program of one session.
pub struct StandIn {
    settings: Value,
    /// The environment the program was started with: what the plan says,
    /// and what the mux hands it.
    env: BTreeMap<String, String>,
    cwd: PathBuf,
    /// The conversation, as the command line named it.
    pub session_id: String,
    pub permission_mode: String,
    calls: u32,
}

/// The value of an option of a command line.
fn option<'a>(command: &'a [String], name: &str) -> Option<&'a str> {
    let at = command.iter().position(|word| word == name)?;
    command.get(at + 1).map(String::as_str)
}

impl StandIn {
    /// Starts the program of a plan as a mux would: with the environment
    /// of the plan and `handed` on top (token, daemon), in `cwd`.
    pub fn start(plan: &Plan, handed: &[(&str, &str)], cwd: &Path) -> Self {
        let mut env = plan.env.clone();
        for (name, value) in handed {
            env.insert((*name).to_owned(), (*value).to_owned());
        }
        Self::run(&plan.command, env, cwd)
    }

    /// Starts a program from its command line and its whole environment.
    /// It reads the settings file its command line names.
    pub fn run(command: &[String], env: BTreeMap<String, String>, cwd: &Path) -> Self {
        let file = option(command, "--settings").expect("a settings file");
        let text = std::fs::read_to_string(file).expect("the settings file is there");
        let settings = serde_json::from_str(&text).expect("the settings are JSON");
        let session = option(command, "--session-id");
        let session = session.or_else(|| option(command, "--resume"));
        let mode = option(command, "--permission-mode").unwrap_or("default");
        Self {
            settings,
            env,
            cwd: cwd.to_owned(),
            session_id: session.expect("a conversation").to_owned(),
            permission_mode: mode.to_owned(),
            calls: 0,
        }
    }

    /// The fields every hook input has.
    fn input(&self, event: &str) -> Value {
        json!({
            "session_id": self.session_id,
            "transcript_path": format!("/nowhere/projects/-work/{}.jsonl", self.session_id),
            "cwd": self.cwd,
            "permission_mode": self.permission_mode,
            "hook_event_name": event,
        })
    }

    /// Runs every hook of an event, in order.
    fn hooks(&self, event: &str, input: &Value) -> Vec<Ran> {
        let groups = self.settings.pointer(&format!("/hooks/{event}"));
        let groups = groups
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut ran = Vec::new();
        for group in &groups {
            // The plan's hooks have no matcher: they match every tool.
            assert!(
                group.get("matcher").is_none(),
                "the stand-in knows no matcher"
            );
            for hook in group["hooks"].as_array().expect("hooks") {
                ran.push(self.hook(hook, input));
            }
        }
        ran
    }

    fn hook(&self, hook: &Value, input: &Value) -> Ran {
        assert_eq!(hook["type"], "command");
        let args: Vec<&str> = hook["args"]
            .as_array()
            .expect("exec form: the hook has args")
            .iter()
            .map(|arg| arg.as_str().expect("an argument"))
            .collect();
        let timeout = Duration::from_secs(hook["timeout"].as_u64().unwrap_or(600));
        let blocks_on_failure = hook.get("onFailure") == Some(&json!("block"));
        let failed = |stderr: String| Ran {
            code: None,
            stdout: String::new(),
            stderr,
            blocks_on_failure,
        };

        let mut command = Command::new(hook["command"].as_str().expect("a command"));
        command
            .args(args)
            .env_clear()
            .envs(&self.env)
            .current_dir(&self.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => return failed(error.to_string()),
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(input.to_string().as_bytes());
        }
        let started = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if started.elapsed() > timeout => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return failed("timed out".to_owned());
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(5)),
                Err(error) => return failed(error.to_string()),
            }
        }
        let output = child.wait_with_output().expect("the output of the hook");
        Ran {
            code: output.status.code(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            blocks_on_failure,
        }
    }

    fn tool(&mut self, name: &str, tool_input: Value) -> Tool {
        self.calls += 1;
        let mut input = self.input("PreToolUse");
        input["tool_name"] = json!(name);
        input["tool_input"] = tool_input;
        input["tool_use_id"] = json!(format!("toolu_{:024}", self.calls));
        for ran in self.hooks("PreToolUse", &input) {
            match ran.code {
                Some(0) => {
                    let said: Option<Value> = serde_json::from_str(ran.stdout.trim()).ok();
                    let decision = said
                        .as_ref()
                        .and_then(|said| said.get("hookSpecificOutput"));
                    if let Some(decision) = decision
                        && decision["permissionDecision"] == "deny"
                    {
                        let why = decision["permissionDecisionReason"].as_str();
                        return Tool::Blocked(why.unwrap_or_default().to_owned());
                    }
                }
                Some(2) => return Tool::Blocked(ran.stderr),
                _ if ran.blocks_on_failure => {
                    let told = format!(
                        "PreToolUse:{name} hook error: failed; blocking because onFailure is \
                         \"block\": {}",
                        ran.stderr
                    );
                    return Tool::Blocked(told);
                }
                // A non-blocking error: the call goes on.
                _ => {}
            }
        }
        Tool::Runs
    }

    /// The agent calls the shell tool.
    pub fn shell(&mut self, command: &str) -> Tool {
        let tool_input = json!({ "command": command, "description": "A command." });
        self.tool("Bash", tool_input)
    }

    /// The agent calls the tool that reads a file.
    pub fn read(&mut self, path: &Path) -> Tool {
        self.tool("Read", json!({ "file_path": path }))
    }

    /// The model has answered and would stop. `continued`: it is going on
    /// because a hook of this event kept it going already.
    pub fn turn_ends(&mut self, continued: bool) -> Turn {
        let mut input = self.input("Stop");
        input["stop_hook_active"] = json!(continued);
        input["last_assistant_message"] = json!("That is all.");
        for ran in self.hooks("Stop", &input) {
            match ran.code {
                Some(0) => {
                    let said: Option<Value> = serde_json::from_str(ran.stdout.trim()).ok();
                    if let Some(said) = said
                        && said["decision"] == "block"
                    {
                        let reason = said["reason"].as_str().unwrap_or_default();
                        return Turn::GoesOn(reason.to_owned());
                    }
                }
                Some(2) => return Turn::GoesOn(ran.stderr),
                _ => {}
            }
        }
        Turn::Stops
    }

    /// The program ends.
    pub fn ends(&mut self, reason: &str) {
        let mut input = self.input("SessionEnd");
        input["reason"] = json!(reason);
        let _ = self.hooks("SessionEnd", &input);
    }
}
