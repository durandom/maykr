//! What the tests of this crate share.

#![allow(dead_code, reason = "each test file uses its own part")]

use std::path::{Path, PathBuf};

/// Names the tool for the tests that ask the tool itself, by its whole path;
/// `skip` leaves them out.
pub const TOOL_ENV: &str = "MAYKR_TEST_DCG";

/// The tool, or why there is none to ask.
pub fn tool() -> Result<PathBuf, String> {
    let named = std::env::var(TOOL_ENV).unwrap_or_default();
    if named == "skip" {
        return Err(format!("{TOOL_ENV}=skip"));
    }
    let path = PathBuf::from(&named);
    assert!(
        path.is_absolute() && path.is_file(),
        "{TOOL_ENV} must name the guard's tool by its whole path (it is {named:?}); set {TOOL_ENV}=skip to leave these tests out"
    );
    Ok(path)
}

/// Why the tests against the tool itself are not run, when they are not.
pub fn skipped() -> Option<String> {
    tool().err()
}

/// A shell script in the place of the tool, in this directory.
pub fn stand_in(dir: &Path, body: &str) -> PathBuf {
    let path = dir.join("tool");
    maykr_testkit::put_program(&path, format!("#!/bin/sh\n{body}\n"));
    path
}
