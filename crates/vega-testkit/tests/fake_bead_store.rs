//! The in-memory work store passes the contract of the Bead facade.

use vega_testkit::FakeBeadStore;

vega_testkit::bead_store_contract!(|| Box::new(FakeBeadStore::new()));
