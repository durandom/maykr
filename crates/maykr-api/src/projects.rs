//! The Projects of the factory: each with its own work store, ledger, rules
//! and configuration, as the daemon's home holds them.

use std::collections::BTreeMap;

use maykr_core::checkout::Remote;
use maykr_core::rule::RuleSet;
use maykr_core::steering::Steering;
use maykr_core::{
    ArenaName, BeadStore, Checkouts, Forge, Gate, Ledger, Mux, Onboardings, ProjectKey, Repository,
    RoleName, SeatAddress, Terminals, Worktrees,
};
use maykr_engine::Config;
use serde::{Deserialize, Serialize};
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

/// What a Project has for a seat the Slayer takes by hand.
pub struct ByHand {
    /// The terminals of the Arenas of the Project that the daemon did not
    /// start: where the Slayer may sit.
    pub terminals: Box<dyn Terminals>,
    /// What the coordinating role is told when a session of it starts: the
    /// text of the role. Empty when it has none.
    pub prompt: String,
}

/// What the daemon's configuration says about a role the Slayer may have a
/// session opened for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MayOpen {
    /// The harness the role file names.
    pub harness: String,
    /// Every harness that may run the role in its Arena, the preferred one
    /// first.
    pub harnesses: Vec<String>,
    /// Whether the role file proposes that the checks of the harness are
    /// off (yolo).
    pub yolo: bool,
    /// Whether the role file proposes that the Slayer talks with it.
    pub interactive: bool,
    /// The harnesses the daemon knows that may not run it, each with a text
    /// that says why and what to change.
    pub refused: BTreeMap<String, String>,
}

/// What the daemon has for a repository that is no Project yet: where it
/// looks at one, and what opens and keeps the onboarding sessions.
pub struct OnboardParts<M> {
    /// The mux the onboarding sessions run in, with what starts them: on
    /// every Arena of `arenas`.
    pub mux: M,
    /// The look at a path on one of these Arenas.
    pub checkouts: Box<dyn Checkouts>,
    /// The records of the onboarding sessions.
    pub kept: Box<dyn Onboardings>,
    /// The Arenas an onboarding session can run in, the one that is
    /// proposed first, each with what such a session may run as there: as
    /// a session of the coordinating role that the Slayer opens.
    pub arenas: Vec<(ArenaName, MayOpen)>,
}

/// What `add` found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Added {
    /// The Project is new: its work store was created.
    New,
    /// The Project was there already. Nothing was done.
    Existed,
}

/// What the Slayer declares of a Project that is new to the factory: where
/// its repository is and what must pass before work lands. Everything else
/// a Project is configured with has a shipped value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Declaration {
    /// The address of the remote. It names no credential.
    pub remote: String,
    /// The name of the main line on the remote. `None`: the daemon's own
    /// default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// The repository on the hosted forge that a Session may get a token
    /// for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<Repository>,
    /// The check of the gate: a program and its arguments.
    pub check: Vec<String>,
    /// How long the check may take, in seconds.
    pub time_limit: u64,
}

impl Declaration {
    /// Why this is no declaration to write down, if it is none. Said
    /// before a file is written: a file that is there is kept, a wrong one
    /// too.
    pub fn wrong(&self) -> Option<&'static str> {
        if self.remote.trim().is_empty() {
            return Some("the remote is empty");
        }
        if holds_credential(&self.remote) {
            return Some("the address of the remote holds a credential");
        }
        if self
            .base
            .as_deref()
            .is_some_and(|base| base.trim().is_empty())
        {
            return Some("the name of the main line is empty");
        }
        if self
            .check
            .first()
            .is_none_or(|program| program.trim().is_empty())
        {
            return Some("the check names no program");
        }
        if self.time_limit == 0 {
            return Some("the time limit of the check is zero");
        }
        None
    }
}

/// Whether an address of a remote carries a secret:
/// `scheme://user:secret@host`.
pub fn holds_credential(remote: &str) -> bool {
    let Some((_, rest)) = remote.split_once("://") else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or_default();
    authority
        .rsplit_once('@')
        .is_some_and(|(user, _)| user.contains(':'))
}

/// The address of a remote as it can be shown: a secret in it is not.
pub fn without_secret(remote: &str) -> String {
    let split = remote
        .split_once("://")
        .filter(|_| holds_credential(remote));
    let Some((scheme, rest)) = split else {
        return remote.to_owned();
    };
    let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let (login, host) = authority.rsplit_once('@').unwrap_or(("", authority));
    let user = login.split(':').next().unwrap_or_default();
    format!("{scheme}://{user}:***@{host}{path}")
}

/// Why the repository of a remote cannot be onboarded, when its address
/// carries a secret: it would stand in the files of the Project, and in
/// the first message of the onboarding session.
pub fn secret_in(remote: &Remote) -> Option<String> {
    holds_credential(&remote.url).then(|| {
        let name = &remote.name;
        format!(
            "the address of the remote {name} holds a secret, and it would stand in the files of \
             the Project. Take it out with `git remote set-url {name} <address>`, let git's \
             credential helper keep it, and look again"
        )
    })
}

/// One file of a Project's configuration that a declaration is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placed {
    /// Its name below the configuration of the Project.
    pub file: String,
    /// False when a file was there already: it was kept as it is.
    pub written: bool,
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

    /// Writes down what the Slayer declares of a Project, each file of its
    /// configuration only where none is: what a hand wrote is kept. Gives
    /// every file it is for. The Project is not added by it.
    fn declare(
        &mut self,
        project: &ProjectKey,
        declaration: &Declaration,
    ) -> Result<Vec<Placed>, ProjectError> {
        let _ = declaration;
        Err(ProjectError::Unavailable {
            project: project.clone(),
            reason: "these Projects take no declaration".to_owned(),
        })
    }

    /// Takes back what `declare` wrote just now, and only that: the files
    /// it found are not touched. For a Project that was declared and could
    /// not be added: what was declared may be why, and a file that is
    /// there would be kept the next time.
    fn undeclare(&mut self, project: &ProjectKey, files: &[Placed]) {
        let _ = (project, files);
    }

    /// The Projects, in the order of their keys.
    fn list(&self) -> Result<Vec<ProjectKey>, ProjectError>;

    #[allow(clippy::type_complexity)]
    fn open(
        &self,
        project: &ProjectKey,
    ) -> Result<Parts<Self::Store, Self::Mux, Self::Ledger, Self::Gate, Self::Forge>, ProjectError>;

    /// What a seat of the Project needs that the Slayer takes by hand.
    /// `None`: these Projects have no hand on a terminal they did not
    /// start, and no seat is taken by hand.
    fn by_hand(&self, project: &ProjectKey) -> Option<ByHand> {
        let _ = project;
        None
    }

    /// The roles of the Project the Slayer may have a session opened for,
    /// as their role files say it. No Arena is asked for it, and it needs no
    /// hand on a terminal: the daemon starts such a session itself.
    ///
    /// There is no default, for it could only be "none": Projects that wrap
    /// others and forgot to pass this on would refuse every opening, and the
    /// refusal would send the Slayer to a role file that is right.
    fn openings(&self, project: &ProjectKey) -> BTreeMap<RoleName, MayOpen>;

    /// The coordinating role of the Project, when its role file says that it
    /// acts as the Slayer at the forge: its sessions have the login of their
    /// host, and no forge token is minted for them.
    ///
    /// There is no default, as for `openings`: Projects that wrap others and
    /// forgot to pass this on would hand out tokens nobody wants.
    fn acts_as_slayer(&self, project: &ProjectKey) -> Option<RoleName>;

    /// What an onboarding session is looked for, opened and kept with. An
    /// error says why this daemon opens none.
    ///
    /// There is no default, as for `openings`: Projects that wrap others
    /// and forgot to pass this on would open no onboarding session, and
    /// the refusal would send the Slayer to a configuration that is right.
    fn onboarding(&self) -> Result<OnboardParts<Self::Mux>, String>;

    /// The branch the sessions of a seat of the Project work on, when the
    /// daemon starts them: by its name alone, no clone is asked. `None`: it
    /// gives them none, or the Project is not there.
    ///
    /// There is no default, as for `openings`: Projects that wrap others and
    /// forgot to pass this on would know no branch.
    fn branch(&self, project: &ProjectKey, seat: &SeatAddress) -> Option<String>;

    /// The clone of a Project in an Arena, with the worktrees its sessions
    /// work in. `None` when the daemon has no hand on it, or the Project or
    /// the Arena is not there: then no worktree is removed there.
    fn worktrees(&self, project: &ProjectKey, arena: &ArenaName) -> Option<Box<dyn Worktrees>>;
}
