//! `vegad`: the daemon of vega 2.0.

use std::process::ExitCode;

use vega_daemon::Home;
use vega_daemon::process::stop_on_signals;

const HELP: &str = "\
vegad: the daemon of vega 2.0

  vegad                      run the daemon over its home until it is told to stop
  vegad check                read the whole configuration and say what is missing or wrong;
                             writes nothing, starts nothing; exit 1 if something is
  vegad init                 write the shipped harness configuration where none is
  vegad init --project <p>   also write the shipped role files of that project
  vegad drift [--arena <a>]  compare the harness files of every arena's user with what is
                             declared for every host; writes nothing; exit 1 if one could
                             not be looked at
  vegad --version
  vegad --help

The home is ~/.config/vega2 (configuration, the Slayer's) and ~/.local/state/vega2 (state, the
daemon's); VEGA2_CONFIG_DIR and VEGA2_STATE_DIR move them. One daemon runs over one home.
It stops on SIGTERM, SIGINT or SIGHUP after the job it has in hand, and it finds everything
again when it is started the next time, also after a kill.
";

fn home() -> Result<Home, String> {
    Home::from_env(|name| std::env::var(name).ok()).map_err(|error| error.to_string())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match args.as_slice() {
        [] => home().and_then(|home| {
            let stop = stop_on_signals().map_err(|error| error.to_string())?;
            vegad::run::run(&home, &stop, &mut std::io::stderr())
        }),
        ["check"] => home().map(|home| {
            let report = vegad::check::check(&home);
            println!("{report}");
            if report.problems() > 0 {
                std::process::exit(1);
            }
        }),
        ["init"] | ["init", "--project", _] => home().and_then(|home| {
            let project = match args.get(2) {
                Some(key) => Some(
                    key.parse()
                        .map_err(|_| format!("{key:?} is no project key"))?,
                ),
                None => None,
            };
            for line in vegad::init::init(&home, project.as_ref())? {
                println!("{line}");
            }
            println!("next: vegad check");
            Ok(())
        }),
        ["drift"] | ["drift", "--arena", _] => home().and_then(|home| {
            let arena = match args.get(2) {
                Some(name) => Some(
                    name.parse()
                        .map_err(|_| format!("{name:?} is no name of an arena"))?,
                ),
                None => None,
            };
            let drifts = vegad::drift::drift(&home, arena.as_ref())?;
            println!("{drifts}");
            if !drifts.whole() {
                std::process::exit(1);
            }
            Ok(())
        }),
        ["--version"] => {
            println!("vegad {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["--help" | "-h" | "help"] => {
            print!("{HELP}");
            Ok(())
        }
        _ => {
            eprint!("vegad: unknown arguments\n\n{HELP}");
            return ExitCode::from(2);
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("vegad: {error}");
            ExitCode::FAILURE
        }
    }
}
