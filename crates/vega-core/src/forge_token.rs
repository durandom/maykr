//! Forge tokens: what a Session publishes its branch with.
//!
//! A Session never holds a credential of its own for the forge. It asks the
//! daemon, and the daemon's host mints a token that is short-lived and may
//! write contents to exactly one repository: the Project's. Which
//! repository a Project has is the daemon's configuration, never the
//! caller's word.

use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{ParseError, ProjectKey, Timestamp};

/// The longest a forge token lives.
pub const FORGE_TOKEN_MAX_LIFE: Duration = Duration::from_secs(3600);

const WHAT: &str = "repository";

/// One repository on a forge: the host and the path below it, as in
/// `forge.example/owner/name`. Its text form and its JSON form are that
/// text. The host is in lowercase; a `.git` at the end of the path and a
/// slash around it are not part of it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Repository {
    host: String,
    path: String,
}

impl Repository {
    /// The repository at a path of a host, as a git remote names them.
    pub fn new(host: &str, path: &str) -> Result<Self, ParseError> {
        let host = host.to_ascii_lowercase();
        let named = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
        let plain = |c: char| c.is_ascii_alphanumeric();
        if host.is_empty() {
            return Err(ParseError::Empty { what: WHAT });
        }
        // A port may follow the name of the host.
        let name = match host.split_once(':') {
            Some((name, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => {
                name
            }
            Some(_) => {
                return Err(ParseError::BadChar {
                    what: WHAT,
                    found: ':',
                });
            }
            None => &host,
        };
        if let Some(found) = name.chars().find(|c| !named(*c)) {
            return Err(ParseError::BadChar { what: WHAT, found });
        }
        if !name.starts_with(plain) {
            return Err(ParseError::Empty { what: WHAT });
        }

        let path = path.trim_matches('/');
        let path = path.strip_suffix(".git").unwrap_or(path);
        let parts: Vec<&str> = path.split('/').collect();
        if parts.len() < 2 {
            return Err(ParseError::MissingSeparator {
                what: WHAT,
                missing: '/',
            });
        }
        for part in parts {
            if part.is_empty() {
                return Err(ParseError::Empty { what: WHAT });
            }
            if let Some(found) = part.chars().find(|c| !named(*c)) {
                return Err(ParseError::BadChar { what: WHAT, found });
            }
            // No part is `.`, `..` or hidden.
            if !part.starts_with(plain) {
                return Err(ParseError::BadChar {
                    what: WHAT,
                    found: part.chars().next().unwrap_or('.'),
                });
            }
        }
        Ok(Self {
            host,
            path: path.to_owned(),
        })
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    /// The path below the host, without a slash at either end and without
    /// `.git`.
    pub fn path(&self) -> &str {
        &self.path
    }
}

impl fmt::Display for Repository {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.host, self.path)
    }
}

impl FromStr for Repository {
    type Err = ParseError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let (host, path) = text.split_once('/').ok_or(ParseError::MissingSeparator {
            what: WHAT,
            missing: '/',
        })?;
        Self::new(host, path)
    }
}

impl TryFrom<String> for Repository {
    type Error = ParseError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<Repository> for String {
    fn from(repository: Repository) -> String {
        repository.to_string()
    }
}

/// A token for the forge, as git takes a credential: a user name and a
/// secret. The secret is shown by no `Debug` form.
#[derive(Clone, PartialEq, Eq)]
pub struct ForgeToken {
    /// The user name the forge wants beside a token of this kind.
    pub username: String,
    pub secret: String,
    /// When the forge stops taking it.
    pub expires: Timestamp,
}

impl fmt::Debug for ForgeToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ForgeToken")
            .field("username", &self.username)
            .field("secret", &"<not shown>")
            .field("expires", &self.expires)
            .finish()
    }
}

/// Why no token was minted.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ForgeTokenError {
    /// The repository is not the Project's. No token was minted, for this
    /// repository or for any other.
    #[error("{repository} is not the repository of project {project}")]
    NotAllowed {
        project: ProjectKey,
        repository: Repository,
    },

    /// The mint could not be asked, or the forge did not answer as a mint
    /// must. No token is known. The reason names no secret.
    #[error("no forge token could be minted: {reason}")]
    Unavailable { reason: String },
}

/// The mint of forge tokens, on the daemon's host.
///
/// Every token may write contents to exactly the repository asked for and
/// to nothing else, and it lives no longer than `FORGE_TOKEN_MAX_LIFE`.
/// Nothing is cached: every call mints anew. Which repository belongs to
/// which Project is the mint's own configuration; a repository that is not
/// the Project's gets no token, however it is asked for.
pub trait ForgeTokens: fmt::Debug {
    fn mint(
        &mut self,
        project: &ProjectKey,
        repository: &Repository,
        now: Timestamp,
    ) -> Result<ForgeToken, ForgeTokenError>;
}
