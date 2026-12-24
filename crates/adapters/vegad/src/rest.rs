//! The Projects behind the work stores: everything of a Project but its
//! work. The ledger in a file, the mux with the launcher in front of it,
//! the gate and the forge on the daemon's own clone.
//!
//! A Project is opened once, when the daemon starts or when the Slayer
//! adds it, and what was opened is handed out again for every request:
//! each part is a handle to files and programs, with no state of its own.
//! So a change of the configuration takes effect with the next start of
//! the daemon, and not in the middle of a piece of work.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use vega_api::{Added, Parts, ProjectError, Projects};
use vega_core::harness_config::Host;
use vega_core::steering::Steering;
use vega_core::{ArenaName, ProjectKey, Worktrees};
use vega_daemon::arenas::{Arena, Arenas};
use vega_daemon::launch::{self, Launching, Setup};
use vega_daemon::{
    DaemonConfig, FileLedger, Home, NoStore, Programs, ProjectFiles, evidence, files, programs,
};
use vega_forge_git::{Config as ForgeConfig, Git, GitForge, Identity};
use vega_gate_local::{Config as GateConfig, LocalGate};
use vega_harness_claude::{ClaudeHarness, NAME as HARNESS};
use vega_mux_rex::RexMux;
use vega_worktree_wt::{Config as TreeConfig, Wt, WtWorktrees};

use crate::seats::{ArenaSeats, Seats, Trees};

/// The mux of a Project: the real one, with the launcher in front.
pub type TheMux = Launching<RexMux, ClaudeHarness>;

/// What every Project is opened with: the daemon's own configuration.
#[derive(Debug, Clone)]
pub struct Shared {
    pub home: Home,
    pub daemon: DaemonConfig,
    pub arenas: Arenas,
    pub programs: Programs,
    pub mux: RexMux,
    /// A number from the system, drawn when the daemon started.
    pub seed: u128,
}

/// One Project, opened.
#[derive(Debug, Clone)]
struct Opened {
    files: ProjectFiles,
    ledger: FileLedger,
    gate: LocalGate,
    forge: GitForge,
    seats: Seats,
    sessions: PathBuf,
}

/// See the head of this file.
#[derive(Debug)]
pub struct Rest {
    shared: Shared,
    opened: BTreeMap<ProjectKey, Result<Opened, String>>,
}

/// The directories of a Project in the state tree, beside its work store.
pub mod place {
    use super::{Home, PathBuf, ProjectKey};

    /// The ledger of the Project.
    pub fn ledger(home: &Home, project: &ProjectKey) -> PathBuf {
        home.project_state(project).join("ledger.json")
    }

    /// The daemon's own clone: where a head is checked and lands from.
    pub fn clone(home: &Home, project: &ProjectKey) -> PathBuf {
        home.project_state(project).join("repo")
    }

    /// The runs of the gate.
    pub fn gate(home: &Home, project: &ProjectKey) -> PathBuf {
        home.project_state(project).join("gate")
    }

    /// The directory below which every session has its own.
    pub fn sessions(home: &Home, project: &ProjectKey) -> PathBuf {
        home.project_state(project).join("sessions")
    }

    /// The home the daemon's git runs with: no person's configuration.
    pub fn git_home(home: &Home) -> PathBuf {
        home.state().join("git-home")
    }

    /// Where the worktree tool keeps its settings and approvals.
    pub fn tree_settings(home: &Home) -> PathBuf {
        home.state().join("worktree-settings")
    }
}

/// Gives every start a number nobody can guess: from the system, or,
/// should the system have none at that moment, from the number the daemon
/// drew from the system when it started.
fn salt(seed: u128) -> Box<dyn FnMut() -> u128> {
    let mut starts: u128 = 0;
    Box::new(move || {
        starts += 1;
        let spare = seed ^ starts.wrapping_mul(0x9e37_79b9_7f4a_7c15_f39c_c060_5ced_c835);
        launch::random().unwrap_or(spare)
    })
}

fn private_dir(path: &Path) -> Result<(), String> {
    let made = fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path);
    made.map_err(|error| format!("{} cannot be made: {error}", path.display()))
}

/// The session's `PATH` behind its shims: the directory of its CLI, then
/// what the programs file lists.
pub fn session_path(programs: &Programs) -> Vec<PathBuf> {
    let mut path: Vec<PathBuf> = Vec::new();
    let dirs = programs
        .vega
        .parent()
        .into_iter()
        .chain(programs.path.iter().map(PathBuf::as_path));
    for dir in dirs {
        if !path.iter().any(|held| held == dir) {
            path.push(dir.to_owned());
        }
    }
    path
}

impl Shared {
    fn identity(&self) -> Identity {
        Identity {
            name: self.daemon.author.name.clone(),
            email: self.daemon.author.email.clone(),
        }
    }

    fn git(&self) -> Git {
        Git::new(&self.programs.git, place::git_home(&self.home))
    }

    /// A clone of the Project's repository with the worktrees beside it.
    fn forge(
        &self,
        file: &evidence::ForgeFile,
        clone: PathBuf,
        worktrees: PathBuf,
    ) -> Result<GitForge, String> {
        let namespace = self.daemon.namespace.clone();
        let config = ForgeConfig {
            git: self.git(),
            clone,
            worktrees,
            remote: file.remote.clone(),
            base: file.base.clone(),
            namespace: namespace.unwrap_or_else(|| vega_forge_git::DEFAULT_NAMESPACE.to_owned()),
            identity: self.identity(),
        };
        GitForge::open(config).map_err(|error| error.to_string())
    }

    /// What one Arena gives the sessions of the Project.
    fn arena_seats(
        &self,
        project: &ProjectKey,
        arena: &Arena,
        file: &evidence::ForgeFile,
        approved: &[String],
    ) -> Result<ArenaSeats, String> {
        let name = &arena.name;
        let missing = |what: &str| {
            format!(
                "the arena {name} runs sessions of this project and names no {what} in {}",
                vega_daemon::arenas::ARENAS
            )
        };
        let home = arena.home.clone().ok_or_else(|| missing("home"))?;
        let work = arena.work.clone().ok_or_else(|| missing("work"))?;
        if arena.mux.is_none() {
            return Err(missing("mux"));
        }
        let dir = work.join(project.as_str());
        let forge = self.forge(file, dir.join("clone"), dir.join("worktrees"))?;
        let trees = match &self.programs.worktrees {
            None => Trees::Git(Box::new(forge)),
            Some(tool) => {
                let settings = place::tree_settings(&self.home);
                let mut wt = Wt::new(&tool.program, &self.git(), settings);
                if let Some(patience) = tool.hook_patience {
                    wt = wt.hook_patience(patience);
                }
                let approved = approved.to_vec();
                Trees::Tool(Box::new(WtWorktrees::new(
                    forge,
                    TreeConfig { wt, approved },
                )))
            }
        };
        let own = format!("unix:{}", self.home.socket().display());
        Ok(ArenaSeats {
            trees,
            host: Host { home },
            daemon: arena.daemon.clone().unwrap_or(own),
        })
    }

    fn open(&self, project: &ProjectKey) -> Result<Opened, String> {
        let home = &self.home;
        let files = files::load(home, project).map_err(|error| error.to_string())?;
        for (role, setup) in &files.setups {
            if setup.harness != HARNESS {
                return Err(format!(
                    "the role {role} names the harness {}, and this daemon has only {HARNESS}",
                    setup.harness
                ));
            }
        }
        let forge_file = evidence::forge(home, project).map_err(|error| error.to_string())?;
        let gate_file = evidence::gate(home, project).map_err(|error| error.to_string())?;
        let approved = programs::approvals(home, project).map_err(|error| error.to_string())?;

        // The daemon's own clone: what is checked and what lands. No seat
        // works in it; its worktree directory stays empty.
        let state = home.project_state(project);
        private_dir(&state)?;
        let forge = self.forge(
            &forge_file,
            place::clone(home, project),
            state.join("no-seats"),
        )?;
        let runs = place::gate(home, project);
        private_dir(&runs)?;
        let gate = LocalGate::new(GateConfig {
            repo: forge.repo().clone(),
            runs,
            command: gate_file.command,
            time_limit: gate_file.time_limit,
            evidence_bytes: gate_file.evidence_bytes,
            env: gate_file
                .env
                .into_iter()
                .map(|(name, value)| (name.into(), value.into()))
                .collect(),
            identity: self.identity(),
        })
        .map_err(|error| error.to_string())?;

        // Every Arena a role of the Project runs in gets its clone.
        let mut arenas: BTreeMap<ArenaName, ArenaSeats> = BTreeMap::new();
        for role in files.config.roles.values() {
            if arenas.contains_key(&role.arena) {
                continue;
            }
            let Some(arena) = self.arenas.get(&role.arena) else {
                return Err(format!("the arena {} is not declared", role.arena));
            };
            let seats = self.arena_seats(project, arena, &forge_file, &approved)?;
            arenas.insert(role.arena.clone(), seats);
        }
        let sessions = place::sessions(home, project);
        private_dir(&sessions)?;
        Ok(Opened {
            files,
            ledger: FileLedger::new(place::ledger(home, project)),
            gate,
            forge,
            seats: Seats {
                arenas,
                shim: self.programs.shim.clone(),
                vega: self.programs.vega.clone(),
                path: session_path(&self.programs),
            },
            sessions,
        })
    }

    fn harness(&self) -> Result<ClaudeHarness, String> {
        let Some(program) = self.programs.harness.get(HARNESS) else {
            return Err(format!(
                "{} names no program for the harness {HARNESS}",
                programs::PROGRAMS
            ));
        };
        Ok(ClaudeHarness {
            program: program.clone(),
            path: session_path(&self.programs),
        })
    }
}

impl Rest {
    /// The Projects of this home, none opened yet: the work stores in
    /// front tell which there are.
    pub fn new(shared: Shared) -> Self {
        Self {
            shared,
            opened: BTreeMap::new(),
        }
    }

    /// Every Project that could not be opened, with the reason.
    pub fn failed(&self) -> Vec<(ProjectKey, String)> {
        let failed = |(project, opened): (&ProjectKey, &Result<Opened, String>)| {
            let reason = opened.as_ref().err()?;
            Some((project.clone(), reason.clone()))
        };
        self.opened.iter().filter_map(failed).collect()
    }
}

fn unavailable(project: &ProjectKey, reason: &str) -> ProjectError {
    ProjectError::Unavailable {
        project: project.clone(),
        reason: reason.to_owned(),
    }
}

impl Projects for Rest {
    type Store = NoStore;
    type Mux = TheMux;
    type Ledger = FileLedger;
    type Gate = LocalGate;
    type Forge = GitForge;

    fn add(&mut self, project: &ProjectKey) -> Result<Added, ProjectError> {
        if matches!(self.opened.get(project), Some(Ok(_))) {
            return Ok(Added::Existed);
        }
        // Not opened yet, or not opened the last time: tried anew.
        let opened = self.shared.open(project);
        let answer = match &opened {
            Ok(_) => Ok(Added::New),
            Err(reason) => Err(unavailable(project, reason)),
        };
        self.opened.insert(project.clone(), opened);
        answer
    }

    fn list(&self) -> Result<Vec<ProjectKey>, ProjectError> {
        Ok(self.opened.keys().cloned().collect())
    }

    fn open(
        &self,
        project: &ProjectKey,
    ) -> Result<Parts<NoStore, TheMux, FileLedger, LocalGate, GitForge>, ProjectError> {
        let opened = match self.opened.get(project) {
            None => {
                return Err(ProjectError::Unknown {
                    project: project.clone(),
                });
            }
            Some(Err(reason)) => return Err(unavailable(project, reason)),
            Some(Ok(opened)) => opened,
        };
        let harness = self
            .shared
            .harness()
            .map_err(|reason| unavailable(project, &reason))?;
        // The one directory and the one user of the setup are never used:
        // every session is given its place.
        let setup = Setup {
            roles: opened.files.setups.clone(),
            sessions: opened.sessions.clone(),
            work_dir: opened.sessions.clone(),
            host: Host {
                home: opened.sessions.clone(),
            },
            daemon: format!("unix:{}", self.shared.home.socket().display()),
            salt: salt(self.shared.seed),
        };
        let mux = Launching::new(self.shared.mux.clone(), harness, setup)
            .placing(Box::new(opened.seats.clone()));
        Ok(Parts {
            store: NoStore,
            mux,
            ledger: opened.ledger.clone(),
            gate: opened.gate.clone(),
            forge: opened.forge.clone(),
            rules: opened.files.rules.clone(),
            config: opened.files.config.clone(),
            steering: Steering::default(),
        })
    }

    fn worktrees(&self, project: &ProjectKey, arena: &ArenaName) -> Option<Box<dyn Worktrees>> {
        let opened = self.opened.get(project)?.as_ref().ok()?;
        let seats = opened.seats.arenas.get(arena)?;
        Some(match &seats.trees {
            Trees::Git(forge) => forge.clone(),
            Trees::Tool(tool) => tool.clone(),
        })
    }
}
