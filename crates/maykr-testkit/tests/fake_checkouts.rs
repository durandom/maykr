//! The fake look passes the contract of the facade.

use maykr_core::ArenaName;
use maykr_core::checkout::{Checkouts, LookError};
use maykr_testkit::{FakeCheckouts, FakeCheckoutsBench, Made};

maykr_testkit::checkouts_contract!(|| Box::new(FakeCheckoutsBench::new()));

fn arena(name: &str) -> ArenaName {
    name.parse().expect("an arena")
}

#[test]
fn a_second_handle_is_the_same_ground_and_counts_every_look() {
    let checkouts = FakeCheckouts::new();
    let held = checkouts.clone();
    let near = arena("near");
    checkouts.arena(&near, "/home/tester");
    checkouts.make(
        &near,
        Made {
            dir: "work/widget".to_owned(),
            ..Made::default()
        },
    );

    assert!(held.look(&near, "~/work/widget").is_ok());
    assert!(held.look(&near, "~/nothing").is_err());

    assert_eq!(checkouts.looks(), 2);
}

#[test]
fn a_repository_lies_on_its_arena_and_on_no_other() {
    let checkouts = FakeCheckouts::new();
    let (near, other) = (arena("near"), arena("other"));
    checkouts.arena(&near, "/home/tester");
    checkouts.arena(&other, "/home/tester");
    checkouts.make(
        &near,
        Made {
            dir: "work/widget".to_owned(),
            ..Made::default()
        },
    );

    let elsewhere = checkouts.look(&other, "/home/tester/work/widget");

    assert!(
        matches!(elsewhere, Err(LookError::Nothing { .. })),
        "{elsewhere:?}"
    );
    // An arena the fake was never told of cannot be asked.
    let unknown = checkouts.look(&arena("nowhere"), "/home/tester");
    assert!(
        matches!(unknown, Err(LookError::Unreachable { .. })),
        "{unknown:?}"
    );
}
