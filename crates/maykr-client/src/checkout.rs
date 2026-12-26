//! What the directory a client runs in says of a repository: what
//! `maykr onboard` proposes for a Project the factory does not know yet.
//!
//! It is the look of the core (`maykr_core::checkout`), the same the
//! daemon takes at a path the Slayer names in the HUD. What looks only an
//! adapter knows, and only the binary knows the adapter: the client is
//! given what was found.

pub use maykr_core::checkout::{Checkout, Remote, SIGNS};
