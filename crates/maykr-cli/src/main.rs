//! The binary `maykr`: the arguments and the environment of the process go
//! in, what `maykr_cli::run` gives comes out.

use std::io::{Read, Write};
use std::process::ExitCode;

use maykr_cli::{Env, OldStore, VERSION, connect, credential, onboard, run};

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
    let onboards = args.first().is_some_and(|word| word == onboard::WORD);
    if onboards {
        env = env.in_this_directory();
    }
    let has_old_store = |dir: std::path::PathBuf| maykr_old_store::is_there(&dir);
    env = env.with_old_store(OldStore {
        read: maykr_old_store::read_file,
        how: maykr_old_store::HOW,
        here: onboards && std::env::current_dir().is_ok_and(has_old_store),
    });
    let mut transport = connect(&env);
    // `git` asks for a credential: its question is on stdin.
    let output = if args.first().is_some_and(|word| word == credential::WORD) {
        let mut input = String::new();
        let _ = std::io::stdin().read_to_string(&mut input);
        credential::run(&args[1..], &input, &env, &mut *transport)
    } else {
        run(&args, &env, &mut *transport)
    };
    // A reader that went away is no error of the CLI.
    let _ = std::io::stdout().write_all(output.stdout.as_bytes());
    let _ = std::io::stderr().write_all(output.stderr.as_bytes());
    ExitCode::from(output.code)
}
