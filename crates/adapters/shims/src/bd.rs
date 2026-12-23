//! The shim for `bd` in a vega 2.0 Session.
//!
//! A Session does not write to the work store by itself: every read and
//! every write goes through the daemon, which knows who is calling. In a
//! Session this shim runs nothing and says which `vega` command to use.
//!
//! Outside a Session (no `VEGA2_TOKEN`) it is not there: the call goes to
//! the original `bd` unchanged, with its output and its exit code.

use std::env;
use std::ffi::OsString;
use std::process::ExitCode;

use crate::core;
use crate::{MARKER_ENV, REFUSED, session_var};

const TOOL: &str = "bd";

/// The `vega` command for what was asked of `bd`: the first word that is
/// no flag says what was meant.
pub fn instead(args: &[OsString]) -> &'static str {
    let asked = args
        .iter()
        .find(|word| !word.as_encoded_bytes().starts_with(b"-"));
    match asked.and_then(|word| word.to_str()).unwrap_or_default() {
        "ready" => "vega ready",
        "show" => "vega show <bead>",
        "list" | "search" | "blocked" => "vega list   (flags: vega list --help)",
        "create" | "q" => "vega create <kind> \"<title>\" [--parent <bead>]",
        "update" => {
            "vega update <bead> --set <key>=<value>, or vega comment <bead> \"<text>\" for a note"
        }
        "comment" | "comments" | "note" => "vega comment <bead> \"<text>\"",
        "label" => "vega label add|remove <bead> <label>",
        "dep" => "vega dep add|remove <bead> <on>",
        "close" => "vega report done [--head <commit>]: the daemon closes a bead on evidence",
        "reopen" => "vega reopen <bead>",
        "prime" | "onboard" | "quickstart" => {
            "vega brief   (what you were started for), then vega --help"
        }
        _ => "vega --help   (every command in one line)",
    }
}

/// The shim, run under the name `bd`.
pub fn main() -> ExitCode {
    let entered = match core::enter(TOOL) {
        Ok(entered) => entered,
        Err(code) => return code,
    };
    if session_var(MARKER_ENV).is_none() {
        return core::exec_real(TOOL, &entered);
    }
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    eprintln!(
        "bd is not for a vega 2.0 Session: the work store is reached through the daemon, which knows who is calling."
    );
    eprintln!("Nothing was run. Use in its place:");
    eprintln!("  {}", instead(&args));
    ExitCode::from(REFUSED)
}
