//! The in-memory clone passes the contract of the Worktrees facade, and
//! gives a test the handles a real clone has no verbs for.

use maykr_core::{SeatAddress, WorktreeError, Worktrees};
use maykr_testkit::{FakeWorktrees, FakeWorktreesBench};

maykr_testkit::worktrees_contract!(|| Box::new(FakeWorktreesBench::new()));

fn seat() -> SeatAddress {
    "sentinel@maykr/maykr-12".parse().expect("a seat address")
}

#[test]
fn a_clone_is_a_handle_to_the_same_repository() {
    let mut clone = FakeWorktrees::new();
    let handle = clone.clone();
    clone.worktree(&seat()).unwrap();

    let commit = handle.commit(&seat());

    assert_eq!(clone.ahead(&seat()), Ok(vec![commit]));
}

#[test]
fn a_test_sees_what_the_remote_has_whether_the_clone_saw_it_or_not() {
    let mut clone = FakeWorktrees::new();
    clone.worktree(&seat()).unwrap();
    let commit = clone.commit(&seat());
    assert_eq!(clone.on_remote(&seat()), None);

    clone.publish(&seat()).unwrap();

    assert_eq!(clone.on_remote(&seat()), Some(commit));
}

#[test]
fn a_remote_that_is_back_takes_what_was_held_up() {
    let mut clone = FakeWorktrees::new();
    clone.worktree(&seat()).unwrap();
    let commit = clone.commit(&seat());
    clone.make_unavailable();
    let cut = clone.publish(&seat());
    assert!(matches!(cut, Err(WorktreeError::Unavailable { .. })));

    clone.make_available();

    assert_eq!(clone.publish(&seat()), Ok(commit));
}
