//! What `maykrd check` says about an Arena that is another host.
//!
//! It asks the Arena itself, by commands that only look: whether the user,
//! the directories, the programs and the logins a session needs are there,
//! and whether the forge can be read from there. Three programs are run
//! there, git, the harness and the mux's tool, to say their version. The
//! guard's tool judges two commands by its own rules and runs neither, and
//! the program behind the shims is asked about two in the same way. The
//! mux is asked for its sessions and for the apps that are connected, and
//! while a daemon runs here, maykr there asks whether it answers. Nothing is
//! written there and nothing is left running. A state file or a credential
//! is asked whether it is there and what it is called, and nothing of it is
//! shown.

use std::path::Path;
use std::rc::Rc;

use maykr_core::guard::Question;
use maykr_core::harness_config::Host;
use maykr_core::{ArenaExec, Call, Mux, MuxError, ProjectKey};
use maykr_daemon::arenas::{ARENAS, Arena, Arenas};
use maykr_daemon::programs::{ArenaPrograms, MANAGED, PROGRAMS, is_managed};
use maykr_daemon::tools::{Recipe, new_enough};
use maykr_daemon::{
    ArenaFiles, DAEMON_ENV, DAEMON_FILE, DaemonConfig, Home, Programs, evidence, files,
};
use maykr_forge_git::Git;
use maykr_forge_git::provision::GitRelease;
use maykr_guard_dcg::provision::{TOOL_NAME as GUARD, VERSION};
use maykr_guard_dcg::{TRIAL, judges};
use maykr_harness_claude::NAME as HARNESS;
use maykr_harness_claude::provision::ClaudeRelease;
use maykr_mux_rex::{Apps, RexMux, RexRelease, TOOL_NAME as MUX};
use maykr_shims::guard::{WITHOUT_RULES, call, question};

use crate::arena_tools::{MAYKR, mend_guard, programs_on};
use crate::check::{Finding, Report, Status, daemon_runs};
use crate::compose;
use crate::rest::{FAR_GIT_SSH, known, place};
use crate::seats::{how_it_ended, said_by};
use crate::ways::{Ways, is_here, way};

/// `$1` is the home, `$2` the work directory, `$3` the state file of the
/// harness, the rest the entries of the path. One word for everything that
/// is not as it must be.
const LOOK: &str = r#"home=$1; work=$2; state=$3; shift 3
if [ ! -d "$home" ]; then
    echo home
elif [ "$(cd -- "$home" && pwd -P)" != "$(cd && pwd -P)" ]; then
    echo user
fi
if [ -e "$work" ]; then
    if [ ! -d "$work" ] || [ ! -w "$work" ]; then echo work; fi
else
    above=$work
    while [ ! -e "$above" ]; do above=$(dirname -- "$above"); done
    if [ ! -d "$above" ] || [ ! -w "$above" ]; then echo work; fi
fi
if [ ! -f "$state" ]; then
    echo state
elif [ ! -f "$home/.claude/.credentials.json" ] && ! grep -q -e '"oauthAccount"' -e '"primaryApiKey"' "$state"; then
    echo login
fi
at=0
for dir in "$@"; do
    at=$((at + 1))
    if [ ! -d "$dir" ]; then echo "path $at"; fi
done"#;

/// Looks at every declared Arena that is another host. `config` is what the
/// daemon's own file says.
pub fn check(
    home: &Home,
    config: &DaemonConfig,
    arenas: &Arenas,
    programs: &Programs,
    report: &mut Report,
) {
    for name in programs.arenas.keys() {
        if arenas.get(name).is_none() {
            report.fix(
                Status::Wrong,
                PROGRAMS,
                format!("[arena.{name}] is about an arena that is not declared"),
                format!("declare {name} in {ARENAS}, or take the table out"),
            );
        }
    }
    for arena in arenas.list() {
        // An Arena with no mux and no reach is named already.
        if !is_here(arena) && arena.reached().is_some() {
            check_one(home, config, arenas, arena, programs, report);
        }
    }
}

fn check_one(
    home: &Home,
    config: &DaemonConfig,
    arenas: &Arenas,
    arena: &Arena,
    programs: &Programs,
    report: &mut Report,
) {
    let name = format!("arena {}", arena.name);
    let before = report.problems();
    match arena.daemon.as_deref() {
        None => report.fix(
            Status::Missing,
            &name,
            "it is another host and does not say how a session there reaches the daemon",
            "add daemon = \"tcp:<address of this host>:<port>\", and listen in daemon.toml",
        ),
        Some(daemon) if is_loopback(daemon) => report.fix(
            Status::Note,
            &name,
            format!("its sessions look for the daemon on their own host: {daemon}"),
            "right only when something there forwards that address to this host",
        ),
        Some(_) => {}
    }
    let there = match programs_on(arena, programs, &home.tools()) {
        Ok(there) => there,
        Err(error) => {
            report.fix(Status::Wrong, &name, error, "correct the table");
            return;
        }
    };
    if there.is_none() {
        report.fix(
            Status::Missing,
            &name,
            format!("it is another host, and {PROGRAMS} does not name the programs there"),
            format!(
                "add [arena.{}] with mux, git, maykr, shim, path and harness, by their paths there; for all but mux, git and path {MANAGED:?} will do",
                arena.name
            ),
        );
    }
    let exec = match way(arena, programs) {
        Ok(Some(exec)) => exec,
        Ok(None) => return,
        Err(error) => {
            report.fix(Status::Wrong, &name, error, "correct its reach");
            return;
        }
    };
    let files = ArenaFiles::new(Rc::clone(&exec), arena.name.clone());
    // One command first: an Arena that is away gets one line, not ten.
    if let Err(error) = files.must("a first command", &Call::new("/bin/sh", &["-c", ":"])) {
        report.fix(
            Status::Wrong,
            &name,
            format!("no command can be run there: {error}"),
            "as the daemon's user, connect once by hand and accept the host key; the account there must take a key without a question",
        );
        return;
    }
    let path = there.as_ref().map_or(&[][..], |there| &there.path);
    look(arena, &files, path, &name, report);
    let runs = daemon_runs(home);
    let (mut apps, mut answers) = (None, None);
    if let Some(there) = &there {
        let own = programs.on(&arena.name, false);
        let lacking = check_programs(arena, &files, there, own.as_ref(), &name, report);
        let good = check_versions(arena, &*exec, there, &name, report);
        check_asking(&files, &there.shim, report);
        if let Some(guard) = &there.guard {
            answers = check_guard(&files, guard, " there", report);
        }
        // A tool of the mux that is none, or too old, is named already.
        if good.contains(&MUX) {
            let ways = Ways::default().with(arena.name.clone(), Rc::clone(&exec));
            let mux = compose::mux(config, arenas, programs, &ways);
            apps = check_mux(arena, mux, report);
        }
        check_git(home, arena, &exec, there, &name, report);
        // A maykr that is no program there is named already.
        if runs && !lacking.contains(&there.maykr) {
            check_daemon(arena, &*exec, there, &name, report);
        }
    }
    // An Arena that names no mux is named already.
    let good = report.problems() == before && arena.mux.is_some();
    if good {
        let reached = if runs {
            "the forge and the daemon"
        } else {
            "the forge"
        };
        report.add(
            Status::Ok,
            &name,
            format!(
                "another host: its user, its directories, its programs, its mux, and {reached} from there"
            ),
        );
    }
    let named = programs.on(&arena.name, false);
    let (placed, checked) = named.as_ref().map(who_places).unwrap_or_default();
    let unasked = if runs {
        ""
    } else {
        "; no daemon runs here, so whether it is reached from there was not asked"
    };
    report.add(
        Status::Note,
        &name,
        format!(
            "the daemon places there: {}; it checks only: {}{unasked}",
            listed(&placed),
            listed(&checked)
        ),
    );
    // No line calls anything of an Arena ok that is not.
    report.0.extend(answers.filter(|_| good));
    report.0.extend(apps);
}

fn listed(names: &[&str]) -> String {
    if names.is_empty() {
        return "nothing".to_owned();
    }
    names.join(" and ")
}

/// The tools the daemon places on the Arena, and those it only checks.
fn who_places(named: &ArenaPrograms) -> (Vec<&'static str>, Vec<&'static str>) {
    let harness = named.harness.get(HARNESS);
    let worktrees = named.worktrees.as_ref().map(|tool| &tool.program);
    let mut all = vec![(MAYKR, is_managed(&named.maykr))];
    all.extend(harness.map(|program| (HARNESS, is_managed(program))));
    all.extend(worktrees.map(|program| (maykr_worktree_wt::TOOL_NAME, is_managed(program))));
    all.push((GUARD, named.guard.is_none()));
    all.push((maykr_forge_git::provision::TOOL_NAME, false));
    all.push((MUX, false));
    let (placed, checked): (Vec<_>, Vec<_>) = all.into_iter().partition(|(_, placed)| *placed);
    let names = |all: Vec<(&'static str, bool)>| all.into_iter().map(|(name, _)| name).collect();
    (names(placed), names(checked))
}

/// Whether the guard's tool at `path` answers, and as a guard: asked by its
/// own rules, so that nothing has to be written first. `at` says where that
/// is, for the text. Gives the line about one that does, for whoever puts the
/// lines about the Arena in their order.
pub(crate) fn check_guard(
    files: &ArenaFiles,
    path: &Path,
    at: &str,
    report: &mut Report,
) -> Option<Finding> {
    let name = format!("arena {}", files.arena());
    let fix = mend_guard(files.arena(), path);
    let shown = path.display();
    match files.lacking(&[path]) {
        Err(error) => {
            report.fix(Status::Wrong, name, error, "run the check again");
            return None;
        }
        Ok(lacking) if !lacking.is_empty() => {
            let message = format!("guard: {shown} is no program{at}");
            report.fix(Status::Missing, name, message, fix);
            return None;
        }
        Ok(_) => {}
    }
    match judges(&shown.to_string(), &mut |call| files.run(call)) {
        Ok(()) => {
            let [(goes, _), (stops, _)] = TRIAL;
            let message = format!(
                "the guard answers: {GUARD} {VERSION} lets `{goes}` go and stops `{stops}`"
            );
            Some(Finding {
                status: Status::Ok,
                name,
                message,
                fix: String::new(),
            })
        }
        Err(why) => {
            let message = format!("the guard does not answer as one, {shown}: {why}");
            report.fix(Status::Wrong, name, message, fix);
            None
        }
    }
}

/// Whether the program behind the shims is one a harness can ask before a
/// command: it is asked about two for which it needs no rules, so nothing has
/// to be written first. One of another release that asks the tool for another
/// version is not noticed here, but before a start. One that is no program is
/// named elsewhere.
pub(crate) fn check_asking(files: &ArenaFiles, shim: &Path, report: &mut Report) -> bool {
    let name = format!("arena {}", files.arena());
    let shown = shim.display().to_string();
    if !files.lacking(&[shim]).is_ok_and(|none| none.is_empty()) {
        return false;
    }
    let guard = call(&shown, "/nonexistent", "/nonexistent");
    for (command, may_run) in WITHOUT_RULES {
        let asked = question(&Question {
            command: command.to_owned(),
            dir: "/".into(),
        });
        let ran = files.run(&Call::new(&shown, &guard.command[1..]).stdin(&asked));
        let ended = match ran {
            Err(error) => {
                report.fix(Status::Wrong, name, error, "run the check again");
                return false;
            }
            Ok(ran) if ran.code == Some(said_by(may_run)) => continue,
            Ok(ran) => how_it_ended(ran.code),
        };
        let message = format!(
            "the program behind the shims, {shown}, is not the guard of this release: asked about `{command}` it {ended}"
        );
        let fix = format!(
            "put {MAYKR}-shim of the same release as the daemon there; where the daemon places it: maykr tool upgrade {MAYKR} --arena {}",
            files.arena()
        );
        report.fix(Status::Wrong, name, message, fix);
        return false;
    }
    true
}

/// Asks the programs that have an oldest version for theirs, on whichever
/// host, and gives those whose version will do. One that is not there is
/// named already.
pub fn check_versions(
    arena: &Arena,
    exec: &dyn ArenaExec,
    there: &ArenaPrograms,
    name: &str,
    report: &mut Report,
) -> Vec<&'static str> {
    let (harness, mux) = (ClaudeRelease::new(), RexRelease::new());
    let git: (&str, &Path, &dyn Recipe) = ("git", &there.git, &GitRelease);
    let program = there.harness.get(HARNESS);
    let harness = program.map(|program| (HARNESS, program.as_path(), &harness as &dyn Recipe));
    let program = there.mux.as_ref();
    let mux = program.map(|program| (MUX, program.as_path(), &mux as &dyn Recipe));
    let files = |path: &Path| {
        let call = Call::sh(
            r#"test -f "$1" && test -x "$1""#,
            &[path.display().to_string()],
        );
        exec.run(&arena.name, &call).map(|ran| ran.ok())
    };
    let mut good = Vec::new();
    for (tool, program, recipe) in std::iter::once(git).chain(harness).chain(mux) {
        match files(program) {
            Ok(true) => {}
            Ok(false) => continue,
            // Nobody answered: that is no word about the program.
            Err(error) => {
                report.fix(
                    Status::Wrong,
                    name,
                    error.to_string(),
                    "run the check again",
                );
                continue;
            }
        }
        let path = program.display().to_string();
        if let Err(why) = new_enough(exec, &arena.name, recipe, &path) {
            let old = " is too old:";
            let what = if why.contains(old) {
                let why = why.replacen(old, ";", 1);
                format!("the {tool} there is too old, {path}: {why}")
            } else {
                format!("the {tool} there, {path}: {why}")
            };
            let mut fix = format!("install a newer {tool}, or name another one in {PROGRAMS}");
            if tool == HARNESS {
                let arena = &arena.name;
                fix.push_str(&format!(
                    "; where the daemon places it: maykr tool upgrade {tool} --arena {arena}"
                ));
            }
            report.fix(Status::Wrong, name, what, fix);
        } else {
            good.push(tool);
        }
    }
    good
}

/// Whether the mux of an Arena answers and lists its sessions, asked as the
/// daemon asks it: `mux` is the daemon's own. Gives the line about the apps
/// that would show a session, for whoever puts the lines about the Arena in
/// their order.
pub(crate) fn check_mux(
    arena: &Arena,
    mux: Result<RexMux, String>,
    report: &mut Report,
) -> Option<Finding> {
    // An Arena that names no mux is named already.
    arena.mux.as_ref()?;
    let name = format!("arena {}", arena.name);
    let start = if is_here(arena) {
        "start the mux's server"
    } else {
        "start the mux's server there, as that account and as a service that outlives a logout"
    };
    let silent = |report: &mut Report, error: String| {
        report.fix(
            Status::Wrong,
            &name,
            format!("its mux does not answer: {error}"),
            format!("{start}: the daemon starts none. When \"own\" does not find it, name its socket: mux = \"socket:<path>\""),
        );
        None
    };
    let mux = match mux {
        Ok(mux) => mux,
        Err(error) => return silent(report, error),
    };
    match mux.list(&arena.name) {
        Ok(_) => {}
        // It was asked and did not list them: another start of the server
        // would change nothing.
        Err(MuxError::Failed { reason, .. }) => {
            report.fix(
                Status::Wrong,
                &name,
                format!("its mux does not list its sessions: {reason}"),
                "put right what it names: until it lists them the daemon starts nothing there",
            );
            return None;
        }
        Err(error) => return silent(report, error.to_string()),
    }
    Some(match mux.apps(&arena.name) {
        Ok(apps) => shown_in(name, &apps),
        Err(error) => Finding {
            status: Status::Note,
            name,
            message: format!("which apps would show a session cannot be told: {error}"),
            fix: "run the check again".to_owned(),
        },
    })
}

/// Which apps are asked to show a session of an Arena. That one of them
/// would not come is good to know: the session runs all the same.
fn shown_in(name: String, apps: &Apps) -> Finding {
    let fix = if !apps.missing.is_empty() {
        format!("connect the app to the mux of that arena, or correct apps in {DAEMON_FILE}")
    } else if apps.named.is_none() && apps.asked.is_empty() {
        "connect an app to the mux of that arena: until then nothing shows a session that is opened"
            .to_owned()
    } else {
        String::new()
    };
    Finding {
        status: if fix.is_empty() {
            Status::Ok
        } else {
            Status::Note
        },
        name,
        message: apps.lines().join("; "),
        fix,
    }
}

/// Whether a session there would find the daemon: the CLI it is given asks,
/// at the address it is given. That needs no token.
fn check_daemon(
    arena: &Arena,
    exec: &dyn ArenaExec,
    there: &ArenaPrograms,
    name: &str,
    report: &mut Report,
) {
    // An Arena that does not say is named already.
    let Some(daemon) = &arena.daemon else { return };
    let maykr = there.maykr.display().to_string();
    let call = Call::new(&maykr, &["health"]).env(DAEMON_ENV, daemon);
    let why = match exec.run(&arena.name, &call) {
        Ok(ran) if ran.ok() => return,
        // The shell there says so of a program it cannot run: nobody was
        // asked, and the line that calls the Arena ok names the daemon.
        Ok(ran) if matches!(ran.code, Some(126 | 127)) => {
            report.fix(
                Status::Wrong,
                name,
                format!(
                    "{maykr} cannot be run there, so whether the daemon answers from there was not asked: {}",
                    ran.said()
                ),
                format!(
                    "install a maykr that runs on that host, or name one under [arena.{}] in {PROGRAMS}",
                    arena.name
                ),
            );
            return;
        }
        Ok(ran) => ran.said(),
        Err(error) => error.to_string(),
    };
    report.fix(
        Status::Wrong,
        name,
        format!("the daemon does not answer from there at {daemon}: {why}"),
        format!("correct daemon in {ARENAS} or listen in {DAEMON_FILE}, and start the daemon again; something between the two hosts may refuse the address"),
    );
}

fn is_loopback(daemon: &str) -> bool {
    ["tcp:127.", "tcp:localhost:", "tcp:[::1]"]
        .iter()
        .any(|start| daemon.starts_with(start))
}

fn look(
    arena: &Arena,
    files: &ArenaFiles,
    path: &[std::path::PathBuf],
    name: &str,
    report: &mut Report,
) {
    // What is not declared is named already.
    let (Some(home), Some(work)) = (&arena.home, &arena.work) else {
        return;
    };
    let state = maykr_harness_claude::trust::state_file(&Host { home: home.clone() });
    let mut words: Vec<String> = [home, work, &state]
        .map(|path| path.display().to_string())
        .to_vec();
    words.extend(path.iter().map(|dir| dir.display().to_string()));
    let said = match files.must("looking around", &Call::sh(LOOK, &words)) {
        Ok(said) => said,
        Err(error) => {
            report.fix(Status::Wrong, name, error, "run the check again");
            return;
        }
    };
    let (home, work) = (home.display(), work.display());
    for word in said.lines() {
        let (status, message, fix) = match word {
            "home" => (
                Status::Missing,
                format!("its home {home} is no directory there"),
                "make the account there, or name its home".to_owned(),
            ),
            "user" => (
                Status::Wrong,
                format!("the account that is reached there does not have the home {home}"),
                format!("name its home, or reach another account, in {ARENAS}"),
            ),
            "work" => (
                Status::Wrong,
                format!("its work directory {work} cannot be made or written there"),
                "make it there and give it to the account".to_owned(),
            ),
            "state" => (
                Status::Missing,
                format!(
                    "the harness {HARNESS} has no state file {} there: it never ran for that user",
                    state.display()
                ),
                "start the harness once there as that user and log it in".to_owned(),
            ),
            "login" => (
                Status::Note,
                format!("no sign of a login of the harness {HARNESS} was found there"),
                "start the harness there as that user and see whether it asks for a login"
                    .to_owned(),
            ),
            other => {
                let at = other.strip_prefix("path ").and_then(|at| at.parse().ok());
                let dir = at.and_then(|at: usize| path.get(at.checked_sub(1)?));
                let dir = dir.map_or(other.to_owned(), |dir| dir.display().to_string());
                (
                    Status::Wrong,
                    format!("the path entry {dir} is no directory there"),
                    format!("take it out of path under [arena.{}]", arena.name),
                )
            }
        };
        report.fix(status, name, message, fix);
    }
}

/// Names every program that is none there, and gives those it named.
fn check_programs(
    arena: &Arena,
    files: &ArenaFiles,
    there: &ArenaPrograms,
    named: Option<&ArenaPrograms>,
    name: &str,
    report: &mut Report,
) -> Vec<std::path::PathBuf> {
    // The guard has a question of its own (`check_guard`).
    let but_the_guard = |programs: &ArenaPrograms| ArenaPrograms {
        guard: None,
        ..programs.clone()
    };
    // The same programs in the same order, as the file names them.
    let named: Vec<bool> = named.map_or_else(Vec::new, |named| {
        let named = but_the_guard(named);
        let all = named.all();
        all.iter().map(|(_, path)| is_managed(path)).collect()
    });
    let there = &but_the_guard(there);
    let all = there.all();
    let paths: Vec<&Path> = all.iter().map(|(_, path)| *path).collect();
    let mut none = Vec::new();
    match files.lacking(&paths) {
        Err(error) => report.fix(Status::Wrong, name, error, "run the check again"),
        Ok(lacking) => {
            for (at, (what, path)) in all.iter().enumerate() {
                if !lacking.contains(path) {
                    continue;
                }
                none.push(path.to_path_buf());
                let placed = named.get(at).copied().unwrap_or_default();
                report.fix(
                    Status::Missing,
                    name,
                    format!("{what}: {} is no program there", path.display()),
                    if placed {
                        format!(
                            "the daemon places it: maykr tool upgrade <name> --arena {}; maykr tool list names them",
                            arena.name
                        )
                    } else {
                        format!(
                            "install it there, or name where it is under [arena.{}] in {PROGRAMS}",
                            arena.name
                        )
                    },
                );
            }
        }
    }
    if !there.harness.contains_key(HARNESS) {
        report.fix(
            Status::Missing,
            name,
            format!("{PROGRAMS} names no program for the harness {HARNESS} there"),
            format!(
                "add {HARNESS} = \"<path>\" under [arena.{}.harness]",
                arena.name
            ),
        );
    }
    none
}

/// Whether git there reads the forge of every Project with a role in the
/// Arena.
fn check_git(
    home: &Home,
    arena: &Arena,
    exec: &Rc<dyn ArenaExec>,
    there: &ArenaPrograms,
    name: &str,
    report: &mut Report,
) {
    let Some(work) = &arena.work else { return };
    let git = Git::new(&there.git, work.join(place::THERE).join("git-home"))
        .env("GIT_SSH_COMMAND", FAR_GIT_SSH)
        .on(Rc::clone(exec), arena.name.clone());
    let root = Path::new("/");
    // A program that is not there is named already.
    if !git.run(root, &["version"]).is_ok_and(|ran| ran.ok()) {
        return;
    }
    for project in files::projects(home).unwrap_or_default() {
        if !runs_there(home, &project, arena) {
            continue;
        }
        let Ok(forge) = evidence::forge(home, &project) else {
            continue;
        };
        let head = format!("refs/heads/{}", forge.base);
        let read = git.run(
            root,
            &["ls-remote", "--exit-code", "--", &forge.remote, &head],
        );
        if !read.is_ok_and(|ran| ran.ok()) {
            // What git said may repeat an address with a secret in it.
            report.fix(
                Status::Wrong,
                name,
                format!("git there cannot read {} of the remote of {project}", forge.base),
                format!("give the account there read access; try it there: git ls-remote <remote in {}>", evidence::FORGE),
            );
        }
    }
}

fn runs_there(home: &Home, project: &ProjectKey, arena: &Arena) -> bool {
    files::load(home, project, &known()).is_ok_and(|files| {
        let mut roles = files.config.roles.values();
        roles.any(|role| role.arena == arena.name)
    })
}
