//! The in-memory harness passes the contract of the Harness facade.

use vega_core::Harness;
use vega_core::harness::HarnessError;
use vega_testkit::harness_contract::{HarnessBench, ask};
use vega_testkit::{FakeHarness, FakeHarnessBench};

vega_testkit::harness_contract!(|| Box::new(FakeHarnessBench::new()));

#[test]
fn a_test_makes_the_fake_refuse_every_plan() {
    let mut bench = FakeHarnessBench::new();
    let ask = ask(&mut bench);
    let mut harness = FakeHarness::new();
    assert!(harness.plan(&ask).is_ok());

    harness.refuse("the test says so");

    let reason = "the test says so".to_owned();
    assert_eq!(harness.plan(&ask), Err(HarnessError::Refused { reason }));
    assert_eq!(bench.session_dir().file_name().unwrap(), "2");
}
