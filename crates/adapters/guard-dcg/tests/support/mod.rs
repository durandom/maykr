//! What the tests of this crate share.

#![allow(dead_code, reason = "each test file uses its own part")]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Names the tool for the tests that ask the tool itself, by its whole path;
/// `skip` leaves them out.
pub const TOOL_ENV: &str = "MAYKR_TEST_DCG";

/// The tool, or why there is none to ask.
pub fn tool() -> Result<PathBuf, String> {
    let named = std::env::var(TOOL_ENV).unwrap_or_default();
    match named.as_str() {
        "skip" => Err(format!("{TOOL_ENV}=skip")),
        "" => {
            let runner = std::env::var_os("GITHUB_ACTIONS").is_some();
            assert!(!runner, "{TOOL_ENV} names no tool: the workflow fetches it");
            Err(format!("{TOOL_ENV} names no tool"))
        }
        named => {
            let path = PathBuf::from(named);
            assert!(
                path.is_absolute() && path.is_file(),
                "{TOOL_ENV} must be the whole path of the program, or `skip`: {named}"
            );
            Ok(path)
        }
    }
}

/// Why the tests against the tool itself are not run, when they are not.
pub fn not_run() -> Option<String> {
    tool().err()
}

/// A shell script in the place of the tool, in this directory.
///
/// Another process writes it: while a file is open for writing anywhere,
/// Linux does not start it, and a test beside this one may start a program
/// at any moment and hand it every open file for an instant.
pub fn stand_in(dir: &Path, body: &str) -> PathBuf {
    let path = dir.join("tool");
    let mut writer = Command::new("/bin/sh")
        .args(["-c", "cat > \"$1\" && chmod 0755 \"$1\"", "sh"])
        .arg(&path)
        .stdin(Stdio::piped())
        .spawn()
        .expect("a shell");
    let mut input = writer.stdin.take().expect("its input");
    write!(input, "#!/bin/sh\n{body}\n").expect("a script");
    drop(input);
    assert!(writer.wait().expect("a shell").success(), "a script");
    path
}
