//! The fake backup target passes the contract of the facade.

use maykr_testkit::FakeShippingBench;

maykr_testkit::shipping_contract!(|| Box::new(FakeShippingBench::new()));
