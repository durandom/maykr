//! The place of one session: the worktree of its seat in its Arena, the
//! shims in front of its tools, the guard before its commands, a name for its
//! browsers, and the user whose harness it runs with.
//!
//! The guard is tried before every start, on the Arena and by the very words
//! the harness will run: it must let one command go and stop another. Where
//! it does not, nothing starts. In a session that runs already the guard that
//! went away says no to every command but a plain call of the CLI.
//!
//! An Arena that is another host has a ground of its own. Everything of a
//! session is made there by commands, and its clone is opened when the
//! first session needs it: an Arena that is away stops its own sessions
//! and nothing else of the Project.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use maykr_core::guard::{Question, Stance};
use maykr_core::harness_config::Host;
use maykr_core::{
    ArenaName, Call, CommitId, GuardCall, GuardRules, LaunchSpec, ProjectKey, RoleName,
    SeatAddress, SummonId, Unpublished, Worktree, WorktreeError, Worktrees,
};
use maykr_daemon::allowed::Allowed;
use maykr_daemon::launch::{Ground, Place, Placing};
use maykr_daemon::programs::{ArenaPrograms, PROGRAMS};
use maykr_daemon::tools::LocalExec;
use maykr_daemon::{ArenaFiles, Author, Contacts, Home, guard_rules};
use maykr_forge_git::GitForge;
use maykr_guard_dcg::{RULES_FILE, TRIAL, rules_file, shipped};
use maykr_harness_claude::NAME as HARNESS;
use maykr_harness_claude::provision::ClaudeRelease;
use maykr_shims::guard::{NO, call, question};
use maykr_shims::{ACTIVATE, ACTIVATE_SCRIPT, Commits, Session, TOOLS, materialise, session_env};
use maykr_worktree_wt::WtWorktrees;

use crate::arena_tools::mend_guard;
use crate::check::is_program;

/// The name of the directory of the shims in a session's own directory.
pub const SHIMS: &str = "shims";

/// The name of the directory with the guard's rules in a session's own
/// directory. Nothing else lies in it.
pub const GUARD: &str = "guard";

/// The exit code with which a guard says whether a command may run.
pub(crate) fn said_by(may_run: bool) -> i32 {
    if may_run { 0 } else { i32::from(NO) }
}

/// How a guard ended, for the text of a finding or a refusal.
pub(crate) fn how_it_ended(code: Option<i32>) -> String {
    code.map_or_else(
        || "was ended by a signal".to_owned(),
        |code| format!("ended with exit code {code}"),
    )
}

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

/// The clone of an Arena: opened, or opened when it is first needed. Every
/// handle to it shares what was opened.
#[derive(Clone)]
pub struct ArenaClone {
    open: Rc<dyn Fn() -> Result<Trees, String>>,
    held: Rc<RefCell<Option<Trees>>>,
}

impl std::fmt::Debug for ArenaClone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("ArenaClone").field(&self.held).finish()
    }
}

impl ArenaClone {
    /// A clone that `open` opens when it is first needed.
    pub fn later(open: impl Fn() -> Result<Trees, String> + 'static) -> Self {
        Self {
            open: Rc::new(open),
            held: Rc::default(),
        }
    }

    /// Opens it now.
    pub fn open(&self) -> Result<(), String> {
        self.with(|_| Ok(())).map_err(|error| error.to_string())
    }

    fn with<T>(
        &self,
        act: impl FnOnce(&mut dyn Worktrees) -> Result<T, WorktreeError>,
    ) -> Result<T, WorktreeError> {
        let mut held = self.held.borrow_mut();
        let trees = match held.take() {
            Some(trees) => trees,
            None => (self.open)().map_err(|reason| WorktreeError::Unavailable { reason })?,
        };
        act(held.insert(trees).worktrees())
    }

    /// The worktree of a seat, from the newest main line.
    fn fresh(&self, seat: &SeatAddress) -> Result<Worktree, WorktreeError> {
        let mut clone = self.clone();
        clone.sync()?;
        clone.worktree(seat)
    }
}

/// What the engine removes a worktree through: the same clone the sessions
/// of the Arena are placed in, opened when it is first needed.
impl Worktrees for ArenaClone {
    fn worktree(&mut self, seat: &SeatAddress) -> Result<Worktree, WorktreeError> {
        self.with(|trees| trees.worktree(seat))
    }

    fn remove(&mut self, seat: &SeatAddress) -> Result<(), WorktreeError> {
        self.with(|trees| trees.remove(seat))
    }

    fn discard(&mut self, seat: &SeatAddress) -> Result<(), WorktreeError> {
        self.with(|trees| trees.discard(seat))
    }

    fn unpublished(&self, seat: &SeatAddress) -> Result<Unpublished, WorktreeError> {
        self.with(|trees| trees.unpublished(seat))
    }

    fn sync(&mut self) -> Result<(), WorktreeError> {
        let synced = self.with(|trees| trees.sync());
        if synced.is_err() {
            // Whatever is wrong with it, the next one who asks looks anew.
            self.held.borrow_mut().take();
        }
        synced
    }

    fn publish(&mut self, seat: &SeatAddress) -> Result<CommitId, WorktreeError> {
        self.with(|trees| trees.publish(seat))
    }

    fn published(&self, seat: &SeatAddress) -> Result<Option<CommitId>, WorktreeError> {
        self.with(|trees| trees.published(seat))
    }

    fn ahead(&self, seat: &SeatAddress) -> Result<Vec<CommitId>, WorktreeError> {
        self.with(|trees| trees.ahead(seat))
    }
}

/// What an Arena gives the sessions of one Project.
#[derive(Debug, Clone)]
pub struct ArenaSeats {
    pub clone: ArenaClone,
    /// The user the sessions run as there.
    pub host: Host,
    /// How a session there reaches the daemon.
    pub daemon: String,
    /// The programs there.
    pub programs: ArenaPrograms,
    /// What the guard of its sessions is told.
    pub guard: GuardRules,
    /// Where the files of its sessions lie, when it is another host.
    pub ground: Option<Ground>,
}

/// The places of the sessions of one Project, per Arena.
#[derive(Debug, Clone, Default)]
pub struct Seats {
    pub arenas: BTreeMap<ArenaName, ArenaSeats>,
    /// Which of the Arenas on other hosts answer.
    pub contacts: Contacts,
    /// These are the places of onboarding sessions (see `onboard`): each
    /// works in the checkout its launch names, and no worktree is made.
    pub in_checkout: bool,
    /// Who the commits of the sessions are by. `None`: git refuses them.
    pub author: Option<Author>,
    /// The role whose sessions act as the Slayer at the forge instead: with
    /// the name and the login git has on their host.
    pub acts_as_slayer: Option<RoleName>,
}

impl Seats {
    fn commits(&self, role: &RoleName) -> Commits {
        if self.acts_as_slayer.as_ref() == Some(role) {
            return Commits::User;
        }
        match self.author.clone() {
            Some(Author { name, email }) => Commits::By { name, email },
            None => Commits::Nobody,
        }
    }
}

/// The session's `PATH` behind its shims: the directory of its CLI, then
/// what the programs file lists.
pub fn session_path(programs: &ArenaPrograms) -> Vec<PathBuf> {
    let mut path: Vec<PathBuf> = Vec::new();
    let dirs =
        (programs.maykr.parent().into_iter()).chain(programs.path.iter().map(PathBuf::as_path));
    for dir in dirs {
        if !path.iter().any(|held| held == dir) {
            path.push(dir.to_owned());
        }
    }
    path
}

fn text(what: &str, value: OsString) -> Result<String, String> {
    value
        .into_string()
        .map_err(|_| format!("{what} is not text, and the mux carries only text"))
}

fn shims_here(shims: &Path, shim: &Path) -> Result<(), String> {
    let made = fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(shims)
        .and_then(|()| materialise(shims, shim));
    made.map_err(|error| format!("the shims of the session cannot be made: {error}"))
}

fn shims_there(files: &ArenaFiles, shims: &Path, shim: &Path) -> Result<(), String> {
    files.private_dir(shims)?;
    for tool in TOOLS {
        files.link(shim, &shims.join(tool))?;
    }
    files.write_private(&shims.join(ACTIVATE), ACTIVATE_SCRIPT)
}

/// The rule that stops the second command of the trial. Whoever lets it go
/// would have no session start.
const TRIED_BY: &str = "core.git:reset-hard";

/// What the guard of the sessions of a Project is told, or, without a
/// Project, what counts for all. An error is a file that is refused.
pub fn guard_rules(home: &Home, project: Option<&ProjectKey>) -> Result<GuardRules, String> {
    let rules = guard_rules::load(home, project, shipped()).map_err(|error| error.to_string())?;
    let refused = |error: String| format!("{} is refused: {error}", guard_rules::GUARD_RULES);
    rules_file(&rules, None).map_err(refused)?;
    if rules.rules.get(TRIED_BY) == Some(&Stance::Let) {
        return Err(refused(format!(
            "{TRIED_BY} cannot be let: before every start the daemon tries the guard with a command that this rule stops"
        )));
    }
    Ok(rules)
}

/// The files of an Arena, on every host in the same way: by commands of the
/// user the sessions run as.
fn files_of(arena: &ArenaName, seats: &ArenaSeats) -> ArenaFiles {
    match &seats.ground {
        Some(ground) => ground.files.clone(),
        None => {
            let exec = LocalExec::new(arena.clone(), &seats.host.home);
            ArenaFiles::new(Rc::new(exec), arena.clone())
        }
    }
}

/// Asks the harness for its version. One that is too old takes a guard that
/// fails for a yes, and nobody would see it.
fn harness_obeys_a_guard(arena: &ArenaName, seats: &ArenaSeats) -> Result<(), String> {
    let Some(program) = seats.programs.harness.get(HARNESS) else {
        return Ok(());
    };
    let path = program.display().to_string();
    let asked = files_of(arena, seats).new_enough(&ClaudeRelease::new(), &path);
    asked.map(|_| ()).map_err(|why| {
        format!(
            "nothing is started on the arena {arena} with the {HARNESS} at {path}: {why}. Install a newer one there; where the daemon places it: maykr tool upgrade {HARNESS} --arena {arena}"
        )
    })
}

/// Writes what the guard of a session is told into a directory of its own,
/// and tries the guard. Gives the words the harness is to run.
fn guard_answers(
    arena: &ArenaName,
    seats: &ArenaSeats,
    session_dir: &Path,
    worktree: &Path,
    its_own: bool,
) -> Result<GuardCall, String> {
    let programs = &seats.programs;
    let Some(tool) = &programs.guard else {
        return Err(format!(
            "nothing is started on the arena {arena}: it has no guard"
        ));
    };
    let files = files_of(arena, seats);
    // In a directory with the home in it, the files of the user would count
    // as the work of the session. And so they would in a checkout of the
    // user's own.
    let own = (its_own && !seats.host.home.starts_with(worktree)).then_some(worktree);
    let rules = rules_file(&seats.guard, own)?;
    // What a start before this one left there goes: the tool looks into this
    // directory, and through a link it would look into another.
    let dir = session_dir.join(GUARD);
    files.remove_dir(&dir)?;
    files.private_dir(&dir)?;
    files.write_private(&dir.join(RULES_FILE), &rules)?;

    let word = |path: &Path| {
        let text = path.to_str().map(str::to_owned);
        text.ok_or_else(|| format!("{} is no path in text", path.display()))
    };
    let guard = call(&word(&programs.shim)?, &word(tool)?, &word(&dir)?);
    let (program, words) = guard.words()?;
    for (command, may_run) in TRIAL {
        let asked = question(&Question {
            command: command.to_owned(),
            dir: worktree.to_owned(),
        });
        let ran = files.run(&Call::new(program, words).stdin(&asked))?;
        if ran.code == Some(said_by(may_run)) {
            continue;
        }
        let must = if may_run {
            "does not let it go"
        } else {
            "does not stop it"
        };
        let end = how_it_ended(ran.code);
        return Err(format!(
            "nothing is started on the arena {arena}, since its guard does not answer as one: asked about `{command}`, {program} {end} and {must}: {}. `maykrd check` looks at the guard's tool at {}; {}. The program behind the shims has to be of the same release as this daemon",
            ran.said().trim_end_matches('.'),
            tool.display(),
            mend_guard(arena, tool)
        ));
    }
    Ok(guard)
}

/// Asks the Arena for every program a session on this harness needs, before
/// anything is made for it: another host by a command, the daemon's own by
/// a look at its disk. A session without its program would be a terminal
/// that shows an error. Another harness that is not there is no matter of
/// this session.
fn programs_are_there(
    arena: &ArenaName,
    seats: &ArenaSeats,
    harness: &Allowed,
) -> Result<(), String> {
    let mut needed = seats.programs.clone();
    needed.harness.retain(|name, _| *name == harness.harness);
    let all = needed.all();
    let mut lacking: Vec<&Path> = all.iter().map(|(_, path)| *path).collect();
    match &seats.ground {
        Some(ground) => lacking = ground.files.lacking(&lacking)?,
        None => lacking.retain(|path| is_program(path).is_err()),
    }
    if lacking.is_empty() {
        return Ok(());
    }
    let named = all.iter().filter(|(_, path)| lacking.contains(path));
    let named: Vec<String> = named
        .map(|(what, path)| format!("{what} is no program at {}", path.display()))
        .collect();
    let guard = seats.programs.guard.as_deref();
    if let Some(guard) = guard.filter(|_| lacking.iter().all(|path| guard == Some(*path))) {
        return Err(format!(
            "nothing is started on the arena {arena} without a guard: {} is no program there; {}",
            guard.display(),
            mend_guard(arena, guard)
        ));
    }
    let help = if seats.ground.is_some() {
        format!(
            "What {PROGRAMS} calls managed the daemon places: maykr tool upgrade <name> --arena {arena}. Install the rest there, or name where it is under [arena.{arena}]"
        )
    } else {
        format!("Install it there, or name where it is in {PROGRAMS}, a harness under [harness]")
    };
    Err(format!(
        "the arena {arena} lacks what a session needs: {}. {help}",
        named.join("; ")
    ))
}

impl Placing for Seats {
    fn place(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        spec: &LaunchSpec,
        session_dir: &Path,
        harness: &Allowed,
    ) -> Result<Place, String> {
        let Some(seats) = self.arenas.get(arena) else {
            return Err(format!(
                "the arena {arena} has no place for a session: it needs a home, a work \
                 directory and a mux in the arenas file"
            ));
        };
        programs_are_there(arena, seats, harness)?;
        if harness.harness == HARNESS {
            harness_obeys_a_guard(arena, seats)?;
        }
        let programs = &seats.programs;
        let work = if self.in_checkout {
            let named = spec.run.dir.clone();
            named.ok_or("an onboarding session is started without the checkout it works in")?
        } else {
            let tree = seats.clone.fresh(&spec.seat);
            tree.map_err(|error| error.to_string())?.path
        };
        let shims = session_dir.join(SHIMS);
        match &seats.ground {
            Some(ground) => shims_there(&ground.files, &shims, &programs.shim)?,
            None => shims_here(&shims, &programs.shim)?,
        }

        let path = std::env::join_paths(session_path(programs))
            .map_err(|error| format!("the PATH of the session cannot be put together: {error}"))?;
        let guard = guard_answers(arena, seats, session_dir, &work, !self.in_checkout)?;
        let session = Session {
            shims,
            path,
            worktree: work.clone(),
            maykr: programs.maykr.clone(),
            commits: self.commits(&spec.role),
        };
        let mut env = BTreeMap::from(maykr_browser_ab::session_env(id));
        for (name, value) in session_env(&session) {
            let name = text("the name of a variable", name)?;
            // In the Slayer's own checkout `git` stays the Slayer's: its
            // credentials and its name are not replaced by those of a seat.
            if self.in_checkout && name.starts_with("GIT_") {
                continue;
            }
            let value = text(&format!("the value of {name}"), value)?;
            env.insert(name, value);
        }
        Ok(Place {
            work_dir: work,
            host: seats.host.clone(),
            guard,
            env,
            daemon: Some(seats.daemon.clone()),
        })
    }

    fn reach(&self, arena: &ArenaName) -> Result<(), String> {
        self.contacts.reach(arena)
    }

    fn ground(&self, arena: &ArenaName) -> Option<Ground> {
        self.arenas.get(arena)?.ground.clone()
    }
}
