//! The adapter against small scripts in the place of the tool: everything
//! that can go wrong with a program, and none of it is a go.
//!
//! What the scripts print has the form the tool prints. Whether the tool
//! still prints it is what `real.rs` asks.

mod support;

use std::path::Path;
use std::time::{Duration, Instant};

use maykr_core::Guard;
use maykr_core::guard::{NoAnswer, Question, Verdict};
use maykr_git_lab::Scratch;
use maykr_guard_dcg::DcgGuard;
use serde_json::json;
use support::stand_in;

/// The answer that lets `git status` go.
const GO: &str =
    r#"{"schema_version":1,"dcg_version":"0.18.1","command":"git status","decision":"allow"}"#;

/// One that does not.
const NO: &str = r#"{"schema_version":1,"dcg_version":"0.18.1","command":"git status","decision":"deny","rule_id":"core.x:y","reason":"It is gone."}"#;

fn asked(command: &str, dir: &Path) -> Question {
    Question {
        command: command.to_owned(),
        dir: dir.to_owned(),
    }
}

/// Asks a stand-in with this body whether `git status` may run.
fn judged(body: &str) -> Result<Verdict, NoAnswer> {
    let scratch = Scratch::new("guard-stand-in");
    let tool = stand_in(scratch.path(), body);
    let guard = DcgGuard::new(tool, scratch.path(), Some(scratch.path().to_owned()));
    guard.ask(&asked("git status", scratch.path()))
}

/// A stand-in that prints this text and ends with this code.
fn prints(text: &str, code: i32) -> String {
    format!("cat <<'ANSWER'\n{text}\nANSWER\nexit {code}")
}

fn reason(answer: Result<Verdict, NoAnswer>) -> String {
    match answer {
        Err(NoAnswer { reason }) => reason,
        judged => panic!("this must be no answer: {judged:?}"),
    }
}

#[test]
fn a_go_and_a_no_are_read_as_the_tool_means_them() {
    assert_eq!(judged(&prints(GO, 0)), Ok(Verdict::Go));
    // A rule that only warns, and one the configuration lets go.
    for word in ["warn", "log"] {
        let answer = GO.replace("allow", word);
        assert_eq!(judged(&prints(&answer, 0)), Ok(Verdict::Go), "{word}");
    }
    let no = Verdict::No {
        rule: "core.x:y".to_owned(),
        why: "It is gone".to_owned(),
        instead: Vec::new(),
    };
    // There is nobody a question could be put to.
    for word in ["deny", "ask"] {
        let answer = NO.replace("deny", word);
        assert_eq!(judged(&prints(&answer, 1)), Ok(no.clone()), "{word}");
    }
}

#[test]
fn a_missing_program_is_no_answer() {
    let scratch = Scratch::new("guard-missing");
    let dir = scratch.path();
    std::fs::write(dir.join("text"), "not a program").expect("a file");
    for tool in [dir.join("nothing"), dir.join("text"), dir.to_owned()] {
        let guard = DcgGuard::new(tool, dir, Some(dir.to_owned()));
        let reason = reason(guard.ask(&asked("git status", dir)));
        assert!(reason.contains("cannot be started"), "{reason}");
    }
    // A name would be looked for on a path, and a short path from the
    // directory of the command.
    let tool = stand_in(dir, &prints(GO, 0));
    let short = Path::new(tool.file_name().expect("a name"));
    for (tool, rules) in [(short, dir), (tool.as_path(), Path::new("rules"))] {
        let guard = DcgGuard::new(tool, rules, Some(dir.to_owned()));
        reason(guard.ask(&asked("git status", dir)));
    }
}

#[test]
fn a_tool_that_hangs_and_is_ended_is_no_answer() {
    let scratch = Scratch::new("guard-hangs");
    let dir = scratch.path();
    // It has said a go, and it is not done.
    let tool = stand_in(dir, &format!("echo '{GO}'\nsleep 600"));
    let guard = DcgGuard::new(tool, dir, Some(dir.to_owned())).within(Duration::from_millis(400));
    let begun = Instant::now();
    let reason = reason(guard.ask(&asked("git status", dir)));
    assert!(reason.contains("within 400.0ms"), "{reason}");
    assert!(
        begun.elapsed() < Duration::from_secs(60),
        "{:?}",
        begun.elapsed()
    );
}

#[test]
fn an_exit_code_nobody_knows_is_no_answer() {
    for code in [2, 101, 126, 127] {
        for answer in [GO, NO] {
            let reason = reason(judged(&prints(answer, code)));
            assert!(reason.ends_with(&format!("exit code {code}")), "{reason}");
        }
    }
    // Nor is one that goes with another answer.
    for (answer, code) in [(GO, 1), (GO, 3), (NO, 0), (NO, 3)] {
        reason(judged(&prints(answer, code)));
    }
}

#[test]
fn a_tool_killed_by_a_signal_is_no_answer() {
    let reason = reason(judged(&format!("echo '{GO}'\nkill -KILL $$")));
    assert!(reason.contains("signal"), "{reason}");
}

#[test]
fn a_go_without_readable_words_is_no_answer() {
    for said in [
        "",
        "ok",
        "{}",
        "[]",
        "null",
        r#"{"schema_version":1,"dcg_version":"0.18.1","command":"git status"}"#,
        r#"{"schema_version":1,"dcg_version":"0.18.1","decision":"allow"}"#,
        r#"{"dcg_version":"0.18.1","command":"git status","decision":"allow"}"#,
        // Another form of answer, and a decision of a later version.
        r#"{"schema_version":2,"dcg_version":"0.18.1","command":"git status","decision":"allow"}"#,
        r#"{"schema_version":1,"dcg_version":"0.18.1","command":"git status","decision":"allowed"}"#,
        // About another command, or about a part of this one.
        r#"{"schema_version":1,"dcg_version":"0.18.1","command":"git statu","decision":"allow"}"#,
        r#"{"schema_version":1,"dcg_version":"0.18.1","command":"git status\n","decision":"allow"}"#,
        // Two answers, and half of one.
        &format!("{GO}\n{GO}"),
        &GO[..GO.len() - 1],
        // A list somebody made by hand let it go. maykr writes none.
        r#"{"schema_version":1,"dcg_version":"0.18.1","command":"git status","decision":"allow","allowlist":{"layer":"user"}}"#,
    ] {
        reason(judged(&prints(said, 0)));
    }
    // Nor is a no without a rule or a reason, or about another command.
    for said in [
        r#"{"schema_version":1,"dcg_version":"0.18.1","command":"git status","decision":"deny","reason":"It is gone."}"#,
        r#"{"schema_version":1,"dcg_version":"0.18.1","command":"git status","decision":"deny","rule_id":"core.x:y"}"#,
        &NO.replace("git status", "rm x"),
    ] {
        reason(judged(&prints(said, 1)));
    }
}

#[test]
fn an_answer_of_another_version_is_none() {
    // What another one lets go, nobody has looked at.
    for (answer, code) in [(GO, 0), (NO, 1)] {
        for version in ["0.18.0", "0.18.10", "0.19.0", "0.18.1-rc.1", ""] {
            let answer = answer.replace("0.18.1", version);
            let reason = reason(judged(&prints(&answer, code)));
            assert_eq!(reason, "its program is not of version 0.18.1", "{version}");
        }
        let without = answer.replace(r#""dcg_version":"0.18.1","#, "");
        reason(judged(&prints(&without, code)));
    }
}

#[test]
fn a_tool_that_gave_up_by_itself_is_no_answer() {
    let said = r#"{"schema_version":1,"dcg_version":"0.18.1","command":"git status","decision":"indeterminate","reason":"The analysis did not complete."}"#;
    let reason = reason(judged(&prints(said, 1)));
    assert_eq!(reason, "it could not judge this command");
}

#[test]
fn a_broken_rules_file_is_no_answer() {
    let scratch = Scratch::new("guard-rules");
    let dir = scratch.path();
    // It says "deny", and it judged nothing.
    let rules = dir.join("rules.toml");
    let message = format!(
        "configuration error in '{}': at line 1: unclosed table, expected `]`. Repair it and run 'dcg doctor'.",
        rules.display()
    );
    let said = format!(
        r#"{{"schema_version":1,"dcg_version":"0.18.1","decision":"deny","error":{{"kind":"configuration_error","message":"{message}"}},"reason":"{message}"}}"#
    );
    let tool = stand_in(dir, &prints(&said, 3));
    let guard = DcgGuard::new(tool, dir, Some(dir.to_owned()));
    // What is wrong is said, and neither where the file lies nor what the
    // tool would have an agent do.
    assert_eq!(
        reason(guard.ask(&asked("git status", dir))),
        "its rules cannot be read: at line 1: unclosed table, expected `]`"
    );
}

#[test]
fn a_long_command_and_its_echo_are_read_whole() {
    // It gives back what it read, whole, without the line end that closes
    // the question.
    let echo = r#"printf '{"schema_version":1,"dcg_version":"0.18.1","decision":"allow","command":"'
tr -d '\n'
printf '"}'"#;
    let scratch = Scratch::new("guard-long");
    let dir = scratch.path();
    let tool = stand_in(dir, echo);
    let guard = DcgGuard::new(tool, dir, Some(dir.to_owned()));
    // More than a pipe holds, in both directions.
    let long = format!("echo {}", "a".repeat(300 * 1024));
    assert_eq!(guard.ask(&asked(&long, dir)), Ok(Verdict::Go));

    // And one that is longer than the tool reads is not sent to it.
    let longer = format!("echo {}", "a".repeat(3 << 20));
    let reason = reason(guard.ask(&asked(&longer, dir)));
    assert!(reason.contains("longer"), "{reason}");
}

#[test]
fn the_environment_of_the_session_does_not_reach_the_tool() {
    // Cargo gives its tests this one, as a session has many.
    assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some());
    let scratch = Scratch::new("guard-env");
    let dir = scratch.path();
    let tool = stand_in(
        dir,
        &format!("/usr/bin/env > \"$0.env\"\n{}", prints(GO, 0)),
    );
    let home = dir.join("home");
    let guard = DcgGuard::new(&tool, dir, Some(home.clone()));
    assert_eq!(guard.ask(&asked("git status", dir)), Ok(Verdict::Go));

    let environment = std::fs::read_to_string(tool.with_extension("env")).expect("its environment");
    let mut names: Vec<(&str, &str)> = environment
        .lines()
        .filter_map(|line| line.split_once('='))
        // The shell of the stand-in sets these itself.
        .filter(|(name, _)| !["PWD", "SHLVL", "_", "OLDPWD"].contains(name))
        .collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            // The lists of this machine and of the user open nothing.
            ("DCG_ALLOWLIST_SYSTEM_PATH", ""),
            // What is right below the home is judged by where it lies.
            ("HOME", home.to_str().expect("a path in text")),
            ("XDG_CONFIG_HOME", dir.to_str().expect("a path in text")),
        ]
    );
}

#[test]
fn the_tool_is_asked_in_its_test_mode_and_in_the_directory_of_the_command() {
    let scratch = Scratch::new("guard-words");
    let dir = scratch.path();
    let work = dir.join("work");
    std::fs::create_dir(&work).expect("a directory");
    let note = "{ pwd -P; printf '%s\\n' \"$@\"; cat; } > \"$0.asked\"";
    let tool = stand_in(dir, &format!("{note}\n{}", prints(GO, 0)));
    let guard = DcgGuard::new(&tool, dir, Some(dir.to_owned()));
    let asked_in = |place: &Path| {
        assert_eq!(guard.ask(&asked("git status", place)), Ok(Verdict::Go));
        std::fs::read_to_string(tool.with_extension("asked")).expect("what it was asked")
    };
    let words = |place: &Path| {
        format!(
            "{}\n--robot\ntest\n--dialect\nposix\n--config\n{}\n--stdin\ngit status\n",
            place.display(),
            dir.join("rules.toml").display()
        )
    };
    assert_eq!(asked_in(&work), words(&work));
    // One that is gone, and one that is there for this process and says
    // nothing about where the command would run.
    assert!(Path::new("src").is_dir());
    for other in [dir.join("gone").as_path(), Path::new("src")] {
        assert_eq!(asked_in(other), words(Path::new("/")));
    }
}

#[test]
fn a_command_with_two_readings_may_run_only_when_both_may() {
    // In a comment the backslash joins nothing: see `reading.rs`.
    let command = "git status # look \\\ngit reset --hard";
    let joined = "git status # look git reset --hard";
    let ended = "git status \ngit reset --hard";
    let go = |command: &str| {
        let answer = json!({"schema_version": 1, "dcg_version": "0.18.1", "command": command, "decision": "allow"});
        prints(&answer.to_string(), 0)
    };
    let no = |command: &str| {
        let answer = json!({
            "schema_version": 1, "dcg_version": "0.18.1", "command": command, "decision": "deny",
            "rule_id": "core.x:y", "reason": "It is gone.",
        });
        prints(&answer.to_string(), 1)
    };
    let refused = Verdict::No {
        rule: "core.x:y".to_owned(),
        why: "It is gone".to_owned(),
        instead: Vec::new(),
    };
    // What the tool says to the first, what to the second, what the guard
    // makes of it, and which it was asked about.
    for (first, second, answer, heard) in [
        (
            go(joined),
            go(ended),
            Some(&Verdict::Go),
            &[joined, ended][..],
        ),
        (go(joined), no(ended), Some(&refused), &[joined, ended]),
        (go(joined), "exit 9".to_owned(), None, &[joined, ended]),
        // One no is enough.
        (no(joined), go(ended), Some(&refused), &[joined]),
        ("exit 9".to_owned(), go(ended), None, &[joined]),
    ] {
        let scratch = Scratch::new("guard-readings");
        let dir = scratch.path();
        let body = format!(
            "if [ -e \"$0.1\" ]; then cat > \"$0.2\"\n{second}\nelse cat > \"$0.1\"\n{first}\nfi"
        );
        let tool = stand_in(dir, &body);
        let guard = DcgGuard::new(&tool, dir, Some(dir.to_owned()));
        assert_eq!(guard.ask(&asked(command, dir)).ok().as_ref(), answer);
        let asked_about: Vec<String> = ["1", "2"]
            .iter()
            .filter_map(|at| std::fs::read_to_string(tool.with_extension(at)).ok())
            .map(|text| text.strip_suffix('\n').expect("a line end").to_owned())
            .collect();
        assert_eq!(asked_about, heard);
    }
}

#[test]
#[ignore = "full check: waits for seconds of real time"]
fn two_readings_take_no_longer_than_one_may() {
    let scratch = Scratch::new("guard-both");
    let dir = scratch.path();
    // A slow answer to the first, and none to the second.
    let go =
        r##"{"schema_version":1,"dcg_version":"0.18.1","command":"ls # x","decision":"allow"}"##;
    let body = format!(
        "if [ -e \"$0.1\" ]; then sleep 600; fi\n: > \"$0.1\"\nsleep 2.5\n{}",
        prints(go, 0)
    );
    let tool = stand_in(dir, &body);
    let guard = DcgGuard::new(&tool, dir, Some(dir.to_owned())).within(Duration::from_secs(3));
    let begun = Instant::now();
    let reason = reason(guard.ask(&asked("ls # \\\nx", dir)));
    let took = begun.elapsed();
    assert!(tool.with_extension("1").exists());
    assert!(reason.contains("did not end within 3.0s"), "{reason}");
    // With three seconds for each it would be five and a half at least.
    assert!(took < Duration::from_millis(5500), "{took:?}");
}
