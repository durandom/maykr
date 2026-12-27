//! The standing HUD, over the real mux: where it stands, `maykrd hud`,
//! which goes to it, and what `maykrd check` says of it. What keeps it is
//! `maykr_daemon::standing`.

use std::path::PathBuf;
use std::time::Duration;

use maykr_core::{ArenaName, Mux, Switched};
use maykr_daemon::arenas::Arenas;
use maykr_daemon::standing::{self, HUD, PROGRAM, Stands};
use maykr_daemon::{DAEMON_FILE, DaemonConfig, Home, Programs, Standing, arenas, programs};
use maykr_engine::HIDDEN_FOR;
use maykr_mux_rex::{DEFAULT_NAMESPACE, RexMux};

use crate::check::{Report, Status, is_program};
use crate::compose;
use crate::ways::{Ways, is_here};

/// How long a server is waited for. The daemon looks between two beats, so
/// this is shorter than for a session.
const PATIENCE: Duration = Duration::from_secs(1);

/// What a terminal is called from then on that a restart of the server left
/// in the place of the HUD, and in which a person has started something.
const GIVEN_UP: &str = "yours, where the HUD was";

/// What the check calls it.
const NAME: &str = "standing hud";

/// Where the HUD stands: on the daemon's own host, with a mux that sees
/// nothing but it. The mux of the Projects does not see it.
pub struct Place {
    pub arena: ArenaName,
    pub mux: RexMux,
    pub program: PathBuf,
}

/// `None`: no Arena is this host and has a mux.
pub fn place(
    config: &DaemonConfig,
    arenas: &Arenas,
    programs: &Programs,
) -> Result<Option<Place>, String> {
    let mut here = arenas.list().iter();
    let Some(arena) = here.find(|arena| is_here(arena) && arena.mux.is_some()) else {
        return Ok(None);
    };
    let namespace = config.namespace.as_deref().unwrap_or(DEFAULT_NAMESPACE);
    let mux = compose::mux(config, arenas, programs, &Ways::default())?
        .with_namespace(&format!("{namespace}-{HUD}"))
        .map_err(|error| format!("the namespace in {DAEMON_FILE} is too long for {NAME}: {error}"))?
        .with_patience(PATIENCE)
        .giving_up(GIVEN_UP);
    Ok(Some(Place {
        arena: arena.name.clone(),
        mux,
        program: program(programs)?,
    }))
}

/// The program `tools.toml` names, or the one beside this program.
fn program(programs: &Programs) -> Result<PathBuf, String> {
    if let Some(named) = &programs.hud {
        return Ok(named.clone());
    }
    let own = std::env::current_exe()
        .map_err(|error| format!("where this program lies cannot be told: {error}"))?;
    Ok(own.with_file_name(PROGRAM))
}

/// What the daemon does for it between two beats. An error is said once,
/// and the daemon starts without a standing HUD.
pub fn standing(
    home: &Home,
    config: &DaemonConfig,
    arenas: &Arenas,
    programs: &Programs,
) -> Result<Option<Standing<RexMux>>, String> {
    let place = place(config, arenas, programs)?;
    Ok(place.map(|place| Standing::new(home, place.mux, place.arena, place.program, config.hud)))
}

/// `maykrd hud`: brings the standing HUD before whoever runs it. `from` is
/// the terminal they sit at. Starts nothing: that is the daemon's.
pub fn go(home: &Home, from: Option<&str>) -> Result<String, String> {
    let config = DaemonConfig::read(home).map_err(|error| error.to_string())?;
    if !config.hud {
        return Err(format!(
            "there is no standing HUD: {DAEMON_FILE} says hud = false. `{PROGRAM}` starts one here"
        ));
    }
    let arenas = arenas::load(home).map_err(|error| error.to_string())?;
    let programs = programs::load(home).map_err(|error| error.to_string())?;
    let place = match (&arenas, &programs) {
        (Some(arenas), Some(programs)) => place(&config, arenas, programs)?,
        _ => None,
    };
    let Some(mut place) = place else {
        return Err("there is no standing HUD: no arena is this host and has a mux".to_owned());
    };
    match standing::stands(&place.mux, &place.arena, &place.program) {
        Stands::Runs | Stands::Ended => {}
        stands => {
            let (_, message, fix) = said(&stands);
            return Err(format!("{message}. {fix}"));
        }
    }
    match place.mux.switch_to(&place.arena, &standing::id(), from) {
        Ok(Switched::Yes { apps }) => Ok(format!("shown in: {}", apps.join(", "))),
        Ok(Switched::No { why }) => Err(format!(
            "no app showed the standing HUD: {why}. It is the tab `{HUD}` in the session `{HUD}`"
        )),
        Err(error) => Err(error.to_string()),
    }
}

/// How it stands, in words, and what to do.
fn said(stands: &Stands) -> (Status, String, String) {
    match stands {
        Stands::Runs => (
            Status::Ok,
            format!(
                "runs as the tab `{HUD}` in the session `{HUD}` of the mux; `maykrd hud` goes to it"
            ),
            String::new(),
        ),
        Stands::Ended => (
            Status::Note,
            "its terminal is there and nothing runs in it".to_owned(),
            "a daemon that runs starts it within seconds".to_owned(),
        ),
        Stands::Gone { .. } => (
            Status::Note,
            "it is not there".to_owned(),
            format!(
                "a daemon that runs starts it within seconds, or after {} seconds when its tab \
                 may have been closed or other tabs are in its place",
                HIDDEN_FOR.as_secs()
            ),
        ),
        Stands::InTheWay(others) => (
            Status::Wrong,
            format!(
                "it is not started, for a HUD runs in its place already, in {}",
                others.join(" and ")
            ),
            format!(
                "close that terminal, and the daemon starts its own; or say hud = false in \
                 {DAEMON_FILE}"
            ),
        ),
        Stands::Unknown(reason) => (
            Status::Note,
            format!("how it stands cannot be told: {reason}"),
            "the daemon waits until the mux answers, and starts no server of it".to_owned(),
        ),
    }
}

pub(crate) fn check(
    config: &DaemonConfig,
    arenas: &Arenas,
    programs: &Programs,
    report: &mut Report,
) {
    if !config.hud {
        let message = format!("switched off: {DAEMON_FILE} says hud = false");
        return report.add(Status::Ok, NAME, message);
    }
    let place = match place(config, arenas, programs) {
        Ok(Some(place)) => place,
        // An Arena that lacks its mux is named already.
        Ok(None) => return,
        Err(error) => {
            let fix = "shorten it, or say hud = false";
            return report.fix(Status::Wrong, NAME, error, fix);
        }
    };
    if let Err(why) = is_program(&place.program) {
        // One the file names is named already.
        if programs.hud.is_none() {
            let message = format!("it is not started: {} {why}", place.program.display());
            let fix = format!(
                "install it there, or name it: hud in tools.toml; or say hud = false in {DAEMON_FILE}"
            );
            report.fix(Status::Note, NAME, message, fix);
        }
        return;
    }
    if is_program(&programs.mux).is_ok() {
        let (status, message, fix) =
            said(&standing::stands(&place.mux, &place.arena, &place.program));
        report.fix(status, NAME, message, fix);
    }
}
