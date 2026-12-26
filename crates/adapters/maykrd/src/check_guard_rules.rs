//! What `maykrd check` says about `guard.toml`: whether each file can be
//! read, and whether what it says counts for anything. The names in it are
//! asked of the guard's tool on the daemon's own host, which writes nothing
//! for that. The tool itself takes a wrong name in silence.

use std::collections::BTreeSet;

use maykr_core::GuardRules;
use maykr_daemon::arenas::Arenas;
use maykr_daemon::guard_rules::{GUARD_RULES, load};
use maykr_daemon::tools::LocalExec;
use maykr_daemon::{ArenaFiles, Home, Programs, files};
use maykr_guard_dcg::{rules_file, shipped, unknown};

use crate::arena_tools::programs_on;
use crate::check::{Report, Status, is_program};
use crate::ways::is_here;

/// Answers with a sentence for each name that counts for nothing. `None`:
/// there is no tool on this host to ask, which is said elsewhere.
type Asking<'a> = dyn Fn(&GuardRules) -> Option<Result<Vec<String>, String>> + 'a;

/// Looks at the file for all and at that of every Project.
pub(crate) fn check(
    home: &Home,
    arenas: Option<&Arenas>,
    programs: Option<&Programs>,
    report: &mut Report,
) {
    let tool = || {
        let arena = arenas?.list().iter().find(|arena| is_here(arena))?;
        let there = programs_on(arena, programs?, &home.tools()).ok()??;
        let own = arena.home.as_ref().filter(|home| home.is_dir())?;
        let guard = there.guard.filter(|guard| is_program(guard).is_ok())?;
        let exec = LocalExec::new(arena.name.clone(), own);
        let files = ArenaFiles::new(std::rc::Rc::new(exec), arena.name.clone());
        Some((guard.display().to_string(), files))
    };
    let tool = tool();
    let ask = |rules: &GuardRules| {
        let (tool, files) = tool.as_ref()?;
        Some(unknown(rules, tool, &mut |call| files.run(call)))
    };
    look(home, &ask, report);
}

fn look(home: &Home, ask: &Asking<'_>, report: &mut Report) {
    let before = report.problems();
    // What is wrong with the file for all is said once, and no Project is
    // looked at that has its rules over it.
    let Some(for_all) = read(home, None, ask, GUARD_RULES, report) else {
        return;
    };
    // A rule of a group that is off may be the word for the Projects that
    // turn it on.
    let projects = files::projects(home).unwrap_or_default();
    let mut idle_everywhere: Option<BTreeSet<String>> = None;
    for project in &projects {
        let name = format!("project {project}");
        let Some(told) = read(home, Some(project), ask, &name, report) else {
            continue;
        };
        for line in told.difference(&for_all) {
            wrong(report, &name, line);
        }
        let idle = idle_everywhere.take();
        idle_everywhere = Some(idle.map_or_else(|| told.clone(), |idle| &idle & &told));
    }
    let everywhere = idle_everywhere.unwrap_or_else(|| for_all.clone());
    for line in for_all.intersection(&everywhere) {
        wrong(report, GUARD_RULES, line);
    }
    if report.problems() == before {
        let message = if home.config().join(GUARD_RULES).exists() {
            "what the guard stops and lets go is read"
        } else {
            "it is not there: the rules maykr ships count"
        };
        report.add(Status::Ok, GUARD_RULES, message);
    }
}

fn wrong(report: &mut Report, name: &str, line: &str) {
    let fix = if line.contains("counts for nothing") {
        "add the group to packs, or take the rule out"
    } else {
        "correct the name"
    };
    let line = if name == GUARD_RULES {
        line.to_owned()
    } else {
        format!("{GUARD_RULES}: {line}")
    };
    report.fix(Status::Wrong, name, line, fix);
}

/// What counts for nothing in the rules of a Project, or in those for all.
/// `None`: they cannot be read, and it is said under `name`.
fn read(
    home: &Home,
    project: Option<&maykr_core::ProjectKey>,
    ask: &Asking<'_>,
    name: &str,
    report: &mut Report,
) -> Option<BTreeSet<String>> {
    let rules = load(home, project, shipped());
    let rules = rules.map_err(|error| error.to_string());
    let rules = rules.and_then(|rules| rules_file(&rules, None).map(|_| rules));
    let rules = match rules {
        Ok(rules) => rules,
        Err(error) => {
            report.fix(Status::Wrong, name, error, format!("correct {GUARD_RULES}"));
            return None;
        }
    };
    match ask(&rules) {
        None => Some(BTreeSet::new()),
        Some(Ok(told)) => Some(told.into_iter().collect()),
        Some(Err(error)) => {
            let message = format!("whether the guard knows the names was not told: {error}");
            report.fix(Status::Wrong, name, message, "run the check again");
            None
        }
    }
}
