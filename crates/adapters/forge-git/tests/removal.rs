//! A removal that was cut off, wherever it stopped, is finished by whoever
//! asks for the worktree next, and what a person left behind is not taken
//! for one.

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use maykr_core::{WorktreeError, Worktrees};
use maykr_forge_git::{Git, GitForge};
use maykr_git_lab::Lab;
use support::{config, forge, seat};

const BRANCH: &str = "refs/heads/maykr/sentinel/maykr-12";

/// A lab with the published worktree of a seat, and a clone whose `git`
/// dies in the middle of `worktree remove`: a file is gone, the rest is
/// there.
fn dying(name: &str) -> (Lab, GitForge, PathBuf) {
    let lab = Lab::new(name);
    let mut whole = forge(&lab);
    let seat = seat("sentinel@maykr/maykr-12");
    let tree = whole.worktree(&seat).unwrap();
    lab.commit_in(&tree.path, "work.txt", "work\n");
    whole.publish(&seat).unwrap();

    let program = lab.dir("dying-git");
    let real = lab.program().display();
    let script = format!(
        "#!/bin/sh\ncase \"$*\" in\n*'worktree remove'*)\n  rm '{}'\n  exit 137 ;;\nesac\n\
         exec '{real}' \"$@\"\n",
        tree.path.join("work.txt").display()
    );
    fs::write(&program, script).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let mut config = config(&lab, "clone");
    config.git = Git::new(&program, lab.home());
    let dying = GitForge::open(config).unwrap();
    (lab, dying, tree.path)
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_removal_git_died_in_is_finished_by_the_next_call() {
    let (lab, mut dying, path) = dying("dying");
    let seat = seat("sentinel@maykr/maykr-12");
    let died = dying.remove(&seat);
    assert!(
        matches!(died, Err(WorktreeError::Unavailable { .. })),
        "{died:?}"
    );
    assert!(path.exists() && !path.join("work.txt").exists());

    // The daemon comes back, with a git that lives.
    let mut back = GitForge::open(config(&lab, "clone")).unwrap();
    assert_eq!(back.remove(&seat), Ok(()));

    assert!(!path.exists());
    assert_eq!(back.repo().commit(BRANCH).unwrap(), None);
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_removal_cut_off_after_the_worktree_went_takes_the_branch_as_well() {
    let lab = Lab::new("branch-left");
    let mut forge = forge(&lab);
    let seat = seat("sentinel@maykr/maykr-12");
    let tree = forge.worktree(&seat).unwrap();
    forge.begin_removal(&seat).unwrap();
    let path = tree.path.to_str().unwrap();
    lab.git(
        &config(&lab, "clone").clone,
        &["worktree", "remove", "--force", path],
    );
    assert!(forge.repo().commit(BRANCH).unwrap().is_some());

    assert_eq!(forge.remove(&seat), Ok(()));

    assert_eq!(forge.repo().commit(BRANCH).unwrap(), None);
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_directory_of_somebody_else_is_no_removal_that_was_cut_off() {
    let lab = Lab::new("not-ours");
    let mut forge = forge(&lab);
    let seat = seat("sentinel@maykr/maykr-12");
    let path = forge.worktree(&seat).unwrap().path;
    forge.remove(&seat).unwrap();
    // The removal is over: what lies there later is not the adapter's.
    fs::create_dir_all(&path).unwrap();
    fs::write(path.join("mine.txt"), "mine\n").unwrap();

    assert_eq!(forge.remove(&seat), Ok(()));
    assert!(path.join("mine.txt").exists());
    let refused = forge.worktree(&seat);
    assert!(
        matches!(refused, Err(WorktreeError::Refused { .. })),
        "{refused:?}"
    );
}
