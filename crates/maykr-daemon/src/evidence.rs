//! What a Project configures about its evidence and its landing: the gate
//! and the forge, read from the configuration tree of the daemon's home
//! and from nowhere else.
//!
//! ```text
//! <config>/projects/<project>/
//!     gate.toml     the check: its command, its time limit, its evidence
//!     forge.toml    the remote, the name of the main line, the repository
//! ```
//!
//! No function here takes the path of a repository. A check that an agent
//! could change in the branch it is checked on would be no gate.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::time::Duration;

use maykr_core::{ProjectKey, Repository};
use serde::Deserialize;

use crate::{FilesError, Home};

/// The name of the file with the gate of a Project.
pub const GATE: &str = "gate.toml";

/// The name of the file with the forge of a Project.
pub const FORGE: &str = "forge.toml";

/// How much of the end of a check's output is kept as evidence unless a
/// Project configures another size, in bytes.
pub const DEFAULT_EVIDENCE_BYTES: u32 = 8192;

/// The name of the main line unless a Project configures another.
pub const DEFAULT_BASE: &str = "main";

/// What `gate.toml` says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateFile {
    /// The check: a program and its arguments, run in a clean working tree
    /// of the head on the base.
    pub command: Vec<String>,
    /// How long the check may take.
    pub time_limit: Duration,
    /// How much of the end of the output is kept as evidence, in bytes.
    pub evidence_bytes: u32,
    /// Variables the check gets besides what the daemon hands it.
    pub env: BTreeMap<String, String>,
}

/// What `forge.toml` says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgeFile {
    /// The address of the remote. It names no credential.
    pub remote: String,
    /// The name of the main line on the remote.
    pub base: String,
    /// The repository on the hosted forge that a Session may get a token
    /// for. Without one no Session gets a token.
    pub repository: Option<Repository>,
}

/// `gate.toml`. The time is in seconds.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Gate {
    command: Vec<String>,
    time_limit: u64,
    evidence_bytes: Option<u32>,
    #[serde(default)]
    env: BTreeMap<String, String>,
}

/// `forge.toml`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Forge {
    remote: String,
    base: Option<String>,
    repository: Option<Repository>,
}

fn invalid(path: &Path, reason: impl ToString) -> FilesError {
    FilesError::Invalid {
        path: path.to_owned(),
        reason: reason.to_string(),
    }
}

/// Reads a file of a Project's configuration. A Project without a
/// directory is no Project; a Project without the file has not configured
/// it, and nothing stands in for it.
fn read(
    home: &Home,
    project: &ProjectKey,
    name: &str,
) -> Result<(std::path::PathBuf, String), FilesError> {
    let dir = home.project_config(project);
    if !dir.is_dir() {
        return Err(FilesError::NoProject { path: dir });
    }
    let path = dir.join(name);
    match fs::read_to_string(&path) {
        Ok(text) => Ok((path, text)),
        Err(error) => {
            let missing = error.kind() == ErrorKind::NotFound;
            let reason = if missing {
                "it is not there".to_owned()
            } else {
                error.to_string()
            };
            Err(FilesError::Unreadable { path, reason })
        }
    }
}

/// The gate of a Project, from the daemon's home.
pub fn gate(home: &Home, project: &ProjectKey) -> Result<GateFile, FilesError> {
    let (path, text) = read(home, project, GATE)?;
    let gate: Gate = toml::from_str(&text).map_err(|error| invalid(&path, error))?;
    if gate.command.first().is_none_or(String::is_empty) {
        return Err(invalid(&path, "the command names no program"));
    }
    if gate.time_limit == 0 {
        return Err(invalid(&path, "the time limit is zero"));
    }
    if gate.evidence_bytes == Some(0) {
        return Err(invalid(&path, "the evidence would be empty"));
    }
    // A check runs as nobody: it is handed no token, by no way.
    if let Some(name) = gate.env.keys().find(|name| name.starts_with("MAYKR_")) {
        return Err(invalid(
            &path,
            format!("{name} is maykr's own and not for a check"),
        ));
    }
    Ok(GateFile {
        command: gate.command,
        time_limit: Duration::from_secs(gate.time_limit),
        evidence_bytes: gate.evidence_bytes.unwrap_or(DEFAULT_EVIDENCE_BYTES),
        env: gate.env,
    })
}

/// Whether an address of a remote carries a secret:
/// `scheme://user:secret@host`.
fn holds_credential(remote: &str) -> bool {
    let Some((_, rest)) = remote.split_once("://") else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or_default();
    authority
        .rsplit_once('@')
        .is_some_and(|(user, _)| user.contains(':'))
}

/// The forge of a Project, from the daemon's home.
pub fn forge(home: &Home, project: &ProjectKey) -> Result<ForgeFile, FilesError> {
    let (path, text) = read(home, project, FORGE)?;
    let forge: Forge = match toml::from_str(&text) {
        Ok(forge) => forge,
        // The text of the file is not repeated: it may hold a secret that
        // has no place there.
        Err(error) => return Err(invalid(&path, error.message())),
    };
    if forge.remote.trim().is_empty() {
        return Err(invalid(&path, "the remote is empty"));
    }
    if holds_credential(&forge.remote) {
        return Err(invalid(
            &path,
            "the address of the remote holds a credential",
        ));
    }
    let base = forge.base.unwrap_or_else(|| DEFAULT_BASE.to_owned());
    if base.trim().is_empty() {
        return Err(invalid(&path, "the name of the main line is empty"));
    }
    Ok(ForgeFile {
        remote: forge.remote,
        base,
        repository: forge.repository,
    })
}
