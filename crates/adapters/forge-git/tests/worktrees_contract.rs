//! The git adapter passes the contract of the Worktrees facade, on a clone
//! it made itself (no main checkout) and on one that has a main checkout.

mod support;

mod a_clone_the_adapter_made {
    maykr_testkit::worktrees_contract!(
        #[ignore = "full check: needs the real git"]
        || Box::new(super::support::WorktreesLab::new())
    );
}

mod a_clone_with_a_main_checkout {
    maykr_testkit::worktrees_contract!(
        #[ignore = "full check: needs the real git"]
        || Box::new(super::support::WorktreesLab::with_main_checkout())
    );
}
