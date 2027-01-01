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
use std::rc::Rc;

use maykr_api::{
    Added, ByHand, Declaration, MayOpen, OnboardParts, Parts, Placed, ProjectError, Projects,
};
use maykr_core::harness_config::Host;
use maykr_core::steering::Steering;
use maykr_core::{ArenaName, GuardCall, Mux, ProjectKey, RoleName, SeatAddress, Worktrees};
use maykr_daemon::allowed::Known;
use maykr_daemon::arenas::{Arena, Arenas};
use maykr_daemon::launch::{self, Ground, Launching, Setup};
use maykr_daemon::programs::ArenaPrograms;
use maykr_daemon::{
    DaemonConfig, FileLedger, Home, NoStore, Programs, ProjectFiles, Watched, evidence, files,
    programs,
};
use maykr_forge_git::{Config as ForgeConfig, Git, GitForge, Identity, branch_of};
use maykr_gate_local::{Config as GateConfig, LocalGate};
use maykr_harness_claude::{ArenaHarness, ClaudeHarness, EFFORT, NAME as HARNESS};
use maykr_mux_rex::RexMux;
use maykr_worktree_wt::{Config as TreeConfig, Wt, WtWorktrees};

use crate::arena_tools::programs_on;
use crate::dropped::Held;
use crate::onboard::Onboard;
use crate::seats::{ArenaClone, ArenaSeats, Seats, Trees, guard_rules, session_path};
use crate::ways::{Ways, is_here};

/// The mux of a Project: the real one, with the launcher in front.
pub type TheMux = Launching<Watched<RexMux>, ArenaHarness>;

/// The harnesses this daemon has an adapter for. The daemon and its check
/// read the files of a Project with the same ones.
pub fn known() -> Vec<Known> {
    vec![Known {
        name: HARNESS.to_owned(),
        several: false,
        effort: Some(EFFORT.to_owned()),
    }]
}

/// How git reaches the remote from an Arena that is another host, when the
/// remote is behind ssh: with nobody there to answer a question.
pub(crate) const FAR_GIT_SSH: &str = "ssh -o BatchMode=yes";

/// What every Project is opened with: the daemon's own configuration.
#[derive(Debug, Clone)]
pub struct Shared {
    pub home: Home,
    pub daemon: DaemonConfig,
    pub arenas: Arenas,
    pub programs: Programs,
    pub mux: RexMux,
    /// How a command is run in the Arenas that are another host.
    pub ways: Ways,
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
    held: Held,
    /// What onboarding sessions are opened with, or why none is.
    onboard: Result<Onboard, String>,
}

/// The directories of a Project in the state tree, beside its work store.
pub mod place {
    use super::{Home, PathBuf, ProjectKey};

    /// Below the work directory of an Arena that is another host: what the
    /// daemon keeps there for every Project. No Project has a dot in its
    /// name.
    pub const THERE: &str = ".maykr";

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
pub(crate) fn salt(seed: u128) -> Box<dyn FnMut() -> u128> {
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

    /// What the names of the branches of the seats begin with.
    fn namespace(&self) -> &str {
        let named = self.daemon.namespace.as_deref();
        named.unwrap_or(maykr_forge_git::DEFAULT_NAMESPACE)
    }

    /// A clone of the Project's repository with the worktrees beside it.
    fn forge_config(
        &self,
        git: Git,
        file: &evidence::ForgeFile,
        clone: PathBuf,
        worktrees: PathBuf,
    ) -> ForgeConfig {
        ForgeConfig {
            git,
            clone,
            worktrees,
            remote: file.remote.clone(),
            base: file.base.clone(),
            namespace: self.namespace().to_owned(),
        }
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
                maykr_daemon::arenas::ARENAS
            )
        };
        let home = arena.home.clone().ok_or_else(|| missing("home"))?;
        let work = arena.work.clone().ok_or_else(|| missing("work"))?;
        if arena.mux.is_none() {
            return Err(missing("mux"));
        }
        let programs = programs_on(arena, &self.programs, &self.home.tools())?.ok_or_else(|| {
            format!(
                "the arena {name} is another host, and {} has no [arena.{name}] with the programs there",
                programs::PROGRAMS
            )
        })?;
        let daemon = match &arena.daemon {
            Some(daemon) => daemon.clone(),
            None if is_here(arena) => format!("unix:{}", self.home.socket().display()),
            None => return Err(missing("daemon, and it is another host")),
        };
        let dir = work.join(project.as_str());
        let exec = self.ways.exec(name);
        let (git, settings) = match &exec {
            None => (
                Git::new(&programs.git, place::git_home(&self.home)),
                place::tree_settings(&self.home),
            ),
            Some(exec) => {
                let own = work.join(place::THERE);
                let git = Git::new(&programs.git, own.join("git-home"))
                    .env("GIT_SSH_COMMAND", FAR_GIT_SSH)
                    .on(Rc::clone(exec), name.clone());
                (git, own.join("worktree-settings"))
            }
        };
        let config = self.forge_config(git.clone(), file, dir.join("clone"), dir.join("worktrees"));
        let (tool, approved) = (programs.worktrees.clone(), approved.to_vec());
        // Said when the Project is opened, and not at a launch.
        let guard = guard_rules(&self.home, Some(project))?;
        let clone = ArenaClone::later(move || {
            let forge = GitForge::open(config.clone()).map_err(|error| error.to_string())?;
            let Some(tool) = &tool else {
                return Ok(Trees::Git(Box::new(forge)));
            };
            let mut wt = Wt::new(&tool.program, &git, &settings);
            if let Some(patience) = tool.hook_patience {
                wt = wt.hook_patience(patience);
            }
            let approved = approved.clone();
            let trees = WtWorktrees::new(forge, TreeConfig { wt, approved });
            Ok(Trees::Tool(Box::new(trees)))
        });
        let ground = self.ways.files(name).map(|files| Ground {
            files,
            sessions: dir.join("sessions"),
        });
        // On the daemon's own host a clone that cannot be made is known at
        // once; another host may only be away for now.
        if ground.is_none() {
            clone.open()?;
        }
        Ok(ArenaSeats {
            clone,
            host: Host { home },
            daemon,
            programs,
            guard,
            ground,
        })
    }

    /// The places of a Project's sessions: every Arena one of its roles
    /// runs in gets its clone.
    pub fn seats(&self, project: &ProjectKey, files: &ProjectFiles) -> Result<Seats, String> {
        let forge = evidence::forge(&self.home, project).map_err(|error| error.to_string())?;
        let approved =
            programs::approvals(&self.home, project).map_err(|error| error.to_string())?;
        let mut seats = Seats {
            contacts: self.ways.contacts(),
            author: forge.author.clone(),
            acts_as_slayer: files.acts_as_slayer.clone(),
            ..Seats::default()
        };
        for role in files.config.roles.values() {
            if seats.arenas.contains_key(&role.arena) {
                continue;
            }
            let Some(arena) = self.arenas.get(&role.arena) else {
                return Err(format!("the arena {} is not declared", role.arena));
            };
            let arena_seats = self.arena_seats(project, arena, &forge, &approved)?;
            // Said when the Project is opened, and not at a launch.
            self.harness(&role.arena, &arena_seats.programs)?;
            seats.arenas.insert(role.arena.clone(), arena_seats);
        }
        Ok(seats)
    }

    /// The harness as an Arena has it.
    pub(crate) fn harness(
        &self,
        arena: &ArenaName,
        programs: &ArenaPrograms,
    ) -> Result<ArenaHarness, String> {
        let Some(program) = programs.harness.get(HARNESS) else {
            return Err(format!(
                "{} names no program for the harness {HARNESS} on the arena {arena}",
                programs::PROGRAMS
            ));
        };
        let harness = ClaudeHarness {
            program: program.clone(),
            path: session_path(programs),
        };
        Ok(match self.ways.files(arena) {
            Some(files) => ArenaHarness::on(harness, files),
            None => ArenaHarness::here(harness),
        })
    }

    /// The launcher of a Project in front of a mux.
    pub fn launching<M: Mux>(
        &self,
        mux: M,
        files: &ProjectFiles,
        seats: Seats,
        sessions: &Path,
    ) -> Result<Launching<M, ArenaHarness>, String> {
        // The one directory, user and guard of the setup are never used:
        // every session is given its place.
        let setup = Setup {
            roles: files.setups.clone(),
            sessions: sessions.to_owned(),
            work_dir: sessions.to_owned(),
            host: Host {
                home: sessions.to_owned(),
            },
            // No harness plans a session with it.
            guard: GuardCall {
                command: Vec::new(),
            },
            daemon: format!("unix:{}", self.home.socket().display()),
            salt: salt(self.seed),
        };
        let mut launching = Launching::by_name(mux, setup);
        for (arena, seats) in &seats.arenas {
            let harness = self.harness(arena, &seats.programs)?;
            launching = launching.harness_on(arena.clone(), HARNESS, harness);
        }
        Ok(launching.placing(Box::new(seats)))
    }

    fn open(&self, project: &ProjectKey) -> Result<Opened, String> {
        let home = &self.home;
        let files = files::load(home, project, &known()).map_err(|error| error.to_string())?;
        for (role, setup) in &files.setups {
            // Said when the Project is opened, and not at a launch.
            let allowed = setup.allows(&setup.harness);
            allowed.map_err(|refused| format!("the role {role}: {refused}"))?;
        }
        let forge_file = evidence::forge(home, project).map_err(|error| error.to_string())?;
        let gate_file = evidence::gate(home, project).map_err(|error| error.to_string())?;

        // The daemon's own clone: what is checked and what lands. No seat
        // works in it; its worktree directory stays empty.
        let state = home.project_state(project);
        private_dir(&state)?;
        let forge = GitForge::open(self.forge_config(
            self.git(),
            &forge_file,
            place::clone(home, project),
            state.join("no-seats"),
        ))
        .map_err(|error| error.to_string())?;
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

        let seats = self.seats(project, &files)?;
        let sessions = place::sessions(home, project);
        private_dir(&sessions)?;
        Ok(Opened {
            files,
            ledger: FileLedger::new(place::ledger(home, project)),
            gate,
            forge,
            seats,
            sessions,
        })
    }
}

impl Rest {
    /// The Projects of this home, none opened yet: the work stores in
    /// front tell which there are.
    pub fn new(shared: Shared) -> Self {
        Self {
            onboard: shared.onboard(),
            shared,
            opened: BTreeMap::new(),
            held: Held::default(),
        }
    }

    /// The Projects that are open, now and later.
    pub fn held(&self) -> Held {
        Rc::clone(&self.held)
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
            Ok(_) => {
                self.held.borrow_mut().insert(project.clone());
                Ok(Added::New)
            }
            Err(reason) => Err(unavailable(project, reason)),
        };
        self.opened.insert(project.clone(), opened);
        answer
    }

    fn declare(
        &mut self,
        project: &ProjectKey,
        declaration: &Declaration,
    ) -> Result<Vec<Placed>, ProjectError> {
        // The check runs on the daemon's host, as the daemon's user.
        let here = self
            .shared
            .arenas
            .list()
            .iter()
            .find(|arena| is_here(arena));
        let user_home = here.and_then(|arena| arena.home.as_deref());
        let env = crate::init::check_env(&self.shared.programs.path, user_home);
        crate::init::declare(&self.shared.home, project, declaration, &env)
            .map_err(|reason| unavailable(project, &reason))
    }

    fn undeclare(&mut self, project: &ProjectKey, files: &[Placed]) {
        crate::init::undeclare(&self.shared.home, project, files);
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
        let mux = (self.shared)
            .launching(
                Watched::new(self.shared.mux.clone(), self.shared.ways.contacts()),
                &opened.files,
                opened.seats.clone(),
                &opened.sessions,
            )
            .map_err(|reason| unavailable(project, &reason))?;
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

    fn by_hand(&self, project: &ProjectKey) -> Option<ByHand> {
        let opened = self.opened.get(project)?.as_ref().ok()?;
        // A terminal the Slayer opened is looked for on the server of the
        // Arena, with the mux as it is: nothing is launched into it. A
        // role without a file is told nothing.
        let role = opened.files.setups.get(opened.files.rules.coordinator());
        Some(ByHand {
            terminals: Box::new(self.shared.mux.clone()),
            prompt: role.map(launch::told).unwrap_or_default(),
        })
    }

    fn openings(&self, project: &ProjectKey) -> BTreeMap<RoleName, MayOpen> {
        // The role files as they were when the daemon started: what the
        // launcher goes by when it starts such a session.
        match self.opened.get(project) {
            Some(Ok(opened)) => opened.files.openings(),
            _ => BTreeMap::new(),
        }
    }

    fn acts_as_slayer(&self, project: &ProjectKey) -> Option<RoleName> {
        let opened = self.opened.get(project)?.as_ref().ok()?;
        opened.files.acts_as_slayer.clone()
    }

    fn onboarding(&self) -> Result<OnboardParts<TheMux>, String> {
        let held = self.onboard.as_ref().map_err(String::clone)?;
        self.shared.onboard_parts(held)
    }

    fn branch(&self, project: &ProjectKey, seat: &SeatAddress) -> Option<String> {
        let opened = self.opened.get(project)?.as_ref().ok()?;
        // Who works nowhere has no branch.
        let arena = &opened.files.config.roles.get(&seat.role)?.arena;
        opened.seats.arenas.get(arena)?;
        Some(branch_of(self.shared.namespace(), seat))
    }

    fn worktrees(&self, project: &ProjectKey, arena: &ArenaName) -> Option<Box<dyn Worktrees>> {
        let opened = self.opened.get(project)?.as_ref().ok()?;
        let seats = opened.seats.arenas.get(arena)?;
        // The clone the sessions there get their worktrees from: on an
        // Arena that is another host, everything of it is done over there.
        Some(Box::new(seats.clone.clone()))
    }
}
