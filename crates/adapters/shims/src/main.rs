//! The shim binary. It stands on the PATH of a Session under the names of
//! the tools it is a shim for, and is each of them by the name it is
//! called with.

use std::path::Path;
use std::process::ExitCode;

use maykr_shims::{TOOLS, bd, git};

fn main() -> ExitCode {
    let called = std::env::args_os().next().unwrap_or_default();
    let name = Path::new(&called)
        .file_name()
        .and_then(|name| name.to_str());
    match name {
        Some("git") => git::main(),
        Some("bd") => bd::main(),
        _ => {
            eprintln!(
                "maykr-shim stands in for a tool by the name it is called with: one of {}",
                TOOLS.join(", ")
            );
            ExitCode::from(2)
        }
    }
}
