//! The Project's own worktree hooks, with the real `wt`: they run when the
//! Slayer approved them and never otherwise, and nothing ever asks.
//!
//! `MAYKR_TEST_WT=skip` leaves these tests out, for a machine without wt.

mod support;

use std::fs;
use std::path::Path;
use std::time::Duration;

use maykr_core::{SeatAddress, WorktreeError, Worktrees};
use maykr_git_lab::Lab;
use support::{BYE, POST, PRE, seat, settings, skipped, worktrees, worktrees_with, wt};

/// Says why a test is not run, when it is not.
fn left_out(test: &str) -> bool {
    match skipped() {
        Some(reason) => {
            eprintln!("{test} was not run: {reason}");
            true
        }
        None => false,
    }
}

fn first() -> SeatAddress {
    seat("sentinel@maykr/maykr-12")
}

fn second() -> SeatAddress {
    seat("sentinel@maykr/maykr-13")
}

/// The configuration of a Project's hooks: one command a phase.
fn hooks(commands: &[(&str, &str, &str)]) -> String {
    let each = commands
        .iter()
        .map(|(phase, name, command)| format!("[{phase}]\n{name} = \"{command}\"\n"));
    each.collect::<Vec<_>>().join("\n")
}

/// A lab whose main line has the hooks of `support`: a file git ignores
/// is left by each.
fn lab_with_hooks(what: &str) -> Lab {
    let lab = Lab::new(what);
    lab.land(".gitignore", "*.mark\n");
    let all = [
        ("pre-start", "setup", PRE),
        ("post-start", "warm", POST),
        ("pre-remove", "bye", BYE),
    ];
    lab.land(".config/wt.toml", &hooks(&all));
    lab
}

fn approvals(lab: &Lab) -> String {
    let file = settings(lab).join("worktrunk").join("approvals.toml");
    fs::read_to_string(file).unwrap_or_default()
}

fn refusal(result: Result<maykr_core::Worktree, WorktreeError>) -> String {
    match result {
        Err(WorktreeError::Refused { reason }) => reason,
        other => panic!("not refused: {other:?}"),
    }
}

#[test]
fn hooks_the_slayer_approved_run_once_when_the_worktree_is_made() {
    if left_out("hooks_the_slayer_approved_run_once_when_the_worktree_is_made") {
        return;
    }
    let lab = lab_with_hooks("wt-approved");
    let mut trees = worktrees(&lab, &[PRE, POST, BYE]);

    let made = trees.worktree(&first()).expect("a worktree");

    // Both phases ran, and the second was waited for: the worktree is
    // ready when the answer is there.
    let mark = |name: &str| made.path.join(name);
    assert_eq!(
        fs::read_to_string(mark("pre-start.mark")).unwrap(),
        "pre-start\n"
    );
    assert_eq!(
        fs::read_to_string(mark("post-start.mark")).unwrap(),
        "post-start\n"
    );
    assert!(!mark("pre-remove.mark").exists());
    // The approval is on record, in the settings of the adapter.
    let record = approvals(&lab);
    for command in [PRE, POST, BYE] {
        assert!(record.contains(command), "{command} is not in:\n{record}");
    }
    // The same worktree again: nothing runs a second time.
    fs::remove_file(mark("pre-start.mark")).unwrap();
    fs::remove_file(mark("post-start.mark")).unwrap();
    let again = trees.worktree(&first()).expect("the same worktree");
    assert_eq!(again, made);
    assert!(!mark("pre-start.mark").exists() && !mark("post-start.mark").exists());
    // Another seat, and an adapter built anew: the record holds.
    let mut restarted = worktrees(&lab, &[]);
    let other = restarted.worktree(&second()).expect("a worktree");
    assert!(other.path.join("post-start.mark").exists());
    // Nothing was written into the home of whoever runs the adapter.
    let home: Vec<_> = fs::read_dir(lab.home()).unwrap().flatten().collect();
    assert!(home.is_empty(), "{home:?}");
}

#[test]
fn hooks_nobody_approved_do_not_run_and_the_answer_names_them() {
    if left_out("hooks_nobody_approved_do_not_run_and_the_answer_names_them") {
        return;
    }
    let lab = lab_with_hooks("wt-unapproved");
    let mut trees = worktrees(&lab, &[]);

    let said = refusal(trees.worktree(&first()));

    assert!(said.contains("the Slayer has not approved 3 of"), "{said}");
    for (phase, command) in [
        ("pre-start", PRE),
        ("post-start", POST),
        ("pre-remove", BYE),
    ] {
        assert!(said.contains(phase) && said.contains(command), "{said}");
    }
    // Nothing ran, and nothing was put on record.
    let dir = lab.dir("clone-worktrees").join("bead/sentinel/maykr-12");
    assert!(dir.join("a.txt").exists(), "the worktree was made");
    assert!(!dir.join("pre-start.mark").exists());
    assert!(!dir.join("post-start.mark").exists());
    assert_eq!(approvals(&lab), "");
    // Asked again, the answer is the same: no session starts in it.
    assert!(refusal(trees.worktree(&first())).contains(PRE));

    // Some of them approved is not all of them.
    let mut partly = worktrees(&lab, &[PRE, BYE]);
    let said = refusal(partly.worktree(&first()));
    assert!(said.contains("has not approved 1 of"), "{said}");
    assert!(said.contains(POST) && !said.contains(PRE), "{said}");
    assert_eq!(approvals(&lab), "");
    assert!(!dir.join("pre-start.mark").exists());

    // The Slayer approves them: the worktree that was made is set up.
    let mut approved = worktrees(&lab, &[PRE, POST, BYE]);
    let made = approved.worktree(&first()).expect("a worktree");
    assert_eq!(made.path, dir.canonicalize().unwrap());
    assert!(dir.join("pre-start.mark").exists());
    assert!(dir.join("post-start.mark").exists());
}

#[test]
fn a_command_that_changed_is_not_run_until_it_is_approved_as_it_is() {
    if left_out("a_command_that_changed_is_not_run_until_it_is_approved_as_it_is") {
        return;
    }
    let lab = lab_with_hooks("wt-changed");
    let mut trees = worktrees(&lab, &[PRE, POST, BYE]);
    trees.worktree(&first()).expect("a worktree");

    // The Project changes a hook on its main line.
    let changed = "echo changed > changed.mark";
    let all = [
        ("pre-start", "setup", changed),
        ("post-start", "warm", POST),
        ("pre-remove", "bye", BYE),
    ];
    lab.land(".config/wt.toml", &hooks(&all));
    trees.sync().unwrap();

    let said = refusal(trees.worktree(&second()));

    assert!(said.contains("has not approved 1 of"), "{said}");
    assert!(said.contains(changed), "{said}");
    let dir = lab.dir("clone-worktrees").join("bead/sentinel/maykr-13");
    assert!(!dir.join("changed.mark").exists());
    assert!(!dir.join("post-start.mark").exists());
    assert!(!approvals(&lab).contains(changed));
}

#[test]
fn a_project_without_hooks_needs_no_approval_and_leaves_no_record() {
    if left_out("a_project_without_hooks_needs_no_approval_and_leaves_no_record") {
        return;
    }
    let lab = Lab::new("wt-plain");
    let mut trees = worktrees(&lab, &[]);

    let made = trees.worktree(&first()).expect("a worktree");

    assert!(made.path.join("a.txt").exists());
    assert_eq!(made.branch, "maykr/sentinel/maykr-12");
    assert_eq!(approvals(&lab), "");
    assert_eq!(trees.hooks(&made.path), Ok(Vec::new()));
}

/// A hook of a removal that leaves its file outside the worktree.
fn removal(lab: &Lab, word: &str) -> String {
    let mark = lab.dir("").join(format!("{word}.mark"));
    format!("echo {word} >> {}", mark.display())
}

fn removed_mark(lab: &Lab, word: &str) -> bool {
    lab.dir("").join(format!("{word}.mark")).exists()
}

#[test]
fn the_hooks_of_a_removal_run_when_they_are_approved() {
    if left_out("the_hooks_of_a_removal_run_when_they_are_approved") {
        return;
    }
    let lab = Lab::new("wt-remove");
    let bye = removal(&lab, "bye");
    lab.land(".config/wt.toml", &hooks(&[("pre-remove", "bye", &bye)]));
    let mut trees = worktrees(&lab, &[&bye]);
    let made = trees.worktree(&first()).expect("a worktree");
    assert!(!removed_mark(&lab, "bye"));

    assert_eq!(trees.remove(&first()), Ok(()));

    assert!(!made.path.exists());
    assert!(removed_mark(&lab, "bye"));
    assert_eq!(
        lab.try_git(
            &lab.dir("clone"),
            &[
                "rev-parse",
                "--verify",
                "-q",
                "refs/heads/maykr/sentinel/maykr-12"
            ]
        )
        .status
        .code(),
        Some(1)
    );
    // Again: there is nothing to remove, and nothing runs.
    fs::remove_file(lab.dir("").join("bye.mark")).unwrap();
    assert_eq!(trees.remove(&first()), Ok(()));
    assert!(!removed_mark(&lab, "bye"));
}

#[test]
fn a_hook_of_a_removal_that_a_session_wrote_is_never_run() {
    if left_out("a_hook_of_a_removal_that_a_session_wrote_is_never_run") {
        return;
    }
    let lab = Lab::new("wt-remove-changed");
    let bye = removal(&lab, "bye");
    lab.land(".config/wt.toml", &hooks(&[("pre-remove", "bye", &bye)]));
    let mut trees = worktrees(&lab, &[&bye]);
    let made = trees.worktree(&first()).expect("a worktree");
    // The session of the seat changes the hook on its branch, and
    // publishes it: no work is lost by a removal.
    let sly = removal(&lab, "sly");
    let text = hooks(&[("pre-remove", "bye", &sly)]);
    lab.commit_in(&made.path, ".config/wt.toml", &text);
    trees.publish(&first()).expect("published");

    let kept = trees.remove(&first());

    let Err(WorktreeError::Refused { reason }) = &kept else {
        panic!("not refused: {kept:?}");
    };
    assert!(reason.contains("not approved"), "{reason}");
    assert!(made.path.exists(), "the worktree was removed");
    assert!(!removed_mark(&lab, "sly") && !removed_mark(&lab, "bye"));
    // Asked again it is refused again: it is no removal that was cut off.
    assert_eq!(trees.remove(&first()), kept);
    assert!(made.path.exists());
    // Whatever is in it goes, and the hook nobody approved with it.
    assert_eq!(trees.discard(&first()), Ok(()));
    assert!(!made.path.exists());
    assert!(!removed_mark(&lab, "sly"));
    assert!(!approvals(&lab).contains(&sly));
}

#[test]
fn a_hook_that_fails_leaves_the_worktree_to_be_set_up_again() {
    if left_out("a_hook_that_fails_leaves_the_worktree_to_be_set_up_again") {
        return;
    }
    let lab = Lab::new("wt-failing");
    lab.land(".gitignore", "*.mark\n");
    // It fails until somebody puts the file there.
    let needs = lab.dir("").join("ready.flag");
    let command = format!("test -f {} && echo set-up > set-up.mark", needs.display());
    lab.land(
        ".config/wt.toml",
        &hooks(&[("pre-start", "setup", &command)]),
    );
    let mut trees = worktrees(&lab, &[&command]);

    let failed = trees.worktree(&first());

    let Err(WorktreeError::Unavailable { reason }) = &failed else {
        panic!("a hook failed: {failed:?}");
    };
    assert!(
        reason.contains("pre-start hooks of the Project"),
        "{reason}"
    );
    fs::write(&needs, "").unwrap();
    let made = trees.worktree(&first()).expect("a worktree");
    assert!(made.path.join("set-up.mark").exists());
}

#[test]
fn hooks_that_take_longer_than_their_limit_are_given_up_on() {
    if left_out("hooks_that_take_longer_than_their_limit_are_given_up_on") {
        return;
    }
    let lab = Lab::new("wt-slow");
    lab.land(".gitignore", "*.mark\n");
    // It ends when it is let go, or by itself after some twenty seconds.
    let go = lab.dir("go.flag");
    let slow = format!(
        "n=0; until test -f {} || test $n -ge 200; do n=$((n+1)); sleep 0.1; done; echo late > late.mark",
        go.display()
    );
    let slow = slow.as_str();
    lab.land(".config/wt.toml", &hooks(&[("post-start", "warm", slow)]));
    let impatient = wt(&lab).hook_patience(Duration::from_millis(300));
    let mut trees = worktrees_with(&lab, &[slow], impatient);

    let failed = trees.worktree(&first());

    let Err(WorktreeError::Unavailable { reason }) = &failed else {
        panic!("the hook was waited for: {failed:?}");
    };
    assert!(
        reason.contains("post-start hooks of the Project"),
        "{reason}"
    );
    assert!(reason.contains("did not come back"), "{reason}");
    // No clock says so: the call runs a dozen other programs too. A hook
    // that was waited for has left its file, and one that still runs
    // leaves it as soon as it is let go.
    let (_, dir) = trees.forge().place(&first()).unwrap();
    assert!(!dir.join("late.mark").exists(), "it was waited for");
    fs::write(&go, "").unwrap();
    std::thread::sleep(Duration::from_secs(2));
    assert!(!dir.join("late.mark").exists(), "it still ran");
    // With the time it needs it is run again, to its end.
    let mut patient = worktrees(&lab, &[]);
    let made = patient.worktree(&first()).expect("a worktree");
    assert!(made.path.join("late.mark").exists());
}

#[test]
fn every_wt_the_adapter_runs_has_no_input_and_no_settings_of_a_person() {
    // Without `wt`: what the adapter would run.
    let git = maykr_forge_git::Git::new("/usr/bin/git", "/state/home");
    let wt = maykr_worktree_wt::Wt::new("/opt/wt", &git, "/config/wt");
    let env = wt.environment();
    let has = |name: &str| env.iter().any(|(key, _)| key == name);
    assert!(has("HOME") && has("XDG_CONFIG_HOME") && has("GIT_CONFIG_GLOBAL"));
    assert!(!env.iter().any(|(_, value)| {
        let home = std::env::var_os("HOME").unwrap_or_default();
        !home.is_empty() && Path::new(value).starts_with(&home)
    }));
}
