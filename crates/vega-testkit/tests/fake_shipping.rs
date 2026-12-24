//! The fake backup target passes the contract of the facade.

use vega_testkit::FakeShippingBench;

vega_testkit::shipping_contract!(|| Box::new(FakeShippingBench::new()));
