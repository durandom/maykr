//! In-memory fakes and contract test suites for the facades in `maykr-core`
//! and `maykr-api`.
//!
//! A fake and its real adapter pass the same contract tests. See `MANIFEST.md`.

pub mod bead_contract;
mod crash;
mod fake_bead_store;
mod fake_forge;
mod fake_forge_tokens;
mod fake_gate;
mod fake_harness;
mod fake_ledger;
mod fake_mux;
mod fake_projects;
mod fake_proof;
mod fake_tokens;
mod fake_worktrees;
pub mod forge_contract;
pub mod forge_tokens_contract;
pub mod gate_contract;
pub mod harness_config_contract;
pub mod harness_contract;
pub mod ledger_contract;
pub mod mux_contract;
mod shared_bead_store;
pub mod tokens_contract;
pub mod transport_contract;
pub mod worktrees_contract;

mod not_run;
pub use not_run::not_run;

// Stand-ins for a program, on the disk.
mod program;
pub use program::{copy_program, put_program};

pub use crash::{Crash, Crashed};
pub use fake_bead_store::FakeBeadStore;
pub use fake_forge::{FakeForge, FakeForgeBench, REFUSED_BECAUSE};
pub use fake_forge_tokens::{FakeForgeTokens, FakeForgeTokensBench};
pub use fake_gate::{FakeGate, FakeGateBench};
pub use fake_harness::{FakeHarness, FakeHarnessBench};
pub use fake_ledger::FakeLedger;
pub use fake_mux::{FakeMux, FakeMuxBench, Interference, Look};
pub use fake_projects::FakeProjects;
pub use fake_proof::FakeProof;
pub use fake_tokens::FakeTokens;
pub use fake_worktrees::{FakeWorktrees, FakeWorktreesBench, branch_of};
pub use shared_bead_store::SharedBeadStore;

// The tools an adapter drives, and the commands that put them on a host.
mod fake_tool;
pub mod tool_contract;

pub use fake_tool::{FakeArenaExec, FakeBackup, FakeTool, FakeToolBench, StepLog, ran, ran_failed};

// An Arena that is not the daemon's host, and what every way to run a
// command on one must do.
pub mod arena_exec_contract;
mod far_arena;

pub use far_arena::FarArena;

// Where a copy of the work goes that must outlive the host.
mod fake_shipping;
pub mod shipping_contract;

pub use fake_shipping::{FakeShipping, FakeShippingBench};

// Terminals the daemon did not start: where the Slayer took a seat by hand.
mod fake_terminals;
pub mod terminals_contract;

pub use fake_terminals::{FakeTerminals, FakeTerminalsBench};

// The keys of the tools a Session calls.
mod fake_secrets;
pub mod secrets_contract;

pub use fake_secrets::{FakeSecrets, FakeSecretsBench};

// Whether a command may run that a harness is about to run.
mod fake_guard;
pub mod guard_contract;

pub use fake_guard::{FakeGuard, FakeGuardBench};

// Which incidents there are outside.
mod fake_pager;
pub mod pager_contract;

pub use fake_pager::{FakePager, FakePagerBench};

// What rings the Slayer when something waits for them.
pub mod bell_contract;
mod fake_bell;

pub use fake_bell::FakeBell;

// What a look at a path finds, for a repository that shall become a Project.
pub mod checkouts_contract;
mod fake_checkouts;

pub use fake_checkouts::{FakeCheckouts, FakeCheckoutsBench, Made, MadeOld};

// What the daemon keeps of the sessions that onboard a repository.
mod fake_onboardings;
pub mod onboardings_contract;

pub use fake_onboardings::FakeOnboardings;
