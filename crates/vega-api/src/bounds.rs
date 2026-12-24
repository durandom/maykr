//! How long who waits for whom. The bounds hang together, so they stand
//! together.
//!
//! The daemon does one request after the other, and what takes its time in
//! one is a call of the tool that keeps the work. A client waits behind
//! the request ahead of its own; so it must wait longer than two calls that
//! are as slow as a call may be, or it gives up on a daemon that works.

use std::time::Duration;

/// How long one call of the tool that keeps the work may take before it is
/// killed. The slowest one measured took four seconds.
pub const STORE_CALL: Duration = Duration::from_secs(45);

/// How long a client waits for the answer of the daemon: one slow store
/// call of its own, one of the request ahead of it, and what the two do
/// besides. Less than the two minutes after which a harness gives a
/// command up, or nobody would read what the client says then.
pub const CLIENT_WAIT: Duration = Duration::from_secs(110);

/// What a client's wait holds beyond the two store calls.
pub const BESIDES: Duration = Duration::from_secs(20);

const _: () = assert!(
    CLIENT_WAIT.as_secs() >= 2 * STORE_CALL.as_secs() + BESIDES.as_secs()
        && CLIENT_WAIT.as_secs() < 120
);
