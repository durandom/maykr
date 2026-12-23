//! The `bd` adapter against a real `bd`: it passes the contract of the Bead
//! facade, on stores in throwaway directories (see `support`), and fills
//! what `bd` lacks.
//!
//! `VEGA_TEST_BD` names the binary by its absolute path. `VEGA_TEST_BD=skip`
//! leaves these tests out, for a machine without one. Without the variable
//! they fail and say so.

mod backup;
mod journal;
mod projects;
mod provisioning;
mod support;
mod upgrade;
mod values;

use support::{new_store, skipped};

vega_testkit::bead_store_contract!(new_store, unless skipped);
