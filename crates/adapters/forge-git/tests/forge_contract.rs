//! The git adapter passes the contract of the Forge facade, against a bare
//! repository in a temporary directory that plays the remote.

mod support;

maykr_testkit::forge_contract!(
    #[ignore = "full check: needs the real git"]
    || Box::new(support::ForgeLab::new())
);
