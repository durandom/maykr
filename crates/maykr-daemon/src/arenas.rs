//! The Arenas of the factory, as the daemon's configuration declares
//! them, and the place that picks one for a role.
//!
//! ```text
//! <config>/arenas.toml
//!     [[arena]]
//!     name = "ganymede"
//!     capabilities = ["daemon"]
//!     home = "/home/agent"              the user the sessions run as
//!     work = "/home/agent/maykr-work"   clones and worktrees, per Project
//!     mux = "own"                       or socket:<path>, ssh:[<user>@]<host>
//!     daemon = "tcp:100.64.0.5:7411"    how a session there reaches the daemon
//!
//!     [[arena]]
//!     name = "triton"
//!     capabilities = ["build"]
//!     home = "/home/agent"
//!     work = "/home/agent/maykr-work"
//!     mux = "ssh:agent@triton"
//!     reach = "ssh:agent@triton"        how commands are run there
//!     daemon = "tcp:100.64.0.5:7411"
//! ```
//!
//! `reach` says how the daemon runs a command in an Arena: `here`, on its
//! own host, or `ssh:[<user>@]<host>`. Without it the mux says: a mux
//! behind another host is reached the same way as its commands. Every path
//! of an Arena that is another host is a path of that host.
//!
//! What an Arena can do decides which Session may run there, not its
//! name: a role says what it needs, and runs in the first Arena declared
//! that has all of it. The order of the file is the order of preference.
//! A role may still name its Arena; that is the exception, and the Arena
//! named must be declared and have what the role needs.

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use maykr_core::ArenaName;
use serde::Deserialize;

use crate::{FilesError, Home};

/// The name of the file in the configuration tree.
pub const ARENAS: &str = "arenas.toml";

/// One Arena: a machine where sessions run.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arena {
    pub name: ArenaName,
    /// What it can do, in the words the roles use for what they need.
    #[serde(default)]
    pub capabilities: Vec<String>,
    /// The home directory of the user the sessions run as there: where
    /// their harness keeps what it trusts.
    pub home: Option<PathBuf>,
    /// The directory the Arena keeps its clone of each Project and the
    /// worktrees of the seats in.
    pub work: Option<PathBuf>,
    /// Where the server of the mux is: `own`, `socket:<absolute path>`,
    /// or `ssh:[<user>@]<host>`.
    pub mux: Option<MuxServer>,
    /// How commands are run there: `here` or `ssh:[<user>@]<host>`.
    /// Without it: as the mux is reached. See `Arena::reached`.
    pub reach: Option<Reach>,
    /// How a session there reaches the daemon: `unix:<path>` or
    /// `tcp:<host>:<port>`. Without it: the socket in the daemon's home,
    /// which only an Arena on the daemon's own host can use.
    pub daemon: Option<String>,
}

/// How a command is run in an Arena.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub enum Reach {
    /// The Arena is the daemon's own host.
    Here,
    /// As an account on another host.
    Ssh { user: Option<String>, host: String },
}

impl TryFrom<String> for Reach {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        if text == "here" {
            return Ok(Self::Here);
        }
        let target = text.strip_prefix("ssh:").and_then(target);
        match target {
            Some((user, host)) => Ok(Self::Ssh { user, host }),
            None => Err(format!(
                "{text:?} says no way to run a command: write here or ssh:[<user>@]<host>"
            )),
        }
    }
}

/// Reads `[<user>@]<host>`. What the two words may hold is the adapter's
/// to say.
fn target(text: &str) -> Option<(Option<String>, String)> {
    let (user, host) = match text.split_once('@') {
        Some((user, host)) => (Some(user.to_owned()), host),
        None => (None, text),
    };
    let empty = host.is_empty() || user.as_deref() == Some("");
    (!empty).then(|| (user, host.to_owned()))
}

impl Arena {
    /// How a command is run there: what the file says, or as its mux is
    /// reached. `None`: the file says neither.
    pub fn reached(&self) -> Option<Reach> {
        if let Some(reach) = &self.reach {
            return Some(reach.clone());
        }
        Some(match self.mux.as_ref()? {
            MuxServer::Own | MuxServer::Socket(_) => Reach::Here,
            MuxServer::Ssh { user, host } => Reach::Ssh {
                user: user.clone(),
                host: host.clone(),
            },
        })
    }
}

/// Where the server of an Arena's mux is.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub enum MuxServer {
    /// The server of the account the daemon runs as, on its own host.
    Own,
    /// A server behind a socket on the daemon's own host.
    Socket(PathBuf),
    /// The server of an account on another host.
    Ssh { user: Option<String>, host: String },
}

impl TryFrom<String> for MuxServer {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let no = || {
            format!(
                "{text:?} names no mux server: write own, socket:<absolute path> or ssh:[<user>@]<host>"
            )
        };
        match text.split_once(':') {
            None if text == "own" => Ok(Self::Own),
            Some(("socket", path)) if path.starts_with('/') => Ok(Self::Socket(path.into())),
            Some(("ssh", rest)) => {
                let (user, host) = target(rest).ok_or_else(no)?;
                Ok(Self::Ssh { user, host })
            }
            _ => Err(no()),
        }
    }
}

/// The Arenas, in the order they are declared.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Arenas(Vec<Arena>);

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    arena: Vec<Arena>,
}

impl Arenas {
    /// Reads the text of the file. An Arena is declared once.
    pub fn parse(text: &str) -> Result<Self, String> {
        let file: File = toml::from_str(text).map_err(|error| error.to_string())?;
        for (at, arena) in file.arena.iter().enumerate() {
            if file.arena[..at]
                .iter()
                .any(|other| other.name == arena.name)
            {
                return Err(format!("the arena {} is declared twice", arena.name));
            }
            for (what, path) in [("home", &arena.home), ("work", &arena.work)] {
                if path.as_ref().is_some_and(|path| !path.is_absolute()) {
                    return Err(format!(
                        "the {what} of the arena {} is not an absolute path",
                        arena.name
                    ));
                }
            }
            // Files made here for a session that runs over there: refused.
            let away = matches!(arena.mux, Some(MuxServer::Ssh { .. }));
            if away && arena.reach == Some(Reach::Here) {
                return Err(format!(
                    "the arena {} has its mux on another host and is reached here: its sessions would find nothing of theirs",
                    arena.name
                ));
            }
            if let Some(daemon) = &arena.daemon {
                daemon
                    .parse::<crate::Endpoint>()
                    .map_err(|error| format!("the daemon of the arena {}: {error}", arena.name))?;
            }
        }
        Ok(Self(file.arena))
    }

    pub fn list(&self) -> &[Arena] {
        &self.0
    }

    /// The Arena of this name, when it is declared.
    pub fn get(&self, name: &ArenaName) -> Option<&Arena> {
        self.0.iter().find(|arena| arena.name == *name)
    }

    /// What of `needs` the Arena does not have.
    fn missing<'n>(arena: &Arena, needs: &'n [String]) -> Vec<&'n str> {
        let lacks = |need: &&String| !arena.capabilities.contains(need);
        needs.iter().filter(lacks).map(String::as_str).collect()
    }

    /// The Arena for a role that needs `needs`: the one it names, or the
    /// first declared that has everything. The error says what is missing
    /// where.
    pub fn pick(&self, needs: &[String], named: Option<&ArenaName>) -> Result<ArenaName, String> {
        if let Some(named) = named {
            let Some(arena) = self.0.iter().find(|arena| arena.name == *named) else {
                return Err(format!(
                    "it names the arena {named}, which is not declared in {ARENAS}"
                ));
            };
            let missing = Self::missing(arena, needs);
            if !missing.is_empty() {
                return Err(format!(
                    "it names the arena {named}, which does not have what it needs: {}",
                    missing.join(", ")
                ));
            }
            return Ok(named.clone());
        }
        if let Some(arena) = self.0.iter().find(|a| Self::missing(a, needs).is_empty()) {
            return Ok(arena.name.clone());
        }
        if self.0.is_empty() {
            return Err(format!("{ARENAS} declares no arena"));
        }
        let lacking: Vec<String> = self
            .0
            .iter()
            .map(|arena| {
                format!(
                    "{} lacks {}",
                    arena.name,
                    Self::missing(arena, needs).join(", ")
                )
            })
            .collect();
        Err(format!(
            "no arena has everything it needs: {}",
            lacking.join("; ")
        ))
    }
}

/// Reads the Arenas from the daemon's home. `None`: the file is not
/// there, and nothing is declared.
pub fn load(home: &Home) -> Result<Option<Arenas>, FilesError> {
    let path = home.config().join(ARENAS);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(FilesError::Unreadable {
                path,
                reason: error.to_string(),
            });
        }
    };
    match Arenas::parse(&text) {
        Ok(arenas) => Ok(Some(arenas)),
        Err(reason) => Err(FilesError::Invalid { path, reason }),
    }
}

/// The Arena of a role. Without declared Arenas a role runs where its
/// file says, and a role that says nothing cannot be placed.
pub fn place(
    arenas: Option<&Arenas>,
    needs: &[String],
    named: Option<&ArenaName>,
) -> Result<ArenaName, String> {
    match (arenas, named) {
        (Some(arenas), named) => arenas.pick(needs, named),
        (None, Some(named)) => Ok(named.clone()),
        (None, None) => Err(format!(
            "it names no arena, and no {ARENAS} declares the arenas to pick one from"
        )),
    }
}
