//! `maykrd check`: reads the whole configuration of a home and says what
//! is missing or wrong, one line each with what to do.
//!
//! It opens nothing for writing, makes no directory and listens nowhere.
//! On this host it runs six programs: the one that reaches another host,
//! git and the harness for their versions alone, the mux's tool, which asks
//! the server for its sessions and for the apps that are connected, and the
//! guard's tool, which judges two commands by its own rules, runs neither,
//! and says which names of `guard.toml` it knows, and the program behind the
//! shims, which is asked about two commands too. No server is started by
//! that. An Arena that is another host is asked by
//! commands that only look (`check_there`). A key file is asked for its
//! kind and its mode and is never read, and of a secret it is asked whether
//! a value lies there. No line repeats the text of a file.

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::rc::Rc;

use maykr_core::harness_config::Host;
use maykr_core::{ArenaName, ProjectKey, Timestamp};
use maykr_daemon::arenas::{self, ARENAS, Arena, Arenas};
use maykr_daemon::backups::{Copy, Kept, Record};
use maykr_daemon::programs::{self, PROGRAMS};
use maykr_daemon::proof::{ALLOWED_SIGNERS, DEFAULT_IDENTITY};
use maykr_daemon::tools::LocalExec;
use maykr_daemon::{
    ArenaFiles, DAEMON_FILE, DaemonConfig, DirShipping, FileSecrets, Home, Programs, ProjectFiles,
    SECRETS, TARGET_MARK, evidence, files, profiles, utc,
};
use maykr_forge_token_github::Allowlist;
use maykr_harness_claude::NAME as HARNESS;

use crate::arena_tools::{RELEASED, programs_on};
use crate::compose::{backups_dir, fits_the_mux, mint_file, server, tokens_file};
use crate::rest::known;
use crate::run::clock;
use crate::ways::{Ways, is_here};
use crate::{MINT, check_alarms, check_bell, check_guard_rules, check_there, compose};

/// How one thing stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok,
    /// Good to know; the daemon starts all the same.
    Note,
    /// Not there.
    Missing,
    /// There, and not as it must be.
    Wrong,
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Ok => "ok",
            Self::Note => "note",
            Self::Missing => "missing",
            Self::Wrong => "wrong",
        })
    }
}

/// One line of the check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub status: Status,
    /// What was looked at.
    pub name: String,
    /// How it stands.
    pub message: String,
    /// What to do. Empty when there is nothing to do.
    pub fix: String,
}

/// Everything the check found, in the order it looked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report(pub Vec<Finding>);

impl Report {
    pub(crate) fn add(
        &mut self,
        status: Status,
        name: impl fmt::Display,
        message: impl fmt::Display,
    ) {
        self.fix(status, name, message, "");
    }

    pub(crate) fn fix(
        &mut self,
        status: Status,
        name: impl fmt::Display,
        message: impl fmt::Display,
        fix: impl fmt::Display,
    ) {
        self.0.push(Finding {
            status,
            name: name.to_string(),
            message: message.to_string(),
            fix: fix.to_string(),
        });
    }

    /// How many lines say that something is missing or wrong.
    pub fn problems(&self) -> usize {
        let bad = |finding: &&Finding| matches!(finding.status, Status::Missing | Status::Wrong);
        self.0.iter().filter(bad).count()
    }

    /// The findings about `name`.
    pub fn about(&self, name: &str) -> Vec<&Finding> {
        self.0
            .iter()
            .filter(|finding| finding.name == name)
            .collect()
    }
}

/// A text as one cell of a line: no comma and no line break ends it early.
/// A character that moves the cursor, or that nobody sees, is written out:
/// a name from a file could show a line that is none.
pub(crate) fn cell(text: &str) -> String {
    let mut flat = String::new();
    for c in text.chars() {
        match c {
            '\n' => flat.push(' '),
            '"' => flat.push('\''),
            '\u{2028}' | '\u{2029}' => flat.extend(c.escape_unicode()),
            c if c.is_control() || profiles::unseen(c) => flat.extend(c.escape_unicode()),
            c => flat.push(c),
        }
    }
    if text.contains([',', '"', '\n']) || text.is_empty() {
        flat = format!("\"{flat}\"");
    }
    flat
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "checks[{}]{{status,name,message,fix}}:", self.0.len())?;
        for finding in &self.0 {
            let (name, message) = (cell(&finding.name), cell(&finding.message));
            let fix = if finding.fix.is_empty() {
                String::new()
            } else {
                cell(&finding.fix)
            };
            writeln!(f, "  {},{name},{message},{fix}", finding.status)?;
        }
        let count = |status| self.0.iter().filter(|f| f.status == status).count();
        write!(
            f,
            "summary: {} missing, {} wrong, {} notes, {} ok",
            count(Status::Missing),
            count(Status::Wrong),
            count(Status::Note),
            count(Status::Ok)
        )
    }
}

/// Whether a daemon answers at the socket of this home.
pub(crate) fn daemon_runs(home: &Home) -> bool {
    UnixStream::connect(home.socket()).is_ok()
}

pub(crate) fn is_program(path: &Path) -> Result<(), &'static str> {
    match fs::metadata(path) {
        Err(_) => Err("is not there"),
        Ok(meta) if !meta.is_file() => Err("is no file"),
        Ok(meta) if meta.permissions().mode() & 0o111 == 0 => {
            Err("is not a program anybody may run")
        }
        Ok(_) => Ok(()),
    }
}

fn check_programs(home: &Home, report: &mut Report) -> Option<Programs> {
    let path = home.config().join(PROGRAMS);
    let programs = match programs::load(home) {
        Ok(Some(programs)) => programs,
        Ok(None) => {
            report.fix(
                Status::Missing,
                PROGRAMS,
                format!("{} is not there", path.display()),
                "write it: store, mux, git, maykr, shim and path, a [harness] table with one \
                 program per harness, and [worktrees] if the worktree tool is used; every \
                 path absolute",
            );
            return None;
        }
        Err(error) => {
            report.fix(Status::Wrong, PROGRAMS, error, "correct the file");
            return None;
        }
    };
    let mut bad = 0;
    for (what, program) in programs.all() {
        if let Err(why) = is_program(program) {
            bad += 1;
            report.fix(
                Status::Missing,
                PROGRAMS,
                format!("{what}: {} {why}", program.display()),
                "install the program there, or name where it is",
            );
        }
    }
    for dir in &programs.path {
        if !dir.is_dir() {
            bad += 1;
            let message = format!("the path entry {} is no directory", dir.display());
            report.fix(Status::Wrong, PROGRAMS, message, "take it out of path");
        }
    }
    if bad == 0 {
        let count = programs.all().len();
        report.add(
            Status::Ok,
            PROGRAMS,
            format!("{count} programs, each where the file says"),
        );
    }
    Some(programs)
}

/// The programs the sessions of an Arena on this host use: their versions,
/// and whether the guard answers.
fn check_programs_here(own: &Home, arena: &Arena, programs: &Programs, report: &mut Report) {
    let name = format!("arena {}", arena.name);
    let there = match programs_on(arena, programs, &own.tools()) {
        Ok(Some(there)) => there,
        Ok(None) => return,
        Err(error) => {
            report.fix(Status::Wrong, &name, error, "correct the table");
            return;
        }
    };
    // A home that is not there is named already, and is not made here.
    let Some(home) = arena.home.as_ref().filter(|home| home.is_dir()) else {
        return;
    };
    let exec = LocalExec::new(arena.name.clone(), home);
    check_there::check_versions(arena, &exec, &there, &name, report);
    let files = ArenaFiles::new(Rc::new(exec), arena.name.clone());
    let asks = check_there::check_asking(&files, &there.shim, report);
    let guard = there.guard.as_deref();
    // One the file names at its top and that is not there is named already.
    let named = |path: &&Path| programs.guard.as_deref() == Some(*path);
    if let Some(guard) = guard.filter(|path| !named(path) || is_program(path).is_ok()) {
        let answers = check_there::check_guard(&files, guard, "", report);
        report.0.extend(answers.filter(|_| asks));
    }
}

/// The daemon's own file. Gives what the rest of the check goes by: that of
/// a file the daemon does not start with is nobody's setting.
fn check_daemon_file(home: &Home, report: &mut Report) -> DaemonConfig {
    let read = DaemonConfig::read(home).map_err(|error| error.to_string());
    let config = match read.and_then(|config| fits_the_mux(&config).map(|()| config)) {
        Ok(config) => config,
        Err(error) => {
            report.fix(Status::Wrong, DAEMON_FILE, error, "correct the file");
            return DaemonConfig::default();
        }
    };
    let over = config
        .listen
        .map_or_else(String::new, |address| format!(" and on {address}"));
    let message = format!(
        "listens on its socket{over}; a project rests {} s between beats",
        config.rhythm.as_secs()
    );
    report.add(Status::Ok, DAEMON_FILE, message);
    config
}

/// What the daemon would place on other hosts: whether anybody asks for
/// it, and whether its archives are here and are the ones that were named.
fn check_releases(programs: &Programs, report: &mut Report) {
    for (tool, release) in &programs.releases {
        let name = format!("release {tool}");
        let before = report.problems();
        if !RELEASED.contains(&tool.as_str()) {
            let message =
                format!("[release.{tool}] is about no tool that is placed from a release");
            let fix = format!("it is one of {}; take the table out", RELEASED.join(", "));
            report.fix(Status::Wrong, &name, message, fix);
        }
        for trouble in release.troubles() {
            let fix = "put the archive there, and its own checksum into the file";
            report.fix(Status::Wrong, &name, trouble, fix);
        }
        if report.problems() == before {
            let platforms: Vec<String> = (release.files.iter())
                .map(|(platform, _)| platform.to_string())
                .collect();
            let message = format!(
                "version {} for {}",
                release.version,
                platforms.join(" and ")
            );
            report.add(Status::Ok, &name, message);
        }
    }
}

fn check_arenas(home: &Home, report: &mut Report) -> Option<Arenas> {
    let path = home.config().join(ARENAS);
    let arenas = match arenas::load(home) {
        Ok(Some(arenas)) => arenas,
        Ok(None) => {
            report.fix(
                Status::Missing,
                ARENAS,
                format!("{} is not there", path.display()),
                "write it: one [[arena]] per machine that runs sessions, with name, \
                 capabilities, home, work and mux",
            );
            return None;
        }
        Err(error) => {
            report.fix(Status::Wrong, ARENAS, error, "correct the file");
            return None;
        }
    };
    if arenas.list().is_empty() {
        report.fix(
            Status::Missing,
            ARENAS,
            "it declares no arena",
            "add an [[arena]]",
        );
    }
    for arena in arenas.list() {
        let name = format!("arena {}", arena.name);
        let mut bad = 0;
        let mut wrong = |report: &mut Report, status, message: String, fix: &str| {
            bad += 1;
            report.fix(status, &name, message, fix);
        };
        match &arena.mux {
            None => wrong(
                report,
                Status::Missing,
                "it names no mux".to_owned(),
                "add mux = \"own\" or \"socket:<path>\": a server of its host",
            ),
            Some(place) => {
                if let Err(error) = server(place) {
                    wrong(report, Status::Wrong, error, "correct its mux");
                }
            }
        }
        match &arena.home {
            None => wrong(
                report,
                Status::Missing,
                "it names no home".to_owned(),
                "add home = the home directory of the user the sessions run as",
            ),
            Some(dir) if is_here(arena) && !dir.is_dir() => wrong(
                report,
                Status::Wrong,
                format!("its home {} is no directory", dir.display()),
                "name the home of the user the sessions run as",
            ),
            Some(dir) if is_here(arena) => {
                let host = Host { home: dir.clone() };
                let state = maykr_harness_claude::trust::state_file(&host);
                if !state.is_file() {
                    wrong(
                        report,
                        Status::Missing,
                        format!(
                            "the harness {HARNESS} has no state file {}: it never ran for that user",
                            state.display()
                        ),
                        "start the harness once as that user and log it in",
                    );
                }
            }
            Some(_) => {}
        }
        match &arena.work {
            None => wrong(
                report,
                Status::Missing,
                "it names no work directory".to_owned(),
                "add work = the directory for its clones and worktrees",
            ),
            Some(dir) if is_here(arena) && dir.exists() && !dir.is_dir() => wrong(
                report,
                Status::Wrong,
                format!("its work directory {} is no directory", dir.display()),
                "name a directory",
            ),
            Some(_) => {}
        }
        // An Arena that is another host is looked at on its own.
        if bad == 0 && is_here(arena) {
            report.add(
                Status::Ok,
                &name,
                "a home, a work directory and a mux on this host",
            );
        }
    }
    Some(arenas)
}

/// The names, or the word that there is none.
fn listed(names: &[String]) -> String {
    if names.is_empty() {
        return "none".to_owned();
    }
    names.join(", ")
}

/// What the role files of a Project say about whom a person sits at, and
/// about sessions nobody sits at: the roles the Slayer may have opened, with
/// what he is proposed, and those the daemon starts without the checks of
/// their harness (yolo). The lists that are not in force are said, too: one
/// that is written wrong looks like one for a harness that comes later.
fn check_roles(name: &str, files: &ProjectFiles, report: &mut Report) {
    let by_hand = files.setups.iter().filter_map(|(role, setup)| {
        let yolo = if setup.open?.yolo { ", yolo" } else { "" };
        Some(format!("{role} ({}{yolo})", setup.harness))
    });
    let by_hand: Vec<String> = by_hand.collect();
    let message = format!("opened by hand: {}", listed(&by_hand));
    report.add(Status::Ok, name, message);

    let known: Vec<String> = known().into_iter().map(|known| known.name).collect();
    let (mut alone, mut idle) = (Vec::new(), Vec::new());
    let mut nobodys = BTreeSet::new();
    for (role, setup) in &files.setups {
        let (lists, runs_on) = (&setup.yolo_alone, &setup.harness);
        if lists.contains(runs_on) {
            alone.push(format!("{role} on {runs_on}"));
        } else if !lists.is_empty() {
            let lists = lists.join(" and ");
            idle.push(format!("{role} lists {lists} and runs on {runs_on}"));
        }
        nobodys.extend(lists.iter().filter(|listed| !known.contains(listed)));
    }
    let mut said = vec![format!("without checks by itself: {}", listed(&alone))];
    said.extend(idle);
    let no_harness = |name: &&String| {
        format!("{name} is no harness this maykrd has: there it counts for nothing")
    };
    said.extend(nobodys.iter().map(no_harness));
    let (status, fix) = if nobodys.is_empty() {
        let quiet = alone.is_empty();
        let status = if quiet { Status::Ok } else { Status::Note };
        (status, String::new())
    } else {
        let fix = format!(
            "it has: {}. Correct the name in the role file, or leave it for a maykrd that has it",
            known.join(", ")
        );
        (Status::Note, fix)
    };
    report.fix(status, name, said.join("; "), fix);
}

fn check_project(
    home: &Home,
    project: &ProjectKey,
    arenas: Option<&Arenas>,
    programs: Option<&Programs>,
    mint: Option<&Allowlist>,
    report: &mut Report,
) {
    let name = format!("project {project}");
    let before = report.problems();
    let mut as_slayer = None;
    match files::load(home, project, &known()) {
        Err(error) => report.fix(Status::Wrong, &name, error, "correct the file it names"),
        Ok(files) => {
            as_slayer = files.acts_as_slayer.clone();
            check_roles(&name, &files, report);
            for (role, config) in &files.config.roles {
                let complete = arenas
                    .and_then(|arenas| arenas.get(&config.arena))
                    .is_some_and(|arena| {
                        arena.home.is_some() && arena.work.is_some() && arena.mux.is_some()
                    });
                if arenas.is_some() && !complete {
                    report.fix(
                        Status::Wrong,
                        &name,
                        format!("the role {role} runs in the arena {}, which lacks a home, a work directory or a mux", config.arena),
                        format!("complete that arena in {ARENAS}"),
                    );
                    // Until then nobody can say what may run there.
                    continue;
                }
                let setup = files.setups.get(role);
                // Without that file no harness has a program, and that is
                // said on a line of its own.
                let Some(setup) = setup.filter(|_| programs.is_some()) else {
                    continue;
                };
                // The daemon opens no Project with such a role.
                if let Err(refused) = setup.allows(&setup.harness) {
                    let message = format!("the role {role}: {}", refused.message);
                    report.fix(Status::Wrong, &name, message, refused.fix);
                }
            }
        }
    }
    if let Err(error) = evidence::gate(home, project) {
        report.fix(
            Status::Wrong,
            &name,
            error,
            format!("write {} there: command and time_limit", evidence::GATE),
        );
    }
    if let Err(error) = programs::approvals(home, project) {
        report.fix(Status::Wrong, &name, error, "correct the file");
    }
    match evidence::forge(home, project) {
        Err(error) => report.fix(
            Status::Wrong,
            &name,
            error,
            format!(
                "write {} there: remote, and base if it is not main",
                evidence::FORGE
            ),
        ),
        Ok(forge) => {
            if forge.author.is_none() {
                let but = as_slayer.map(|role| format!(" but those of the {role}"));
                let but = but.unwrap_or_default();
                report.fix(
                    Status::Note,
                    &name,
                    format!("{} names no author: git refuses every commit in its sessions{but}", evidence::FORGE),
                    format!("write the table [author] with name and email at the end of {}: the account at the forge that pushes for its sessions", evidence::FORGE),
                );
            }
            check_mint(project, &forge, mint, report);
        }
    }
    let store = maykr_bead_bd::store_dir(home, project);
    if !store.is_dir() {
        report.fix(
            Status::Note,
            &name,
            "it has no work store yet",
            format!("with the daemon running: maykr project add {project}"),
        );
    }
    if report.problems() == before {
        report.add(
            Status::Ok,
            &name,
            "its rules, limits, roles, gate and forge are read",
        );
    }
}

/// The forge file of a Project and the mint's file name the repository
/// each; they must say the same.
fn check_mint(
    project: &ProjectKey,
    forge: &evidence::ForgeFile,
    mint: Option<&Allowlist>,
    report: &mut Report,
) {
    let name = format!("project {project}");
    let entry = mint.and_then(|mint| mint.entry(project));
    match (&forge.repository, entry) {
        (None, None) => {}
        (Some(repository), None) => report.fix(
            Status::Note,
            &name,
            format!("{} names the repository {repository}, and {MINT} has no entry for the project: its sessions get no token of the forge", evidence::FORGE),
            format!("add [projects.{project}] to {MINT} if the remote asks for a token"),
        ),
        (None, Some(_)) => report.fix(
            Status::Wrong,
            &name,
            format!("{MINT} has an entry for it and {} names no repository", evidence::FORGE),
            "name the same repository in both",
        ),
        (Some(repository), Some(entry)) => {
            if *repository != entry.repository {
                report.fix(
                    Status::Wrong,
                    &name,
                    format!("{} names {repository} and {MINT} names {}", evidence::FORGE, entry.repository),
                    "name the same repository in both",
                );
            }
            check_key(&name, &entry.key, "the private key of the App", report);
        }
    }
}

/// The secrets that are declared: whether their Arenas are, and which of
/// them still needs a value. No value is opened.
fn check_secrets(home: &Home, arenas: Option<&Arenas>, report: &mut Report) {
    let secrets = match FileSecrets::open(home) {
        Ok(secrets) => secrets,
        Err(error) => {
            report.fix(Status::Wrong, SECRETS, error, "correct the file");
            return;
        }
    };
    match secrets.declared().count() {
        0 => {}
        1 => report.add(Status::Ok, SECRETS, "1 secret is declared"),
        count => report.add(Status::Ok, SECRETS, format!("{count} secrets are declared")),
    }
    for secret in secrets.declared() {
        let name = format!("secret {}", secret.name);
        let nowhere = |arena: &&ArenaName| arenas.is_some_and(|known| known.get(arena).is_none());
        for arena in secret.arenas.iter().filter(nowhere) {
            report.fix(
                Status::Wrong,
                &name,
                format!("it is for the arena {arena}, which {ARENAS} does not declare"),
                format!("name an arena of {ARENAS} in {SECRETS}"),
            );
        }
        if !secrets.has_value(&secret.name) {
            report.fix(
                Status::Note,
                &name,
                "it has no value yet: no command starts that would get it",
                format!(
                    "with the daemon running: <password manager> | maykr secret set {}",
                    secret.name
                ),
            );
        }
    }
}

/// A key file, asked what it is. It is not read.
pub(crate) fn check_key(name: &str, key: &Path, what: &str, report: &mut Report) {
    let shown = key.display();
    match fs::metadata(key) {
        Err(_) => report.fix(
            Status::Missing,
            name,
            format!("the key file {shown} is not there"),
            format!("put {what} there, for the daemon's user alone"),
        ),
        Ok(meta) if !meta.is_file() => report.fix(
            Status::Wrong,
            name,
            format!("the key file {shown} is no file"),
            "name the file",
        ),
        Ok(meta) if meta.permissions().mode() & 0o077 != 0 => report.fix(
            Status::Wrong,
            name,
            format!("the key file {shown} can be read by others"),
            format!("chmod 600 {shown}"),
        ),
        Ok(_) => {}
    }
}

/// Reads the whole configuration of the home. See the head of this file.
pub fn check(home: &Home) -> Report {
    check_at(home, clock())
}

/// The backups: when the last good one of each Project was made and when
/// it was shipped, and what stands in the way of the next.
fn check_backups(home: &Home, stored: &[ProjectKey], now: Timestamp, report: &mut Report) {
    // A daemon file that cannot be read is a finding of its own.
    let config = DaemonConfig::read(home).unwrap_or_default().backup;
    match &config.to {
        None => report.fix(
            Status::Note,
            "backups",
            "no target is named: the backups stay on this host and are lost with it",
            format!("mount a directory of another host, mark it with a file {TARGET_MARK} and name it in {DAEMON_FILE}: [backup] to = \"dir:<path>\""),
        ),
        Some(to) => match DirShipping::new(to).reach() {
            Ok(()) => report.add(Status::Ok, "backups", format!("the target {} is there and marked", to.display())),
            Err(error) => report.fix(
                Status::Wrong,
                "backups",
                error,
                format!("mount it; the first time, and only when the right directory is mounted there, make the file {TARGET_MARK} in it"),
            ),
        },
    }
    let record = match Record::read(&backups_dir(home)) {
        Ok(record) => record,
        Err(error) => {
            report.fix(
                Status::Wrong,
                "backups",
                error,
                "start the daemon: it puts the record aside and begins a new one",
            );
            return;
        }
    };
    let late = config.plan.every * 2;
    let when = |copy: Option<&Copy>| match copy {
        None => "never".to_owned(),
        Some(copy) => utc(copy.at.unix_millis()),
    };
    // Twice the rhythm: one round may be missed, two are a finding.
    let old = |copy: Option<&Copy>| {
        copy.is_none_or(|copy| {
            let gone = now.unix_millis().saturating_sub(copy.at.unix_millis());
            u128::from(gone) > late.as_millis()
        })
    };
    let none = Kept::default();
    for project in stored {
        let kept = record.projects.get(project).unwrap_or(&none);
        let name = format!("backup {project}");
        let (made, shipped) = (kept.made.as_ref(), kept.shipped.as_ref());
        let line = format!(
            "the last good backup was made {} and shipped {}",
            when(made),
            when(shipped)
        );
        if let Some(trouble) = &kept.trouble {
            let fix = "put right what it says; the daemon tries again on its rhythm";
            report.fix(
                Status::Wrong,
                name,
                format!("{line}. {}", trouble.text),
                fix,
            );
        } else if made.is_none() && kept.tried.is_none() {
            let fix = "start the daemon: it makes the first one at once";
            report.fix(Status::Note, name, line, fix);
        } else if config.to.is_some()
            && shipped.is_none()
            && !old(made)
            && !record.held_up.contains(project)
        {
            // The daemon calls a copy held up that failed or takes too long.
            let made = when(made);
            report.fix(
                Status::Note,
                name,
                format!("the first backup was made {made} and is on its way to the target"),
                "nothing, unless it still says so in some minutes",
            );
        } else if old(made) || (config.to.is_some() && old(shipped)) {
            report.fix(
                Status::Wrong,
                name,
                format!("{line}: that is more than {} s ago", late.as_secs()),
                "look whether the daemon runs, and at what its log says of the backups",
            );
        } else {
            report.add(Status::Ok, name, line);
        }
    }
}

/// `check`, at this time.
pub fn check_at(home: &Home, now: Timestamp) -> Report {
    let mut report = Report::default();
    if !home.config().is_dir() {
        report.fix(
            Status::Missing,
            "home",
            format!(
                "the configuration tree {} is not there",
                home.config().display()
            ),
            "make it and write the daemon's configuration into it",
        );
        return report;
    }
    if home.state().is_dir() {
        report.add(
            Status::Ok,
            "home",
            format!(
                "configuration in {}, state in {}",
                home.config().display(),
                home.state().display()
            ),
        );
    } else {
        report.add(
            Status::Note,
            "home",
            format!(
                "the state tree {} is not there yet: the daemon makes it at its first start",
                home.state().display()
            ),
        );
    }

    let config = check_daemon_file(home, &mut report);
    let arenas = check_arenas(home, &mut report);
    let programs = check_programs(home, &mut report);
    if let (Some(arenas), Some(programs)) = (&arenas, &programs) {
        for arena in arenas.list().iter().filter(|arena| is_here(arena)) {
            check_programs_here(home, arena, programs, &mut report);
            // A tool that is no program is named already.
            if is_program(&programs.mux).is_ok() {
                let mux = compose::mux(&config, arenas, programs, &Ways::default());
                let apps = check_there::check_mux(arena, mux, &mut report);
                report.0.extend(apps);
            }
        }
        crate::hud::check(&config, arenas, programs, &mut report);
        check_releases(programs, &mut report);
        check_there::check(home, &config, arenas, programs, &mut report);
    }
    if let Some(arenas) = &arenas {
        crate::check_texts::check(home, arenas, programs.as_ref(), &mut report);
    }

    // Who the Slayer is.
    let signers = home.config().join(ALLOWED_SIGNERS);
    let slayer = format!("{DEFAULT_IDENTITY} ");
    match fs::read_to_string(&signers) {
        Ok(text) if text.lines().any(|line| line.starts_with(&slayer)) => {
            report.add(
                Status::Ok,
                ALLOWED_SIGNERS,
                "the Slayer's public key is there",
            );
        }
        Ok(_) => report.fix(
            Status::Wrong,
            ALLOWED_SIGNERS,
            format!("{} has no line for {DEFAULT_IDENTITY}", signers.display()),
            format!("add a line: {DEFAULT_IDENTITY} <the Slayer's public ssh key>"),
        ),
        Err(_) => report.fix(
            Status::Missing,
            ALLOWED_SIGNERS,
            format!(
                "{} is not there: nobody can log in as the Slayer",
                signers.display()
            ),
            format!("write one line into it: {DEFAULT_IDENTITY} <the Slayer's public ssh key>"),
        ),
    }

    // The mint.
    let path = mint_file(home);
    let mint = match fs::read_to_string(&path) {
        Err(_) => {
            report.add(Status::Note, MINT, "it is not there: no session gets a token of the forge, which only a remote that asks for one needs");
            None
        }
        Ok(text) => match Allowlist::from_toml(&text) {
            Ok(mint) => {
                report.add(
                    Status::Ok,
                    MINT,
                    "it is read; each key file is looked at with its project",
                );
                if let Some(stand_in) = mint.api() {
                    report.fix(
                        Status::Note,
                        MINT,
                        format!("api names {stand_in}: a stand-in on this host is asked for tokens, and not the forge"),
                        "take the line with api out, unless this is a rehearsal",
                    );
                }
                Some(mint)
            }
            Err(error) => {
                report.fix(Status::Wrong, MINT, error, "correct the file");
                None
            }
        },
    };

    check_secrets(home, arenas.as_ref(), &mut report);
    check_guard_rules::check(home, arenas.as_ref(), programs.as_ref(), &mut report);

    check_bell::check(home, &mut report);

    // The Projects: those with a configuration, and those with a store.
    let configured = match files::projects(home) {
        Ok(projects) => projects,
        Err(error) => {
            report.fix(
                Status::Wrong,
                "projects",
                error,
                "make the directory readable",
            );
            Vec::new()
        }
    };
    if configured.is_empty() {
        report.fix(
            Status::Note,
            "projects",
            "no project is configured",
            format!("make {}/<project>/ with limits.toml, gate.toml, forge.toml and roles/, or run `maykrd init --project <project>` for the shipped roles", home.projects_config().display()),
        );
    }
    for project in &configured {
        check_project(
            home,
            project,
            arenas.as_ref(),
            programs.as_ref(),
            mint.as_ref(),
            &mut report,
        );
    }
    check_alarms::check(home, &configured, &mut report);
    if let Ok(entries) = fs::read_dir(home.state().join("projects")) {
        let mut stored: Vec<ProjectKey> = entries
            .flatten()
            .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
            .filter(|project| maykr_bead_bd::store_dir(home, project).is_dir())
            .collect();
        stored.sort();
        check_backups(home, &stored, now, &mut report);
        for project in stored
            .iter()
            .filter(|project| !configured.contains(project))
        {
            report.fix(
                Status::Wrong,
                format!("project {project}"),
                "it has a work store and no configuration: the daemon cannot open it",
                format!(
                    "write its configuration into {}",
                    home.project_config(project).display()
                ),
            );
        }
    }

    // What the daemon wrote, where it is there.
    let tokens = tokens_file(home);
    if let Ok(meta) = fs::metadata(&tokens) {
        if meta.permissions().mode() & 0o077 == 0 {
            report.add(Status::Ok, "tokens", "the token store is its owner's alone");
        } else {
            report.fix(
                Status::Wrong,
                "tokens",
                format!("{} can be read by others", tokens.display()),
                "stop the daemon, remove the file (every session logs in anew) and find out who opened it",
            );
        }
    }
    if daemon_runs(home) {
        report.add(
            Status::Note,
            "daemon",
            format!("a daemon listens on {}", home.socket().display()),
        );
    }
    report
}
