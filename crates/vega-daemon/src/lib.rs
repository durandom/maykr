//! The IO around the API: where the daemon's home is, what a Project's
//! configuration says, and the transport that carries a call over a socket.
//!
//! Nothing here decides anything. The dispatcher is `vega-api`; the daemon
//! that wires a clock, the adapters and a listener together comes with the
//! first install. See `MANIFEST.md`, "The daemon".

pub mod evidence;
pub mod files;
pub mod home;
pub mod socket;

pub use files::{FilesError, ProjectFiles};
pub use home::{CONFIG_ENV, Home, HomeError, STATE_ENV};
pub use socket::{DAEMON_ENV, Endpoint, Listener, SocketTransport};
