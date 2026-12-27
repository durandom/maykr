//! `maykrd`: the daemon of maykr.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use maykr_client::Env;
use maykr_core::ArenaName;
use maykr_daemon::Home;
use maykr_daemon::process::stop_on_signals;
use maykrd::service::Service;

const HELP: &str = "\
maykrd: the daemon of maykr

  maykrd                      run the daemon over its home until it is told to stop
  maykrd --service            the same, with its log in maykrd.log of the state directory
  maykrd check                read the whole configuration and say what is missing or wrong;
                             writes nothing, starts nothing; exit 1 if something is
  maykrd init                 write the shipped harness configuration where none is
  maykrd init --project <p>   also write the shipped role files of that project
  maykrd drift [--arena <a>]  compare the harness files of every arena's user with what is
                             declared for every host; writes nothing; exit 1 if one could
                             not be looked at
  maykrd apply [--arena <a>]  write what drift shows, and nothing else; exit 1 if something is
                             not as declared after that
  maykrd ring                 ring the Slayer once with the program of bell.toml, whatever
                             the time; exit 1 if it did not take the ring
  maykrd hud                  show the HUD the daemon keeps on this host in the app you sit at;
                             starts nothing; exit 1 if it is not there or no app showed it
  maykrd service install [--program <path>]
                             write the definition by which launchd starts the daemon at every
                             login and again after a failure; starts nothing
  maykrd service start        have launchd start the daemon, and wait until it listens; refused
                             while one runs that launchd did not start
  maykrd service stop         end the daemon over this home, whoever started it, after the job
                             it has in hand; it stays down until the next login
  maykrd service status       definition, job, daemon, log and what to do next
  maykrd service remove       take the definition away; ends nothing
  maykrd --version
  maykrd --help

The home is ~/.config/maykr (configuration, the Slayer's) and ~/.local/state/maykr (state, the
daemon's); MAYKR_CONFIG_DIR and MAYKR_STATE_DIR move them. One daemon runs over one home.
It stops on SIGTERM, SIGINT or SIGHUP after the job it has in hand, and it finds everything
again when it is started the next time, also after a kill.
";

fn home() -> Result<Home, String> {
    Home::from_env(|name| std::env::var(name).ok()).map_err(|error| error.to_string())
}

/// The daemon as a job of this user. launchd reads the definition below
/// their home directory, and nowhere else.
fn job() -> Result<Service, String> {
    let user = std::env::var("HOME").map_err(|error| format!("HOME cannot be told: {error}"))?;
    if !Path::new(&user).is_absolute() {
        return Err(format!("HOME is {user:?}, which is not an absolute path"));
    }
    Ok(Service::new(home()?, Path::new(&user)))
}

/// Whoever may have a hand in `what`: no session.
fn no_session(what: &str) -> Result<(), String> {
    if Env::from_process().in_session() {
        return Err(format!("this is a session: {what} is for the Slayer"));
    }
    Ok(())
}

/// The same, for whoever may have a hand in it.
fn service() -> Result<Service, String> {
    no_session("the daemon's service")?;
    job()
}

/// The Arena named behind `--arena`. `None`: all of them are meant.
fn arena(name: Option<&&str>) -> Result<Option<ArenaName>, String> {
    let read = |name: &&str| {
        let arena = name.parse();
        arena.map_err(|_| format!("{name:?} is no name of an arena"))
    };
    name.map(read).transpose()
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match args.as_slice() {
        [] => home().and_then(|home| {
            let stop = stop_on_signals().map_err(|error| error.to_string())?;
            maykrd::run::run(&home, &stop, &mut std::io::stderr())
        }),
        ["--service"] => home().and_then(|home| maykrd::service::run(&home)),
        ["check"] => home().map(|home| {
            let mut report = maykrd::check::check(&home);
            report.0.extend(job().ok().map(|job| job.finding()));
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
            for line in maykrd::init::init(&home, project.as_ref())? {
                println!("{line}");
            }
            println!("next: maykrd check");
            Ok(())
        }),
        ["drift"] | ["drift", "--arena", _] => home().and_then(|home| {
            let drifts = maykrd::drift::drift(&home, arena(args.get(2))?.as_ref())?;
            println!("{drifts}");
            if !drifts.whole() {
                std::process::exit(1);
            }
            Ok(())
        }),
        ["apply"] | ["apply", "--arena", _] => home().and_then(|home| {
            no_session("writing the files of a host")?;
            let done = maykrd::apply::apply(&home, arena(args.get(2))?.as_ref())?;
            println!("{done}");
            if !done.whole() {
                std::process::exit(1);
            }
            Ok(())
        }),
        ["ring"] => home().and_then(|home| {
            println!("{}", maykrd::ring::ring(&home)?);
            Ok(())
        }),
        ["hud"] => home().and_then(|home| {
            no_session("the standing HUD")?;
            println!(
                "{}",
                maykrd::hud::go(&home, maykr_terminal::name().as_deref())?
            );
            Ok(())
        }),
        ["service", "install"] | ["service", "install", "--program", _] => {
            service().and_then(|service| {
                let program = match args.get(3) {
                    Some(named) => PathBuf::from(named),
                    None => std::env::current_exe().map_err(|error| error.to_string())?,
                };
                println!("{}", service.install(&program)?);
                Ok(())
            })
        }
        [
            "service",
            command @ ("start" | "stop" | "status" | "remove"),
        ] => service().and_then(|service| {
            let said = match *command {
                "start" => service.start(),
                "stop" => service.stop(),
                "status" => service.status(),
                _ => service.remove(),
            };
            println!("{}", said?);
            Ok(())
        }),
        ["--version"] => {
            println!("maykrd {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["--help" | "-h" | "help"] => {
            print!("{HELP}");
            Ok(())
        }
        _ => {
            eprint!("maykrd: unknown arguments\n\n{HELP}");
            return ExitCode::from(2);
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("maykrd: {error}");
            ExitCode::FAILURE
        }
    }
}
