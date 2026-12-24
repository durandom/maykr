//! The ways to the Arenas that are not the daemon's own host.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;

use maykr_api::ONE_CALL;
use maykr_core::{ArenaExec, ArenaName};
use maykr_daemon::arenas::{Arena, Arenas, Reach};
use maykr_daemon::{ArenaFiles, Contacts, Programs};
use maykr_exec_ssh::SshExec;

/// The variables of the daemon its `ssh` is given: who it is, and the
/// agent that holds its key. Nothing else of the daemon's environment.
const OWN: &[&str] = &["HOME", "USER", "LOGNAME", "SSH_AUTH_SOCK"];

/// A hook that hangs costs no more than any other command.
const _: () = assert!(maykr_worktree_wt::DEFAULT_HOOK_PATIENCE.as_secs() <= ONE_CALL.as_secs());

/// How a command is run in every Arena that is another host.
#[derive(Clone, Default)]
pub struct Ways {
    ways: BTreeMap<ArenaName, Rc<dyn ArenaExec>>,
    contacts: Contacts,
}

impl std::fmt::Debug for Ways {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.ways.keys()).finish()
    }
}

/// Whether the Arena is the daemon's own host.
pub fn is_here(arena: &Arena) -> bool {
    arena.reached() == Some(Reach::Here)
}

/// The way to one Arena; `None` when it is the daemon's own host or does
/// not say how it is reached. Nothing is connected here.
pub fn way(arena: &Arena, programs: &Programs) -> Result<Option<Rc<dyn ArenaExec>>, String> {
    let Some(Reach::Ssh { user, host }) = arena.reached() else {
        return Ok(None);
    };
    let exec = SshExec::new(arena.name.clone(), user.as_deref(), &host)
        .and_then(|exec| exec.with_program(&programs.ssh))
        .map_err(|error| error.to_string())?;
    // No command there takes longer than any other the daemon waits for,
    // a hook of a Project included.
    let mut exec = exec.with_patience(ONE_CALL);
    for name in OWN {
        if let Some(value) = std::env::var_os(name) {
            exec = exec.env(name, value);
        }
    }
    Ok(Some(Rc::new(exec)))
}

impl Ways {
    /// The ways the configuration names, each of them watched: an Arena
    /// that does not answer costs one timeout, and not one per command.
    pub fn of(arenas: &Arenas, programs: &Programs) -> Result<Self, String> {
        let mut ways = Self::default();
        for arena in arenas.list() {
            let way = way(arena, programs);
            let way = way.map_err(|error| format!("the arena {}: {error}", arena.name))?;
            if let Some(exec) = way {
                ways = ways.watching(arena.name.clone(), exec, arena.work.clone());
            }
        }
        Ok(ways)
    }

    /// The same, with this way to an Arena.
    #[must_use]
    pub fn with(mut self, arena: ArenaName, exec: Rc<dyn ArenaExec>) -> Self {
        self.ways.insert(arena, exec);
        self
    }

    /// The same, with this way to an Arena, watched. `work` is where the
    /// daemon keeps what it has there.
    #[must_use]
    pub fn watching(
        self,
        arena: ArenaName,
        exec: Rc<dyn ArenaExec>,
        work: Option<PathBuf>,
    ) -> Self {
        let exec = self.contacts.watch(&arena, exec, work);
        self.with(arena, exec)
    }

    /// The same, watching by these contacts: before any way is added.
    #[must_use]
    pub fn by(mut self, contacts: Contacts) -> Self {
        self.contacts = contacts;
        self
    }

    /// What is known of the Arenas that are watched.
    pub fn contacts(&self) -> Contacts {
        self.contacts.clone()
    }

    pub fn exec(&self, arena: &ArenaName) -> Option<Rc<dyn ArenaExec>> {
        self.ways.get(arena).cloned()
    }

    /// The files of an Arena that is another host.
    pub fn files(&self, arena: &ArenaName) -> Option<ArenaFiles> {
        let exec = self.exec(arena)?;
        Some(ArenaFiles::new(exec, arena.clone()))
    }
}
