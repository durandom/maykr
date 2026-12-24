//! The web browser of a Session, by the environment the Session starts with.
//!
//! `agent-browser` keeps one background program with one browser per session
//! name, and the logins a script saves beside them, below the home of the
//! user it runs as. All Sessions of an Arena run as one user. Two of them
//! that open a page under the same name, or under none, would drive one
//! browser and read each other's logins.
//!
//! The tool has a switch for this, its namespace. Every Session gets one of
//! its own, so whatever names it and its scripts use, they are its own, and
//! plain `agent-browser open <address>` is right.
//!
//! Nothing is made on the Arena and nothing is started here, so nothing can
//! fail here. Nothing is closed either when a Session ends: the background
//! program has no terminal, outlives it, and ends by itself (`IDLE`).
//!
//! A socket lies at `namespaces/<name>/run/<session name>.sock` in the
//! tool's directory, and its whole path has room for 103 bytes. A name here
//! is always sixteen of them. Below a home so deep that this is too much,
//! the tool refuses to open a page and says how long the path would be: it
//! neither cuts the name nor falls back to the browsers everybody shares.
//!
//! What a namespace does not divide, and the Sessions of an Arena share: the
//! tool's own store of logins (`agent-browser auth`), its configuration and
//! the browser it downloaded.

use std::time::Duration;

use maykr_core::SummonId;

/// The variable of the tool that keeps its background programs, their
/// sockets and what `--restore` saved apart from those of another name.
pub const NAMESPACE_ENV: &str = "AGENT_BROWSER_NAMESPACE";

/// The variable of the tool that says after how many milliseconds without a
/// command a background program ends, its browser with it.
pub const IDLE_ENV: &str = "AGENT_BROWSER_IDLE_TIMEOUT_MS";

/// How long a browser stays that nobody uses: the tool's own default. It is
/// set all the same, because the default spares a browser with a window, and
/// a time that is set does not.
pub const IDLE: Duration = Duration::from_secs(60 * 60);

/// The variables a launch adds to the environment of one Session: the name
/// its browsers go by, and how long one stays that it no longer uses. The
/// same summon always gets the same name.
pub fn session_env(id: &SummonId) -> [(String, String); 2] {
    [
        (NAMESPACE_ENV.to_owned(), name(id)),
        (IDLE_ENV.to_owned(), IDLE.as_millis().to_string()),
    ]
}

/// The digest of the whole summon (FNV-1a, 64 bits), as sixteen hex digits:
/// the same in every process and every build, which the standard library
/// does not promise of its own. The summon itself will not do: it has any
/// length, and the tool writes a name its own way, so that two of them
/// could become one.
fn name(id: &SummonId) -> String {
    let digest = (id.to_string().bytes()).fold(0xcbf2_9ce4_8422_2325_u64, |digest, byte| {
        (digest ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    format!("{digest:016x}")
}
