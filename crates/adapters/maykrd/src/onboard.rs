//! What the daemon has for a repository that is no Project yet: the look
//! at a path on an Arena, and what opens and keeps the onboarding sessions.
//!
//! An onboarding session is placed as every session the daemon starts: its
//! own directory, the shims first on its `PATH`, the guard before its
//! commands, tried before the start. Three things differ, since it holds
//! no seat and works for the Slayer who sits at it:
//!
//! - It works in the checkout the Slayer named, and no worktree is made.
//! - The guard knows no directory as the work of the session: the checkout
//!   is the Slayer's own, so nothing in it may be deleted or written over
//!   by its whole path.
//! - `git` keeps the credentials of the user: what the session pushes on
//!   the Slayer's yes, it pushes as the Slayer.
//!
//! It is read once, when the daemon starts, like a Project.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use maykr_api::{MayOpen, OnboardParts};
use maykr_checkout_git::GitCheckouts;
use maykr_core::checkout::{Checkout, Checkouts, LookError};
use maykr_core::harness_config::Host;
use maykr_core::onboarding::ONBOARD;
use maykr_core::{ArenaExec, ArenaName, Call, ExecError, GuardCall, Ran, RoleName};
use maykr_daemon::arenas::Arena;
use maykr_daemon::launch::{Ground, Launching, Setup};
use maykr_daemon::tools::LocalExec;
use maykr_daemon::{FileOnboardings, ONBOARDING, RoleSetup, Watched, files, programs};
use maykr_harness_claude::NAME as HARNESS;

use crate::arena_tools::programs_on;
use crate::rest::{Shared, TheMux, known, place, salt};
use crate::seats::{ArenaClone, ArenaSeats, Seats, guard_rules};
use crate::ways::is_here;

/// How long a look at a path may take on the daemon's own host. The
/// daemon answers nobody else meanwhile.
const LOOK: Duration = Duration::from_secs(20);

/// The directory below which every onboarding session has its own, beside
/// the records.
const SESSIONS: &str = "sessions";

/// The way to one Arena, for the look.
#[derive(Clone)]
struct Through(Rc<dyn ArenaExec>);

impl ArenaExec for Through {
    fn run(&self, arena: &ArenaName, call: &Call) -> Result<Ran, ExecError> {
        self.0.run(arena, call)
    }
}

/// The look, on each Arena through its own way and with its own git.
#[derive(Clone, Default)]
struct Looks(BTreeMap<ArenaName, GitCheckouts<Through>>);

impl Checkouts for Looks {
    fn look(&self, arena: &ArenaName, path: &str) -> Result<Checkout, LookError> {
        match self.0.get(arena) {
            Some(checkouts) => checkouts.look(arena, path),
            None => Err(LookError::Unreachable {
                arena: arena.clone(),
                reason: "no onboarding session runs there".to_owned(),
            }),
        }
    }
}

/// What onboarding sessions are opened with, read when the daemon started.
#[derive(Clone)]
pub struct Onboard {
    /// The Arenas one can run in, as they are declared, each with what the
    /// Slayer is proposed there.
    arenas: Vec<(ArenaName, MayOpen)>,
    setups: BTreeMap<ArenaName, RoleSetup>,
    seats: Seats,
    looks: Looks,
    sessions: PathBuf,
}

impl std::fmt::Debug for Onboard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Onboard")
            .field("arenas", &self.arenas)
            .finish_non_exhaustive()
    }
}

impl Shared {
    /// What one Arena gives an onboarding session, and what runs it there.
    fn onboard_on(&self, arena: &Arena) -> Result<(ArenaSeats, RoleSetup, MayOpen), String> {
        let name = &arena.name;
        let missing =
            |what: &str| format!("it names no {what} in {}", maykr_daemon::arenas::ARENAS);
        let home = arena.home.clone().ok_or_else(|| missing("home"))?;
        if arena.mux.is_none() {
            return Err(missing("mux"));
        }
        let programs = programs_on(arena, &self.programs, &self.home.tools())?;
        let mut programs = programs.ok_or_else(|| {
            format!(
                "it is another host, and {} has no [arena.{name}] with the programs there",
                programs::PROGRAMS
            )
        })?;
        let here = is_here(arena);
        if here {
            // Behind the shims the session finds the tool of an old store:
            // without a token they hand a call on to it.
            if let Some(dir) = self.programs.store.parent() {
                programs.path.push(dir.to_owned());
            }
        }
        let daemon = match &arena.daemon {
            Some(daemon) => daemon.clone(),
            None if here => format!("unix:{}", self.home.socket().display()),
            None => return Err(missing("daemon, and it is another host")),
        };
        let ground = match self.ways.files(name) {
            None => None,
            Some(files) => {
                let work = arena.work.clone().ok_or_else(|| missing("work"))?;
                let sessions = work.join(place::THERE).join(ONBOARDING).join(SESSIONS);
                Some(Ground { files, sessions })
            }
        };
        self.harness(name, &programs)?;
        let setup =
            files::onboard(&self.home, arena, &known()).map_err(|error| error.to_string())?;
        setup
            .allows(&setup.harness)
            .map_err(|refused| refused.to_string())?;
        let Some(may) = setup.may_open() else {
            return Err("the coordinating role maykr ships is not opened by hand".to_owned());
        };
        let seats = ArenaSeats {
            clone: ArenaClone::later(|| {
                Err("an onboarding session works in the checkout it was opened for".to_owned())
            }),
            host: Host { home },
            daemon,
            programs,
            // What counts for all: no Project has a word about it yet.
            guard: guard_rules(&self.home, None)?,
            ground,
        };
        Ok((seats, setup, may))
    }

    /// Reads what onboarding sessions are opened with. An error says why
    /// this daemon opens none.
    pub fn onboard(&self) -> Result<Onboard, String> {
        let mut held = Onboard {
            arenas: Vec::new(),
            setups: BTreeMap::new(),
            seats: Seats {
                contacts: self.ways.contacts(),
                in_checkout: true,
                ..Seats::default()
            },
            looks: Looks::default(),
            sessions: self.home.state().join(ONBOARDING).join(SESSIONS),
        };
        let mut refused = Vec::new();
        for arena in self.arenas.list() {
            let name = &arena.name;
            let (seats, setup, may) = match self.onboard_on(arena) {
                Ok(found) => found,
                Err(why) => {
                    refused.push(format!("the arena {name}: {why}"));
                    continue;
                }
            };
            let exec: Rc<dyn ArenaExec> = match self.ways.exec(name) {
                Some(exec) => exec,
                None => {
                    let local = LocalExec::new(name.clone(), &seats.host.home);
                    Rc::new(local.with_patience(LOOK))
                }
            };
            let git = seats.programs.git.display().to_string();
            let look = GitCheckouts::new(Through(exec)).with_program(git);
            held.looks.0.insert(name.clone(), look);
            held.seats.arenas.insert(name.clone(), seats);
            held.setups.insert(name.clone(), setup);
            held.arenas.push((name.clone(), may));
        }
        if held.arenas.is_empty() {
            if refused.is_empty() {
                return Err("no arena is declared".to_owned());
            }
            return Err(refused.join("; "));
        }
        Ok(held)
    }

    /// The parts for one request, from what was read.
    pub fn onboard_parts(&self, held: &Onboard) -> Result<OnboardParts<TheMux>, String> {
        let Ok(role) = ONBOARD.parse::<RoleName>() else {
            return Err("the name of the onboarding session is no role name".to_owned());
        };
        // The one directory, user and guard of the setup are never used:
        // every session is given its place.
        let setup = Setup {
            roles: BTreeMap::new(),
            sessions: held.sessions.clone(),
            work_dir: held.sessions.clone(),
            host: Host {
                home: held.sessions.clone(),
            },
            guard: GuardCall {
                command: Vec::new(),
            },
            daemon: format!("unix:{}", self.home.socket().display()),
            salt: salt(self.seed),
        };
        let mux = Watched::new(self.mux.clone(), self.ways.contacts());
        let mut launching = Launching::by_name(mux, setup);
        for (arena, setup) in &held.setups {
            let Some(seats) = held.seats.arenas.get(arena) else {
                continue;
            };
            let harness = self.harness(arena, &seats.programs)?;
            launching = launching
                .harness_on(arena.clone(), HARNESS, harness)
                .role_on(arena.clone(), role.clone(), setup.clone());
        }
        Ok(OnboardParts {
            mux: launching.placing(Box::new(held.seats.clone())),
            checkouts: Box::new(held.looks.clone()),
            kept: Box::new(FileOnboardings::new(self.home.state().join(ONBOARDING))),
            arenas: held.arenas.clone(),
        })
    }
}
