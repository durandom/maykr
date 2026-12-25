//! Steering: the Slayer's will on a bead, as reserved labels and metadata.
//!
//! Everything here is plain code over the Bead facade: no IO and no clock.
//! What is in effect on a bead is worked out from the bead and the beads
//! above it each time it is asked; nothing is kept beside the work store, so
//! nothing is lost with a restart. See `MANIFEST.md`, "Steering".

mod effective;
mod explain;
mod guard;
mod preview;

pub use effective::{Effective, Go, Void};
pub use explain::Explanation;
pub use guard::{Guarded, Refusal, Write};
pub(crate) use preview::Digest;
pub use preview::{Action, Affected, Preview, PreviewToken, SteeringError, below};

/// Every label and every metadata key that starts with this is steering.
pub const STEER_PREFIX: &str = "steer:";

/// Allows work on a bead.
pub const STEER_GO: &str = "steer:go";

/// Forbids work on a bead and on everything below it.
pub const STEER_HOLD: &str = "steer:hold";

/// The label that narrows a go, unless a Project configures another.
pub const DEFAULT_NARROW_LABEL: &str = "risky";

/// The metadata keys steering writes. All lie in the reserved namespace.
pub mod key {
    /// What a go approved: the kind of the bead that carries it.
    pub const GO_KIND: &str = "steer:go.kind";
    /// What a go approved: the title.
    pub const GO_TITLE: &str = "steer:go.title";
    /// What a go approved: the description.
    pub const GO_DESCRIPTION: &str = "steer:go.description";
    /// What a go approved: the acceptance.
    pub const GO_ACCEPTANCE: &str = "steer:go.acceptance";
    /// The beads a narrow go covers, their ids separated by one blank. A go
    /// without this entry covers everything below its bead.
    pub const GO_COVERS: &str = "steer:go.covers";
}

/// Whether a label lies in the reserved namespace.
///
/// The whole namespace is reserved, not only the labels known today. Another
/// case or leading whitespace does not lead out of it: a label that some store
/// or reader might take for `steer:go` must not get past this test.
pub fn is_reserved_label(label: &str) -> bool {
    label
        .trim_start()
        .get(..STEER_PREFIX.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(STEER_PREFIX))
}

/// The metadata entry that holds the Slayer's answer to a decision. An answer
/// is steering, so the entry is reserved like the namespace.
pub const ANSWER: &str = "answer";

/// Whether a metadata key is one steering uses: a key of the reserved
/// namespace, or the answer. As with labels, another case or blanks around it
/// do not make it another key.
pub fn is_reserved_metadata(key: &str) -> bool {
    is_reserved_label(key) || key.trim().eq_ignore_ascii_case(ANSWER)
}

/// Steering for one Project: the functions of the block, and the one thing a
/// Project configures about them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Steering {
    narrow_label: String,
}

impl Default for Steering {
    fn default() -> Self {
        Self::with_narrow_label(DEFAULT_NARROW_LABEL)
    }
}

impl Steering {
    /// Steering in which a go on a bead that carries `label` covers exactly
    /// the beads of its preview.
    pub fn with_narrow_label(label: impl Into<String>) -> Self {
        Self {
            narrow_label: label.into(),
        }
    }

    /// The label that narrows a go.
    pub fn narrow_label(&self) -> &str {
        &self.narrow_label
    }
}
