//! The reserved steering namespace. Only the Slayer writes into it.

/// Every label that starts with this is steering.
pub const STEER_PREFIX: &str = "steer:";

/// Allows work on a bead.
pub const STEER_GO: &str = "steer:go";

/// Forbids work on a bead and on everything below it.
pub const STEER_HOLD: &str = "steer:hold";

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
