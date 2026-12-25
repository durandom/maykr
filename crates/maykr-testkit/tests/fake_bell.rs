//! The fake bell passes the contract of the facade.

use maykr_core::{Bell, BellError, Ring};
use maykr_testkit::FakeBell;
use maykr_testkit::bell_contract::BellBench;

struct Bench(FakeBell);

impl BellBench for Bench {
    fn bell(&mut self) -> &mut dyn Bell {
        &mut self.0
    }

    fn arrived(&self) -> Vec<Ring> {
        self.0.arrived()
    }

    fn refuse(&mut self) {
        let reason = "the test takes no ring".to_owned();
        self.0.fail_with(Some(BellError::Refused { reason }));
    }

    fn cut_off(&mut self) {
        let reason = "the test cut it off".to_owned();
        self.0.fail_with(Some(BellError::Unreachable { reason }));
    }
}

maykr_testkit::bell_contract!(|| Box::new(Bench(FakeBell::new())));

#[test]
fn a_second_handle_is_the_same_bell_and_counts_every_try() {
    let bell = FakeBell::new();
    let mut held = bell.clone();
    let ring = Ring {
        title: "A decision waits".to_owned(),
        text: "Which one?".to_owned(),
    };
    let reason = "the test cut it off".to_owned();
    bell.fail_with(Some(BellError::Unreachable { reason }));
    assert!(held.ring(&ring).is_err());
    bell.fail_with(None);
    assert_eq!(held.ring(&ring), Ok(()));
    assert_eq!((bell.tried(), bell.arrived()), (2, vec![ring]));
}
