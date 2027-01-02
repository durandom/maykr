//! The shim for `bd` in a maykr Session.
//!
//! A Session does not write to the work store by itself: every read and
//! every write goes through the daemon, which knows who is calling. In a
//! Session this shim runs nothing and says which `maykr` command to use.
//!
//! Outside a Session (no token, see `in_session`) it is not there: the call
//! goes to the original `bd` unchanged, with its output and its exit code.

use std::env;
use std::ffi::OsString;
use std::process::ExitCode;

use crate::core;
use crate::{REFUSED, in_session};

const TOOL: &str = "bd";

/// The `maykr` command for what was asked of `bd`: the first word that is
/// no flag says what was meant.
pub fn instead(args: &[OsString]) -> &'static str {
    let asked = args
        .iter()
        .find(|word| !word.as_encoded_bytes().starts_with(b"-"));
    match asked.and_then(|word| word.to_str()).unwrap_or_default() {
        "ready" => "maykr ready",
        "show" => "maykr show <bead>",
        "list" | "search" | "blocked" => "maykr list   (flags: maykr list --help)",
        "create" | "q" => "maykr create <kind> \"<title>\" [--parent <bead>]",
        "update" => {
            "maykr update <bead> --set <key>=<value> or --parent <bead>, or maykr comment <bead> \"<text>\" for a note"
        }
        "comment" | "comments" | "note" => "maykr comment <bead> \"<text>\"",
        "label" => "maykr label add|remove <bead> <label>",
        "dep" => "maykr dep add|remove <bead> <on>",
        "close" => "maykr report done [--head <commit>]: the daemon closes a bead on evidence",
        "reopen" => "maykr reopen <bead>",
        "prime" | "onboard" | "quickstart" => {
            "maykr brief   (what you were started for), then maykr --help"
        }
        _ => "maykr --help   (every command in one line)",
    }
}

/// The shim, run under the name `bd`.
pub fn main() -> ExitCode {
    let entered = match core::enter(TOOL) {
        Ok(entered) => entered,
        Err(code) => return code,
    };
    if !in_session() {
        return core::exec_real(TOOL, &entered);
    }
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    eprintln!(
        "maykr: refused: bd: the work store is reached through the daemon, which knows who is calling."
    );
    eprintln!("Nothing was run. Use in its place:");
    eprintln!("  {}", instead(&args));
    ExitCode::from(REFUSED)
}
