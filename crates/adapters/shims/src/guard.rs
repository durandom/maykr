//! `maykr-shim guard <tool> <directory>`: what a harness runs before every
//! command of a Session, and where the command stops when it must not run.
//!
//! The question comes on standard input as claude and codex put it, one
//! object in JSON with `cwd` and `tool_input.command`. The answer is the exit
//! code: 0 is a go, and nothing is said. 2 is a no, and standard error says
//! why, for the agent to read. `<tool>` is the program that knows the
//! commands, and `<directory>` holds the rules of this Session (see
//! `maykr_guard_dcg`).
//!
//! # No answer is a no
//!
//! A question nobody can read, a tool that is not there, one that hangs and a
//! guard that breaks off are all a no. The judging runs beside a clock, and
//! the one place that waits for both settles once.
//!
//! Then the agent must still be able to say so. So a plain call of `maykr` is
//! a go without the tool: one call, on one line, with nothing in it that
//! starts something else. `maykr secret run` starts any program, so it is
//! none of them, and the command is judged once more without it, with that
//! program in its place: the tool lets everything go that stands behind a
//! program it does not know, and what is piped into it.
//!
//! # What the text may not say
//!
//! It names no way past the guard, because there is none inside a Session.
//! It names the other way to the same end, or the Slayer.

use std::ffi::OsString;
use std::io::{self, BufReader, Read, Write};
use std::ops::Range;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use maykr_core::guard::{NoAnswer, Question, Verdict};
use maykr_core::{Guard, GuardCall};
use maykr_guard_dcg::DcgGuard;
use serde_json::{Deserializer, Value, json};

/// The word that makes the shim program the guard.
pub const GUARD: &str = "guard";

/// How long the whole may take. The harness waits for twice as long.
const PATIENCE: Duration = Duration::from_secs(5);

/// How much of that the tool may take. The rest is for ending it.
const FOR_THE_TOOL: Duration = Duration::from_millis(4500);

/// The exit code of a no. A harness gives the agent what standard error says
/// with this one.
pub const NO: u8 = 2;

/// Two commands about which every guard says the same where neither the tool
/// nor the rules are there, and whether each may run: a plain call of the CLI,
/// and one that is asked about. Whoever only looks at this program can ask it
/// these and write nothing first. One from before there was a guard says no
/// to the first.
pub const WITHOUT_RULES: [(&str, bool); 2] = [("maykr brief", true), ("git reset --hard", false)];

/// A go, or the text of a no.
type Answer = Result<(), String>;

/// The words a harness runs. All three are whole paths on the Arena.
pub fn call(shim: &str, tool: &str, dir: &str) -> GuardCall {
    GuardCall {
        command: [shim, GUARD, tool, dir].map(str::to_owned).to_vec(),
    }
}

/// A question as the harnesses put it.
pub fn question(question: &Question) -> String {
    json!({
        "cwd": question.dir.to_string_lossy(),
        "tool_name": "Bash",
        "tool_input": {"command": question.command},
    })
    .to_string()
}

/// The guard's command line, behind its word.
pub fn main(words: impl Iterator<Item = OsString>) -> ExitCode {
    let begun = Instant::now();
    let words: Vec<OsString> = words.collect();
    match settled(PATIENCE, move || judged(&words, begun)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(text) => {
            // When nobody reads it, the exit code still says no.
            let _ = io::stderr().write_all(text.as_bytes());
            ExitCode::from(NO)
        }
    }
}

/// Runs the judging beside a clock and gives one answer: that of the
/// judging, or a no when there is none.
fn settled(patience: Duration, judging: impl FnOnce() -> Answer + Send + 'static) -> Answer {
    let (tell, told) = mpsc::channel();
    let judge = move || {
        let _ = tell.send(judging());
    };
    if let Err(error) = thread::Builder::new().spawn(judge) {
        return Err(silent(&format!("it cannot be started: {error}")));
    }
    told.recv_timeout(patience).unwrap_or_else(|nothing| {
        Err(match nothing {
            RecvTimeoutError::Timeout => silent(&format!("it was not done within {patience:?}")),
            RecvTimeoutError::Disconnected => silent("it broke off"),
        })
    })
}

/// Judges the question on standard input.
fn judged(words: &[OsString], begun: Instant) -> Answer {
    let Some(question) = read(io::stdin())? else {
        return Ok(());
    };
    if question.command.trim().is_empty() || plain(&question.command) {
        return Ok(());
    }

    let [tool, dir] = words else {
        return Err(silent(
            "it was called with other words than a tool and a directory",
        ));
    };
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let guard = DcgGuard::new(tool, dir, home.filter(|home| home.is_absolute()));
    let ask = |command: String| {
        let left = FOR_THE_TOOL.saturating_sub(begun.elapsed());
        let dir = question.dir.clone();
        match guard.clone().within(left).ask(&Question { command, dir }) {
            Ok(Verdict::Go) => Ok(()),
            Ok(Verdict::No { rule, why, instead }) => Err(refusal(&rule, &why, &instead)),
            Err(NoAnswer { reason }) => Err(silent(&reason)),
        }
    };
    ask(question.command.clone())?;
    match alone(&question.command) {
        Some(command) if !command.trim().is_empty() => ask(command),
        _ => Ok(()),
    }
}

/// Reads what a harness asks. `None` when it is about no command at all. An
/// error is the text of a no.
///
/// It reads to the end of the question and not to the end of the input: a
/// program the harness starts at the same moment may keep the pipe open.
fn read(input: impl Read) -> Result<Option<Question>, String> {
    let mut input = BufReader::new(input);
    let said = Deserializer::from_reader(&mut input).into_iter().next();
    let said: Value = said
        .unwrap_or(Ok(Value::Null))
        .map_err(|error| unread(&format!("it is no JSON: {error}")))?;
    if !input.buffer().trim_ascii().is_empty() {
        return Err(unread("there is something behind it"));
    }
    let tool = said.get("tool_name").and_then(Value::as_str);
    let tool = tool.unwrap_or_default();
    if tool.eq_ignore_ascii_case("powershell") {
        return Err(
            "maykr: refused: the guard reads no PowerShell. Say it in Bash.\nNothing was run.\n"
                .to_owned(),
        );
    }
    let Some(command) = said.pointer("/tool_input/command") else {
        // claude's `Monitor` watches the output of a command, or a socket.
        if tool == "Monitor" && said.pointer("/tool_input/ws").is_some() {
            return Ok(None);
        }
        return Err(unread("it names no command"));
    };
    let Some(command) = command.as_str() else {
        return Err(unread("its command is no text"));
    };
    if command.contains('\0') {
        return Err(unread("its command holds a NUL, which no shell takes"));
    }
    let Some(dir) = said.get("cwd").and_then(Value::as_str) else {
        return Err(unread("it names no directory"));
    };
    Ok(Some(Question {
        command: command.to_owned(),
        dir: PathBuf::from(dir),
    }))
}

/// Whether the command is one call of `maykr` that starts nothing else.
/// Everything about which there could be two opinions is not plain, and is
/// asked about: a word in quotes, a flag before the word of the command.
fn plain(command: &str) -> bool {
    let command = command.trim_matches([' ', '\t', '\n']);
    if command.contains([';', '&', '|', '<', '>', '$', '(', ')', '`', '\n', '\r']) {
        return false;
    }
    let mut words = command.split([' ', '\t']).filter(|word| !word.is_empty());
    let harmless = |word: &str| {
        word != "secret"
            && word.starts_with(|c: char| c.is_ascii_lowercase())
            && word.chars().all(|c| c.is_ascii_lowercase() || c == '-')
    };
    words.next() == Some("maykr") && words.next().is_none_or(harmless)
}

/// The command without its calls of `maykr secret run`: what they start
/// stands in their place. `None` when there is none in it.
///
/// This looks at the text and knows no shell, so it finds a call in the
/// quotes of another program too. It may take something for a call that is
/// none. That can only stop a command, since the whole is judged as well.
fn alone(command: &str) -> Option<String> {
    let words = words(command);
    let word = |at: usize| words.get(at).map(|place| &command[place.clone()]);
    let mut left = String::new();
    // What stands before `from`, and the words before `first`, are done with.
    let (mut from, mut first) = (0, 0);
    for at in 0..words.len() {
        if at < first || word(at) != Some("secret") || word(at + 1) != Some("run") {
            continue;
        }
        let Some(begin) = begin(command, from, &words[first..at]) else {
            continue;
        };
        // The first `--` ends the words of `maykr`.
        let Some(dashes) = (at..words.len()).find(|&at| word(at) == Some("--")) else {
            break;
        };
        left.push_str(&command[from..begin]);
        from = end(command, &words[dashes]);
        first = dashes + 1;
    }
    (first > 0).then(|| left + &command[from..])
}

/// Where the words of a command stand in it. A quote ends a word as a blank
/// does, and so does a backslash that ends the line.
fn words(command: &str) -> Vec<Range<usize>> {
    let mut words = Vec::new();
    let mut start = None;
    for (at, c) in command.char_indices() {
        let between =
            c.is_whitespace() || "'\"`;&|()<>".contains(c) || command[at..].starts_with("\\\n");
        if !between {
            start = start.or(Some(at));
        } else if let Some(start) = start.take() {
            words.push(start..at);
        }
    }
    words.extend(start.map(|start| start..command.len()));
    words
}

/// Where a call of `maykr` begins, by the words before its `secret`: at the
/// name of the program, whatever that is, with the quotes around it. Between
/// the two stand the flags `maykr` takes before a command. It begins behind
/// `from`, where the words do.
fn begin(command: &str, from: usize, before: &[Range<usize>]) -> Option<usize> {
    let mut before = before.iter().rev().peekable();
    let program = loop {
        let word = before.next()?;
        let is_value = before.next_if(|flag| &command[(*flag).clone()] == "--project");
        if is_value.is_none() && !command[word.clone()].starts_with('-') {
            break word;
        }
    };
    let ahead = &command[from..program.start];
    let open = match command[program.end..].chars().next() {
        Some(quote @ ('\'' | '"')) => ahead.rfind(quote),
        _ => None,
    };
    // The quotes may be in the quotes of another program.
    let begin = open.map_or(ahead.len(), |open| {
        ahead[..open].trim_end_matches('\\').len()
    });
    Some(from + begin)
}

/// Where a word ends, with the quotes around it.
fn end(command: &str, word: &Range<usize>) -> usize {
    let quote = command[word.end..].chars().next();
    let quoted =
        matches!(quote, Some('\'' | '"')) && command[..word.start].chars().next_back() == quote;
    word.end + usize::from(quoted)
}

/// The text of a no.
fn refusal(rule: &str, why: &str, instead: &[String]) -> String {
    let mut text = format!("maykr: refused: {why}.\nNothing was run ({rule}).");
    if !instead.is_empty() {
        text += " In its place:";
        for way in instead {
            text += &format!("\n  {way}");
        }
    }
    text + "\nMust it be this very command? Do not reword it. \
        Ask: maykr ask <bead> \"<the command, and why>\"\n"
}

/// What both texts of a missing answer say.
const NOTHING: &str = "Nothing was run: no answer is a no. Do not look for a way around it.\n";

/// The text of a no where the guard did not answer. It may be this one
/// command, so it says how to find out.
fn silent(reason: &str) -> String {
    format!(
        "maykr: refused: the guard did not answer: {reason}.\n{NOTHING}\
         Is it only this command? Run its steps one by one.\n\
         Is it silent about other commands too? Then say so: \
         maykr ask <bead> \"the guard does not answer: <why, in words>\"\n\
         `maykr` runs without the guard: one call, on one line, \
         without ; & | < > $ ( ) and backticks.\n"
    )
}

/// The text of a no where the question cannot be read. Then nobody knows
/// that it is about `maykr` either.
fn unread(reason: &str) -> String {
    format!(
        "maykr: refused: the guard cannot read what it was asked: {reason}.\n{NOTHING}\
         Does it say so of other commands too? \
         Then this Session can run nothing: end the turn.\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_secret_run_starts_stands_by_itself() {
        for (command, left) in [
            ("maykr secret run --for x -- rm a", " rm a"),
            ("maykr --json secret run --for=x -- rm a", " rm a"),
            ("maykr --project p secret run --for x -- rm a", " rm a"),
            (
                "maykr --project=p --json secret run --for x -- rm a",
                " rm a",
            ),
            (
                "cd a && /opt/maykr secret run --for x -- rm a; ls",
                "cd a &&  rm a; ls",
            ),
            ("cd a;maykr secret run --for x -- rm a", "cd a; rm a"),
            (
                "A=1 sudo maykr secret run --for x -- rm a",
                "A=1 sudo  rm a",
            ),
            ("cat a | maykr secret run --for x -- sh", "cat a |  sh"),
            ("echo $(maykr secret run --for x -- rm a)", "echo $( rm a)"),
            ("echo `maykr secret run --for x -- rm a`", "echo ` rm a`"),
            // Over several lines.
            (
                "maykr secret run \\\n  --for x \\\n  -- \\\n  rm a",
                " \\\n  rm a",
            ),
            ("maykr \\\n secret\\\n run --for x --\\\n rm a", "\\\n rm a"),
            ("ls\nmaykr secret run --for x -- rm a\nls", "ls\n rm a\nls"),
            // With quotes around its words, and in the quotes of another.
            ("\"$MAYKR_BIN\" secret run --for x -- rm a", " rm a"),
            ("'/my dir/maykr' secret run --for x -- rm a", " rm a"),
            ("maykr 'secret' \"run\" --for 'a; b' '--' rm a", " rm a"),
            (
                "bash -c 'maykr secret run --for x -- rm a'",
                "bash -c ' rm a'",
            ),
            (
                "bash -c \"maykr secret run --for x -- rm a\"",
                "bash -c \" rm a\"",
            ),
            (
                "bash -c '\"$M\" secret run --for x -- rm a'",
                "bash -c ' rm a'",
            ),
            (
                "bash -c \"\\\"$M\\\" secret run --for x -- rm a\"",
                "bash -c \" rm a\"",
            ),
            // More than one.
            (
                "maykr secret run --for x -- maykr secret run --for y -- rm a",
                "  rm a",
            ),
            (
                "maykr secret run --for x -- a; maykr secret run --for y -- rm a",
                " a;  rm a",
            ),
            (
                "maykr secret run --help; maykr secret run --for y -- rm a",
                " rm a",
            ),
            // The first `--` ends its words. The next is of the program.
            ("maykr secret run --for x -- git log -- a", " git log -- a"),
            (
                "maykr secret run --for x -- secret run -- a",
                " secret run -- a",
            ),
        ] {
            assert_eq!(alone(command).as_deref(), Some(left), "{command:?}");
        }
    }

    #[test]
    fn where_secret_run_starts_nothing_there_is_nothing_to_judge() {
        for command in [
            "",
            "maykr secret run --for x",
            "maykr secret list -- run",
            "maykr secret set x --note run -- y",
            "maykr secret running -- x",
            "secret run -- x",
            "--json secret run -- x",
            "git log -- secret run",
        ] {
            assert_eq!(alone(command), None, "{command:?}");
        }
    }

    #[test]
    fn no_command_breaks_the_look_behind_secret_run() {
        // Every row of five of these. The last two are there so that a row
        // may hold more than one call.
        let pieces = [
            "m ",
            "secret ",
            "run ",
            "-- ",
            "--project ",
            "'",
            "\"",
            "\\",
            "\n",
            "ü",
            "m secret run -- ",
            "secret run -- ",
        ];
        let mut rows = vec![String::new()];
        for _ in 0..5 {
            let longer = rows
                .iter()
                .flat_map(|row| pieces.map(|piece| format!("{row}{piece}")));
            rows = longer.collect();
        }
        let mut cut = 0;
        for row in &rows {
            if let Some(left) = alone(row) {
                assert!(left.len() < row.len(), "{row:?}: {left:?}");
                cut += 1;
            }
        }
        assert!(cut > 1000, "{cut} of {}", rows.len());
    }

    #[test]
    fn a_judging_that_does_not_end_is_a_no() {
        let begun = Instant::now();
        let answer = settled(Duration::from_millis(100), || {
            thread::sleep(Duration::from_secs(20));
            Ok(())
        });
        let text = answer.expect_err("nobody said go");
        assert!(text.contains("within 100ms"), "{text}");
        assert!(begun.elapsed() < Duration::from_secs(15));
    }

    #[test]
    fn a_judging_that_breaks_off_is_a_no() {
        let answer = settled(Duration::from_secs(60), || panic!("on purpose"));
        let text = answer.expect_err("nobody said go");
        assert!(text.contains("did not answer: it broke off."), "{text}");
    }

    #[test]
    fn a_judging_in_time_is_the_answer() {
        assert_eq!(settled(PATIENCE, || Ok(())), Ok(()));
        let no = || Err("no".to_owned());
        assert_eq!(settled(PATIENCE, no), no());
    }
}
