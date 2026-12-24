//! The place of one session: the worktree of its seat in its Arena, the
//! shims in front of its tools, and the user whose harness it runs with.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use vega_core::harness_config::Host;
use vega_core::{ArenaName, LaunchSpec, SummonId, Worktrees};
use vega_daemon::launch::{Place, Placing};
use vega_forge_git::GitForge;
use vega_shims::{Session, materialise, session_env};
use vega_worktree_wt::WtWorktrees;

/// The name of the directory of the shims in a session's own directory.
pub const SHIMS: &str = "shims";

/// Who makes the worktrees of an Arena.
#[derive(Debug, Clone)]
pub enum Trees {
    /// Plain git.
    Git(Box<GitForge>),
    /// The worktree tool, which also runs the Project's hooks.
    Tool(Box<WtWorktrees>),
}

impl Trees {
    fn worktrees(&mut self) -> &mut dyn Worktrees {
        match self {
            Self::Git(forge) => forge.as_mut(),
            Self::Tool(tool) => tool.as_mut(),
        }
    }
}

/// What an Arena gives the sessions of one Project.
#[derive(Debug, Clone)]
pub struct ArenaSeats {
    pub trees: Trees,
    /// The user the sessions run as there.
    pub host: Host,
    /// How a session there reaches the daemon.
    pub daemon: String,
}

/// The places of the sessions of one Project, per Arena.
#[derive(Debug, Clone)]
pub struct Seats {
    pub arenas: BTreeMap<ArenaName, ArenaSeats>,
    /// The program behind the shims.
    pub shim: PathBuf,
    /// The CLI of the sessions.
    pub vega: PathBuf,
    /// A session's `PATH` behind its shims: the directory of the CLI
    /// first.
    pub path: Vec<PathBuf>,
}

fn text(what: &str, value: OsString) -> Result<String, String> {
    value
        .into_string()
        .map_err(|_| format!("{what} is not text, and the mux carries only text"))
}

impl Placing for Seats {
    fn place(
        &mut self,
        arena: &ArenaName,
        _: &SummonId,
        spec: &LaunchSpec,
        session_dir: &Path,
    ) -> Result<Place, String> {
        let Some(seats) = self.arenas.get_mut(arena) else {
            return Err(format!(
                "the arena {arena} has no place for a session: it needs a home, a work \
                 directory and a mux in the arenas file"
            ));
        };
        // The newest main line first: a worktree starts from it.
        let trees = seats.trees.worktrees();
        trees.sync().map_err(|error| error.to_string())?;
        let tree = trees
            .worktree(&spec.seat)
            .map_err(|error| error.to_string())?;

        let shims = session_dir.join(SHIMS);
        let made = fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&shims)
            .and_then(|()| materialise(&shims, &self.shim));
        made.map_err(|error| format!("the shims of the session cannot be made: {error}"))?;

        let path = std::env::join_paths(&self.path)
            .map_err(|error| format!("the PATH of the session cannot be put together: {error}"))?;
        let session = Session {
            shims,
            path,
            worktree: tree.path.clone(),
            vega: self.vega.clone(),
        };
        let mut env = BTreeMap::new();
        for (name, value) in session_env(&session) {
            let name = text("the name of a variable", name)?;
            let value = text(&format!("the value of {name}"), value)?;
            env.insert(name, value);
        }
        Ok(Place {
            work_dir: tree.path,
            host: seats.host.clone(),
            env,
            daemon: Some(seats.daemon.clone()),
        })
    }
}
