//! What a Project is configured with, read from the configuration tree of
//! the daemon's home and from nowhere else.
//!
//! ```text
//! <config>/projects/<project>/
//!     rules.toml           the rule file; without one, the default set
//!     limits.toml          the cap and the bounds of the daemon
//!     roles/<role>.toml    one file per role: its Arena, its scope, whether it claims
//! ```
//!
//! No function here takes the path of a repository: a rule, a role or a
//! limit that an agent could change in a branch is never read.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use thiserror::Error;
use vega_core::rule::{RuleSet, SeatScope};
use vega_core::{ArenaName, ProjectKey, RoleName};
use vega_engine::{Config, DEFAULT_HOLD_DEADLINE, DEFAULT_MAX_HOPS, RoleConfig};

use crate::Home;

/// The name of the rule file of a Project.
pub const RULES: &str = "rules.toml";

/// The name of the file with the cap and the bounds of a Project.
pub const LIMITS: &str = "limits.toml";

/// The directory with one file per role.
pub const ROLES: &str = "roles";

/// What the files of a Project say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectFiles {
    pub rules: RuleSet,
    pub config: Config,
}

/// Why the configuration of a Project cannot be used. Nothing of a
/// configuration with a problem is used.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FilesError {
    #[error("the project has no configuration: {path:?} is not there")]
    NoProject { path: PathBuf },

    #[error("{path:?} cannot be read: {reason}")]
    Unreadable { path: PathBuf, reason: String },

    #[error("{path:?} is refused: {reason}")]
    Invalid { path: PathBuf, reason: String },
}

/// `limits.toml`. Times are in seconds.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Limits {
    cap: u32,
    receipt_deadline: u64,
    lease: u64,
    max_starts: u32,
    max_hops: Option<u32>,
    hold_deadline: Option<u64>,
}

/// `roles/<role>.toml`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Role {
    arena: ArenaName,
    scope: SeatScope,
    #[serde(default)]
    claims: bool,
}

fn read(path: &Path) -> Result<Option<String>, FilesError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(FilesError::Unreadable {
            path: path.to_owned(),
            reason: error.to_string(),
        }),
    }
}

fn invalid(path: &Path, reason: impl ToString) -> FilesError {
    FilesError::Invalid {
        path: path.to_owned(),
        reason: reason.to_string(),
    }
}

/// The Projects that have a directory in the configuration tree, in the
/// order of their keys. A directory whose name is no Project key is not a
/// Project.
pub fn projects(home: &Home) -> Result<Vec<ProjectKey>, FilesError> {
    let path = home.projects_config();
    let entries = match fs::read_dir(&path) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(FilesError::Unreadable {
                path,
                reason: error.to_string(),
            });
        }
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        if let (true, Some(Ok(key))) = (entry.path().is_dir(), name.to_str().map(str::parse)) {
            found.push(key);
        }
    }
    found.sort();
    Ok(found)
}

/// Reads the configuration of one Project from the daemon's home.
pub fn load(home: &Home, project: &ProjectKey) -> Result<ProjectFiles, FilesError> {
    let dir = home.project_config(project);
    if !dir.is_dir() {
        return Err(FilesError::NoProject { path: dir });
    }

    let path = dir.join(RULES);
    let rules = match read(&path)? {
        Some(text) => RuleSet::parse(&text).map_err(|error| invalid(&path, error))?,
        None => RuleSet::default_set(),
    };

    let path = dir.join(LIMITS);
    let Some(text) = read(&path)? else {
        return Err(FilesError::Unreadable {
            path,
            reason: "it is not there".to_owned(),
        });
    };
    let limits: Limits = toml::from_str(&text).map_err(|error| invalid(&path, error))?;

    let mut roles = BTreeMap::new();
    let path = dir.join(ROLES);
    let entries = match fs::read_dir(&path) {
        Ok(entries) => entries.flatten().collect(),
        Err(error) if error.kind() == ErrorKind::NotFound => Vec::new(),
        Err(error) => {
            return Err(FilesError::Unreadable {
                path,
                reason: error.to_string(),
            });
        }
    };
    for entry in entries {
        let path = entry.path();
        if path.extension().is_none_or(|extension| extension != "toml") {
            continue;
        }
        let stem = path.file_stem().and_then(|stem| stem.to_str());
        let name: RoleName = stem
            .unwrap_or_default()
            .parse()
            .map_err(|error| invalid(&path, error))?;
        let Some(text) = read(&path)? else {
            continue;
        };
        let role: Role = toml::from_str(&text).map_err(|error| invalid(&path, error))?;
        roles.insert(
            name,
            RoleConfig {
                arena: role.arena,
                scope: role.scope,
                claims: role.claims,
            },
        );
    }

    let config = Config {
        project: project.clone(),
        roles,
        cap: limits.cap,
        receipt_deadline: Duration::from_secs(limits.receipt_deadline),
        lease: Duration::from_secs(limits.lease),
        max_starts: limits.max_starts,
        max_hops: limits.max_hops.unwrap_or(DEFAULT_MAX_HOPS),
        hold_deadline: limits
            .hold_deadline
            .map_or(DEFAULT_HOLD_DEADLINE, Duration::from_secs),
    };
    config.check().map_err(|error| invalid(&dir, error))?;
    Ok(ProjectFiles { rules, config })
}
