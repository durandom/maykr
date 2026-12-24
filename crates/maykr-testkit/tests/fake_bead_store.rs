//! The in-memory work store passes the contract of the Bead facade.

use maykr_testkit::FakeBeadStore;

maykr_testkit::bead_store_contract!(|| Box::new(FakeBeadStore::new()));
