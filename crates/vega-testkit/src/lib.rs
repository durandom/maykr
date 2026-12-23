//! In-memory fakes and contract test suites for the facades in `vega-core`.
//!
//! A fake and its real adapter pass the same contract tests. See `MANIFEST.md`.

pub mod bead_contract;
mod fake_bead_store;

pub use fake_bead_store::FakeBeadStore;
