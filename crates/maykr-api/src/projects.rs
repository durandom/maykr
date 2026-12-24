//! The Projects of the factory: each with its own work store, ledger, rules
//! and configuration, as the daemon's home holds them.

use maykr_core::rule::RuleSet;
use maykr_core::steering::Steering;
use maykr_core::{ArenaName, BeadStore, Forge, Gate, Ledger, Mux, ProjectKey, Worktrees};
use maykr_engine::Config;
use thiserror::Error;

/// Everything an engine for one Project is built from.
#[derive(Debug)]
pub struct Parts<S, M, L, G, F> {
    pub store: S,
    pub mux: M,
    pub ledger: L,
    pub gate: G,
    pub forge: F,
    pub rules: RuleSet,
    pub config: Config,
    pub steering: Steering,
}

/// What `add` found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Added {
    /// The Project is new: its work store was created.
    New,
    /// The Project was there already. Nothing was done.
    Existed,
}

/// Why the Projects could not be asked.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ProjectError {
    #[error("there is no project {project}")]
    Unknown { project: ProjectKey },

    /// The work store could not be created, or the configuration of the
    /// Project cannot be read. Unknown stops.
    #[error("the project {project} is not available: {reason}")]
    Unavailable { project: ProjectKey, reason: String },
}

/// The Projects facade: add one, list them, and hand out what an engine for
/// one of them runs over.
///
/// Rules, roles and limits come from the daemon's configuration, never from
/// a Project's repository. The engine keeps nothing between two calls, so
/// `open` may be asked for every request: what it hands out are handles to
/// the same work store and the same ledger each time.
pub trait Projects {
    type Store: BeadStore;
    type Mux: Mux;
    type Ledger: Ledger;
    type Gate: Gate;
    type Forge: Forge;

    /// Adds a Project and creates its work store. Adding one that is there
    /// already does nothing.
    fn add(&mut self, project: &ProjectKey) -> Result<Added, ProjectError>;

    /// The Projects, in the order of their keys.
    fn list(&self) -> Result<Vec<ProjectKey>, ProjectError>;

    #[allow(clippy::type_complexity)]
    fn open(
        &self,
        project: &ProjectKey,
    ) -> Result<Parts<Self::Store, Self::Mux, Self::Ledger, Self::Gate, Self::Forge>, ProjectError>;

    /// The clone of a Project in an Arena, with the worktrees its sessions
    /// work in. `None` when the daemon has no hand on it, or the Project or
    /// the Arena is not there: then no worktree is removed there.
    fn worktrees(&self, project: &ProjectKey, arena: &ArenaName) -> Option<Box<dyn Worktrees>>;
}
