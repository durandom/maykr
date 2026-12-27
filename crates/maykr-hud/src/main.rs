//! The binary `maykr-hud`: what the process says goes in, the browser runs.

use std::io::IsTerminal;
use std::process::ExitCode;

use maykr_client::{Env, PROJECT_ENV, connect};
use maykr_core::ProjectKey;
use maykr_core::env::HUD_PROGRAM;
use maykr_hud::{Again, Daemon, Newer, terminal};

const HELP: &str = "\
usage: maykr-hud [--project <key>]

The Slayer's browser of the work: Projects, beads, work and steering, the
Inbox, the Briefing, and the sessions of all Projects. It opens a session and
goes to one. It asks the daemon and nobody else, with the login of this
device (`maykr login`).

flags:
  --project <key>  The Project to open (default: $MAYKR_PROJECT)
  --version        Show the version
  --help           Show this help
environment: MAYKR_DAEMON (unix:<path> or tcp:<host>:<port>), MAYKR_PROJECT
exit: 0 done, 1 cannot run here, 2 wrong command line
";

fn wrong(message: &str, code: u8) -> ExitCode {
    eprintln!("maykr-hud: {message}");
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
            println!("{}", maykr_client::VERSION);
            return ExitCode::SUCCESS;
        }
        ["--project", key] => Some(key.to_owned()),
        _ => return wrong("wrong command line: see `maykr-hud --help`", 2),
    };
    let env = Env::from_process();
    // Every key here is the Slayer's. A session has the `maykr` command.
    if env.in_session() {
        return wrong(
            "this is a session: the browser is for the Slayer. Use `maykr`",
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
    // The app of this terminal shows a session that is opened here, where the
    // mux knows one. The name goes no further than that. In `env` it would
    // choose who calls: a seat taken by hand in this terminal has a token of
    // its own, and every key here is the Slayer's.
    let terminal = maykr_terminal::name();
    let source = move || {
        let env = env.clone();
        let daemon = Daemon::new(connect(&env), move || {
            env.token().map_err(|error| error.to_string())
        });
        daemon.asked_from(terminal.clone())
    };
    // Standing, it is told where the program lies that is started after it.
    let newer = match std::env::var_os(HUD_PROGRAM) {
        Some(program) => Some((program.into(), Again::ByItself)),
        None => std::env::current_exe().ok().map(|exe| (exe, Again::ByHand)),
    };
    let newer = newer.map(|(program, again)| Newer::new(program, again));
    match terminal::run(project, newer, source) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => wrong(&error.to_string(), 1),
    }
}
