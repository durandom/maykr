//! What a Project configures about its evidence and its landing: the gate
//! and the forge, read from the configuration tree of the daemon's home
//! and from nowhere else.
//!
//! ```text
//! <config>/projects/<project>/
//!     gate.toml     the check: its command, its time limit, its evidence
//!     forge.toml    the remote, the name of the main line, the repository,
//!                   and who the commits of its sessions are by
//! ```
//!
//! No function here takes the path of a repository. A check that an agent
//! could change in the branch it is checked on would be no gate.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::time::Duration;

use maykr_api::holds_credential;
use maykr_core::{ProjectKey, Repository};
use serde::Deserialize;

use crate::{Author, FilesError, Home};

/// The name of the file with the gate of a Project.
pub const GATE: &str = "gate.toml";

/// The name of the file with the forge of a Project.
pub const FORGE: &str = "forge.toml";

/// How much of the end of a check's output is kept as evidence unless a
/// Project configures another size, in bytes.
pub const DEFAULT_EVIDENCE_BYTES: u32 = 8192;

/// How the switches of maykr's own tests begin (`docs/build/fast.md`).
const TEST_SWITCH: &str = "MAYKR_TEST_";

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
    /// Who the commits of the Project's Sessions are by, author and
    /// committer. Without one git refuses every commit in them: no name is
    /// guessed, and nobody else's is used.
    pub author: Option<Author>,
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
    author: Option<Author>,
}

/// Why git would not write a name or an address as it stands: it leaves out
/// some signs without a word, at the ends and in the middle. Which ones
/// depends on its version: 2.54 keeps a full stop at an end.
fn not_written(what: &str, text: &str) -> Option<String> {
    let at_an_end = |c: char| c.is_whitespace() || ".,:;\"\\'".contains(c);
    if text.is_empty() {
        return Some(format!("the {what} of [author] is empty"));
    }
    if text.starts_with(at_an_end) || text.ends_with(at_an_end) {
        return Some(format!(
            "the {what} of [author] begins or ends with a blank or a punctuation mark, which not every git keeps"
        ));
    }
    let nowhere = |c: char| c.is_control() || c == '<' || c == '>';
    let held = text.contains(nowhere);
    held.then(|| format!("the {what} of [author] holds <, > or a control character"))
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
    // A check runs as nobody: it is handed no token, by no way. The switches
    // of maykr's own tests are let through: they say where the real tools
    // are, which maykr's own gate has to be told, and none carries a token.
    let refused = |name: &&String| name.starts_with("MAYKR_") && !name.starts_with(TEST_SWITCH);
    if let Some(name) = gate.env.keys().find(refused) {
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
    if let Some(author) = &forge.author {
        let wrong = not_written("name", &author.name);
        if let Some(why) = wrong.or_else(|| not_written("email", &author.email)) {
            return Err(invalid(&path, why));
        }
    }
    Ok(ForgeFile {
        remote: forge.remote,
        base,
        repository: forge.repository,
        author: forge.author,
    })
}
