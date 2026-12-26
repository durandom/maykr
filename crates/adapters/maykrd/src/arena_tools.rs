//! The tools of an Arena that is another host: which of them the daemon
//! places there, where, and which it only checks.
//!
//! ```text
//! <work>/.maykr/tools/
//!     <name>/<version>/   as on the daemon's own host
//!     use/<name>          a link on the version in use: what sessions run
//! ```
//!
//! A program the configuration calls "managed" is placed; one it gives a
//! path is a person's, and is checked where it is. The guard's tool is the
//! other way round: it is placed unless the configuration gives it a path.
//! On the daemon's own host its copy lies in the same way below the tools of
//! the state tree. git is always checked and never placed. The mux's tool is not among them: `maykrd check` asks
//! it for its version.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use maykr_core::{ArenaExec, ArenaName, Call, CheckReport, Tool, ToolVersion};
use maykr_daemon::Programs;
use maykr_daemon::arenas::Arena;
use maykr_daemon::programs::{ArenaPrograms, MANAGED, PROGRAMS, Placed, is_managed};
use maykr_daemon::tools::{AtPath, InstallerTool, PlacedTool, Recipe, ReleaseTool, Site};
use maykr_forge_git::provision::{self as git, GitRelease};
use maykr_guard_dcg::provision::{DcgRelease, TOOL_NAME as GUARD, VERSION, dcg_tool};
use maykr_harness_claude::NAME as HARNESS;
use maykr_harness_claude::provision::{self as harness, ClaudeRelease};
use maykr_shims::TOOLS;
use maykr_worktree_wt::{self as wt, WtRelease};

use crate::rest::place;
use crate::ways::is_here;

/// The name of maykr's own programs among the tools.
pub const MAYKR: &str = "maykr";

/// The tools that are placed from a `[release.<name>]`.
pub const RELEASED: &[&str] = &[MAYKR, wt::TOOL_NAME];

const SHIM: &str = "maykr-shim";

/// The program the harness runs for the status line of a session. It finds
/// it by this name, beside the CLI on the session's PATH.
const STATUS_LINE: &str = "maykr-statusline";

/// The CLI of the sessions, the program behind their shims and the one
/// behind their status line: built together, placed together. The check is
/// of the first two: without the third a session has no status line, and
/// works.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MaykrRelease;

impl Recipe for MaykrRelease {
    fn binary(&self) -> &str {
        MAYKR
    }

    fn files(&self) -> Vec<&str> {
        vec![MAYKR, SHIM, STATUS_LINE]
    }

    fn version_call(&self, binary: &str) -> Call {
        Call::new(binary, &["--version"])
    }

    /// One word on one line, which starts with a digit.
    fn read_version(&self, said: &str) -> Option<String> {
        let mut words = said.split_whitespace();
        let version = words.next()?;
        let plain = words.next().is_none() && version.starts_with(|c: char| c.is_ascii_digit());
        plain.then(|| version.to_owned())
    }

    /// The shim lies beside the CLI, runs on this host, and stands in for
    /// every tool a session's shims are made for.
    fn check(&self, site: &Site, binary: &str, _: &ToolVersion) -> CheckReport {
        let mut report = CheckReport::new();
        let shim = Path::new(binary).with_file_name(SHIM);
        let ran = site.run(&Call::new(&shim.display().to_string(), &[] as &[&str]));
        let names = ran.map_err(|error| error.to_string()).and_then(|ran| {
            let lacks: Vec<&str> = (TOOLS.iter().copied())
                .filter(|tool| !ran.stderr.contains(tool))
                .collect();
            // Called by its own name it is no tool and says which it is.
            if ran.code == Some(2) && lacks.is_empty() {
                return Ok(());
            }
            Err(format!("{} answers: {}", shim.display(), ran.said()))
        });
        report.case("the shim runs and names its tools", names);
        report
    }
}

/// Where the daemon keeps the tools of an Arena that is another host.
fn root(work: &Path) -> PathBuf {
    work.join(place::THERE).join("tools")
}

/// What stays the path of a tool whatever its version. `tools` is where the
/// tools of its host are kept.
fn stable(tools: &Path, tool: &str) -> PathBuf {
    tools.join("use").join(tool)
}

/// Whether the guard's tool at this path is one the daemon placed.
pub fn is_own_guard(path: &Path) -> bool {
    path.ends_with(stable(Path::new("tools"), GUARD).join(GUARD))
}

/// What to do when the guard's tool at `path` is not there or is none.
pub fn mend_guard(arena: &ArenaName, path: &Path) -> String {
    if is_own_guard(path) {
        format!("the daemon places it: maykr tool upgrade {GUARD} --arena {arena}")
    } else {
        format!(
            "a person places it, as guard in {PROGRAMS} says: put version {VERSION} there, or leave guard out, and the daemon places its own"
        )
    }
}

/// The programs an Arena gives its sessions, each by its path there. `own`
/// is where the daemon keeps the tools of its own host. `None`: the Arena is
/// another host, and nobody said what is there.
pub fn programs_on(
    arena: &Arena,
    programs: &Programs,
    own: &Path,
) -> Result<Option<ArenaPrograms>, String> {
    let here = is_here(arena);
    let Some(there) = programs.on(&arena.name, here) else {
        return Ok(None);
    };
    if here == there.mux.is_some() {
        let why = if here {
            "names a mux, and the arena is the daemon's own host: the mux at the top of the file is asked there"
        } else {
            "names no mux: the absolute path of the mux's tool on that host"
        };
        return Err(format!("[arena.{}] in {PROGRAMS} {why}", arena.name));
    }
    let far = arena.work.as_ref().filter(|_| !here);
    let far = far.map(|work| root(work));
    let settled = there.settled(|which| {
        let (tool, file) = match which {
            Placed::Maykr => (MAYKR, MAYKR),
            Placed::Shim => (MAYKR, SHIM),
            Placed::Harness(HARNESS) => (harness::TOOL_NAME, harness::TOOL_NAME),
            Placed::Harness(_) => return None,
            Placed::Worktrees => (wt::TOOL_NAME, wt::TOOL_NAME),
            Placed::Guard if here => return Some(stable(own, GUARD).join(GUARD)),
            Placed::Guard => (GUARD, GUARD),
        };
        Some(stable(far.as_ref()?, tool).join(file))
    });
    let settled = settled.map_err(|error| {
        let why = if here {
            "the arena is the daemon's own host: name the paths of the programs"
        } else {
            "it needs a work directory in the arenas file"
        };
        format!("[arena.{}] in {PROGRAMS}: {error}; {why}", arena.name)
    });
    settled.map(Some)
}

/// A tool of another host, and its name.
pub type Named = (&'static str, Box<dyn Tool>);

/// The guard's tool on a host: placed in `site`, with a path below `tools`
/// that stays, or one a person put at `path`.
pub fn guard(site: Site, tools: &Path, path: Option<&Path>) -> Result<Named, String> {
    let tool: Box<dyn Tool> = match path {
        None => {
            let stable = stable(tools, GUARD).display().to_string();
            let site = site.with_stable(&stable);
            Box::new(dcg_tool(site.map_err(|error| error.to_string())?))
        }
        Some(path) => {
            let human = format!(
                "put version {VERSION} there; or leave guard out of {PROGRAMS}, and the daemon places it"
            );
            Box::new(PlacedTool::new(site, AtPath::new(DcgRelease, path, &human)))
        }
    };
    Ok((GUARD, tool))
}

/// The tools of an Arena that is another host, by name. `exec` runs the
/// commands there.
pub fn tools(
    arena: &Arena,
    programs: &Programs,
    exec: &Rc<dyn ArenaExec>,
) -> Result<Vec<Named>, String> {
    let (Some(there), Some(work)) = (programs.on(&arena.name, false), &arena.work) else {
        return Ok(Vec::new());
    };
    let site = |name: &str| {
        let root = root(work).join(name).display().to_string();
        Site::new(Rc::clone(exec), arena.name.clone(), &root).map_err(|error| error.to_string())
    };
    let placed = |name: &str| {
        let stable = stable(&root(work), name).display().to_string();
        site(name)?
            .with_stable(&stable)
            .map_err(|error| error.to_string())
    };
    let release = |name: &str| programs.releases.get(name).cloned();
    let instead = |what: &str| {
        format!(
            "{what}; or write {MANAGED:?} in place of the path in {PROGRAMS}, and the daemon places it"
        )
    };

    let mut tools: Vec<Named> = Vec::new();
    tools.push((
        MAYKR,
        if is_managed(&there.maykr) {
            let tool = ReleaseTool::new(placed(MAYKR)?, MaykrRelease, MAYKR, release(MAYKR));
            Box::new(tool)
        } else {
            let human = instead("build it for that host");
            let source = AtPath::new(MaykrRelease, &there.maykr, &human);
            Box::new(PlacedTool::new(site(MAYKR)?, source))
        },
    ));
    if let Some(program) = there.harness.get(HARNESS) {
        let name = harness::TOOL_NAME;
        tools.push((
            name,
            if is_managed(program) {
                Box::new(InstallerTool::new(placed(name)?, ClaudeRelease::new()))
            } else {
                let human = instead("install or update it there");
                let source = AtPath::new(ClaudeRelease::new(), program, &human);
                Box::new(PlacedTool::new(site(name)?, source))
            },
        ));
    }
    if let Some(worktrees) = &there.worktrees {
        let name = wt::TOOL_NAME;
        tools.push((
            name,
            if is_managed(&worktrees.program) {
                let tool = ReleaseTool::new(placed(name)?, WtRelease::new(), name, release(name));
                Box::new(tool)
            } else {
                let human = instead("install or update it there");
                let source = AtPath::new(WtRelease::new(), &worktrees.program, &human);
                Box::new(PlacedTool::new(site(name)?, source))
            },
        ));
    }
    tools.push(guard(site(GUARD)?, &root(work), there.guard.as_deref())?);
    let source = AtPath::new(GitRelease, &there.git, git::HUMAN);
    let tool = PlacedTool::new(site(git::TOOL_NAME)?, source);
    tools.push((git::TOOL_NAME, Box::new(tool)));
    Ok(tools)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_of_the_cli_is_one_word_that_starts_with_a_digit() {
        let read = |said: &str| MaykrRelease.read_version(said);
        assert_eq!(read("0.1.0+3f2a\n").as_deref(), Some("0.1.0+3f2a"));
        assert_eq!(read(maykr_cli_says()).as_deref(), Some("0.0.0"));
        for said in ["", "maykr 0.1.0", "error: no", "beta"] {
            assert_eq!(read(said), None, "{said:?}");
        }
    }

    /// What `maykr --version` prints, as its own test holds it.
    fn maykr_cli_says() -> &'static str {
        "0.0.0\n"
    }
}
