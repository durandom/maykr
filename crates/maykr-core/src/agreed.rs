//! The mark that the Slayer agreed to a bead, as an agent writes it down. It is shown to the
//! Slayer and nothing else: no rule reads it, and a go needs none.

use crate::steering::Digest;

/// The metadata entry that holds the fingerprint of the texts the Slayer agreed to.
pub const MARK: &str = "agreed.text";

/// Of what a bead says: whoever changes one of these texts changes the fingerprint.
pub fn fingerprint(title: &str, description: &str, acceptance: &str) -> String {
    let mut digest = Digest::new();
    for text in [title, description, acceptance] {
        digest.text(text);
    }
    format!("{:016x}", digest.number())
}
