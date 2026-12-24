//! The one question a shim has for the daemon: may this Session work?
//!
//! The shim does not speak to the daemon itself. It runs the `maykr` the
//! Session was started with (`MAYKR_BIN`, an absolute path: a `maykr` of
//! the PATH may be another program) as `maykr may-work --json`, with the
//! token of its environment, and reads the one line it prints.
//!
//! Only a "no" of the daemon is a no. Whatever else happens (no `maykr`,
//! no daemon, an answer nobody can read, an answer that takes too long)
//! is not known, and what is not known does not stand in the way of work:
//! the daemon checks every report and every landing by itself.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::core::Entered;

/// How long a shim waits for the answer before it lets the call through.
pub const PATIENCE: Duration = Duration::from_secs(10);

/// What the daemon said to "may this Session work?".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// It may.
    Yes,
    /// It may not: the code of the reason, and the reason in words.
    No { code: String, message: String },
    /// Nobody knows: why the daemon could not be asked.
    Unknown { reason: String },
}

/// The code with which the daemon says that it could not find out.
const NOT_KNOWN: &str = "unavailable";

/// The errors that are a no: the Session has ended. Every other error of
/// the CLI is a trouble of the asking, not an answer.
const ENDED: &[&str] = &["dead_token", "unknown_token"];

fn unknown(reason: impl Into<String>) -> Answer {
    Answer::Unknown {
        reason: reason.into(),
    }
}

/// Reads the line `maykr may-work --json` printed.
pub fn read(line: &str) -> Answer {
    let unreadable = || unknown("the answer of maykr is not what a shim reads");
    let Ok(said) = serde_json::from_str::<Value>(line.trim()) else {
        return unreadable();
    };
    let text = |value: Option<&Value>, key: &str| {
        let found = value.and_then(|value| value.get(key));
        found.and_then(Value::as_str).unwrap_or_default().to_owned()
    };
    if said.get("type").and_then(Value::as_str) == Some("work") {
        // The answer of the daemon: no brief, a bead that is closed or
        // another seat's, a hold. Or it could not find out.
        let why = said.get("why");
        let (code, message) = (text(why, "code"), text(why, "message"));
        return match said.get("allowed").and_then(Value::as_bool) {
            Some(true) => Answer::Yes,
            Some(false) if code == NOT_KNOWN => unknown(message),
            Some(false) => Answer::No { code, message },
            None => unreadable(),
        };
    }
    // The error the CLI prints in the place of an answer.
    let Some(error) = said.get("error") else {
        return unreadable();
    };
    let (code, message) = (text(Some(error), "code"), text(Some(error), "message"));
    if ENDED.contains(&code.as_str()) {
        Answer::No { code, message }
    } else if message.is_empty() {
        unknown(format!("maykr said {code:?}"))
    } else {
        unknown(message)
    }
}

/// Asks the daemon through `maykr`, and waits no longer than `patience`.
pub fn ask(maykr: &Path, entered: &Entered, patience: Duration) -> Answer {
    if !maykr.is_absolute() {
        return unknown(format!("{} is not an absolute path", maykr.display()));
    }
    let mut command = Command::new(maykr);
    command.args(["may-work", "--json"]);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    entered.mark(&mut command);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => return unknown(format!("{} cannot be run: {error}", maykr.display())),
    };
    let asked = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if asked.elapsed() < patience => thread::sleep(Duration::from_millis(5)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                let waited = patience.as_secs_f32();
                return unknown(format!("maykr gave no answer within {waited} s"));
            }
            Err(error) => return unknown(format!("maykr was lost: {error}")),
        }
    }
    // The answer is one line: it was in the pipe before the program ended.
    let mut said = String::new();
    if let Some(mut pipe) = child.stdout.take() {
        let _ = pipe.read_to_string(&mut said);
    }
    read(&said)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no(code: &str, message: &str) -> Answer {
        Answer::No {
            code: code.to_owned(),
            message: message.to_owned(),
        }
    }

    #[test]
    fn a_yes_is_a_yes_and_a_no_carries_its_reason() {
        assert_eq!(read("{\"type\":\"work\",\"allowed\":true}\n"), Answer::Yes);
        let held = r#"{"type":"work","allowed":false,"why":{"code":"held","message":"a hold by maykr-1 is in effect"}}"#;
        assert_eq!(read(held), no("held", "a hold by maykr-1 is in effect"));
        let none = r#"{"type":"work","allowed":false,"why":{"code":"no_session","message":"session s1 has no brief to work on"}}"#;
        assert_eq!(
            read(none),
            no("no_session", "session s1 has no brief to work on")
        );
        // A no without a reason is still a no.
        assert_eq!(read(r#"{"type":"work","allowed":false}"#), no("", ""));
        // A Session that has ended is told so by the CLI's error.
        let dead = r#"{"error":{"code":"dead_token","message":"the token is dead: its session has ended"},"help":[]}"#;
        assert_eq!(
            read(dead),
            no("dead_token", "the token is dead: its session has ended")
        );
    }

    #[test]
    fn what_is_not_a_no_of_the_daemon_is_not_known() {
        let cases = [
            // The daemon is not there, or something else answers.
            r#"{"error":{"code":"unreachable","message":"the daemon cannot be reached"},"help":["x"]}"#,
            r#"{"error":{"code":"garbled","message":"not an answer"},"help":[]}"#,
            // The daemon could not find out.
            r#"{"type":"work","allowed":false,"why":{"code":"unavailable","message":"the work store is away"}}"#,
            // A `maykr` of another day, and no `maykr` at all.
            r#"{"error":{"code":"usage","message":"unknown command may-work"},"help":[]}"#,
            r#"{"type":"work"}"#,
            r#"{"type":"health","version":"1"}"#,
            "work: allowed",
            "",
        ];
        for line in cases {
            assert!(
                matches!(read(line), Answer::Unknown { .. }),
                "{line}: {:?}",
                read(line)
            );
        }
        let Answer::Unknown { reason } = read(cases[0]) else {
            panic!("not known");
        };
        assert_eq!(reason, "the daemon cannot be reached");
    }
}
