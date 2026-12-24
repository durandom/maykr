//! The in-memory terminals pass the contract of the Terminals facade.

use maykr_testkit::FakeTerminalsBench;

maykr_testkit::terminals_contract!(|| Box::new(FakeTerminalsBench::new()));
