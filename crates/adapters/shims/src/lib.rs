//! The shims of a Session, and the environment that goes with them.
//!
//! A shim is a small executable that stands first on the PATH of a Session
//! under the name of a known tool:
//!
//! - `bd` denies the direct work store tool and says which `vega` command
//!   to use in its place.
//! - `git` refuses a commit in the main checkout of the clone the
//!   Session's worktree belongs to, and is the real `git` for everything
//!   else.
//!
//! Outside a Session a shim is not there: without `VEGA2_TOKEN` in the
//! environment every call goes to the next tool of the name on PATH,
//! unchanged. Where a shim passes a call through, the output and the exit
//! code are the original's.
//!
//! Nothing here installs anything. `materialise` writes the shims into a
//! directory it is given, and `session_env` gives the variables a launch
//! adds to the environment of one Session. The PATH of the host and the
//! hooks and the configuration of every repository stay as they are.
//!
//! # Why the guard is a shim and not a hook
//!
//! A hook of the clone would have to be written into a repository the
//! Slayer may use too, and a hooks directory set from the environment
//! (`core.hooksPath`) takes the place of the Project's own hooks. A hook
//! also sees `commit` only: not a merge that fast-forwards, not a pull,
//! not a rebase, and not a commit made with `--no-verify`. The shim sees
//! every call, changes no repository, and is gone with the Session.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// The variable whose presence marks a vega 2.0 Session: the token the
/// daemon hands a session at its start. Without it every shim is inert.
pub const MARKER_ENV: &str = "VEGA2_TOKEN";

/// The variable that names the worktree of the Session's seat. The guard
/// of the main checkout guards the clone this worktree belongs to.
pub const WORKTREE_ENV: &str = "VEGA2_WORKTREE";

/// The exit code of a shim that refused a call: the tool was found and was
/// not run.
pub const REFUSED: i32 = 126;

/// One shim: the name it stands under and its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shim {
    pub name: &'static str,
    pub script: &'static str,
}

/// Every shim of a Session.
pub const SHIMS: &[Shim] = &[
    Shim {
        name: "bd",
        script: include_str!("bd.sh"),
    },
    Shim {
        name: "git",
        script: include_str!("git.sh"),
    },
];

/// Writes the shims into a directory, which is made when it is not there.
/// Each file is written beside its place and moved there, so a Session
/// that runs never finds half a shim. Done again, it changes nothing.
pub fn materialise(dir: &Path) -> io::Result<()> {
    if !dir.is_absolute() {
        let message = format!("{} is not an absolute path", dir.display());
        return Err(io::Error::new(io::ErrorKind::InvalidInput, message));
    }
    fs::create_dir_all(dir)?;
    for shim in SHIMS {
        let path = dir.join(shim.name);
        if fs::read(&path).is_ok_and(|held| held == shim.script.as_bytes())
            && fs::metadata(&path).is_ok_and(|held| held.permissions().mode() & 0o777 == 0o755)
        {
            continue;
        }
        let beside = dir.join(format!(".{}.{}", shim.name, std::process::id()));
        fs::write(&beside, shim.script)?;
        fs::set_permissions(&beside, fs::Permissions::from_mode(0o755))?;
        fs::rename(&beside, &path)?;
    }
    Ok(())
}

/// What the environment of one Session is made from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    /// The directory the shims were materialised in.
    pub shims: PathBuf,
    /// The PATH the Session would have without the shims.
    pub path: OsString,
    /// The worktree of the Session's seat.
    pub worktree: PathBuf,
    /// The `vega` executable the Session's `git` asks for a credential.
    pub vega: PathBuf,
}

/// A word as a POSIX shell reads it back unchanged.
fn quoted(word: &OsStr) -> OsString {
    let mut out = OsString::from("'");
    let bytes = word.as_encoded_bytes();
    let mut parts = bytes.split(|byte| *byte == b'\'');
    if let Some(first) = parts.next() {
        out.push(part_of(first));
    }
    for part in parts {
        out.push("'\\''");
        out.push(part_of(part));
    }
    out.push("'");
    out
}

/// A part of a word between two quotes, as it was.
fn part_of(bytes: &[u8]) -> &OsStr {
    use std::os::unix::ffi::OsStrExt;
    OsStr::from_bytes(bytes)
}

/// The variables a launch adds to the environment of one Session.
///
/// - `PATH` with the shims first.
/// - `VEGA2_WORKTREE`.
/// - The credential helper of `git`, by `GIT_CONFIG_COUNT` and its keys:
///   every helper configured elsewhere is dropped, `vega git-credential`
///   is the one helper, and git names the repository when it asks. The
///   configuration lives in the environment of the Session alone: nothing
///   is written to a repository or to a home, and no secret is in it.
/// - `GIT_TERMINAL_PROMPT=0`: a `git` without a credential fails; it asks
///   nobody.
///
/// A launch that sets `GIT_CONFIG_COUNT` for something else must count on
/// from the three entries here.
pub fn session_env(session: &Session) -> Vec<(OsString, OsString)> {
    let mut path = session.shims.clone().into_os_string();
    if !session.path.is_empty() {
        path.push(":");
        path.push(&session.path);
    }
    let mut helper = OsString::from("!");
    helper.push(quoted(session.vega.as_os_str()));
    helper.push(" git-credential");
    let pairs: [(&str, OsString); 10] = [
        ("PATH", path),
        (WORKTREE_ENV, session.worktree.clone().into_os_string()),
        ("GIT_TERMINAL_PROMPT", "0".into()),
        ("GIT_CONFIG_COUNT", "3".into()),
        // An empty value drops every helper configured before this one.
        ("GIT_CONFIG_KEY_0", "credential.helper".into()),
        ("GIT_CONFIG_VALUE_0", "".into()),
        ("GIT_CONFIG_KEY_1", "credential.helper".into()),
        ("GIT_CONFIG_VALUE_1", helper),
        ("GIT_CONFIG_KEY_2", "credential.useHttpPath".into()),
        ("GIT_CONFIG_VALUE_2", "true".into()),
    ];
    pairs
        .into_iter()
        .map(|(name, value)| (name.into(), value))
        .collect()
}
