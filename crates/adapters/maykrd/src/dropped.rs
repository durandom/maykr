//! What a Project that was dropped leaves behind goes by rule.
//!
//! A Project is dropped when the Slayer takes its directory out of the
//! configuration tree and starts the daemon again. Its work store stays,
//! and with it its ledger, the runs of its gate and its backups: they are
//! the record of the work, and no rule ever removes them.
//!
//! What a clone can give back goes: the directories of its sessions, the
//! daemon's own clone, and in every Arena its clone with the worktrees. It
//! goes `DROPPED_KEPT` after the daemon first saw the Project dropped, and
//! then only when
//!
//! - every Arena with a mux could be asked, and no session of the Project
//!   runs in any;
//! - no clone and no worktree holds a commit or a change that is nowhere
//!   else. Where one does, all of it stays, and the log says which one.
//!
//! A configuration tree that cannot be read drops nothing, nor does a
//! Project that is open in this daemon. One whose directory comes back is
//! not dropped any more, and its time begins anew if it is dropped again.
//!
//! Every directory is moved aside in one step before it is removed. So a
//! daemon that dies in the middle leaves no half clone in the place of a
//! whole one, and the next one goes on.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use maykr_core::{Mux, ProjectKey, Timestamp};
use maykr_daemon::arenas::{Arena, Arenas};
use maykr_daemon::{Chore, Home, Programs};
use maykr_forge_git::{DEFAULT_PATIENCE, Git, lone_work};

use crate::rest::place;
use crate::ways::{Ways, is_here};

const HOUR: Duration = Duration::from_secs(60 * 60);

/// How long what a dropped Project left is kept. As long as the worktree
/// of work that did not land: a weekend may lie in between.
pub const DROPPED_KEPT: Duration = HOUR.saturating_mul(7 * 24);

/// How often the daemon looks.
const LOOK: Duration = HOUR;

/// The file in the state of a Project that says since when it is dropped,
/// in milliseconds, and `gone` behind it once everything was removed.
pub const NOTE: &str = "dropped";

/// The Projects this daemon has open.
pub type Held = Rc<RefCell<BTreeSet<ProjectKey>>>;

/// See the head of this file.
#[derive(Debug)]
pub struct Dropped<M> {
    pub home: Home,
    pub arenas: Arenas,
    pub programs: Programs,
    pub ways: Ways,
    pub mux: M,
    pub held: Held,
    /// When to look next, and what is left of this look.
    next: Option<Timestamp>,
    left: Vec<ProjectKey>,
    /// Why each was kept when it was last said.
    said: BTreeMap<ProjectKey, String>,
}

/// One directory that goes, and the `git` that runs where it lies.
struct Goes {
    git: Git,
    dir: PathBuf,
    /// Where it is moved first: on the same disk.
    aside: PathBuf,
}

impl Goes {
    fn moved_aside_and_removed(&self) -> Result<(), String> {
        let said = |error: maykr_forge_git::Failure| error.to_string();
        // What an earlier daemon moved here and did not get to remove.
        self.git.take_off(&self.aside).map_err(said)?;
        if !self.git.is_there(&self.dir).map_err(said)? {
            return Ok(());
        }
        let parent = self.aside.parent().unwrap_or(Path::new("/"));
        self.git.real_dir(parent).map_err(said)?;
        let words: [&OsStr; 2] = [self.dir.as_ref(), self.aside.as_ref()];
        let mv = Path::new("/bin/mv");
        let moved = self
            .git
            .run_program(mv, parent, &words, &[], DEFAULT_PATIENCE)
            .map_err(said)?;
        if !moved.ok() {
            let (dir, why) = (self.dir.display(), moved.complaint());
            return Err(format!("{dir} cannot be moved: {why}"));
        }
        self.git.take_off(&self.aside).map_err(said)
    }
}

impl<M: Mux> Dropped<M> {
    pub fn new(
        home: Home,
        (arenas, programs, ways): (Arenas, Programs, Ways),
        mux: M,
        held: Held,
    ) -> Self {
        Self {
            home,
            arenas,
            programs,
            ways,
            mux,
            held,
            next: None,
            left: Vec::new(),
            said: BTreeMap::new(),
        }
    }

    /// The Projects of the state tree that the configuration names no more.
    /// None when the configuration tree cannot be read.
    fn dropped(&self) -> Vec<ProjectKey> {
        if fs::read_dir(self.home.projects_config()).is_err() {
            return Vec::new();
        }
        let Ok(states) = fs::read_dir(self.home.state().join("projects")) else {
            return Vec::new();
        };
        let names = states.flatten().filter_map(|entry| {
            let name = entry.file_name();
            name.to_str()?.parse::<ProjectKey>().ok()
        });
        let gone = |project: &ProjectKey| {
            let config = fs::symlink_metadata(self.home.project_config(project));
            let gone = config.is_err_and(|error| error.kind() == ErrorKind::NotFound);
            if !gone {
                // Back, or never dropped: a note from before says nothing.
                let _ = fs::remove_file(self.note(project));
            }
            gone && !self.held.borrow().contains(project)
        };
        names.filter(gone).collect()
    }

    fn note(&self, project: &ProjectKey) -> PathBuf {
        self.home.project_state(project).join(NOTE)
    }

    fn write(&self, project: &ProjectKey, text: &str) -> Result<(), String> {
        let note = self.note(project);
        fs::write(&note, text).map_err(|error| format!("{} : {error}", note.display()))
    }

    /// Whether the time of a dropped Project is over. The first look notes
    /// the time.
    fn over(&self, project: &ProjectKey, now: Timestamp) -> Result<bool, String> {
        let note = fs::read_to_string(self.note(project)).unwrap_or_default();
        let mut words = note.split_whitespace();
        let since: Option<u64> = words.next().and_then(|since| since.parse().ok());
        // A time to come is a clock that was set back since.
        let since = since.filter(|since| *since <= now.unix_millis());
        let Some(since) = since else {
            self.write(project, &format!("{}\n", now.unix_millis()))?;
            return Ok(false);
        };
        let kept = u128::from(now.unix_millis() - since);
        Ok(words.next() != Some("gone") && kept >= DROPPED_KEPT.as_millis())
    }

    /// The `git` of an Arena, with a home of the daemon's there.
    fn git(&self, arena: &Arena, work: &Path) -> Option<Git> {
        if is_here(arena) {
            return Some(self.own_git());
        }
        let exec = self.ways.exec(&arena.name)?;
        let there = self.programs.on(&arena.name, false)?;
        let home = work.join(place::THERE).join("git-home");
        Some(Git::new(&there.git, home).on(exec, arena.name.clone()))
    }

    fn own_git(&self) -> Git {
        Git::new(&self.programs.git, place::git_home(&self.home))
    }

    /// Why a session of the Project may still need its files.
    fn at_work(&self, project: &ProjectKey) -> Result<(), String> {
        for arena in self.arenas.list().iter().filter(|a| a.mux.is_some()) {
            let name = &arena.name;
            let sessions = (self.mux.list(name))
                .map_err(|error| format!("the arena {name} cannot be asked: {error}"))?;
            let runs = |s: &maykr_core::Session| s.running && s.spec.seat.project == *project;
            if sessions.iter().any(runs) {
                return Err(format!("a session of it runs on the arena {name}"));
            }
        }
        Ok(())
    }

    /// Removes what a Project left, or says why nothing was removed.
    fn remove(&self, project: &ProjectKey) -> Result<(), String> {
        self.at_work(project)?;
        let mut all = Vec::new();
        for arena in self.arenas.list() {
            let Some(work) = &arena.work else { continue };
            let name = &arena.name;
            let git = (self.git(arena, work))
                .ok_or_else(|| format!("nobody said how to reach the arena {name}"))?;
            let dir = work.join(project.as_str());
            let there = |path: &Path| {
                let there = git.is_there(path);
                there.map_err(|error| format!("the arena {name} cannot be asked: {error}"))
            };
            let clone = dir.join("clone");
            if there(&clone)? {
                let lone = lone_work(&git, &clone)
                    .map_err(|error| format!("its clone on the arena {name}: {error}"))?;
                if let Some(lone) = lone {
                    return Err(format!("the arena {name} holds {lone}"));
                }
            } else if there(&dir.join("worktrees"))? {
                return Err(format!(
                    "the arena {name} has worktrees of it and not their clone"
                ));
            }
            let aside = work.join(place::THERE).join("dropped");
            all.push(Goes {
                git,
                dir,
                aside: aside.join(project.as_str()),
            });
        }
        // Everything was looked at: now it goes, the daemon's own last.
        let state = self.home.project_state(project);
        // A clone gets its name when it is whole: the half of one that a kill
        // left lies beside it.
        for name in ["sessions", "no-seats", "repo.part", "repo"] {
            all.push(Goes {
                git: self.own_git(),
                dir: state.join(name),
                aside: state.join(".removing").join(name),
            });
        }
        for goes in &all {
            goes.moved_aside_and_removed()?;
        }
        let _ = fs::remove_dir(state.join(".removing"));
        Ok(())
    }

    /// One dropped Project: a line when there is something new to say.
    fn look_at(&mut self, project: &ProjectKey, now: Timestamp) -> Option<String> {
        let removed = match self.over(project, now) {
            Ok(false) => return None,
            Ok(true) => self.remove(project),
            Err(error) => Err(error),
        };
        let removed = removed.and_then(|()| {
            let since = fs::read_to_string(self.note(project)).unwrap_or_default();
            self.write(project, &format!("{} gone\n", since.trim()))
        });
        match removed {
            Ok(()) => {
                self.said.remove(project);
                Some(format!(
                    "the project {project} is dropped: its clones and the directories of its sessions are removed; its work store and its backups stay"
                ))
            }
            Err(why) => {
                let line =
                    format!("the project {project} is dropped, and what it left is kept: {why}");
                let before = self.said.insert(project.clone(), line.clone());
                (before.as_ref() != Some(&line)).then_some(line)
            }
        }
    }
}

impl<M: Mux + std::fmt::Debug> Chore for Dropped<M> {
    fn turn(&mut self, now: Timestamp) -> Option<String> {
        if self.left.is_empty() {
            let early = self.next.is_some_and(|next| {
                // A clock that was set back makes nobody wait for it.
                let wait = next.unix_millis().saturating_sub(now.unix_millis());
                wait > 0 && u128::from(wait) <= LOOK.as_millis()
            });
            if early {
                return None;
            }
            let next = now.unix_millis().saturating_add(LOOK.as_millis() as u64);
            self.next = Some(Timestamp::from_unix_millis(next));
            self.left = self.dropped();
        }
        // One at a time: a request waits for one Project at most.
        let project = self.left.pop()?;
        self.look_at(&project, now)
    }
}
