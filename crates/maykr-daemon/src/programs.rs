//! The programs the daemon runs and hands to its sessions, as its
//! configuration names them.
//!
//! ```text
//! <config>/tools.toml
//!     store = "/opt/maykr/bin/store-tool"    the work store's tool
//!     mux   = "/opt/maykr/bin/mux-tool"      the mux's tool
//!     git   = "/usr/bin/git"
//!     maykr  = "/opt/maykr/bin/maykr"          the CLI of the sessions
//!     shim  = "/opt/maykr/bin/maykr-shim"     the program behind their shims
//!     guard = "/opt/maykr/bin/guard-tool"    judges their commands; as a rule left out
//!     hud   = "/opt/maykr/bin/maykr-hud"     the HUD the daemon keeps on its host;
//!                                            left out, the one beside the daemon
//!     proof = "/usr/bin/ssh-keygen"          checks the Slayer's signature
//!     path  = ["/usr/bin", "/bin"]           a session's PATH behind its shims
//!     ssh   = "/usr/bin/ssh"                 runs the commands on another host
//!
//!     [harness]
//!     <name> = "/path/to/its/program"        one line per harness a role names
//!
//!     [worktrees]                            without it: plain git worktrees
//!     program = "/opt/maykr/bin/worktree-tool"
//!     hook_patience = 45                     seconds a Project's hook may take, 45 at most
//!
//!     [arena.triton]                         the programs on an Arena that is
//!     mux  = "/opt/maykr/bin/mux-tool"       another host, by their paths there
//!     git  = "/usr/bin/git"
//!     maykr = "/opt/maykr/bin/maykr"
//!     shim = "/opt/maykr/bin/maykr-shim"
//!     guard = "/opt/maykr/bin/guard-tool"    as a rule left out
//!     path = ["/usr/bin", "/bin"]
//!     [arena.triton.harness]                 and [arena.triton.worktrees]
//!     <name> = "/path/to/its/program"
//!
//!     [release.maykr]                         what the daemon places on the
//!     version = "0.1.0"                      Arenas that say "managed"
//!     from = "/srv/maykr/releases"           a directory of this host, or https://
//!     [release.maykr.files]                   linux-x64, linux-arm64, macos-x64,
//!     linux-x64 = { file = "maykr.tar.gz", sha256 = "<64 hex digits>" }
//! ```
//!
//! In the table of an Arena that is another host, `maykr`, `shim`, the
//! program of a harness and that of the worktree tool may be the word
//! "managed" in place of a path: the daemon puts the program there and
//! knows where. A path is a program a person placed: the daemon checks it
//! and never changes it. `mux`, `git` and `path` are always paths.
//!
//! `guard` is the tool that judges every command of a Session, before it
//! runs (`maykr_core::guard`). It is named only where a person placed it.
//! Left out, at the top or in the table of an Arena, it is the copy the
//! daemon places by itself, and never "no guard".
//!
//! An Arena that is another host has nothing of the daemon's: without a
//! table of its own no session is placed there. An Arena on the daemon's
//! host needs none, and is given one only to differ from the rest. Its mux
//! is asked with the daemon's own tool, so its table names none.
//!
//! Every path is absolute: the daemon looks nothing up on a `PATH`, its
//! own or anybody's. Nothing here is a secret, and nothing here is run by
//! reading the file.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use maykr_api::ONE_CALL;
use maykr_core::ArenaName;
use serde::Deserialize;

use crate::tools::{Origin, Platform, Release, ReleaseFile, is_sha256};
use crate::{FilesError, Home, profiles};

/// The name of the file in the configuration tree.
pub const PROGRAMS: &str = "tools.toml";

/// The name of the file of a Project that lists the commands of its
/// worktree hooks the Slayer approved.
pub const APPROVALS: &str = "worktrees.toml";

/// What stands in the table of an Arena in place of a path when the daemon
/// places the program itself.
pub const MANAGED: &str = "managed";

/// A program of an Arena the daemon can place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placed<'a> {
    /// The CLI of the sessions.
    Maykr,
    /// The program behind their shims.
    Shim,
    /// The harness of this name.
    Harness(&'a str),
    /// The worktree tool.
    Worktrees,
    /// The tool that judges the commands of the sessions.
    Guard,
}

/// What the guard's tool is called where the programs are listed.
pub const GUARD_IS_FOR: &str = "the guard's tool (guard)";

/// Whether the daemon places this program.
pub fn is_managed(program: &Path) -> bool {
    program == Path::new(MANAGED)
}

/// What `tools.toml` says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Programs {
    pub store: PathBuf,
    pub mux: PathBuf,
    pub git: PathBuf,
    pub maykr: PathBuf,
    pub shim: PathBuf,
    /// The guard's tool, when a person placed it. `None`: the daemon's own
    /// copy.
    pub guard: Option<PathBuf>,
    /// The HUD the daemon keeps on its own host. `None`: the program beside
    /// the daemon's own.
    pub hud: Option<PathBuf>,
    pub proof: PathBuf,
    /// A session's `PATH` behind its shims and the directory of its CLI.
    pub path: Vec<PathBuf>,
    /// The program of each harness, by the name the role files use.
    pub harness: BTreeMap<String, PathBuf>,
    pub worktrees: Option<WorktreeProgram>,
    /// The program that runs commands on another host.
    pub ssh: PathBuf,
    /// The programs of the Arenas that have a table of their own.
    pub arenas: BTreeMap<ArenaName, ArenaPrograms>,
    /// What the daemon places on Arenas that are another host, by the name
    /// of the tool.
    pub releases: BTreeMap<String, Release>,
}

/// The programs an Arena gives its sessions, by their paths there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArenaPrograms {
    /// The mux's tool there: only an Arena that is another host has one.
    pub mux: Option<PathBuf>,
    pub git: PathBuf,
    pub maykr: PathBuf,
    pub shim: PathBuf,
    /// The guard's tool. `None`: the daemon's own copy there, whose path
    /// `settled` puts here.
    pub guard: Option<PathBuf>,
    pub path: Vec<PathBuf>,
    pub harness: BTreeMap<String, PathBuf>,
    pub worktrees: Option<WorktreeProgram>,
}

/// Where the program that reaches another host is unless the file says
/// otherwise.
pub const DEFAULT_SSH: &str = "/usr/bin/ssh";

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
    maykr: PathBuf,
    shim: PathBuf,
    guard: Option<PathBuf>,
    hud: Option<PathBuf>,
    proof: Option<PathBuf>,
    path: Vec<PathBuf>,
    #[serde(default)]
    harness: BTreeMap<String, PathBuf>,
    worktrees: Option<WorktreeFile>,
    ssh: Option<PathBuf>,
    #[serde(default)]
    arena: BTreeMap<ArenaName, ArenaFile>,
    #[serde(default)]
    release: BTreeMap<String, ReleaseTable>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReleaseTable {
    version: String,
    from: String,
    files: BTreeMap<String, FileTable>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileTable {
    file: String,
    sha256: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ArenaFile {
    mux: Option<PathBuf>,
    git: PathBuf,
    maykr: PathBuf,
    shim: PathBuf,
    guard: Option<PathBuf>,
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

/// A path on an Arena, or the word for "the daemon places it".
fn absolute_or_managed(what: &str, path: &Path) -> Result<(), String> {
    if is_managed(path) {
        return Ok(());
    }
    absolute(what, path).map_err(|error| format!("{error}; or {MANAGED:?}: the daemon places it"))
}

/// The guard's tool where a person placed it. Every other one the daemon
/// places, so no word stands for that.
fn placed_guard(guard: Option<&PathBuf>) -> Result<(), String> {
    let refused = guard.map_or(Ok(()), |guard| absolute("guard", guard));
    refused.map_err(|error| format!("{error}. Leave it out, and the daemon places it"))
}

impl ReleaseTable {
    fn read(self) -> Result<Release, String> {
        let version = self.version.parse();
        let version = version.map_err(|error| format!("version: {error}"))?;
        let from = if self.from.starts_with('/') {
            Origin::Directory(self.from.into())
        } else if self.from.starts_with("https://") {
            Origin::Address(self.from.trim_end_matches('/').to_owned())
        } else {
            return Err(
                "from is neither the absolute path of a directory on this host nor an https address"
                    .to_owned(),
            );
        };
        let mut files = Vec::new();
        for (platform, file) in self.files {
            let platform = Platform::from_name(&platform)?;
            let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+');
            let plain = file.file.starts_with(|c: char| c.is_ascii_alphanumeric());
            if !plain || !file.file.chars().all(allowed) {
                return Err(format!(
                    "the file for {platform} is {:?}, which is no plain name of a file",
                    file.file
                ));
            }
            if !is_sha256(&file.sha256) {
                return Err(format!(
                    "the sha256 for {platform} is not 64 hex digits: nothing is placed without one"
                ));
            }
            let sha256 = file.sha256.to_ascii_lowercase();
            let file = file.file;
            files.push((platform, ReleaseFile { file, sha256 }));
        }
        if files.is_empty() {
            return Err("files names no archive".to_owned());
        }
        Ok(Release {
            version,
            from,
            files,
        })
    }
}

fn harnesses(
    harness: &BTreeMap<String, PathBuf>,
    may_be: fn(&str, &Path) -> Result<(), String>,
) -> Result<(), String> {
    for (name, program) in harness {
        if !profiles::is_harness_name(name) {
            return Err(format!(
                "{name:?} is no name of a harness: lowercase letters, digits and dashes"
            ));
        }
        may_be(&format!("the program of the harness {name}"), program)?;
    }
    Ok(())
}

fn worktree_program(
    file: Option<WorktreeFile>,
    may_be: fn(&str, &Path) -> Result<(), String>,
) -> Result<Option<WorktreeProgram>, String> {
    let Some(worktrees) = file else {
        return Ok(None);
    };
    may_be("the program of [worktrees]", &worktrees.program)?;
    if worktrees.hook_patience == Some(0) {
        return Err("hook_patience is zero: no hook could ever run".to_owned());
    }
    let most = ONE_CALL.as_secs();
    if let Some(asked) = worktrees.hook_patience.filter(|asked| *asked > most) {
        return Err(format!(
            "hook_patience is {asked}, and every request would wait that long for a hook that \
             hangs: {most} seconds at most"
        ));
    }
    Ok(Some(WorktreeProgram {
        program: worktrees.program,
        hook_patience: worktrees.hook_patience.map(Duration::from_secs),
    }))
}

impl ArenaFile {
    fn read(self) -> Result<ArenaPrograms, String> {
        if let Some(mux) = &self.mux {
            absolute("mux", mux)?;
        }
        absolute("git", &self.git)?;
        absolute_or_managed("maykr", &self.maykr)?;
        absolute_or_managed("shim", &self.shim)?;
        // They are one release: the shims call the CLI.
        if is_managed(&self.maykr) != is_managed(&self.shim) {
            return Err(format!(
                "maykr and shim are placed together: both are {MANAGED:?}, or both are paths"
            ));
        }
        placed_guard(self.guard.as_ref())?;
        for dir in &self.path {
            absolute("an entry of path", dir)?;
        }
        harnesses(&self.harness, absolute_or_managed)?;
        Ok(ArenaPrograms {
            mux: self.mux,
            git: self.git,
            maykr: self.maykr,
            shim: self.shim,
            guard: self.guard,
            path: self.path,
            harness: self.harness,
            worktrees: worktree_program(self.worktrees, absolute_or_managed)?,
        })
    }
}

impl ArenaPrograms {
    /// The same, with the path of every program the daemon places as `at`
    /// names it, the guard's among them. `None` from `at`: it places no such program.
    pub fn settled(mut self, at: impl Fn(Placed<'_>) -> Option<PathBuf>) -> Result<Self, String> {
        let settle = |program: &mut PathBuf, which: Placed<'_>| {
            if !is_managed(program) {
                return Ok(());
            }
            let known = at(which).ok_or_else(|| {
                format!("{which:?} is {MANAGED:?}, and the daemon places no such program there")
            });
            known.map(|path| *program = path)
        };
        settle(&mut self.maykr, Placed::Maykr)?;
        settle(&mut self.shim, Placed::Shim)?;
        for (name, program) in &mut self.harness {
            settle(program, Placed::Harness(name))?;
        }
        if let Some(worktrees) = &mut self.worktrees {
            settle(&mut worktrees.program, Placed::Worktrees)?;
        }
        let mut guard = self.guard.unwrap_or_else(|| MANAGED.into());
        settle(&mut guard, Placed::Guard)?;
        self.guard = Some(guard);
        Ok(self)
    }

    /// Every program, with what it is for.
    pub fn all(&self) -> Vec<(String, &Path)> {
        let mut all = vec![
            ("git".to_owned(), self.git.as_path()),
            (
                "the CLI of the sessions (maykr)".to_owned(),
                self.maykr.as_path(),
            ),
            (
                "the program behind the shims (shim)".to_owned(),
                self.shim.as_path(),
            ),
        ];
        if let Some(mux) = &self.mux {
            all.push(("the mux's tool (mux)".to_owned(), mux.as_path()));
        }
        if let Some(guard) = &self.guard {
            all.push((GUARD_IS_FOR.to_owned(), guard.as_path()));
        }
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

impl Programs {
    /// The programs of an Arena: those of its own table, or, on the
    /// daemon's own host, those of the daemon. `None`: the Arena is
    /// another host, and nobody said what is there.
    pub fn on(&self, arena: &ArenaName, is_here: bool) -> Option<ArenaPrograms> {
        if let Some(own) = self.arenas.get(arena) {
            return Some(own.clone());
        }
        is_here.then(|| ArenaPrograms {
            mux: None,
            git: self.git.clone(),
            maykr: self.maykr.clone(),
            shim: self.shim.clone(),
            guard: self.guard.clone(),
            path: self.path.clone(),
            harness: self.harness.clone(),
            worktrees: self.worktrees.clone(),
        })
    }

    /// Reads the text of the file.
    pub fn parse(text: &str) -> Result<Self, String> {
        // The message of the reader without the text of the file.
        let file: File = toml::from_str(text).map_err(|error| error.message().to_owned())?;
        let named = [
            ("store", &file.store),
            ("mux", &file.mux),
            ("git", &file.git),
            ("maykr", &file.maykr),
            ("shim", &file.shim),
        ];
        for (what, path) in named {
            absolute(what, path)?;
        }
        let proof = file
            .proof
            .unwrap_or_else(|| PathBuf::from(crate::proof::DEFAULT_PROGRAM));
        absolute("proof", &proof)?;
        placed_guard(file.guard.as_ref())?;
        if let Some(hud) = &file.hud {
            absolute("hud", hud)?;
        }
        for dir in &file.path {
            absolute("an entry of path", dir)?;
        }
        harnesses(&file.harness, absolute)?;
        let worktrees = worktree_program(file.worktrees, absolute)?;
        let ssh = file.ssh.unwrap_or_else(|| DEFAULT_SSH.into());
        absolute("ssh", &ssh)?;
        let mut arenas = BTreeMap::new();
        for (name, table) in file.arena {
            let read = table.read();
            let read = read.map_err(|error| format!("[arena.{name}]: {error}"))?;
            arenas.insert(name, read);
        }
        let mut releases = BTreeMap::new();
        for (name, table) in file.release {
            let read = table.read();
            let read = read.map_err(|error| format!("[release.{name}]: {error}"))?;
            releases.insert(name, read);
        }
        Ok(Self {
            store: file.store,
            mux: file.mux,
            git: file.git,
            maykr: file.maykr,
            shim: file.shim,
            guard: file.guard,
            hud: file.hud,
            proof,
            path: file.path,
            harness: file.harness,
            worktrees,
            ssh,
            arenas,
            releases,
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
                "the CLI of the sessions (maykr)".to_owned(),
                self.maykr.as_path(),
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
        if let Some(guard) = &self.guard {
            all.push((GUARD_IS_FOR.to_owned(), guard.as_path()));
        }
        if let Some(hud) = &self.hud {
            all.push(("the HUD (hud)".to_owned(), hud.as_path()));
        }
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
pub fn approvals(home: &Home, project: &maykr_core::ProjectKey) -> Result<Vec<String>, FilesError> {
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
