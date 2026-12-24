//! The programs the daemon runs and hands to its sessions, as its
//! configuration names them.
//!
//! ```text
//! <config>/tools.toml
//!     store = "/opt/vega2/bin/store-tool"    the work store's tool
//!     mux   = "/opt/vega2/bin/mux-tool"      the mux's tool
//!     git   = "/usr/bin/git"
//!     vega  = "/opt/vega2/bin/vega"          the CLI of the sessions
//!     shim  = "/opt/vega2/bin/vega-shim"     the program behind their shims
//!     proof = "/usr/bin/ssh-keygen"          checks the Slayer's signature
//!     path  = ["/usr/bin", "/bin"]           a session's PATH behind its shims
//!
//!     [harness]
//!     <name> = "/path/to/its/program"        one line per harness a role names
//!
//!     [worktrees]                            without it: plain git worktrees
//!     program = "/opt/vega2/bin/worktree-tool"
//!     hook_patience = 90                     seconds a Project's hook may take
//! ```
//!
//! Every path is absolute: the daemon looks nothing up on a `PATH`, its
//! own or anybody's. Nothing here is a secret, and nothing here is run by
//! reading the file.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;

use crate::{FilesError, Home, profiles};

/// The name of the file in the configuration tree.
pub const PROGRAMS: &str = "tools.toml";

/// The name of the file of a Project that lists the commands of its
/// worktree hooks the Slayer approved.
pub const APPROVALS: &str = "worktrees.toml";

/// What `tools.toml` says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Programs {
    pub store: PathBuf,
    pub mux: PathBuf,
    pub git: PathBuf,
    pub vega: PathBuf,
    pub shim: PathBuf,
    pub proof: PathBuf,
    /// A session's `PATH` behind its shims and the directory of its CLI.
    pub path: Vec<PathBuf>,
    /// The program of each harness, by the name the role files use.
    pub harness: BTreeMap<String, PathBuf>,
    pub worktrees: Option<WorktreeProgram>,
}

/// The tool that makes the worktrees of the seats, when there is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeProgram {
    pub program: PathBuf,
    /// How long a hook of a Project may take. `None`: the tool's adapter
    /// decides.
    pub hook_patience: Option<Duration>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    store: PathBuf,
    mux: PathBuf,
    git: PathBuf,
    vega: PathBuf,
    shim: PathBuf,
    proof: Option<PathBuf>,
    path: Vec<PathBuf>,
    #[serde(default)]
    harness: BTreeMap<String, PathBuf>,
    worktrees: Option<WorktreeFile>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct WorktreeFile {
    program: PathBuf,
    hook_patience: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ApprovalsFile {
    #[serde(default)]
    approved: Vec<String>,
}

fn absolute(what: &str, path: &Path) -> Result<(), String> {
    if path.is_absolute() {
        return Ok(());
    }
    Err(format!(
        "{what} is {path:?}, which is not an absolute path: the daemon looks nothing up on a PATH"
    ))
}

impl Programs {
    /// Reads the text of the file.
    pub fn parse(text: &str) -> Result<Self, String> {
        // The message of the reader without the text of the file.
        let file: File = toml::from_str(text).map_err(|error| error.message().to_owned())?;
        let named = [
            ("store", &file.store),
            ("mux", &file.mux),
            ("git", &file.git),
            ("vega", &file.vega),
            ("shim", &file.shim),
        ];
        for (what, path) in named {
            absolute(what, path)?;
        }
        let proof = file
            .proof
            .unwrap_or_else(|| PathBuf::from(crate::proof::DEFAULT_PROGRAM));
        absolute("proof", &proof)?;
        for dir in &file.path {
            absolute("an entry of path", dir)?;
        }
        for (name, program) in &file.harness {
            if !profiles::is_harness_name(name) {
                return Err(format!(
                    "{name:?} is no name of a harness: lowercase letters, digits and dashes"
                ));
            }
            absolute(&format!("the program of the harness {name}"), program)?;
        }
        let worktrees = match file.worktrees {
            Some(worktrees) => {
                absolute("the program of [worktrees]", &worktrees.program)?;
                if worktrees.hook_patience == Some(0) {
                    return Err("hook_patience is zero: no hook could ever run".to_owned());
                }
                Some(WorktreeProgram {
                    program: worktrees.program,
                    hook_patience: worktrees.hook_patience.map(Duration::from_secs),
                })
            }
            None => None,
        };
        Ok(Self {
            store: file.store,
            mux: file.mux,
            git: file.git,
            vega: file.vega,
            shim: file.shim,
            proof,
            path: file.path,
            harness: file.harness,
            worktrees,
        })
    }

    /// Every program the file names, with what it is for: for whoever
    /// checks that each is there.
    pub fn all(&self) -> Vec<(String, &Path)> {
        let mut all = vec![
            (
                "the work store's tool (store)".to_owned(),
                self.store.as_path(),
            ),
            ("the mux's tool (mux)".to_owned(), self.mux.as_path()),
            ("git".to_owned(), self.git.as_path()),
            (
                "the CLI of the sessions (vega)".to_owned(),
                self.vega.as_path(),
            ),
            (
                "the program behind the shims (shim)".to_owned(),
                self.shim.as_path(),
            ),
            (
                "the program that checks the Slayer's signature (proof)".to_owned(),
                self.proof.as_path(),
            ),
        ];
        for (name, program) in &self.harness {
            all.push((format!("the harness {name}"), program.as_path()));
        }
        if let Some(worktrees) = &self.worktrees {
            all.push((
                "the worktree tool ([worktrees] program)".to_owned(),
                worktrees.program.as_path(),
            ));
        }
        all
    }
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

/// Reads the programs from the daemon's home. `None`: the file is not
/// there, and the daemon can run nothing.
pub fn load(home: &Home) -> Result<Option<Programs>, FilesError> {
    let path = home.config().join(PROGRAMS);
    let Some(text) = read(&path)? else {
        return Ok(None);
    };
    match Programs::parse(&text) {
        Ok(programs) => Ok(Some(programs)),
        Err(reason) => Err(FilesError::Invalid { path, reason }),
    }
}

/// The commands of a Project's worktree hooks the Slayer approved, each by
/// its whole text. Without the file: none, and a Project whose hooks have
/// commands gets no worktree until they are listed.
pub fn approvals(home: &Home, project: &vega_core::ProjectKey) -> Result<Vec<String>, FilesError> {
    let path = home.project_config(project).join(APPROVALS);
    let Some(text) = read(&path)? else {
        return Ok(Vec::new());
    };
    let file: Result<ApprovalsFile, _> = toml::from_str(&text);
    match file {
        Ok(file) => Ok(file.approved),
        Err(error) => Err(FilesError::Invalid {
            path,
            reason: error.message().to_owned(),
        }),
    }
}
