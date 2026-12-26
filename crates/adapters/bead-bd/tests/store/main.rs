//! The `bd` adapter against a real `bd`: it passes the contract of the Bead
//! facade, on stores in throwaway directories (see `support`), and fills
//! what `bd` lacks.
//!
//! `MAYKR_TEST_BD` names the binary by its absolute path. `MAYKR_TEST_BD=skip`
//! leaves these tests out, for a machine without one. Without the variable
//! they fail and say so.

mod adopt;
mod backup;
mod cleaning;
mod journal;
mod projects;
mod provisioning;
mod support;
mod upgrade;
mod values;

use support::{new_store, skipped};

maykr_testkit::bead_store_contract!(#[ignore = "full check: needs the real bd"] new_store, unless skipped);
