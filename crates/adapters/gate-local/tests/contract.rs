//! The local gate passes the contract of the Gate facade, with a real
//! check in a real working tree of a throwaway repository.

mod support;

maykr_testkit::gate_contract!(|| Box::new(support::GateLab::new()));
