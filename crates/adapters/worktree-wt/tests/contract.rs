//! The worktrunk adapter passes the contract of the Worktrees facade with
//! the real `wt`: on a clone the adapter made (no main checkout), on one
//! that has a main checkout, and on a Project whose repository has hooks.
//!
//! `VEGA_TEST_WT=skip` leaves these tests out, for a machine without wt.

mod support;

use support::skipped;

mod a_clone_the_adapter_made {
    vega_testkit::worktrees_contract!(
        || Box::new(super::support::WtLab::new()),
        unless super::skipped
    );
}

mod a_clone_with_a_main_checkout {
    vega_testkit::worktrees_contract!(
        || Box::new(super::support::WtLab::with_main_checkout()),
        unless super::skipped
    );
}

mod a_project_with_approved_hooks {
    vega_testkit::worktrees_contract!(
        || Box::new(super::support::WtLab::with_hooks()),
        unless super::skipped
    );
}
