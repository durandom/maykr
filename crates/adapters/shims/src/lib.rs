//! The shims of a Session, and the environment that goes with them.
//!
//! A shim stands first on the PATH of a Session under the name of a known
//! tool:
//!
//! - `bd` denies the direct work store tool and says which `maykr` command
//!   to use in its place.
//! - `git` refuses a commit in the main checkout of the clone the
//!   Session's worktree belongs to, asks the daemon at `commit` and `push`
//!   whether the Session may work, and is the real `git` for everything
//!   else.
//!
//! Outside a Session a shim is not there: without `MAYKR_TOKEN_FILE` or
//! `MAYKR_TOKEN` in the environment every call goes to the next tool of the
//! name on PATH, unchanged. Where a shim passes a call through, the output
//! and the exit code are the original's; what a shim says itself goes to stderr.
//!
//! All shims are one program (`maykr-shim`), built on the shim core of
//! vega 1.0 (`core`): it finds the original past every shim, hands the
//! call over by `exec`, and stops a call that comes back to it. The same
//! program is what a harness asks before it runs a command (`guard`): it
//! lies on every Arena already.
//!
//! Nothing here installs anything. `materialise` puts the shims into a
//! directory it is given, and `session_env` gives the variables a launch
//! adds to the environment of one Session. The PATH of the host and the
//! hooks and the configuration of every repository stay as they are.
//!
//! # Why the rails are a shim and not a hook
//!
//! A hook of the clone would have to be written into a repository the
//! Slayer may use too, and a hooks directory set from the environment
//! (`core.hooksPath`) takes the place of the Project's own hooks. A hook
//! also sees `commit` only: not a merge that fast-forwards, not a pull,
//! not a rebase, and not a commit made with `--no-verify`. The shim sees
//! every call, changes no repository, and is gone with the Session.

pub mod ask;
pub mod bd;
pub mod core;
pub mod git;
pub mod guard;

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// The variables of which one marks a maykr Session: the token itself,
/// and the file the daemon hands a session its token in. Without either
/// every shim is inert.
pub const MARKER_ENV: &str = "MAYKR_TOKEN";
pub const MARKER_FILE_ENV: &str = "MAYKR_TOKEN_FILE";

/// The variable that names the worktree of the Session's seat. The rails
/// of `git` are about the clone this worktree belongs to.
pub const WORKTREE_ENV: &str = "MAYKR_WORKTREE";

/// The variable that names the `maykr` of the Session by its whole path: a
/// shim asks the daemon through it and through no `maykr` of the PATH.
pub const MAYKR_ENV: &str = "MAYKR_BIN";

/// The variable that names the directory of the shims: `activate.sh` puts
/// it first on PATH again where a shell moved it.
pub const SHIMS_ENV: &str = "MAYKR_SHIMS";

/// The exit code of a shim that refused a call: the tool was found and was
/// not run.
pub const REFUSED: u8 = 126;

/// The tools a Session finds a shim for.
pub const TOOLS: &[&str] = &["bd", "git"];

/// The name of the file beside the shims that a shell sources.
pub const ACTIVATE: &str = "activate.sh";

/// The text of `activate.sh`.
pub const ACTIVATE_SCRIPT: &str = include_str!("activate.sh");

/// A variable of the Session that is set and not empty.
pub(crate) fn session_var(name: &str) -> Option<OsString> {
    std::env::var_os(name).filter(|value| !value.is_empty())
}

/// Whether this process runs in a Session.
pub(crate) fn in_session() -> bool {
    [MARKER_FILE_ENV, MARKER_ENV]
        .iter()
        .any(|name| session_var(name).is_some())
}

/// Puts the shims into a directory, which is made when it is not there:
/// under the name of each tool a link to the shim program `binary`, and
/// `activate.sh` beside them. Each is made beside its place and moved
/// there, so a Session that runs never finds half a shim. Done again, it
/// changes nothing.
pub fn materialise(dir: &Path, binary: &Path) -> io::Result<()> {
    for path in [dir, binary] {
        if !path.is_absolute() {
            let message = format!("{} is not an absolute path", path.display());
            return Err(io::Error::new(io::ErrorKind::InvalidInput, message));
        }
    }
    fs::create_dir_all(dir)?;
    let beside = |name: &str| dir.join(format!(".{name}.{}", std::process::id()));
    for tool in TOOLS {
        let path = dir.join(tool);
        let linked = fs::symlink_metadata(&path).is_ok_and(|held| held.is_symlink());
        if linked && fs::read_link(&path).is_ok_and(|held| held == binary) {
            continue;
        }
        let new = beside(tool);
        let _ = fs::remove_file(&new);
        std::os::unix::fs::symlink(binary, &new)?;
        fs::rename(&new, &path)?;
    }
    let path = dir.join(ACTIVATE);
    if fs::read(&path).is_ok_and(|held| held == ACTIVATE_SCRIPT.as_bytes()) {
        return Ok(());
    }
    let new = beside(ACTIVATE);
    fs::write(&new, ACTIVATE_SCRIPT)?;
    fs::set_permissions(&new, fs::Permissions::from_mode(0o644))?;
    fs::rename(&new, &path)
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
    /// The `maykr` executable of the Session: its `git` asks it for a
    /// credential, and the shims ask the daemon through it.
    pub maykr: PathBuf,
    /// Who its commits are by. The user of the host logs in as itself, too.
    pub commits: Commits,
}

/// Who the commits of a Session are by, as author and as committer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Commits {
    /// This one, whatever the git of the host has.
    By { name: String, email: String },
    /// Nobody: git refuses to commit, whatever the git of the host has.
    Nobody,
    /// Whom the git of the host has: the user the Session runs as. With the
    /// name goes the login: `git` keeps the credential helpers of that user,
    /// and maykr gives it none.
    User,
}

impl Commits {
    /// The name and the address for the variables git reads before its
    /// configuration. An empty name is one it refuses to commit under, and
    /// it does not tell the agent to configure another.
    fn given(&self) -> Option<(&str, &str)> {
        match self {
            Self::By { name, email } => Some((name, email)),
            Self::Nobody => Some(("", "")),
            Self::User => None,
        }
    }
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
/// - `PATH` with the shims first, and `MAYKR_SHIMS`, which names them.
/// - `MAYKR_WORKTREE`.
/// - `MAYKR_BIN`: the `maykr` the shims ask the daemon through.
/// - The credential helper of `git`, by `GIT_CONFIG_COUNT` and its keys:
///   every helper configured elsewhere is dropped, `maykr git-credential`
///   is the one helper, and git names the repository when it asks. The
///   configuration lives in the environment of the Session alone: nothing
///   is written to a repository or to a home, and no secret is in it. A
///   Session that commits as the user of its host (`Commits::User`) has
///   none of this: it logs in as that user does.
/// - `GIT_TERMINAL_PROMPT=0`: a `git` without a credential fails; it asks
///   nobody.
/// - `GIT_AUTHOR_NAME`, `GIT_AUTHOR_EMAIL`, `GIT_COMMITTER_NAME` and
///   `GIT_COMMITTER_EMAIL`: who its commits are by (`Commits`), and
///   `user.useConfigOnly`, so that git never makes up a name of the
///   account and the host.
/// - `commit.gpgSign=false` where they are by a name it was given: a host
///   that signs every commit would sign with the key of its user, or find
///   none for that name and make no commit.
///
/// A launch that sets `GIT_CONFIG_COUNT` for something else must count on
/// from the entries here.
pub fn session_env(session: &Session) -> Vec<(OsString, OsString)> {
    let mut path = session.shims.clone().into_os_string();
    if !session.path.is_empty() {
        path.push(":");
        path.push(&session.path);
    }
    let mut helper = OsString::from("!");
    helper.push(quoted(session.maykr.as_os_str()));
    helper.push(" git-credential");
    let given = session.commits.given();
    let mut configured: Vec<(&str, OsString)> = Vec::new();
    if session.commits != Commits::User {
        configured.extend([
            // An empty value drops every helper configured before this one.
            ("credential.helper", "".into()),
            ("credential.helper", helper),
            ("credential.useHttpPath", "true".into()),
        ]);
    }
    configured.push(("user.useConfigOnly", "true".into()));
    if given.is_some() {
        configured.push(("commit.gpgSign", "false".into()));
    }
    let mut pairs: Vec<(&str, OsString)> = vec![
        ("PATH", path),
        (SHIMS_ENV, session.shims.clone().into_os_string()),
        (WORKTREE_ENV, session.worktree.clone().into_os_string()),
        (MAYKR_ENV, session.maykr.clone().into_os_string()),
        ("GIT_TERMINAL_PROMPT", "0".into()),
    ];
    if let Some((name, email)) = given {
        pairs.extend([
            ("GIT_AUTHOR_NAME", name.into()),
            ("GIT_AUTHOR_EMAIL", email.into()),
            ("GIT_COMMITTER_NAME", name.into()),
            ("GIT_COMMITTER_EMAIL", email.into()),
        ]);
    }
    let count = configured.len().to_string();
    let named = |(name, value): (&str, OsString)| (name.into(), value);
    let mut env: Vec<(OsString, OsString)> = pairs.into_iter().map(named).collect();
    env.push(("GIT_CONFIG_COUNT".into(), count.into()));
    for (n, (key, value)) in configured.into_iter().enumerate() {
        env.push((format!("GIT_CONFIG_KEY_{n}").into(), key.into()));
        env.push((format!("GIT_CONFIG_VALUE_{n}").into(), value));
    }
    env
}
