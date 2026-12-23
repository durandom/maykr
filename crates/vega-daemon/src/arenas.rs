//! The Arenas of the factory, as the daemon's configuration declares
//! them, and the place that picks one for a role.
//!
//! ```text
//! <config>/arenas.toml
//!     [[arena]]
//!     name = "ganymede"
//!     capabilities = ["daemon"]
//!
//!     [[arena]]
//!     name = "triton"
//!     capabilities = ["build"]
//! ```
//!
//! What an Arena can do decides which Session may run there, not its
//! name: a role says what it needs, and runs in the first Arena declared
//! that has all of it. The order of the file is the order of preference.
//! A role may still name its Arena; that is the exception, and the Arena
//! named must be declared and have what the role needs.

use std::fs;
use std::io::ErrorKind;

use serde::Deserialize;
use vega_core::ArenaName;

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
        }
        Ok(Self(file.arena))
    }

    pub fn list(&self) -> &[Arena] {
        &self.0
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
