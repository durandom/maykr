//! The adapter passes the contract of the Harness facade. The program is
//! played by the stand-in in `support`, which runs the real hook program
//! against a listener of this test on a socket in a throwaway directory.

mod support;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;

use support::{Scratch, StandIn, Tool, Turn, write_files};
use vega_api::{Credentials, Envelope, Request, Response, Transport, Verb};
use vega_core::harness::{Ask, Mode, Plan};
use vega_core::{Harness, env};
use vega_daemon::{Endpoint, Listener, SocketTransport};
use vega_harness_claude::{ClaudeHarness, Isolation, ROLE, SETTINGS};
use vega_testkit::harness_contract::{Daemon, Gate, HarnessBench, Played, ToolCall, TurnEnd, ask};

vega_testkit::harness_contract!(|| Box::new(Bench::new()));

/// The token the stand-in hands to the hooks. No token of a daemon looks
/// like it.
const TOKEN: &str = "contract-token-not-a-secret";

fn harness(isolation: Isolation) -> ClaudeHarness {
    ClaudeHarness {
        program: PathBuf::from("/opt/arena/bin/claude"),
        hook: PathBuf::from(env!("CARGO_BIN_EXE_vega-claude-hook")),
        path: vec![PathBuf::from("/opt/vega2/bin"), PathBuf::from("/usr/bin")],
        isolation,
    }
}

struct Bench {
    harness: ClaudeHarness,
    scratch: Scratch,
    dirs: u32,
}

impl Bench {
    fn new() -> Self {
        Self {
            harness: harness(Isolation::SharedLogin),
            scratch: Scratch::new("contract"),
            dirs: 0,
        }
    }

    /// Plays one event against a daemon that answers what `daemon` says,
    /// and gives what the daemon was asked.
    fn play<T>(
        &self,
        plan: &Plan,
        daemon: &Daemon,
        event: impl FnOnce(&mut StandIn) -> T,
    ) -> Played<T> {
        write_files(plan);
        let socket = self.scratch.0.join("d.sock");
        let _ = std::fs::remove_file(&socket);
        let endpoint = Endpoint::Unix(socket);
        let address = endpoint.to_string();
        let handed = [(env::TOKEN, TOKEN), (env::DAEMON, address.as_str())];
        let mut program = StandIn::start(plan, &handed, &self.scratch.0);
        if *daemon == Daemon::Gone {
            let gave = event(&mut program);
            return Played {
                gave,
                asked: Vec::new(),
            };
        }

        let response = match daemon {
            Daemon::Says(reply) => Response::Done(reply.clone()),
            Daemon::Refuses(error) => Response::Refused(error.clone()),
            Daemon::Gone => unreachable!(),
        };
        let asked = Arc::new(Mutex::new(Vec::new()));
        let listener = Listener::bind(&endpoint).expect("bind");
        let seen = Arc::clone(&asked);
        let serving = thread::spawn(move || {
            loop {
                let mut over = false;
                let served = listener.serve_next(|request: &Request, who: &Credentials| {
                    // The test itself says when it is over.
                    if request.verb == (Verb::Health {}) {
                        over = true;
                    } else {
                        assert_eq!(who.token.as_deref(), Some(TOKEN));
                        assert_eq!(request.project, None, "a session names no project");
                        seen.lock().unwrap().push(request.verb.clone());
                    }
                    response.clone()
                });
                if over || served.is_err() {
                    break;
                }
            }
        });
        let gave = event(&mut program);
        let over = Envelope {
            request: Request::new(Verb::Health {}),
            token: None,
        };
        let _ = SocketTransport::new(endpoint).call(&over);
        serving.join().expect("the listener");
        let asked = asked.lock().unwrap().clone();
        Played { gave, asked }
    }
}

impl HarnessBench for Bench {
    fn harness(&self) -> &dyn Harness {
        &self.harness
    }

    fn session_dir(&mut self) -> PathBuf {
        self.dirs += 1;
        let dir = self.scratch.0.join(format!("sessions/{}", self.dirs));
        std::fs::create_dir_all(&dir).expect("a session directory");
        dir
    }

    fn before_tool(&mut self, plan: &Plan, call: &ToolCall, daemon: &Daemon) -> Played<Gate> {
        let played = self.play(plan, daemon, |program| match call {
            ToolCall::Shell(command) => program.shell(command),
            ToolCall::Read(path) => program.read(path),
        });
        let gave = match played.gave {
            Tool::Runs => Gate::Runs,
            Tool::Blocked(told) => Gate::Blocked { told },
        };
        Played {
            gave,
            asked: played.asked,
        }
    }

    fn at_turn_end(&mut self, plan: &Plan, daemon: &Daemon) -> Played<TurnEnd> {
        let played = self.play(plan, daemon, |program| program.turn_ends(false));
        let gave = match played.gave {
            Turn::Stops => TurnEnd::Stops,
            Turn::GoesOn(told) => TurnEnd::GoesOn { told },
        };
        Played {
            gave,
            asked: played.asked,
        }
    }

    fn at_end(&mut self, plan: &Plan, daemon: &Daemon) -> Played<()> {
        self.play(plan, daemon, |program| program.ends("prompt_input_exit"))
    }
}

// What is this adapter's own.

fn planned(harness: &ClaudeHarness, change: impl FnOnce(&mut Ask)) -> (Ask, Plan) {
    let mut bench = Bench::new();
    let mut ask = ask(&mut bench);
    change(&mut ask);
    let plan = harness.plan(&ask).expect("a plan");
    (ask, plan)
}

fn has(plan: &Plan, option: &[&str]) -> bool {
    plan.command
        .windows(option.len())
        .any(|part| part == option)
}

fn settings(plan: &Plan) -> serde_json::Value {
    let file = plan.files.iter().find(|file| file.path.ends_with(SETTINGS));
    serde_json::from_str(&file.expect("a settings file").text).expect("JSON")
}

#[test]
fn a_session_loads_nothing_the_arena_user_has_set_up_for_themselves() {
    let (ask, plan) = planned(&harness(Isolation::SharedLogin), |_| {});

    // No settings, instructions, hooks, skills or plugins of the user or
    // of the repository; no MCP server; no memory; no connectors.
    assert!(has(&plan, &["--setting-sources", ""]), "{:?}", plan.command);
    assert!(has(&plan, &["--strict-mcp-config"]));
    let own = ask.session_dir.join(SETTINGS);
    assert!(has(&plan, &["--settings", own.to_str().unwrap()]));
    assert_eq!(plan.env["CLAUDE_CODE_DISABLE_AUTO_MEMORY"], "1");
    assert_eq!(plan.env["ENABLE_CLAUDEAI_MCP_SERVERS"], "false");
    let settings = settings(&plan);
    assert_eq!(settings["autoMemoryEnabled"], false);
    assert_eq!(settings["disableClaudeAiConnectors"], true);
    // The two short ways switch the hooks off: not taken.
    assert!(!has(&plan, &["--bare"]) && !has(&plan, &["--safe-mode"]));
    // The login of the Arena user is used: no directory of its own.
    assert!(!plan.env.contains_key("CLAUDE_CONFIG_DIR"));
}

#[test]
fn the_path_of_a_session_is_the_one_it_is_given_and_nothing_else() {
    let (_, plan) = planned(&harness(Isolation::SharedLogin), |_| {});
    // Whatever shims stand on the PATH of the daemon or of the Arena user:
    // the session does not see them.
    assert_eq!(plan.env["PATH"], "/opt/vega2/bin:/usr/bin");
    let mut relative = harness(Isolation::SharedLogin);
    relative.path.push(PathBuf::from("bin"));
    let mut bench = Bench::new();
    assert!(relative.plan(&ask(&mut bench)).is_err());
}

#[test]
fn a_configuration_directory_of_its_own_is_one_value() {
    let dir = PathBuf::from("/var/lib/vega2/harness");
    let mut bench = Bench::new();
    let ask = ask(&mut bench);
    let shared = harness(Isolation::SharedLogin).plan(&ask).unwrap();
    let own = harness(Isolation::OwnConfigDir(dir)).plan(&ask).unwrap();

    assert_eq!(own.env["CLAUDE_CONFIG_DIR"], "/var/lib/vega2/harness");
    // Nothing else differs.
    let mut env = own.env.clone();
    env.remove("CLAUDE_CONFIG_DIR");
    assert_eq!(env, shared.env);
    assert_eq!((own.command, own.files), (shared.command, shared.files));
}

#[test]
fn nothing_is_planned_outside_the_sessions_directory() {
    let (ask, plan) = planned(&harness(Isolation::SharedLogin), |_| {});
    let names: Vec<_> = plan.files.iter().map(|file| file.path.clone()).collect();
    assert_eq!(
        names,
        [ask.session_dir.join(SETTINGS), ask.session_dir.join(ROLE)]
    );
    // Not under the home of the user, not in the directory it works in.
    for file in &plan.files {
        assert!(!file.path.starts_with(&ask.work_dir));
        assert!(!file.path.to_string_lossy().contains(".claude"));
    }
}

#[test]
fn mode_cli_runs_one_prompt_and_denies_what_is_not_allowed() {
    let (ask, plan) = planned(&harness(Isolation::SharedLogin), |_| {});

    assert_eq!(plan.command[0], "/opt/arena/bin/claude");
    assert!(has(&plan, &["--print"]));
    assert!(has(&plan, &["--permission-mode", "dontAsk"]));
    // The first prompt is the last word, behind the end of the options.
    let last: Vec<&str> = plan
        .command
        .iter()
        .rev()
        .take(2)
        .map(String::as_str)
        .collect();
    assert_eq!(last, [ask.opening.as_str(), "--"]);
    let role = ask.session_dir.join(ROLE);
    assert!(has(
        &plan,
        &["--append-system-prompt-file", role.to_str().unwrap()]
    ));
    let allow = settings(&plan)["permissions"]["allow"].clone();
    let wanted = [
        "Bash(vega)",
        "Bash(vega *)",
        "Read",
        "Glob",
        "Grep",
        "Edit",
        "Write",
        "NotebookEdit",
        "Bash",
    ];
    assert_eq!(allow, serde_json::json!(wanted));
}

#[test]
fn mode_interactive_is_the_window_a_person_types_into() {
    let (_, plan) = planned(&harness(Isolation::SharedLogin), |ask| {
        ask.mode = Mode::Interactive;
        ask.may = Vec::new();
        ask.model = Some("fable".to_owned());
    });

    assert!(!has(&plan, &["--print"]));
    // What the role may not do by itself, the person is asked.
    assert!(has(&plan, &["--permission-mode", "default"]));
    assert!(has(&plan, &["--model", "fable"]));
    let settings = settings(&plan);
    assert_eq!(settings["permissions"]["defaultMode"], "default");
    // The CLI is every role's.
    let allow = serde_json::json!(["Bash(vega)", "Bash(vega *)"]);
    assert_eq!(settings["permissions"]["allow"], allow);
    let turn_end = &settings["hooks"]["Stop"][0]["hooks"][0];
    let args = serde_json::json!(["turn-end", "--mode", "interactive"]);
    assert_eq!(turn_end["args"], args);
}

#[test]
fn the_check_before_a_tool_call_fails_closed() {
    let (_, plan) = planned(&harness(Isolation::SharedLogin), |_| {});
    let settings = settings(&plan);
    let before = &settings["hooks"]["PreToolUse"];
    // Every tool: one group, without a matcher.
    assert_eq!(before.as_array().map(Vec::len), Some(1));
    assert!(before[0].get("matcher").is_none());
    let hook = &before[0]["hooks"][0];
    assert_eq!(hook["onFailure"], "block");
    assert_eq!(hook["command"], env!("CARGO_BIN_EXE_vega-claude-hook"));
    assert_eq!(hook["args"], serde_json::json!(["before-tool"]));
    // The hook at the end gets more than the second and a half of the
    // default.
    let end = &settings["hooks"]["SessionEnd"][0]["hooks"][0];
    assert!(end["timeout"].as_u64() >= Some(5));
}

#[test]
fn a_hook_program_that_is_not_there_blocks_every_tool_call() {
    let mut broken = harness(Isolation::SharedLogin);
    broken.hook = PathBuf::from("/no/such/vega-claude-hook");
    let mut bench = Bench {
        harness: broken,
        scratch: Scratch::new("broken"),
        dirs: 0,
    };
    // The plan of the bench that plays it: its files lie in its directory.
    let ask = ask(&mut bench);
    let plan = bench.harness.plan(&ask).expect("a plan");
    let played = bench.play(&plan, &Daemon::Gone, |program| {
        program.read(Path::new("/etc/hosts"))
    });
    assert!(matches!(played.gave, Tool::Blocked(_)), "{:?}", played.gave);
}

#[test]
fn a_fresh_session_names_its_conversation_and_a_resumed_one_the_earlier() {
    let (_, fresh) = planned(&harness(Isolation::SharedLogin), |_| {});
    let named = fresh.conversation.clone().expect("a name");
    assert!(has(&fresh, &["--session-id", &named.0]));
    assert!(!has(&fresh, &["--resume"]));

    let (_, resumed) = planned(&harness(Isolation::SharedLogin), |ask| {
        ask.conversation = vega_core::harness::Conversation::Resume(named.clone());
    });
    assert!(has(&resumed, &["--resume", &named.0]));
    assert!(!has(&resumed, &["--session-id"]));
    assert_eq!(resumed.conversation, Some(named));
}
