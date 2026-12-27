//! From the daemon's home to the daemon: every real adapter, made from
//! the configuration and from nothing else.

use std::cell::RefCell;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use maykr_api::{Api, BEAT, CHANGES, Settings, Trust};
use maykr_bead_bd::{BdProjects, BdRelease, Tool, recover_stores};
use maykr_bell_program::ProgramBell;
use maykr_bounded::Job;
use maykr_core::{ArenaExec, ArenaName};
use maykr_daemon::alarms::{self, ALARMS, Alarms};
use maykr_daemon::arenas::{self, ARENAS, Arenas, MuxServer};
use maykr_daemon::backups::Courier;
use maykr_daemon::bell::{self, BELL, BellFile, Plan, Ringing, local_minute};
use maykr_daemon::programs::{self, PROGRAMS};
use maykr_daemon::proof::ALLOWED_SIGNERS;
use maykr_daemon::tools::{ArchiveTool, InstallerTool, LocalExec, PlacedTool, Site};
use maykr_daemon::{
    Backups, BeforeAnUpgrade, DAEMON_FILE, Daemon, DaemonConfig, DirShipping, FileSecrets,
    FileTokens, Home, Programs, SECRETS, SshProof, Watched, launch,
};
use maykr_engine::{ManagedTool, Pace, Tools};
use maykr_forge_token_github::{Allowlist, GithubAppTokens, HttpsTransport};
use maykr_harness_claude::provision::ClaudeRelease;
use maykr_mux_rex::{RexMux, RexRelease, RexTool, Server};
use maykr_pager_pagerduty::PagerDuty;
use maykr_worktree_wt::WtRelease;

use crate::dropped::Dropped;
use crate::rest::{Rest, Shared};
use crate::ways::{Ways, is_here};
use crate::{MINT, arena_tools, hud};

/// The Projects of the daemon: real work stores in front of the rest.
pub type TheProjects = BdProjects<Rest>;

/// The daemon over the real adapters.
pub type TheDaemon = Daemon<TheProjects, FileTokens, SshProof>;

/// Where the token store lies in the state tree.
pub fn tokens_file(home: &Home) -> PathBuf {
    home.state().join("tokens.json")
}

/// The home the work store's tool runs with.
pub fn store_home(home: &Home) -> PathBuf {
    home.state().join("store-home")
}

/// The file of the mint.
pub fn mint_file(home: &Home) -> PathBuf {
    home.config().join(MINT)
}

/// The daemon, and what it was made from.
pub struct Composed {
    pub daemon: TheDaemon,
    pub config: DaemonConfig,
    /// What whoever starts the daemon should know: one line each.
    pub notes: Vec<String>,
}

/// Which server of its host an Arena's mux is, in the words of its adapter.
pub fn server(place: &MuxServer) -> Result<Server, String> {
    match place {
        MuxServer::Own => Ok(Server::own()),
        MuxServer::Socket(path) => Server::socket(path).map_err(|error| error.to_string()),
    }
}

/// The mux, told what the daemon's own file says for it: the first part of
/// the names it gives, and which apps are asked to show a session. It takes
/// no name that is none.
fn settled(mut mux: RexMux, config: &DaemonConfig) -> Result<RexMux, String> {
    if let Some(namespace) = &config.namespace {
        mux = mux.with_namespace(namespace).map_err(|error| {
            format!("the namespace in {DAEMON_FILE} is no name for the mux: {error}")
        })?;
    }
    if let Some(apps) = &config.apps {
        mux = mux
            .with_apps(apps)
            .map_err(|error| format!("apps in {DAEMON_FILE} names one that cannot be: {error}"))?;
    }
    Ok(mux)
}

/// Whether the mux takes what the daemon's own file says for it, for
/// whoever checks that file. No server is asked.
pub fn fits_the_mux(config: &DaemonConfig) -> Result<(), String> {
    let mux = RexMux::new(&[maykr_mux_rex::TOOL_NAME]).map_err(|error| error.to_string())?;
    settled(mux, config).map(drop)
}

/// The mux over every declared Arena that names its server. That of
/// another host is asked over there, by the way every command goes and
/// with the tool there. One whose tool nobody named cannot be reached, and
/// no Project is opened with it (`arena_tools::programs_on`).
pub fn mux(
    config: &DaemonConfig,
    arenas: &Arenas,
    programs: &Programs,
    ways: &Ways,
) -> Result<RexMux, String> {
    // What a session would run that was given no program. The launcher
    // gives every session one, so this is never run.
    let never = [programs.maykr.display().to_string(), "--version".to_owned()];
    let mux = RexMux::new(&never).map_err(|error| error.to_string())?;
    let mut mux = settled(mux, config)?.with_program(&programs.mux);
    for arena in arenas.list() {
        if let Some(place) = &arena.mux {
            let server =
                server(place).map_err(|error| format!("the arena {}: {error}", arena.name))?;
            let name = arena.name.clone();
            if is_here(arena) {
                mux = mux.with_arena(name, server);
                continue;
            }
            let tool = programs.on(&name, false).and_then(|there| there.mux);
            if let (Some(exec), Some(tool)) = (ways.exec(&name), tool) {
                mux = mux.with_arena_over(name, server, exec, tool);
            }
        }
    }
    Ok(mux)
}

/// The mint, when its file is there. The key files it names are read
/// when a token is asked for, never here.
pub fn mint(home: &Home) -> Result<Option<GithubAppTokens<HttpsTransport>>, String> {
    let path = mint_file(home);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("{} cannot be read: {error}", path.display())),
    };
    let allow = Allowlist::from_toml(&text)
        .map_err(|error| format!("{} is refused: {error}", path.display()))?;
    let transport = match allow.api() {
        Some(stand_in) => HttpsTransport::to(stand_in)
            .map_err(|error| format!("{} is refused: {error}", path.display()))?,
        None => HttpsTransport::new(),
    };
    Ok(Some(GithubAppTokens::new(allow, transport)))
}

/// The intake of the pager, when its file is there. The key file it names
/// is read when the pager is asked, never here.
pub fn alarms(home: &Home) -> Result<Option<Alarms>, String> {
    let Some(plan) = alarms::load(home).map_err(|error| error.to_string())? else {
        return Ok(None);
    };
    let pager = PagerDuty::new(&plan.api, &plan.key).map_err(|error| {
        let path = home.config().join(ALARMS);
        format!("{} is refused: {error}", path.display())
    })?;
    Ok(Some(Alarms::new(Box::new(pager), plan.services)))
}

/// The bell, when its file is there, and when it rings. The program is not
/// looked at here: one that is gone is a ring that does not arrive, and the
/// Slayer is told of it.
pub fn bell(home: &Home) -> Result<Option<(Plan, ProgramBell)>, String> {
    let file = bell::load(home).map_err(|error| error.to_string())?;
    Ok(file.map(|BellFile { plan, channel }| {
        let mut bell = ProgramBell::new(channel.program, channel.args, channel.patience);
        // A tool keeps below it what it was paired with.
        if let Some(home) = std::env::var_os("HOME") {
            bell = bell.at_home(home);
        }
        (plan, bell)
    }))
}

/// Where the copies of the work are kept on the daemon's own host.
pub fn backups_dir(home: &Home) -> PathBuf {
    home.state().join("backups")
}

/// Where the work store's tool lies on the daemon's own host. The host is
/// asked as the Arena it is, but needs not be declared as one.
fn store_site(home: &Home) -> Result<Site, String> {
    let name = "daemon";
    let arena: ArenaName = name
        .parse()
        .map_err(|_| format!("{name:?} is no name of an arena"))?;
    let exec = LocalExec::new(arena.clone(), store_home(home));
    let root = home.tools().join(maykr_bead_bd::TOOL_NAME);
    Site::new(Rc::new(exec), arena, &root.display().to_string()).map_err(|error| error.to_string())
}

fn store_release(home: &Home) -> BdRelease {
    BdRelease::new(store_home(home), home.state().join("tool-checks"))
}

/// The backups of every work store: made with the tool the stores are
/// opened with, kept in the state tree, and shipped to the target the
/// configuration names.
pub fn backups(home: &Home, config: &DaemonConfig, tool: Tool) -> Result<Backups, String> {
    let release = store_release(home);
    let dir = backups_dir(home);
    let copies = release
        .backups(store_site(home)?, &home.state().join("projects"), &dir)
        .or_with(tool);
    let backups = Backups::new(dir, config.backup.plan, Box::new(copies));
    Ok(match &config.backup.to {
        Some(to) => {
            let target = DirShipping::new(to);
            backups.shipping(Box::new(Courier::new(Box::new(target))))
        }
        None => backups,
    })
}

/// The tools the daemon manages, on every Arena: those of its own host
/// below the state tree, those of another host over there
/// (`arena_tools`). The work is backed up by `backups` before the tool
/// that holds it changes.
pub fn tools(
    home: &Home,
    arenas: &Arenas,
    programs: &Programs,
    ways: &Ways,
    backups: &Rc<RefCell<Backups>>,
) -> Result<Tools, String> {
    let mut tools = Tools::new();
    let failed = |error: maykr_core::ToolError| error.to_string();
    let mut store_placed = false;
    for arena in arenas.list().iter().filter(|arena| is_here(arena)) {
        let Some(arena_home) = &arena.home else {
            continue;
        };
        let exec: Rc<dyn ArenaExec> = Rc::new(LocalExec::new(arena.name.clone(), arena_home));
        let site = |name: &str| {
            let root = home.tools().join(name).display().to_string();
            Site::new(Rc::clone(&exec), arena.name.clone(), &root).map_err(failed)
        };
        let name = |name: &str| {
            name.parse()
                .map_err(|_| format!("{name:?} is no name of a tool"))
        };
        // The work store lives on the daemon's host alone: once.
        if !store_placed {
            store_placed = true;
            let release = store_release(home);
            let backup = BeforeAnUpgrade::new(Rc::clone(backups));
            tools = tools.with(ManagedTool {
                name: name(maykr_bead_bd::TOOL_NAME)?,
                arena: arena.name.clone(),
                tool: Box::new(ArchiveTool::new(site(maykr_bead_bd::TOOL_NAME)?, release)),
                backup: Some(Box::new(backup)),
            });
        }
        tools = tools.with(ManagedTool {
            name: name(maykr_mux_rex::TOOL_NAME)?,
            arena: arena.name.clone(),
            tool: Box::new(RexTool::new(
                site(maykr_mux_rex::TOOL_NAME)?,
                RexRelease::new(),
            )),
            backup: None,
        });
        let harness = maykr_harness_claude::provision::TOOL_NAME;
        tools = tools.with(ManagedTool {
            name: name(harness)?,
            arena: arena.name.clone(),
            tool: Box::new(InstallerTool::new(site(harness)?, ClaudeRelease::new())),
            backup: None,
        });
        // The table of an Arena counts here as it does for its sessions.
        let there = programs.on(&arena.name, true);
        let placed = there.as_ref().and_then(|there| there.guard.as_deref());
        let own = maykr_guard_dcg::provision::TOOL_NAME;
        let (guard, tool) = arena_tools::guard(site(own)?, &home.tools(), placed)?;
        tools = tools.with(ManagedTool {
            name: name(guard)?,
            arena: arena.name.clone(),
            tool,
            backup: None,
        });
        if programs.worktrees.is_some() {
            let tool = maykr_worktree_wt::TOOL_NAME;
            tools = tools.with(ManagedTool {
                name: name(tool)?,
                arena: arena.name.clone(),
                tool: Box::new(PlacedTool::new(site(tool)?, WtRelease::new())),
                backup: None,
            });
        }
    }
    for arena in arenas.list().iter().filter(|arena| !is_here(arena)) {
        let Some(exec) = ways.exec(&arena.name) else {
            continue;
        };
        for (name, tool) in arena_tools::tools(arena, programs, &exec)? {
            tools = tools.with(ManagedTool {
                name: name
                    .parse()
                    .map_err(|_| format!("{name:?} is no name of a tool"))?,
                arena: arena.name.clone(),
                tool,
                backup: None,
            });
        }
    }
    Ok(tools)
}

/// Makes the daemon from its home. Nothing is started and nothing
/// listens yet; the work stores are opened, and every Project the home
/// holds is opened with them. A Project that cannot be opened stops no
/// other: it is named in the notes, and at every beat.
pub fn compose(home: &Home) -> Result<Composed, String> {
    let config = DaemonConfig::read(home).map_err(|error| error.to_string())?;
    let arenas = arenas::load(home).map_err(|error| error.to_string())?;
    let Some(arenas) = arenas else {
        return Err(format!(
            "{} is not there: it declares where sessions run",
            home.config().join(ARENAS).display()
        ));
    };
    let programs = programs::load(home).map_err(|error| error.to_string())?;
    let Some(programs) = programs else {
        return Err(format!(
            "{} is not there: it names the programs the daemon runs",
            home.config().join(PROGRAMS).display()
        ));
    };
    let seed =
        launch::random().map_err(|error| format!("the system gives no random number: {error}"))?;
    let ways = Ways::of(&arenas, &programs)?;
    let contacts = ways.contacts();
    let shared = Shared {
        home: home.clone(),
        mux: mux(&config, &arenas, &programs, &ways)?,
        ways: ways.clone(),
        daemon: config.clone(),
        arenas: arenas.clone(),
        programs: programs.clone(),
        seed,
    };
    // The tool the stores are opened with: the version the daemon took
    // into use, or, before it took any, the one the configuration names.
    let named = Tool::new(&programs.store, store_home(home)).map_err(|error| error.to_string())?;
    let (site, release) = (store_site(home)?, store_release(home));
    let unknown = |error: maykr_core::ToolError| {
        format!("which version of the work stores' tool is in use cannot be told: {error}")
    };
    let in_use = site.in_use(&release).map_err(unknown)?;
    let tool = release.tool_in_use(&site).map_err(unknown)?;
    let tool = tool.unwrap_or_else(|| named.clone());
    let backups = Rc::new(RefCell::new(backups(home, &config, named)?));
    // A change of that tool the last daemon died in comes to its end
    // before any store is opened.
    let mut news = Vec::new();
    recover_stores(home, in_use.as_ref(), &mut |text| {
        news.push(text.to_owned())
    })?;
    for text in &news {
        backups.borrow_mut().add_news(text.clone())?;
    }
    let projects = BdProjects::start(home, tool, Rest::new(shared))
        .map_err(|error| format!("the projects of the home cannot be listed: {error}"))?;
    let dropped = Dropped::new(
        home.clone(),
        (arenas.clone(), programs.clone(), ways.clone()),
        Watched::new(mux(&config, &arenas, &programs, &ways)?, contacts.clone()),
        projects.rest().held(),
    );
    let reopening = projects.reopening(release, site);

    let mut notes = news;
    for (project, reason) in projects.rest().failed() {
        notes.push(format!("the project {project} is not available: {reason}"));
    }
    if config.trust == Trust::None {
        notes.push(format!(
            "{DAEMON_FILE} says trust = \"none\": whoever comes by its socket without a token \
             is the Slayer; whoever comes over the network without one is nobody"
        ));
    }
    let proof = SshProof::new(
        home.config().join(ALLOWED_SIGNERS),
        home.state().join("proof"),
    )
    .with_program(&programs.proof);
    let settings = Settings {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        trust: config.trust,
        ..Settings::default()
    };
    let mut api = Api::new(
        projects,
        FileTokens::new(tokens_file(home)),
        proof,
        settings,
    );
    match mint(home)? {
        Some(mint) => api = api.with_forge_tokens(Box::new(mint)),
        None => notes.push(format!(
            "no {MINT}: no session gets a token of the forge, which only a remote that asks \
             for one needs"
        )),
    }
    let secrets = FileSecrets::open(home).map_err(|error| error.to_string())?;
    if secrets.declared().next().is_none() {
        notes.push(format!(
            "no secret is declared in {SECRETS}: `maykr secret run` gives no command a key"
        ));
    }
    api = api.with_secrets(Box::new(secrets));
    let store_tool = maykr_bead_bd::TOOL_NAME
        .parse()
        .map_err(|_| "the work stores' tool has no name".to_owned())?;
    let tools =
        tools(home, &arenas, &programs, &ways, &backups)?.holding(store_tool, Box::new(reopening));
    api = api.with_tools(tools).paced(Pace {
        elapsed: Rc::new(Job::elapsed),
        changes: CHANGES,
        beat: BEAT,
    });
    // An `Instant` goes on while the host is awake, and nobody sets it.
    let begun = Instant::now();
    api = api.beside_a_steady_clock(move || begun.elapsed());
    if config.backup.to.is_none() {
        notes.push(format!(
            "no [backup] to in {DAEMON_FILE}: the backups stay on this host and are lost with it"
        ));
    }
    let mut daemon = Daemon::new(api, config.rhythm)
        .with_backups(backups)
        .with_contacts(contacts);
    // Before the other chore: that one may have something to do for long.
    match hud::standing(home, &config, &arenas, &programs) {
        Ok(Some(standing)) => daemon = daemon.with_chore(Box::new(standing)),
        // Where none is wanted, nothing is in its way.
        Err(error) if config.hud => notes.push(format!("no HUD stands on this host: {error}")),
        Ok(None) | Err(_) => {}
    }
    daemon = daemon.with_chore(Box::new(dropped));
    if let Some(alarms) = alarms(home)? {
        daemon = daemon.with_alarms(alarms);
    }
    match bell(home)? {
        Some((plan, bell)) => {
            let minute = Box::new(local_minute);
            daemon = daemon.with_bell(Ringing::new(home, plan, Box::new(bell), minute));
        }
        None => notes.push(format!(
            "no {BELL}: nobody is rung, and a decision waits in the Inbox until the Slayer looks"
        )),
    }
    Ok(Composed {
        daemon,
        config,
        notes,
    })
}
