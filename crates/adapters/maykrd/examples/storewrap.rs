//! A wrapper around the work store's tool, for the dress rehearsal: it
//! runs the real tool with the arguments and the environment it was
//! given, and notes when the call began and ended. It is how the
//! rehearsal counts the calls from outside the daemon.
//!
//! Beside the program lies `<its name>.conf`: the path of the real tool
//! on the first line, the path of the log on the second.

use std::io::Write;
use std::process::{Command, ExitCode};
use std::time::{SystemTime, UNIX_EPOCH};

fn micros() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_micros())
}

fn main() -> ExitCode {
    let me = std::env::args_os().next().unwrap_or_default();
    let mut conf = me.clone();
    conf.push(".conf");
    let Ok(conf) = std::fs::read_to_string(&conf) else {
        eprintln!("storewrap: no configuration beside the program");
        return ExitCode::from(125);
    };
    let mut lines = conf.lines();
    let (Some(tool), Some(log)) = (lines.next(), lines.next()) else {
        eprintln!("storewrap: the configuration names no tool and no log");
        return ExitCode::from(125);
    };
    let began = micros();
    let status = Command::new(tool)
        .args(std::env::args_os().skip(1))
        .status();
    let ended = micros();
    let verb = std::env::args().nth(1).unwrap_or_default();
    let line = format!("{began} {ended} {} {verb}\n", std::process::id());
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(log)
    {
        let _ = file.write_all(line.as_bytes());
    }
    match status {
        Ok(status) => ExitCode::from(u8::try_from(status.code().unwrap_or(1)).unwrap_or(1)),
        Err(error) => {
            eprintln!("storewrap: the tool cannot be run: {error}");
            ExitCode::from(126)
        }
    }
}
