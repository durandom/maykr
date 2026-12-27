//! The names of the variables through which a session, and the CLI it
//! calls, learn who they are and where the daemon is. Every one starts
//! with `MAYKR_`: vega 1.0 runs on the same hosts and reads `VEGA_`.

/// The token a client calls the daemon with, for a client that is handed
/// it directly. A session the daemon starts is not: see `TOKEN_FILE`.
pub const TOKEN: &str = "MAYKR_TOKEN";

/// The absolute path of the file that holds the token of a session, for
/// its owner alone. The daemon sets it at the start of a session in place
/// of the token: a mux may keep the environment of a program on disk, and
/// longer than the session. Where both are set, the file is meant.
pub const TOKEN_FILE: &str = "MAYKR_TOKEN_FILE";

/// Where the daemon listens: `unix:<path>` or `tcp:<host>:<port>`.
pub const DAEMON: &str = "MAYKR_DAEMON";

/// The Project meant, for the Slayer. A session never names one.
pub const PROJECT: &str = "MAYKR_PROJECT";

/// The role the session plays.
pub const ROLE: &str = "MAYKR_ROLE";

/// The seat it fills.
pub const SEAT: &str = "MAYKR_SEAT";

/// The bead it was woken for.
pub const BEAD: &str = "MAYKR_BEAD";

/// The summon it was started for: what it fetches its brief with.
pub const BRIEF: &str = "MAYKR_BRIEF";

/// The absolute path of the HUD's program, for the standing HUD alone: it is
/// told so that its loop starts that program again when it ends. No session
/// is given it.
pub const HUD_PROGRAM: &str = "MAYKR_HUD_PROGRAM";
