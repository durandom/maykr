//! The in-memory harness passes the contract of the Harness facade and
//! the contract of the managed configuration of a harness.

use vega_core::harness::HarnessError;
use vega_core::harness_config::{ConfigError, Host};
use vega_core::{Harness, HarnessConfig};
use vega_testkit::harness_config_contract::ConfigBench;
use vega_testkit::harness_contract::{HarnessBench, ask};
use vega_testkit::{FakeHarness, FakeHarnessBench};

vega_testkit::harness_contract!(|| Box::new(FakeHarnessBench::new()));

mod configuration {
    use vega_testkit::FakeHarnessBench;

    vega_testkit::harness_config_contract!(|| Box::new(FakeHarnessBench::new()));
}

#[test]
fn a_test_makes_the_fake_refuse_every_plan() {
    let mut bench = FakeHarnessBench::new();
    let ask = ask(&mut bench);
    let mut harness = FakeHarness::new();
    assert!(harness.plan(&ask).is_ok());

    harness.refuse("the test says so");

    let reason = "the test says so".to_owned();
    assert_eq!(harness.plan(&ask), Err(HarnessError::Refused { reason }));
    assert_eq!(
        HarnessBench::session_dir(&mut bench).file_name().unwrap(),
        "2"
    );
}

#[test]
fn a_test_makes_the_fake_take_no_trust_and_sees_what_it_trusts() {
    let mut bench = FakeHarnessBench::new();
    let (host, dir) = (bench.host(), bench.work_dir());
    let harness = FakeHarness::new();
    // A clone is a second handle to the same hosts.
    let seen = harness.clone();

    harness.trust(&host, &dir).unwrap();
    assert_eq!(seen.trusted(&host), std::slice::from_ref(&dir));

    let other = Host {
        home: "/fake/home/other".into(),
    };
    seen.distrust(&other);
    let refused = harness.trust(&other, &dir).unwrap_err();
    assert!(
        matches!(refused, ConfigError::NotWritten { .. }),
        "{refused:?}"
    );
    assert_eq!(seen.trusted(&other), Vec::<std::path::PathBuf>::new());
}
