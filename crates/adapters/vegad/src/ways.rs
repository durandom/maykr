//! The ways to the Arenas that are not the daemon's own host.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use vega_core::{ArenaExec, ArenaName};
use vega_daemon::arenas::{Arena, Arenas, Reach};
use vega_daemon::{ArenaFiles, Programs};
use vega_exec_ssh::SshExec;

/// The variables of the daemon its `ssh` is given: who it is, and the
/// agent that holds its key. Nothing else of the daemon's environment.
const OWN: &[&str] = &["HOME", "USER", "LOGNAME", "SSH_AUTH_SOCK"];

/// How long one command of a tool's install may take: a download there is
/// the longest. As on the daemon's own host.
const INSTALLING: Duration = Duration::from_secs(900);

/// The two ways to one Arena: they differ in their patience.
#[derive(Clone)]
struct Way {
    commands: Rc<dyn ArenaExec>,
    tools: Rc<dyn ArenaExec>,
}

/// How a command is run in every Arena that is another host.
#[derive(Clone, Default)]
pub struct Ways(BTreeMap<ArenaName, Way>);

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
    way_for(arena, programs, vega_exec_ssh::DEFAULT_PATIENCE)
}

/// The same, for commands that may take at least this long.
fn way_for(
    arena: &Arena,
    programs: &Programs,
    least: Duration,
) -> Result<Option<Rc<dyn ArenaExec>>, String> {
    let Some(Reach::Ssh { user, host }) = arena.reached() else {
        return Ok(None);
    };
    let exec = SshExec::new(arena.name.clone(), user.as_deref(), &host)
        .and_then(|exec| exec.with_program(&programs.ssh))
        .map_err(|error| error.to_string())?;
    // A hook of a Project may take its time; the way must not be shorter.
    let there = programs.on(&arena.name, false);
    let hooks = there.and_then(|programs| programs.worktrees?.hook_patience);
    let mut exec = exec.with_patience(hooks.unwrap_or_default().max(least));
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
            let named = |error| format!("the arena {}: {error}", arena.name);
            let commands = way(arena, programs).map_err(named)?;
            let tools = way_for(arena, programs, INSTALLING).map_err(named)?;
            if let (Some(commands), Some(tools)) = (commands, tools) {
                ways.0.insert(arena.name.clone(), Way { commands, tools });
            }
        }
        Ok(ways)
    }

    /// The same, with this way to an Arena, for every command.
    #[must_use]
    pub fn with(mut self, arena: ArenaName, exec: Rc<dyn ArenaExec>) -> Self {
        let tools = Rc::clone(&exec);
        let commands = exec;
        self.0.insert(arena, Way { commands, tools });
        self
    }

    pub fn exec(&self, arena: &ArenaName) -> Option<Rc<dyn ArenaExec>> {
        self.0.get(arena).map(|way| Rc::clone(&way.commands))
    }

    /// The way the tools of the Arena are installed by.
    pub fn tools(&self, arena: &ArenaName) -> Option<Rc<dyn ArenaExec>> {
        self.0.get(arena).map(|way| Rc::clone(&way.tools))
    }

    /// The files of an Arena that is another host.
    pub fn files(&self, arena: &ArenaName) -> Option<ArenaFiles> {
        let exec = self.exec(arena)?;
        Some(ArenaFiles::new(exec, arena.clone()))
    }
}
