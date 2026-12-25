//! The bell over the fakes, one piece at a time: what it rings for and
//! when, what the Slayer gets to read, and that none of it holds up a
//! request or a beat.

mod scratch;

use std::fs;
use std::path::Path;
use std::time::Duration;

use maykr_daemon::bell::{self, BELL, BellFile, Plan, Quiet};
use maykr_daemon::{CONFIG_ENV, FilesError, Home, STATE_ENV};
use scratch::Scratch;

// What `bell.toml` says.

/// The least a file may say.
const CHANNEL: &str = "[channel]\nprogram = \"/opt/bell/push\"\n";

fn home(scratch: &Scratch) -> Home {
    let tree = |name: &str| Some(scratch.path().join(name).display().to_string());
    let var = |name: &str| match name {
        CONFIG_ENV => tree("config"),
        STATE_ENV => tree("state"),
        _ => None,
    };
    Home::from_env(var).expect("a home")
}

/// Reads this text as the file of a daemon.
fn read(text: &str) -> Result<Option<BellFile>, FilesError> {
    let scratch = Scratch::new("bell-file");
    let home = home(&scratch);
    fs::create_dir_all(home.config()).unwrap();
    fs::write(home.config().join(BELL), text).unwrap();
    bell::load(&home)
}

/// Why this text is refused as such a file.
fn refused(text: &str) -> String {
    match read(text) {
        Err(FilesError::Invalid { reason, .. }) => reason,
        Err(other) => panic!("{other}"),
        Ok(_) => panic!("it was taken:\n{text}"),
    }
}

#[test]
fn without_the_file_there_is_no_bell() {
    let scratch = Scratch::new("bell-file");
    assert!(bell::load(&home(&scratch)).unwrap().is_none());
}

#[test]
fn a_file_that_names_only_the_program_rings_by_the_times_maykr_ships() {
    let file = read(CHANNEL).unwrap().expect("a file");
    let seconds = Duration::from_secs;
    let quiet = Quiet {
        from: 22 * 60 + 30,
        to: 7 * 60 + 30,
    };
    let plan = Plan {
        after: seconds(900),
        remind: seconds(3600),
        quiet,
    };
    assert_eq!((file.plan, Plan::default()), (plan, plan));
    assert_eq!(file.channel.program, Path::new("/opt/bell/push"));
    assert_eq!(file.channel.args, [""; 0]);
    assert_eq!(file.channel.patience, seconds(60));
}

#[test]
fn what_the_file_says_goes_before_what_maykr_ships() {
    let text = "after = 60\nremind = 120\nquiet = \"01:05-02:00\"\n\
                [channel]\nprogram = \"/opt/bell/push\"\n\
                args = [\"--strict\", \"two words\"]\npatience = 5\n";
    let file = read(text).unwrap().expect("a file");
    let quiet = Quiet { from: 65, to: 120 };
    assert_eq!(file.plan.after, Duration::from_secs(60));
    assert_eq!(file.plan.remind, Duration::from_secs(120));
    assert_eq!(file.plan.quiet, quiet);
    assert_eq!(file.channel.args, ["--strict", "two words"]);
    assert_eq!(file.channel.patience, Duration::from_secs(5));
}

#[test]
fn a_file_that_makes_no_sense_is_refused_and_says_what_is_wrong() {
    for (text, why) in [
        (String::new(), "channel"),
        (CHANNEL.replace("/opt/bell/", ""), "absolute"),
        (format!("{CHANNEL}patience = 0\n"), "patience"),
        (format!("{CHANNEL}token = \"x\"\n"), "token"),
        // The reminder would come before the ring it reminds of.
        (format!("remind = 900\n{CHANNEL}"), "remind"),
        (format!("quiet = \"22:30\"\n{CHANNEL}"), "quiet"),
        (format!("quiet = \"25:00-07:00\"\n{CHANNEL}"), "quiet"),
        (format!("quiet = \"07:00-07:60\"\n{CHANNEL}"), "quiet"),
        (format!("quiet = \"07:00-07:00\"\n{CHANNEL}"), "quiet"),
    ] {
        let reason = refused(&text);
        assert!(reason.contains(why), "{reason} for:\n{text}");
    }
}

#[test]
fn no_error_about_the_file_repeats_the_arguments_of_the_program() {
    for args in [
        "\"--token a-secret\"",
        "[\"--token\", [\"a-secret\"]]",
        "[\"--token\", \"a-secret\", 7]",
        "{ token = \"a-secret\" }",
        "[\"--token\", \"a-secret\"",
    ] {
        let reason = refused(&format!("{CHANNEL}args = {args}\n"));
        assert!(!reason.contains("secret"), "{reason}");
    }
}

#[test]
fn the_system_says_which_minute_of_the_day_it_is_here() {
    let minute = bell::local_minute().expect("a clock");
    assert!(minute < 24 * 60, "{minute}");
}
