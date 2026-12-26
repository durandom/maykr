//! A program that is given up on is gone, with all it started; and the
//! limit of a job holds for every program in it.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use maykr_bounded::{Failure, Job, Limit, end_group, run, signal};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let nth = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("v2-bounded-{}-{nth}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn sh(&self, script: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]).current_dir(&self.0);
        command
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A script that never stops starting children, each of which would live
/// for a long time. A single signal misses the one that is being started.
const STARTS_CHILDREN: &str = "echo $$ > group
i=0
while [ $i -lt 400 ]; do sleep 600 & i=$((i+1)); done
wait";

fn number_in(file: &Path) -> u32 {
    std::fs::read_to_string(file)
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

#[test]
#[ignore = "full check: starts hundreds of processes"]
fn what_is_given_up_on_is_gone_however_many_children_it_is_starting() {
    // The moment it is cut off is another one each time.
    for wait in [40, 55, 70, 85, 100, 115, 130, 145] {
        let scratch = Scratch::new();
        let limit = Limit::Own(Duration::from_millis(wait));
        let ran = run(&mut scratch.sh(STARTS_CHILDREN), None, limit);
        assert!(matches!(ran, Err(Failure::GaveUp(_))), "{ran:?}");
        let Ok(group) = std::fs::read_to_string(scratch.0.join("group")) else {
            continue; // It never got to say its number.
        };
        let Ok(group) = group.trim().parse() else {
            continue;
        };
        assert!(!signal(group, "0"), "a process of group {group} lives on");
    }
}

#[test]
#[ignore = "full check: starts hundreds of processes"]
fn a_group_is_ended_until_it_is_empty() {
    use std::os::unix::process::CommandExt;
    let scratch = Scratch::new();
    let mut child = scratch
        .sh(STARTS_CHILDREN)
        .stdin(Stdio::null())
        .process_group(0)
        .spawn()
        .unwrap();
    while !scratch.0.join("group").exists() {
        std::thread::sleep(Duration::from_millis(5));
    }
    // Reaped as it dies, as a daemon's own child would be.
    let waits = std::thread::spawn(move || child.wait());
    std::thread::sleep(Duration::from_millis(30));
    let group = number_in(&scratch.0.join("group"));
    end_group(group);
    assert!(!signal(group, "0"));
    let _ = waits.join();
}

#[test]
fn output_that_is_held_open_by_what_was_left_behind_holds_up_nobody() {
    let scratch = Scratch::new();
    // The program ends at once; its child holds the output.
    let script = "echo $$ > group; sleep 600 & echo $! > child; echo done";
    let ran = run(
        &mut scratch.sh(script),
        None,
        Limit::Own(Duration::from_secs(1)),
    );
    assert!(matches!(ran, Err(Failure::GaveUp(_))), "{ran:?}");
    assert!(!signal(number_in(&scratch.0.join("group")), "0"));
    // Asked for by its own number too: without a group of its own there is
    // no group to be empty. The system may take a moment to forget it.
    let child = number_in(&scratch.0.join("child")).to_string();
    let lives = || {
        let mut asked = Command::new("/bin/kill");
        let asked = asked.args(["-0", &child]).stderr(Stdio::null()).status();
        asked.unwrap().success()
    };
    let asked = Instant::now();
    while lives() {
        assert!(asked.elapsed() < Duration::from_secs(60), "{child} lives");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn an_answer_is_the_code_and_the_output_and_the_input_arrives() {
    let scratch = Scratch::new();
    let text = "x".repeat(300_000);
    let mut command = scratch.sh("cat; echo no >&2; exit 7");
    let ran = run(
        &mut command,
        Some(text.clone().into_bytes()),
        Limit::Own(Duration::from_secs(60)),
    );
    let ran = ran.unwrap();
    assert_eq!((ran.code, ran.stderr.as_str()), (Some(7), "no\n"));
    assert_eq!(ran.stdout, text);
    let missing = run(
        &mut Command::new("/nowhere/tool"),
        None,
        Limit::Own(Duration::from_secs(60)),
    );
    assert!(matches!(missing, Err(Failure::NotRun(_))));
}

#[test]
fn a_program_gets_no_more_than_what_is_left_of_its_job() {
    let scratch = Scratch::new();
    assert_eq!((Job::left(), Job::elapsed()), (None, Duration::ZERO));
    let begun = Instant::now();
    {
        let _job = Job::begin(Duration::from_millis(100));
        // One inside the other ends with the outer one.
        let _inner = Job::begin(Duration::from_secs(600));
        assert!(Job::left().unwrap() <= Duration::from_millis(100));
        std::thread::sleep(Duration::from_millis(20));
        assert!(Job::elapsed() >= Duration::from_millis(20));
        let long = Limit::InJob(Duration::from_secs(600));
        let ran = run(&mut scratch.sh("sleep 600"), None, long);
        assert!(matches!(ran, Err(Failure::GaveUp(_))), "{ran:?}");
        // Nothing is left: what comes after is not even started.
        let ran = run(&mut scratch.sh("touch ran"), None, long);
        assert!(matches!(ran, Err(Failure::GaveUp(_))), "{ran:?}");
        assert!(!scratch.0.join("ran").exists());
        // But for what has a limit of its own.
        let own = Limit::Own(Duration::from_secs(600));
        assert!(run(&mut scratch.sh("touch ran"), None, own).is_ok());
    }
    assert_eq!(Job::left(), None);
    assert!(begun.elapsed() < Duration::from_secs(300));
}
