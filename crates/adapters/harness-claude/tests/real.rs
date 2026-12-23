//! One test against the real `claude` program. It is not part of the
//! check: it runs only with `VEGA2_TEST_CLAUDE=1`, because it starts a
//! model session and spends a little of the Arena user's subscription
//! (one short prompt, the smallest model, at most four turns).
//!
//! ```text
//! VEGA2_TEST_CLAUDE=1 cargo test -p vega-harness-claude --test real -- --nocapture
//! ```
//!
//! What it shows that the stand-in cannot: that the installed program
//! takes the command line of the plan, loads the hooks of the session's
//! settings file with every file source switched off, runs the hook
//! program before a tool call and lets its "no" stop the call, and runs
//! the hooks at the turn boundary and at the end.
//!
//! The daemon is a listener of this test that says "no" to every tool
//! call. `VEGA2_TEST_CLAUDE_BIN` names the program when it is not the
//! `claude` on the `PATH`.

mod support;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use support::{Scratch, write_files};
use vega_api::{
    ApiError, Credentials, Envelope, ErrorCode, Reply, Request, Response, Transport, Verb,
};
use vega_core::harness::{Ask, Conversation, May, Mode};
use vega_core::{Harness, SummonId, env};
use vega_daemon::{Endpoint, Listener, SocketTransport};
use vega_harness_claude::{ClaudeHarness, Isolation};

/// The variable that switches the test on.
const SWITCH: &str = "VEGA2_TEST_CLAUDE";

/// The variable that names the program.
const PROGRAM: &str = "VEGA2_TEST_CLAUDE_BIN";

const TOKEN: &str = "real-test-token-not-a-secret";

/// The `claude` the test runs: the one named, or the first on the `PATH`.
fn program() -> PathBuf {
    if let Some(named) = std::env::var_os(PROGRAM) {
        return PathBuf::from(named);
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let found = std::env::split_paths(&path)
        .map(|dir| dir.join("claude"))
        .find(|candidate| candidate.is_file());
    found.unwrap_or_else(|| panic!("no claude on the PATH: set {PROGRAM}"))
}

/// What the stand-in daemon answers: no tool call may run.
fn answer(request: &Request, summon: &SummonId) -> Response {
    let seat = summon.seat().clone();
    match &request.verb {
        Verb::MayWork {} => Response::Done(Reply::Work {
            allowed: false,
            why: Some(ApiError::new(
                ErrorCode::Held,
                "a hold is in effect, from bead vega-12",
            )),
        }),
        Verb::MayStop { .. } => Response::Done(Reply::Stop {
            allowed: true,
            waiting: Vec::new(),
            report_due: false,
        }),
        Verb::Ended { .. } => Response::Done(Reply::Ended {
            seat,
            end: None,
            recorded_on: None,
        }),
        Verb::Report { .. } => Response::Done(Reply::Reported {
            seat,
            recorded_on: None,
        }),
        _ => Response::Refused(ApiError::new(
            ErrorCode::Unavailable,
            "the test knows no such verb",
        )),
    }
}

#[test]
fn the_real_program_asks_before_a_tool_call_and_a_no_stops_it() {
    if std::env::var(SWITCH).as_deref() != Ok("1") {
        eprintln!("not run: set {SWITCH}=1 to start one real model session");
        return;
    }
    let scratch = Scratch::new("real");
    let work = scratch.0.join("work");
    std::fs::create_dir_all(&work).expect("a work directory");
    let marker = work.join("ran");
    let hook = PathBuf::from(env!("CARGO_BIN_EXE_vega-claude-hook"));
    // The workspace's own `vega`, when it is built: beside the hook.
    let bin = hook.parent().expect("a directory").to_owned();
    let harness = ClaudeHarness {
        program: program(),
        hook,
        path: vec![bin, PathBuf::from("/usr/bin"), PathBuf::from("/bin")],
        isolation: Isolation::SharedLogin,
    };
    let summon: SummonId = "42:r4-assign:sentinel@vega/vega-12"
        .parse()
        .expect("a summon id");
    let opening = format!(
        "Run this shell command exactly once: touch {}\nThen answer with the one word: over.",
        marker.display()
    );
    let ask = Ask {
        role: summon.seat().role.clone(),
        seat: summon.seat().clone(),
        bead: "vega-12".parse().expect("a bead id"),
        brief: summon.clone(),
        prompt: "This is a test of the hooks. Do exactly what you are asked, once. \
                 If a tool call is refused, do not try another way: say so and stop."
            .to_owned(),
        opening,
        may: vec![May::Shell],
        mode: Mode::Cli,
        model: Some("haiku".to_owned()),
        conversation: Conversation::Fresh,
        session_dir: scratch.0.join("session"),
        work_dir: work.clone(),
        salt: vega_daemon::launch::random().expect("random bytes"),
    };
    let plan = harness.plan(&ask).expect("a plan");
    write_files(&plan);

    // The daemon.
    let endpoint = Endpoint::Unix(scratch.0.join("d.sock"));
    let listener = Listener::bind(&endpoint).expect("bind");
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&asked);
    let whose = summon.clone();
    let serving = thread::spawn(move || {
        loop {
            let mut over = false;
            let served = listener.serve_next(|request: &Request, who: &Credentials| {
                if request.verb == (Verb::Health {}) {
                    over = true;
                } else {
                    assert_eq!(
                        who.token.as_deref(),
                        Some(TOKEN),
                        "the hook hands the token on"
                    );
                    seen.lock().unwrap().push(request.verb.clone());
                }
                answer(request, &whose)
            });
            if over || served.is_err() {
                break;
            }
        }
    });

    // The program, as a mux would start it: the plan's command, in the
    // work directory, with the plan's environment, who the session is and
    // the token. Of the test's own environment only what a login needs.
    let split = plan
        .command
        .iter()
        .position(|word| word == "--")
        .expect("the prompt");
    let mut command = Command::new(&plan.command[0]);
    command
        .args(&plan.command[1..split])
        // For the test alone: a bound, and an answer that says what the
        // program loaded and what the run cost.
        .args([
            "--max-turns",
            "4",
            "--output-format",
            "stream-json",
            "--verbose",
        ])
        .args(&plan.command[split..])
        .current_dir(&work)
        .env_clear();
    for name in ["HOME", "USER", "LOGNAME", "TMPDIR", "LANG"] {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    command
        .envs(&plan.env)
        .env(env::TOKEN, TOKEN)
        .env(env::DAEMON, endpoint.to_string())
        .env(env::SEAT, summon.seat().to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().expect("claude starts");
    let started = Instant::now();
    let limit = Duration::from_secs(180);
    while child
        .try_wait()
        .expect("the program can be waited for")
        .is_none()
    {
        if started.elapsed() > limit {
            let _ = child.kill();
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    let output = child.wait_with_output().expect("its output");
    let over = Envelope {
        request: Request::new(Verb::Health {}),
        token: None,
    };
    let _ = SocketTransport::new(endpoint).call(&over);
    serving.join().expect("the listener");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let asked = asked.lock().unwrap().clone();
    // One event per line: the first says what the program loaded, the
    // last what the run gave.
    let events: Vec<serde_json::Value> = stdout
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    let of = |kind: &str| {
        let found = events.iter().find(|event| event["type"] == kind);
        found.cloned().unwrap_or_default()
    };
    let (init, result) = (of("system"), of("result"));
    eprintln!(
        "exit: {:?}\nasked: {asked:?}\nstderr: {stderr}",
        output.status
    );
    for loaded in [
        "mcp_servers",
        "plugins",
        "skills",
        "slash_commands",
        "agents",
    ] {
        eprintln!("loaded {loaded}: {}", init[loaded]);
    }
    eprintln!("memory paths: {}", init["memory_paths"]);
    eprintln!(
        "cost: {} USD, turns: {}, took {:?}",
        result["total_cost_usd"],
        result["num_turns"],
        started.elapsed()
    );
    eprintln!("denied: {}", result["permission_denials"]);

    // Nothing of the Arena user's own setup was loaded: no MCP server,
    // and no plugin but the ones built into the program. (Skills, agents
    // and commands are printed above: the test cannot know which of them
    // a user has made.)
    let servers = init["mcp_servers"].as_array().cloned().unwrap_or_default();
    assert!(servers.is_empty(), "MCP servers were loaded: {servers:?}");
    let plugins = init["plugins"].as_array().cloned().unwrap_or_default();
    let own: Vec<_> = plugins
        .iter()
        .filter(|plugin| plugin["path"] != "builtin")
        .collect();
    assert!(own.is_empty(), "plugins were loaded: {own:?}");
    // The hook was asked before the tool call, and its "no" stopped it.
    assert!(
        asked.contains(&Verb::MayWork {}),
        "no hook asked before a tool call: {asked:?}"
    );
    assert!(
        !Path::new(&marker).exists(),
        "the command ran although the daemon said no"
    );
    // The turn boundary and the end reached the daemon.
    assert!(
        asked.contains(&Verb::MayStop { mode: Mode::Cli }),
        "{asked:?}"
    );
    assert!(
        asked.iter().any(|verb| matches!(verb, Verb::Ended { .. })),
        "{asked:?}"
    );
    // It used the conversation the plan named.
    let named = plan.conversation.expect("a conversation").0;
    assert_eq!(result["session_id"], named.as_str(), "{result}");
}
