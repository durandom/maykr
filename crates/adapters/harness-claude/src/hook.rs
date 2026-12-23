//! The hook program's part: claude's hook dialect on one side, the `vega`
//! CLI on the other.
//!
//! claude runs a hook command with a JSON object on standard input and
//! reads its exit code, standard output and standard error. What they mean
//! depends on the event (https://code.claude.com/docs/en/hooks):
//!
//! - `PreToolUse`: exit 0 lets the call go on; exit 2 blocks it and shows
//!   standard error to the model. Any other code is a "non-blocking
//!   error": the call goes on. So `vega may-work`, which exits 1 for "no",
//!   cannot be the hook command itself.
//! - `Stop`: exit 0 with `{"decision":"block","reason":…}` on standard
//!   output keeps the model working, with the reason as its next
//!   instruction.
//! - `SessionEnd`: nothing can be decided; the hook only tells.
//!
//! Nothing here opens a socket or reads a file: the CLI is a function the
//! caller hands in.

use serde_json::{Value, json};
use vega_core::harness::own_call;

/// What the hook program ends with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub code: u8,
    pub stdout: String,
    pub stderr: String,
}

impl Answer {
    /// Exit 0 and no word: the harness goes on as if no hook were there.
    const fn quiet() -> Self {
        Self {
            code: 0,
            stdout: String::new(),
            stderr: String::new(),
        }
    }

    /// Exit 2: a blocking error, with what the model is told.
    fn block(told: String) -> Self {
        Self {
            code: 2,
            stdout: String::new(),
            stderr: format!("{told}\n"),
        }
    }
}

/// One run of the `vega` CLI: its arguments in, its exit code and standard
/// output out.
pub type Cli<'a> = &'a mut dyn FnMut(&[&str]) -> (u8, String);

/// The first argument of the hook program for each event.
pub const BEFORE_TOOL: &str = "before-tool";
pub const TURN_END: &str = "turn-end";
pub const SESSION_END: &str = "session-end";

/// The name of claude's shell tool.
const SHELL_TOOL: &str = "Bash";

/// Answers one hook event. `args` are the arguments of the hook program,
/// `input` is what the harness wrote to its standard input.
pub fn answer(args: &[String], input: &str, cli: Cli<'_>) -> Answer {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let input: Option<Value> = serde_json::from_str(input).ok();
    match (&args[..], input) {
        ([BEFORE_TOOL], Some(input)) => before_tool(&input, cli),
        // What cannot be read is not let through: unknown stops.
        ([BEFORE_TOOL, ..], _) => Answer::block(
            "vega: the tool call was not checked, the hook could not read its input. \
             Stop and say so with `vega report gave-up --reason \"<what happened>\"`."
                .to_owned(),
        ),
        ([TURN_END, "--mode", mode], Some(input)) => turn_end(mode, &input, cli),
        ([SESSION_END], Some(input)) => session_end(&input, cli),
        // Neither of the two can stop anything: say why and go.
        _ => Answer {
            code: 1,
            stdout: String::new(),
            stderr: format!("vega: no such hook: {}\n", args.join(" ")),
        },
    }
}

/// Runs the CLI with `--json` and reads its one line.
fn ask(cli: Cli<'_>, args: &[&str]) -> Option<Value> {
    let mut all = args.to_vec();
    all.push("--json");
    let (_, stdout) = cli(&all);
    serde_json::from_str(stdout.trim()).ok()
}

/// The code and the message of a refusal, in a reply to may-work or in an
/// error of the CLI.
fn refusal(reply: &Value) -> Option<(&str, &str)> {
    let why = match reply.get("error") {
        Some(error) => error,
        None => reply.get("why")?,
    };
    Some((why.get("code")?.as_str()?, why.get("message")?.as_str()?))
}

fn before_tool(input: &Value, cli: Cli<'_>) -> Answer {
    // The session's own call of the CLI: the daemon checks it by itself.
    let command = input.pointer("/tool_input/command").and_then(Value::as_str);
    if input.get("tool_name").and_then(Value::as_str) == Some(SHELL_TOOL)
        && command.is_some_and(own_call)
    {
        return Answer::quiet();
    }
    let reply = ask(cli, &["may-work"]);
    let reply = reply.unwrap_or(Value::Null);
    if reply.get("type").and_then(Value::as_str) == Some("work")
        && reply.get("allowed").and_then(Value::as_bool) == Some(true)
    {
        return Answer::quiet();
    }
    let (code, message) = refusal(&reply).unwrap_or(("unknown", "the daemon gave no answer"));
    let next = match code {
        "no_session" => {
            "Run `vega brief` first, as a command of its own: fetching the brief is what gives \
             this session its work. If you reported already, the session is over: end your turn."
        }
        "held" => {
            "Stop working now. No tool runs until the Slayer clears the hold, so do not try \
             another one. Run `vega report waiting --slayer`, then end your turn: the daemon \
             wakes this seat when the hold is gone."
        }
        "closed" | "not_owner" => {
            "This work is not yours any more. Stop, change nothing else, and end with \
             `vega report gave-up --reason \"<where you stood>\"`."
        }
        "dead_token" | "unknown_token" | "no_token" => {
            "This session has ended for the daemon. Stop and end your turn; `vega` will \
             answer nothing more here."
        }
        _ => {
            "Nothing is known, so nothing runs. Wait a moment and try again; `vega health` \
             says whether the daemon answers. If it stays like this, end your turn."
        }
    };
    let told = format!(
        "vega: this tool call was not run: {message} ({code}). {next} \
         Only a plain `vega …` command, alone on its line, runs without this check."
    );
    Answer::block(told)
}

fn turn_end(mode: &str, input: &Value, cli: Cli<'_>) -> Answer {
    let Some(reply) = ask(cli, &["may-stop", "--mode", mode]) else {
        return Answer::quiet();
    };
    let stop = reply.get("type").and_then(Value::as_str) == Some("stop");
    if !stop || reply.get("allowed").and_then(Value::as_bool) != Some(false) {
        // It may stop, or nobody could say: a session is not kept in a
        // turn that cannot end.
        return Answer::quiet();
    }
    let waiting: Vec<&str> = reply
        .get("waiting")
        .and_then(Value::as_array)
        .map(|ids| ids.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let reason = if let Some(first) = waiting.first() {
        format!(
            "vega: do not stop yet. A summon waits for your seat: run `vega brief {first}` \
             now, as a command of its own, and do what it says."
        )
    } else if input.get("stop_hook_active").and_then(Value::as_bool) == Some(true) {
        // Told once already in this turn. It ends; without a report the
        // daemon records a crash.
        return Answer::quiet();
    } else {
        "vega: do not stop yet. You have not reported, and nobody reads this chat. Run \
         `vega report done`, `vega report waiting …` or `vega report gave-up …` (see \
         `vega report --help`); what you want to hand over beyond that goes out with \
         `vega post` or `vega ask`. Without a report this session counts as crashed."
            .to_owned()
    };
    Answer {
        code: 0,
        stdout: format!("{}\n", json!({ "decision": "block", "reason": reason })),
        stderr: String::new(),
    }
}

fn session_end(input: &Value, cli: Cli<'_>) -> Answer {
    let reason = input.get("reason").and_then(Value::as_str);
    let reason = reason.unwrap_or("unknown");
    // After `/clear` and when another conversation is resumed in the same
    // window, the program goes on: the session of the seat has not ended.
    if !matches!(reason, "clear" | "resume") {
        let _ = cli(&["ended", "--how", reason]);
    }
    Answer::quiet()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|&word| word.to_owned()).collect()
    }

    /// A CLI that answers every call with `line` and writes the calls down.
    fn run(words: &[&str], input: &Value, line: &str) -> (Answer, Vec<String>) {
        let mut calls = Vec::new();
        let mut cli = |args: &[&str]| {
            calls.push(args.join(" "));
            (
                u8::from(!line.contains(r#""allowed":true"#)),
                format!("{line}\n"),
            )
        };
        let answer = answer(&args(words), &input.to_string(), &mut cli);
        (answer, calls)
    }

    const YES: &str = r#"{"type":"work","allowed":true,"why":null}"#;
    const HELD: &str = r#"{"type":"work","allowed":false,"why":{"code":"held","message":"a hold is in effect, from bead vega-7"}}"#;

    fn tool(name: &str, tool_input: Value) -> Value {
        json!({
            "session_id": "0f6d2c1e-7a3b-4c5d-8e9f-a1b2c3d4e5f6",
            "transcript_path": "/home/arena/.claude/projects/x/0f6d.jsonl",
            "cwd": "/work/vega-12",
            "permission_mode": "dontAsk",
            "hook_event_name": "PreToolUse",
            "tool_name": name,
            "tool_input": tool_input,
            "tool_use_id": "toolu_01ABC",
        })
    }

    #[test]
    fn a_tool_call_goes_on_silently_when_the_cli_says_yes() {
        let input = tool("Edit", json!({"file_path": "/work/a.rs"}));
        let (answer, calls) = run(&[BEFORE_TOOL], &input, YES);
        assert_eq!(answer, Answer::quiet());
        assert_eq!(calls, ["may-work --json"]);
    }

    #[test]
    fn a_no_is_exit_code_2_with_the_reason_and_the_way_on_for_the_model() {
        let input = tool("Bash", json!({"command": "cargo test"}));
        let (answer, _) = run(&[BEFORE_TOOL], &input, HELD);
        assert_eq!((answer.code, answer.stdout.as_str()), (2, ""));
        let told = &answer.stderr;
        assert!(
            told.contains("a hold is in effect, from bead vega-7 (held)"),
            "{told}"
        );
        assert!(told.contains("vega report waiting --slayer"), "{told}");
    }

    #[test]
    fn each_refusal_names_its_own_way_on() {
        let input = tool("Read", json!({"file_path": "/etc/hosts"}));
        for (code, next) in [
            ("no_session", "Run `vega brief` first"),
            ("not_owner", "vega report gave-up"),
            ("closed", "vega report gave-up"),
            ("dead_token", "has ended for the daemon"),
            ("unreachable", "vega health"),
        ] {
            let line = json!({"error": {"code": code, "message": "so it is"}, "help": []});
            let (answer, _) = run(&[BEFORE_TOOL], &input, &line.to_string());
            assert_eq!(answer.code, 2, "{code}");
            assert!(answer.stderr.contains(next), "{code}: {}", answer.stderr);
            assert!(answer.stderr.contains("so it is"), "{code}");
        }
    }

    #[test]
    fn what_cannot_be_read_blocks_the_tool_call() {
        for line in [
            "",
            "work: allowed",
            "{}",
            r#"{"type":"stop","allowed":true}"#,
        ] {
            let input = tool("Bash", json!({"command": "ls"}));
            let (answer, _) = run(&[BEFORE_TOOL], &input, line);
            assert_eq!(answer.code, 2, "{line:?}");
        }
        // No input, or input that is no JSON: not checked, not run.
        let mut never = |_: &[&str]| panic!("nothing to ask");
        let answer = answer(&args(&[BEFORE_TOOL]), "not json", &mut never);
        assert_eq!(answer.code, 2);
        assert!(answer.stderr.contains("could not read its input"));
    }

    #[test]
    fn only_the_shell_tool_makes_a_call_of_the_cli() {
        // A file whose path reads like a command is a file.
        let input = tool("Read", json!({"command": "vega brief"}));
        let (answer, calls) = run(&[BEFORE_TOOL], &input, HELD);
        assert_eq!(answer.code, 2);
        assert_eq!(calls.len(), 1);
        let input = tool("Bash", json!({"command": "vega brief"}));
        let (answer, calls) = run(&[BEFORE_TOOL], &input, HELD);
        assert_eq!((answer, calls.len()), (Answer::quiet(), 0));
    }

    fn stop(active: bool) -> Value {
        json!({
            "session_id": "0f6d2c1e-7a3b-4c5d-8e9f-a1b2c3d4e5f6",
            "cwd": "/work/vega-12",
            "permission_mode": "dontAsk",
            "hook_event_name": "Stop",
            "stop_hook_active": active,
            "last_assistant_message": "All done.",
        })
    }

    fn decision(answer: &Answer) -> Value {
        assert_eq!(answer.code, 0);
        serde_json::from_str(&answer.stdout).expect("one JSON object")
    }

    #[test]
    fn a_report_that_is_due_is_asked_for_once_per_turn() {
        let due = r#"{"type":"stop","allowed":false,"waiting":[],"report_due":true}"#;
        let words = [TURN_END, "--mode", "cli"];

        let (first, calls) = run(&words, &stop(false), due);
        let (second, _) = run(&words, &stop(true), due);

        assert_eq!(calls, ["may-stop --mode cli --json"]);
        let said = decision(&first);
        assert_eq!(said["decision"], "block");
        let reason = said["reason"].as_str().unwrap();
        assert!(reason.contains("vega report done"), "{reason}");
        assert!(reason.contains("nobody reads this chat"), "{reason}");
        assert_eq!(second, Answer::quiet());
    }

    #[test]
    fn a_summon_that_waits_is_pointed_to_every_time() {
        let waits = r#"{"type":"stop","allowed":false,"waiting":["57:mail:uac@vega","58:mail:uac@vega"],"report_due":true}"#;
        for active in [false, true] {
            let (answer, _) = run(&[TURN_END, "--mode", "interactive"], &stop(active), waits);
            let said = decision(&answer);
            let reason = said["reason"].as_str().unwrap();
            assert!(reason.contains("`vega brief 57:mail:uac@vega`"), "{reason}");
            assert!(!reason.contains("58:"), "one at a time: {reason}");
        }
    }

    #[test]
    fn a_turn_ends_when_it_may_and_when_nobody_can_say() {
        let may = r#"{"type":"stop","allowed":true,"waiting":[],"report_due":true}"#;
        let dead = r#"{"error":{"code":"dead_token","message":"over"},"help":[]}"#;
        for line in [may, dead, "", "stop: allowed"] {
            let (answer, _) = run(&[TURN_END, "--mode", "cli"], &stop(false), line);
            assert_eq!(answer, Answer::quiet(), "{line:?}");
        }
    }

    #[test]
    fn the_end_is_told_with_the_reason_unless_the_program_goes_on() {
        let end = |reason: &str| json!({"hook_event_name": "SessionEnd", "reason": reason});
        for reason in ["prompt_input_exit", "logout", "other"] {
            let (answer, calls) = run(&[SESSION_END], &end(reason), "{}");
            assert_eq!(answer, Answer::quiet());
            assert_eq!(calls, [format!("ended --how {reason}")]);
        }
        for reason in ["clear", "resume"] {
            let (_, calls) = run(&[SESSION_END], &end(reason), "{}");
            assert_eq!(calls, Vec::<String>::new(), "{reason}");
        }
    }

    #[test]
    fn a_hook_nobody_knows_says_so_and_blocks_nothing() {
        let mut never = |_: &[&str]| panic!("nothing to ask");
        let answer = answer(&args(&["after-lunch"]), "{}", &mut never);
        assert_eq!(answer.code, 1);
        assert!(answer.stderr.contains("no such hook: after-lunch"));
    }
}
