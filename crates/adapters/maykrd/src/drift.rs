//! `maykrd drift`: what the harness files of a host's user hold against
//! what the global profile declares for every host.
//!
//! It only looks, on this host and by commands on the others. Putting it
//! right is a step of the install, which a person starts; until then the
//! files are the user's. No value of a key nobody declared is shown.

use std::fmt;

use maykr_core::harness_config::{Differs, Drift, Host};
use maykr_core::{ArenaName, HarnessConfig};
use maykr_daemon::arenas::{self, ARENAS, Arena};
use maykr_daemon::{ArenaFiles, Home, Programs, profiles, programs};
use maykr_harness_claude::{ArenaHarness, ClaudeHarness, NAME as HARNESS};

use crate::check::cell;
use crate::ways::{is_here, way};

/// What was found on one Arena, or why nothing could be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Looked {
    pub arena: ArenaName,
    pub found: Result<Vec<Drift>, String>,
}

/// Everything that was looked at.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Drifts(pub Vec<Looked>);

impl Drifts {
    /// Whether every Arena could be looked at.
    pub fn whole(&self) -> bool {
        self.0.iter().all(|looked| looked.found.is_ok())
    }
}

/// Compares the files of the user of every declared Arena, or of one, with
/// the global profile.
pub fn drift(home: &Home, only: Option<&ArenaName>) -> Result<Drifts, String> {
    let declared = profiles::for_hosts(home, HARNESS).map_err(|error| error.to_string())?;
    if !declared.has_profile {
        return Err(format!(
            "{} is not there: nothing is declared. Run `maykrd init`, which writes the shipped one",
            profiles::global_file(home, HARNESS).display()
        ));
    }
    let profile = declared.profile;
    let arenas = arenas::load(home).map_err(|error| error.to_string())?;
    let arenas = arenas.ok_or_else(|| format!("{ARENAS} is not there: no host is declared"))?;
    if let Some(name) = only.filter(|name| arenas.get(name).is_none()) {
        return Err(format!("{ARENAS} declares no arena {name}"));
    }
    let programs = programs::load(home).map_err(|error| error.to_string())?;
    let meant = |arena: &&Arena| only.is_none_or(|name| arena.name == *name);
    let looked = arenas.list().iter().filter(meant).map(|arena| Looked {
        arena: arena.name.clone(),
        found: harness(arena, programs.as_ref()).and_then(|(harness, host)| {
            (harness.drift(&profile, &host)).map_err(|error| error.to_string())
        }),
    });
    Ok(Drifts(looked.collect()))
}

fn harness(arena: &Arena, programs: Option<&Programs>) -> Result<(ArenaHarness, Host), String> {
    let home = (arena.home.clone()).ok_or_else(|| format!("it names no home in {ARENAS}"))?;
    // Its program is not run for this, and needs not be there.
    let harness = ClaudeHarness {
        program: "/".into(),
        path: Vec::new(),
    };
    let host = Host { home };
    if is_here(arena) {
        return Ok((ArenaHarness::here(harness), host));
    }
    let programs = programs.ok_or_else(|| format!("{} is not there", programs::PROGRAMS))?;
    let exec = way(arena, programs)?.ok_or("it does not say how it is reached")?;
    let files = ArenaFiles::new(exec, arena.name.clone());
    Ok((ArenaHarness::on(harness, files), host))
}

impl fmt::Display for Drifts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut rows = Vec::new();
        for Looked { arena, found } in &self.0 {
            for drift in found.iter().flatten() {
                let (how, wanted, there) = match &drift.how {
                    Differs::Missing => ("missing", "", ""),
                    Differs::Changed { wanted, found } => {
                        ("changed", wanted.as_str(), found.as_str())
                    }
                    Differs::Undeclared => ("undeclared", "", ""),
                };
                rows.push(format!(
                    "  {arena},{},{},{how},{},{}",
                    cell(&drift.file.display().to_string()),
                    cell(&drift.key),
                    cell(wanted),
                    cell(there)
                ));
            }
        }
        writeln!(
            f,
            "drift[{}]{{arena,file,key,how,declared,found}}:",
            rows.len()
        )?;
        for row in rows {
            writeln!(f, "{row}")?;
        }
        let away: Vec<(&ArenaName, &String)> = (self.0.iter())
            .filter_map(|looked| Some((&looked.arena, looked.found.as_ref().err()?)))
            .collect();
        if !away.is_empty() {
            writeln!(f, "not_looked_at[{}]{{arena,reason}}:", away.len())?;
            for (arena, reason) in away {
                writeln!(f, "  {arena},{}", cell(reason))?;
            }
        }
        write!(
            f,
            "nothing was written: these files are the user's until the harness is taken over at the install"
        )
    }
}
