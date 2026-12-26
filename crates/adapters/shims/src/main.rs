//! The shim binary. It stands on the PATH of a Session under the names of
//! the tools it is a shim for, and is each of them by the name it is
//! called with. Under its own name it is the guard a harness asks before a
//! command (`maykr-shim guard`).

use std::path::Path;
use std::process::ExitCode;

use maykr_shims::{TOOLS, bd, git, guard};

fn main() -> ExitCode {
    let mut args = std::env::args_os();
    let called = args.next().unwrap_or_default();
    let name = Path::new(&called)
        .file_name()
        .and_then(|name| name.to_str());
    match name {
        Some("git") => git::main(),
        Some("bd") => bd::main(),
        // Under its own name it stands in for no tool. A harness runs it so.
        _ if args.next().is_some_and(|word| word == guard::GUARD) => guard::main(args),
        _ => {
            eprintln!(
                "maykr-shim stands in for a tool by the name it is called with: one of {}",
                TOOLS.join(", ")
            );
            ExitCode::from(2)
        }
    }
}
