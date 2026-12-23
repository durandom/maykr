//! In-memory fakes and contract test suites for the facades in `vega-core`.
//!
//! A fake and its real adapter pass the same contract tests. See `MANIFEST.md`.

pub mod bead_contract;
mod crash;
mod fake_bead_store;
mod fake_forge;
mod fake_gate;
mod fake_ledger;
mod fake_mux;
pub mod forge_contract;
pub mod gate_contract;
pub mod ledger_contract;
pub mod mux_contract;
mod shared_bead_store;

pub use crash::{Crash, Crashed};
pub use fake_bead_store::FakeBeadStore;
pub use fake_forge::{FakeForge, FakeForgeBench};
pub use fake_gate::{FakeGate, FakeGateBench};
pub use fake_ledger::FakeLedger;
pub use fake_mux::{FakeMux, FakeMuxBench};
pub use shared_bead_store::SharedBeadStore;
