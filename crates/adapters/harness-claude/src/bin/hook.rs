//! The hook program a session of vega's runs for every hook event of
//! claude: `vega-claude-hook before-tool|turn-end --mode <mode>|session-end`.
//!
//! It reads the event from standard input, asks the daemon through the
//! CLI's own code with the token and the address of its environment, and
//! answers in claude's dialect. See `vega_harness_claude::hook`.

use std::io::{Read, Write};
use std::process::ExitCode;

use vega_cli::{Env, connect, run};
use vega_harness_claude::hook::answer;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut input = String::new();
    // An input that cannot be read is an empty one: the answer says so.
    let _ = std::io::stdin().read_to_string(&mut input);
    let env = Env::from_process();
    let mut cli = |args: &[&str]| {
        let args: Vec<String> = args.iter().map(|&arg| arg.to_owned()).collect();
        // One connection per question, as with the CLI itself.
        let mut transport = connect(&env);
        let output = run(&args, &env, &mut *transport);
        (output.code, output.stdout)
    };
    let answer = answer(&args, &input, &mut cli);
    let _ = std::io::stdout().write_all(answer.stdout.as_bytes());
    let _ = std::io::stderr().write_all(answer.stderr.as_bytes());
    ExitCode::from(answer.code)
}
