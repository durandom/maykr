//! The tools of an Arena that is another host: which of them the daemon
//! places there, where, and which it only checks.
//!
//! ```text
//! <work>/.vega2/tools/
//!     <name>/<version>/   as on the daemon's own host
//!     use/<name>          a link on the version in use: what sessions run
//! ```
//!
//! A program the configuration calls "managed" is placed; one it gives a
//! path is a person's, and is checked where it is. git is always checked
//! and never placed.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use vega_core::{ArenaExec, Call, CheckReport, Tool, ToolVersion};
use vega_daemon::Programs;
use vega_daemon::arenas::Arena;
use vega_daemon::programs::{ArenaPrograms, MANAGED, PROGRAMS, Placed, is_managed};
use vega_daemon::tools::{AtPath, InstallerTool, PlacedTool, Recipe, ReleaseTool, Site};
use vega_forge_git::provision::{self as git, GitRelease};
use vega_harness_claude::NAME as HARNESS;
use vega_harness_claude::provision::{self as harness, ClaudeRelease};
use vega_shims::TOOLS;
use vega_worktree_wt::{self as wt, WtRelease};

use crate::rest::place;
use crate::ways::is_here;

/// The name of vega's own programs among the tools.
pub const VEGA: &str = "vega";

/// The tools that are placed from a `[release.<name>]`.
pub const RELEASED: &[&str] = &[VEGA, wt::TOOL_NAME];

const SHIM: &str = "vega-shim";

/// The CLI of the sessions and the program behind their shims: built
/// together, placed together, checked together.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VegaRelease;

impl Recipe for VegaRelease {
    fn binary(&self) -> &str {
        VEGA
    }

    fn files(&self) -> Vec<&str> {
        vec![VEGA, SHIM]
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

/// What stays the path of a tool whatever its version.
fn stable(work: &Path, tool: &str) -> PathBuf {
    root(work).join("use").join(tool)
}

/// The programs an Arena gives its sessions, each by its path there.
/// `None`: the Arena is another host, and nobody said what is there.
pub fn programs_on(arena: &Arena, programs: &Programs) -> Result<Option<ArenaPrograms>, String> {
    let here = is_here(arena);
    let Some(there) = programs.on(&arena.name, here) else {
        return Ok(None);
    };
    let work = arena.work.as_ref().filter(|_| !here);
    let settled = there.settled(|which| {
        let (tool, file) = match which {
            Placed::Vega => (VEGA, VEGA),
            Placed::Shim => (VEGA, SHIM),
            Placed::Harness(HARNESS) => (harness::TOOL_NAME, harness::TOOL_NAME),
            Placed::Harness(_) => return None,
            Placed::Worktrees => (wt::TOOL_NAME, wt::TOOL_NAME),
        };
        Some(stable(work?, tool).join(file))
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
        let stable = stable(work, name).display().to_string();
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
        VEGA,
        if is_managed(&there.vega) {
            let tool = ReleaseTool::new(placed(VEGA)?, VegaRelease, VEGA, release(VEGA));
            Box::new(tool)
        } else {
            let human = instead("build it for that host");
            let source = AtPath::new(VegaRelease, &there.vega, &human);
            Box::new(PlacedTool::new(site(VEGA)?, source))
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
        let read = |said: &str| VegaRelease.read_version(said);
        assert_eq!(read("0.1.0+3f2a\n").as_deref(), Some("0.1.0+3f2a"));
        assert_eq!(read(vega_cli_says()).as_deref(), Some("0.0.0"));
        for said in ["", "vega 0.1.0", "error: no", "beta"] {
            assert_eq!(read(said), None, "{said:?}");
        }
    }

    /// What `vega --version` prints, as its own test holds it.
    fn vega_cli_says() -> &'static str {
        "0.0.0\n"
    }
}
