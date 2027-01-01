//! The binary `maykr`: the arguments and the environment of the process go
//! in, what `maykr_cli::run` gives comes out. With `maykr secret run` the
//! process becomes the command that is named there.

use std::io::{Read, Write};
use std::process::ExitCode;

use maykr_cli::{Env, OldStore, VERSION, connect, credential, land, onboard, seat, secret};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The version is asked for often: answer before anything else is set up.
    if let [only] = &args[..]
        && matches!(only.as_str(), "-v" | "-V" | "--version")
    {
        println!("{VERSION}");
        return ExitCode::SUCCESS;
    }
    let mut env = Env::from_process();
    if args.iter().any(|word| word == "login") {
        env = env.on_this_host();
    }
    // The checkout the command runs in is looked at only where it is
    // needed: the look costs processes.
    let onboards = args.first().is_some_and(|word| word == onboard::WORD);
    let takes = args.windows(2).any(|words| words == seat::TAKE);
    let here = if onboards || takes {
        std::env::current_dir()
            .ok()
            .and_then(|dir| maykr_checkout_git::here(&dir))
    } else {
        None
    };
    // An old store is said where the look found one, and in the directory
    // itself where nothing could look.
    let beside = |dir: std::path::PathBuf| maykr_old_store::is_there(&dir);
    let has_old_store = here.as_ref().is_some_and(|checkout| checkout.old.is_some())
        || std::env::current_dir().is_ok_and(beside);
    if let Some(checkout) = here {
        env = env.in_checkout(checkout);
    }
    // In a terminal of the mux, a seat taken by hand there has a token of
    // its own. Taking one needs the Project of the checkout and the
    // processes the command runs under, too.
    if let Some(name) = maykr_terminal::name() {
        env = env.in_terminal(name);
    }
    if takes {
        env = env.run_under(maykr_terminal::above());
    }
    // The value of a secret comes from a pipe.
    if secret::wants_a_value(&args) {
        env = env.with_stdin();
    }
    env = env.with_old_store(OldStore {
        read: maykr_old_store::read_file,
        export: maykr_old_store::export,
        how: maykr_old_store::HOW,
        here: onboards && has_old_store,
    });
    // Many old beads take minutes. Whoever waits sees how far they are.
    env = env.telling(|line| {
        let _ = writeln!(std::io::stderr(), "{line}");
    });
    let mut transport = connect(&env);
    // `git` asks for a credential: its question is on stdin.
    let output = if args.first().is_some_and(|word| word == credential::WORD) {
        let mut input = String::new();
        let _ = std::io::stdin().read_to_string(&mut input);
        credential::run(&args[1..], &input, &env, &mut *transport)
    } else if land::is(&args) {
        land::run(&args, &env, &mut *transport, &mut lander())
    } else {
        match secret::run(&args, &env, &mut *transport) {
            // It comes back only when the command cannot be started.
            Ok(start) => start.exec(),
            Err(output) => output,
        }
    };
    // A reader that went away is no error of the CLI.
    let _ = std::io::stdout().write_all(output.stdout.as_bytes());
    let _ = std::io::stderr().write_all(output.stderr.as_bytes());
    ExitCode::from(output.code)
}

/// Lands with the git of whoever runs this, and so with that login: in a
/// Session the one behind the shims, as they find it.
fn lander() -> maykr_forge_git::UserLander {
    let path = std::env::var_os("PATH");
    let git = maykr_shims::core::resolve_real("git", path.as_deref(), None);
    let here = std::env::current_dir().unwrap_or_else(|_| "/".into());
    maykr_forge_git::UserLander::new(git.unwrap_or_else(|| "git".into()), here)
}
