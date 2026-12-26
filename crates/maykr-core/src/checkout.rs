//! The Checkouts facade: a look at a path on an Arena, for a repository
//! that shall become a Project.
//!
//! The look reads and never writes, and it runs no program of the
//! repository. What it finds is a proposal: the Slayer may name every part
//! otherwise. One look serves both who ask: the daemon, for a path the
//! Slayer names in the HUD, and the CLI, for the directory it is run in.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{ArenaName, ProjectKey, Repository};

/// The files in the top directory of a checkout that say how it is
/// checked, in the order they are looked for.
pub const SIGNS: &[&str] = &[
    "scripts/check.sh",
    "mise.toml",
    ".mise.toml",
    "justfile",
    "Makefile",
    "Cargo.toml",
    "package.json",
    "pyproject.toml",
    "go.mod",
];

/// The name of the main line where neither the checkout nor its remote
/// names one.
pub const DEFAULT_BASE: &str = "main";

/// How the repository lies in the directories of its Arena.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    /// One directory with the repository in it.
    #[default]
    Plain,
    /// A worktree beside its main checkout. The main checkout is what is
    /// taken: `Checkout::top` names it.
    Worktree,
    /// A worktree of a repository that has no main checkout. The worktree
    /// itself is taken.
    LoneWorktree,
    /// A bare repository in a directory `.bare`, and its worktrees beside
    /// it. The directory around them is what is taken.
    BareWithWorktrees,
    /// A bare repository alone: there are no files to work in.
    Bare,
}

impl Layout {
    /// What a person is told it is.
    pub const fn says(&self) -> &'static str {
        match self {
            Self::Plain => "a plain clone",
            Self::Worktree => "a linked worktree: its main checkout is taken",
            Self::LoneWorktree => {
                "a linked worktree of a repository without a main checkout: it is taken itself"
            }
            Self::BareWithWorktrees => "a bare repository (`.bare`) with its worktrees beside it",
            Self::Bare => "a bare repository: it has no files to work in",
        }
    }
}

/// One remote of a repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remote {
    pub name: String,
    /// Its address, as the repository has it.
    pub url: String,
}

impl Remote {
    /// The remote `origin` at an address.
    pub fn origin(url: &str) -> Self {
        Self {
            name: "origin".to_owned(),
            url: url.to_owned(),
        }
    }
}

/// Who said what the main line is called.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BaseFrom {
    /// The checkout knows the main line of its remote.
    Checkout,
    /// The remote was asked.
    Remote,
    /// Nobody: it is the default.
    #[default]
    Nobody,
}

/// The store a project kept its beads in before it came to maykr, as far as
/// its files say without a tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OldStore {
    /// The directory the store's own directory lies in: what the tool of
    /// the store is run in.
    pub dir: PathBuf,
    /// What its ids begin with. `None`: no file says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    /// How many beads its last export holds. `None`: it has none, and only
    /// its tool could count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beads: Option<u32>,
}

impl OldStore {
    /// What its files say of it, in words and in brackets, for the end of
    /// a sentence that names it. Nothing where no file says anything.
    pub fn says(&self) -> String {
        let ids = self.prefix.as_ref();
        let ids = ids.map(|prefix| format!("its ids begin with `{prefix}`"));
        let beads = self.beads;
        let beads = beads.map(|beads| format!("{beads} beads in its last export"));
        let said: Vec<String> = ids.into_iter().chain(beads).collect();
        if said.is_empty() {
            String::new()
        } else {
            format!(" ({})", said.join(", "))
        }
    }
}

/// What a look at a path found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkout {
    pub layout: Layout,
    /// The directory a session that onboards the repository works in: the
    /// top of the checkout. `None`: there is none (`Layout::Bare`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top: Option<PathBuf>,
    /// The name of that directory, or of the repository's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Its remotes, in the order the repository lists them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remotes: Vec<Remote>,
    /// The main line of the remote that is proposed. `None`: nobody says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(default)]
    pub base_from: BaseFrom,
    /// Which of `SIGNS` it holds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub signs: Vec<String>,
    /// The old store, where there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old: Option<OldStore>,
}

/// Why no key is proposed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoKey {
    /// A name that was found and is no key. `None`: nothing names it.
    pub name: Option<String>,
}

/// The host and the path of a remote, as its address names them. The
/// forms `git` takes: `https://host/path`, `ssh://user@host:22/path` and
/// `user@host:path`. A path on this host has neither.
fn host_and_path(remote: &str) -> Option<(&str, &str)> {
    let (authority, path) = match remote.split_once("://") {
        Some((_, rest)) => rest.split_once('/')?,
        None => {
            let (authority, path) = remote.split_once(':')?;
            // `C:\work` and `./a:b` are paths.
            if !authority.contains('@') || authority.contains('/') {
                return None;
            }
            (authority, path)
        }
    };
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    // The port of the connection is not part of the repository's name.
    let host = host.split_once(':').map_or(host, |(name, _)| name);
    Some((host, path))
}

/// The repository on the forge a remote stands for, when its address says.
pub fn repository_of(remote: &str) -> Option<Repository> {
    let (host, path) = host_and_path(remote)?;
    Repository::new(host, path).ok()
}

/// The name of the repository of a remote: the last part of its path.
fn name_of(remote: &str) -> Option<&str> {
    let path = host_and_path(remote).map_or(remote, |(_, path)| path);
    let last = path.trim_end_matches('/').rsplit('/').next()?;
    let name = last.strip_suffix(".git").unwrap_or(last);
    (!name.is_empty()).then_some(name)
}

/// The key a repository is proposed under, by the address of its remote,
/// the name of its directory and the prefix of its old store.
///
/// The prefix comes first, when it is a key: then an old bead and a new one
/// look alike. Then the name of the repository, for a worktree's directory
/// is named after its branch. In lowercase.
pub fn key_for(
    remote: Option<&str>,
    directory: Option<&str>,
    prefix: Option<&str>,
) -> Result<ProjectKey, NoKey> {
    if let Some(Ok(key)) = prefix.map(str::parse) {
        return Ok(key);
    }
    let Some(name) = remote.and_then(name_of).or(directory) else {
        return Err(NoKey { name: None });
    };
    let name = name.to_ascii_lowercase();
    name.parse().map_err(|_| NoKey { name: Some(name) })
}

impl Checkout {
    /// The remote that is proposed: `origin`, and where none is called so,
    /// the first.
    pub fn remote(&self) -> Option<&Remote> {
        let origin = self.remotes.iter().find(|remote| remote.name == "origin");
        origin.or_else(|| self.remotes.first())
    }

    /// The key that is proposed, with the remote that is proposed.
    pub fn key(&self) -> Result<ProjectKey, NoKey> {
        self.key_with(self.remote().map(|remote| remote.url.as_str()))
    }

    /// The key that is proposed, with the address of another remote.
    pub fn key_with(&self, remote: Option<&str>) -> Result<ProjectKey, NoKey> {
        let prefix = self.old.as_ref().and_then(|old| old.prefix.as_deref());
        key_for(remote, self.name.as_deref(), prefix)
    }
}

/// Why a look found nothing.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LookError {
    /// The Arena could not be asked. Nothing is known of the path.
    #[error("the arena {arena} cannot be asked: {reason}")]
    Unreachable { arena: ArenaName, reason: String },

    /// The path was looked at, and no repository can be onboarded from it.
    /// The reason is one a person can act upon.
    #[error("{reason}")]
    Nothing { reason: String },
}

impl LookError {
    fn nothing(reason: String) -> Self {
        Self::Nothing { reason }
    }

    /// A path that begins neither at the root nor at the home.
    pub fn not_absolute(path: &str) -> Self {
        Self::nothing(format!(
            "{path:?} is no absolute path: begin it with `/`, or with `~` for the home on the \
             arena"
        ))
    }

    /// Nothing is at the path.
    pub fn missing(arena: &ArenaName, path: &str) -> Self {
        Self::nothing(format!("there is no {path} on the arena {arena}"))
    }

    /// Something is at the path, and it is no directory, or one that
    /// cannot be entered.
    pub fn no_directory(arena: &ArenaName, path: &str) -> Self {
        Self::nothing(format!(
            "{path} on the arena {arena} is no directory that can be entered"
        ))
    }

    /// A directory that lies in no repository. `said` is what the tool
    /// said of it, when it said something.
    pub fn no_repository(arena: &ArenaName, path: &str, said: Option<&str>) -> Self {
        let said = said.map(str::trim).filter(|said| !said.is_empty());
        let said = said.map_or_else(String::new, |said| format!(" ({said})"));
        Self::nothing(format!(
            "{path} on the arena {arena} is no git checkout{said}: name the directory of a \
             clone, of one of its worktrees, or of a bare repository"
        ))
    }
}

/// The Checkouts facade.
///
/// A look writes nothing, on the Arena or anywhere else, and runs no
/// program of the repository: no hook, no script, no build. Looking twice
/// is looking once.
pub trait Checkouts {
    /// Looks at a path on an Arena. A `~` at its beginning is the home of
    /// the Arena's user; every other path is absolute.
    fn look(&self, arena: &ArenaName, path: &str) -> Result<Checkout, LookError>;
}
