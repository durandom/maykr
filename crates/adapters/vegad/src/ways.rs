//! The ways to the Arenas that are not the daemon's own host.

use std::collections::BTreeMap;
use std::rc::Rc;

use vega_core::{ArenaExec, ArenaName};
use vega_daemon::arenas::{Arena, Arenas, Reach};
use vega_daemon::{ArenaFiles, Programs};
use vega_exec_ssh::SshExec;

/// The variables of the daemon its `ssh` is given: who it is, and the
/// agent that holds its key. Nothing else of the daemon's environment.
const OWN: &[&str] = &["HOME", "USER", "LOGNAME", "SSH_AUTH_SOCK"];

/// How a command is run in every Arena that is another host.
#[derive(Clone, Default)]
pub struct Ways(BTreeMap<ArenaName, Rc<dyn ArenaExec>>);

impl std::fmt::Debug for Ways {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.0.keys()).finish()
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
    // A hook of a Project may take its time; the way must not be shorter.
    let there = programs.on(&arena.name, false);
    let hooks = there.and_then(|programs| programs.worktrees?.hook_patience);
    let patience = hooks
        .unwrap_or_default()
        .max(vega_exec_ssh::DEFAULT_PATIENCE);
    let mut exec = exec.with_patience(patience);
    for name in OWN {
        if let Some(value) = std::env::var_os(name) {
            exec = exec.env(name, value);
        }
    }
    Ok(Some(Rc::new(exec)))
}

impl Ways {
    /// The ways the configuration names.
    pub fn of(arenas: &Arenas, programs: &Programs) -> Result<Self, String> {
        let mut ways = Self::default();
        for arena in arenas.list() {
            let way = way(arena, programs);
            let way = way.map_err(|error| format!("the arena {}: {error}", arena.name))?;
            if let Some(exec) = way {
                ways = ways.with(arena.name.clone(), exec);
            }
        }
        Ok(ways)
    }

    /// The same, with this way to an Arena.
    #[must_use]
    pub fn with(mut self, arena: ArenaName, exec: Rc<dyn ArenaExec>) -> Self {
        self.0.insert(arena, exec);
        self
    }

    pub fn exec(&self, arena: &ArenaName) -> Option<Rc<dyn ArenaExec>> {
        self.0.get(arena).cloned()
    }

    /// The files of an Arena that is another host.
    pub fn files(&self, arena: &ArenaName) -> Option<ArenaFiles> {
        let exec = self.exec(arena)?;
        Some(ArenaFiles::new(exec, arena.clone()))
    }
}
