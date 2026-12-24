//! A command that takes longer than its limit is ended with everything it
//! started.

use std::process::Command;
use std::time::Duration;

use maykr_forge_git::run_bounded;
use maykr_git_lab::Scratch;

#[test]
fn a_command_that_is_given_up_on_leaves_nothing_running() {
    let scratch = Scratch::new("bounded");
    // A program that waits for a program of its own, as wt for a hook.
    let script = "(until test -f go; do sleep 0.1; done; echo late > late) & wait";
    let mut command = Command::new("/bin/sh");
    command.args(["-c", script]).current_dir(scratch.path());

    let refused = run_bounded(&mut command, Duration::from_millis(500), "sh").unwrap_err();

    assert!(refused.reason.contains("did not come back"), "{refused:?}");
    std::fs::write(scratch.path().join("go"), "").unwrap();
    std::thread::sleep(Duration::from_secs(1));
    assert!(!scratch.path().join("late").exists(), "it still ran");
}
