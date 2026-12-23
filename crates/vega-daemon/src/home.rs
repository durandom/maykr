//! The daemon's home: two trees on its host, each with one directory per
//! Project.
//!
//! - configuration (rules, roles, limits): only the Slayer changes it;
//! - state (the work store itself, the ledger, the socket): only the
//!   daemon writes it. It is the one source of the work.
//!
//! Neither shares a path with vega 1.0.

use std::path::{Path, PathBuf};

use thiserror::Error;
use vega_core::ProjectKey;

/// The environment variable that puts the configuration tree elsewhere.
pub const CONFIG_ENV: &str = "VEGA2_CONFIG_DIR";

/// The environment variable that puts the state tree elsewhere.
pub const STATE_ENV: &str = "VEGA2_STATE_DIR";

/// The directories of vega 1.0 below the home directory. Nothing of 2.0
/// lives in them or below them.
const OLD_HOMES: [&str; 3] = [".config/vega", ".local/state/vega", ".local/share/vega"];

/// Where the daemon keeps what it is configured with and what it knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Home {
    config: PathBuf,
    state: PathBuf,
}

/// Why the home cannot be told.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum HomeError {
    /// Neither the override nor `HOME` is set.
    #[error("{var} is not set and neither is HOME: there is no place for the daemon's home")]
    NoHome { var: &'static str },

    #[error("{var} is {path:?}, which is not an absolute path")]
    Relative { var: &'static str, path: PathBuf },

    /// The path is a home of vega 1.0, or lies inside one.
    #[error("{path:?} belongs to vega 1.0: vega 2.0 does not share a path with it")]
    OldHome { path: PathBuf },
}

impl Home {
    /// The home, from the environment: `~/.config/vega2` and
    /// `~/.local/state/vega2`, unless `VEGA2_CONFIG_DIR` or
    /// `VEGA2_STATE_DIR` say otherwise. `var` reads one variable.
    pub fn from_env(var: impl Fn(&str) -> Option<String>) -> Result<Self, HomeError> {
        let home = var("HOME")
            .filter(|home| !home.is_empty())
            .map(PathBuf::from);
        let tree = |name: &'static str, default: &str| {
            let path = match var(name).filter(|path| !path.is_empty()) {
                Some(path) => PathBuf::from(path),
                None => match &home {
                    Some(home) => home.join(default),
                    None => return Err(HomeError::NoHome { var: name }),
                },
            };
            if !path.is_absolute() {
                return Err(HomeError::Relative { var: name, path });
            }
            if let Some(home) = &home {
                let old = OLD_HOMES.iter().map(|old| home.join(old));
                if old.into_iter().any(|old| path.starts_with(old)) {
                    return Err(HomeError::OldHome { path });
                }
            }
            Ok(path)
        };
        Ok(Self {
            config: tree(CONFIG_ENV, ".config/vega2")?,
            state: tree(STATE_ENV, ".local/state/vega2")?,
        })
    }

    /// The configuration tree.
    pub fn config(&self) -> &Path {
        &self.config
    }

    /// The state tree.
    pub fn state(&self) -> &Path {
        &self.state
    }

    /// Where the configuration of every Project lies.
    pub fn projects_config(&self) -> PathBuf {
        self.config.join("projects")
    }

    /// The configuration of one Project: its rules, roles and limits.
    pub fn project_config(&self, project: &ProjectKey) -> PathBuf {
        self.projects_config().join(project.as_str())
    }

    /// The state of one Project: what the daemon keeps about it.
    pub fn project_state(&self, project: &ProjectKey) -> PathBuf {
        self.state.join("projects").join(project.as_str())
    }

    /// Where the tools the daemon installs for itself live, one directory
    /// per tool below it. Only the daemon writes here.
    pub fn tools(&self) -> PathBuf {
        self.state.join("tools")
    }

    /// The socket the daemon listens on for the clients of its own host.
    pub fn socket(&self) -> PathBuf {
        self.state.join("vegad.sock")
    }
}
