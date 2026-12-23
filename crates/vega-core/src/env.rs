//! The names of the variables through which a session, and the CLI it
//! calls, learn who they are and where the daemon is. Every one starts
//! with `VEGA2_`: vega 1.0 runs on the same hosts and reads `VEGA_`.

/// The token a client calls the daemon with. The daemon sets it for a
/// session at its start; the Slayer sets it after a login.
pub const TOKEN: &str = "VEGA2_TOKEN";

/// Where the daemon listens: `unix:<path>` or `tcp:<host>:<port>`.
pub const DAEMON: &str = "VEGA2_DAEMON";

/// The Project meant, for the Slayer. A session never names one.
pub const PROJECT: &str = "VEGA2_PROJECT";

/// The role the session plays.
pub const ROLE: &str = "VEGA2_ROLE";

/// The seat it fills.
pub const SEAT: &str = "VEGA2_SEAT";

/// The bead it was woken for.
pub const BEAD: &str = "VEGA2_BEAD";

/// The summon it was started for: what it fetches its brief with.
pub const BRIEF: &str = "VEGA2_BRIEF";
