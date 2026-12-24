//! The binary `vega-hud`: what the process says goes in, the browser runs.

use std::io::IsTerminal;
use std::process::ExitCode;

use vega_client::{Env, PROJECT_ENV, connect};
use vega_core::ProjectKey;
use vega_hud::{Daemon, terminal};

const HELP: &str = "\
usage: vega-hud [--project <key>]

The Slayer's browser of the work: Projects, beads, work and steering, the
Inbox and the Briefing. It asks the daemon and nobody else, with the login
of this device (`vega login`).

flags:
  --project <key>  The Project to open (default: $VEGA2_PROJECT)
  --version        Show the version
  --help           Show this help
environment: VEGA2_DAEMON (unix:<path> or tcp:<host>:<port>), VEGA2_PROJECT
exit: 0 done, 1 cannot run here, 2 wrong command line
";

fn wrong(message: &str, code: u8) -> ExitCode {
    eprintln!("vega-hud: {message}");
    ExitCode::from(code)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let named = match args[..] {
        [] => None,
        ["--help" | "-h"] => {
            print!("{HELP}");
            return ExitCode::SUCCESS;
        }
        ["--version" | "-V"] => {
            println!("{}", vega_client::VERSION);
            return ExitCode::SUCCESS;
        }
        ["--project", key] => Some(key.to_owned()),
        _ => return wrong("wrong command line: see `vega-hud --help`", 2),
    };
    let env = Env::from_process();
    // Every key here is the Slayer's. A session has the `vega` command.
    if env.in_session() {
        return wrong(
            "this is a session: the browser is for the Slayer. Use `vega`",
            1,
        );
    }
    let project = named.or_else(|| env.var(PROJECT_ENV).map(str::to_owned));
    let project = match project.map(|key| key.parse::<ProjectKey>()).transpose() {
        Ok(project) => project,
        Err(error) => return wrong(&error.to_string(), 2),
    };
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return wrong("this is no terminal", 1);
    }
    let source = move || {
        let env = env.clone();
        Daemon::new(connect(&env), move || {
            env.token().map_err(|error| error.to_string())
        })
    };
    match terminal::run(project, source) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => wrong(&error.to_string(), 1),
    }
}
