//! The worktrunk adapter passes the contract of the Worktrees facade with
//! the real `wt`: on a clone the adapter made (no main checkout), on one
//! that has a main checkout, and on a Project whose repository has hooks.
//!
//! `MAYKR_TEST_WT=skip` leaves these tests out, for a machine without wt.

mod support;

use maykr_testkit::worktrees_contract::WorktreesBench;
use support::skipped;

mod a_clone_the_adapter_made {
    maykr_testkit::worktrees_contract!(
        #[ignore = "full check: needs the real wt"]
        || Box::new(super::support::WtLab::new()),
        unless super::skipped
    );
}

mod a_clone_with_a_main_checkout {
    maykr_testkit::worktrees_contract!(
        #[ignore = "full check: needs the real wt"]
        || Box::new(super::support::WtLab::with_main_checkout()),
        unless super::skipped
    );
}

mod a_project_with_approved_hooks {
    maykr_testkit::worktrees_contract!(
        #[ignore = "full check: needs the real wt"]
        || Box::new(super::support::WtLab::with_hooks()),
        unless super::skipped
    );
}

#[test]
#[ignore = "full check: needs the real wt"]
fn a_removal_that_was_cut_off_leaves_no_file_behind_when_it_is_finished() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut lab = support::WtLab::new();
    let seat = lab.seat();
    let path = lab.worktrees().worktree(&seat).unwrap().path;
    lab.half_remove(&seat);
    assert!(path.exists());

    assert_eq!(lab.worktrees().remove(&seat), Ok(()));

    assert!(!path.exists());
}
