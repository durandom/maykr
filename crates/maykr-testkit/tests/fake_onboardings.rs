//! The fake records of the onboarding sessions pass the contract of the
//! facade.

use maykr_core::onboarding::Onboardings;
use maykr_testkit::FakeOnboardings;
use maykr_testkit::onboardings_contract::record;

maykr_testkit::onboardings_contract!(|| Box::new(FakeOnboardings::new()));

#[test]
fn a_place_that_fails_keeps_nothing_and_says_why() {
    let mut kept = FakeOnboardings::new();
    kept.put(&record("widget")).expect("it is kept");
    kept.fail_with(Some("the disk is full"));

    assert_eq!(
        kept.put(&record("gadget")),
        Err("the disk is full".to_owned())
    );
    assert_eq!(kept.list(), Err("the disk is full".to_owned()));

    kept.fail_with(None);
    assert_eq!(kept.list(), Ok(vec![record("widget")]));
}
