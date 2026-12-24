//! The token store as one file in the daemon's state tree.
//!
//! ```text
//! <state>/tokens.json     mode 0600
//! ```
//!
//! It holds what the daemon issued and has not taken back: the tokens of
//! the sessions with what each is bound to, the logins of the Slayer, the
//! tokens that are dead, and the challenges that wait for a signature.
//! Every change is one write of the whole file, moved into place in one
//! step, so a daemon that is started again knows every token as before:
//! a session that runs through a restart keeps its token, and a login of
//! the Slayer lasts until it is given back.
//!
//! A token is 256 bits from the system's source of random bytes. The
//! file holds the tokens as they are: whoever reads it is every session
//! and the Slayer, so it is the daemon's user's alone, and a file that
//! others can read is not used. Nothing here prints a token.

use std::fmt;
use std::fs;
use std::io::{ErrorKind, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use vega_api::{Grant, Lookup, Minted, SessionGrant, TokenError, Tokens};
use vega_core::{SeatAddress, SessionId, SummonId, Timestamp};

use crate::private;

/// The form this code writes. A file with another number is not read.
const FORMAT: u32 = 1;

/// See the head of this file.
#[derive(Clone, PartialEq, Eq)]
pub struct FileTokens {
    path: PathBuf,
    /// Whether a write waits until the disk holds it.
    to_disk: bool,
}

impl fmt::Debug for FileTokens {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The path, never what the file holds.
        f.debug_struct("FileTokens")
            .field("path", &self.path)
            .finish()
    }
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    format: u32,
    /// The live tokens, in the order they were minted.
    #[serde(default)]
    live: Vec<Held>,
    #[serde(default)]
    dead: Vec<String>,
    #[serde(default)]
    challenges: Vec<Challenge>,
}

#[derive(Serialize, Deserialize)]
struct Held {
    token: String,
    /// What a session token is bound to. `None`: a login of the Slayer.
    #[serde(default)]
    session: Option<Bound>,
}

#[derive(Serialize, Deserialize)]
struct Bound {
    seat: SeatAddress,
    session: SessionId,
    summon: SummonId,
}

#[derive(Serialize, Deserialize)]
struct Challenge {
    text: String,
    until: Timestamp,
}

fn unavailable(reason: String) -> TokenError {
    TokenError::Unavailable { reason }
}

/// A text of `bytes` random bytes in hex. A system without a source of
/// random bytes gives none: nothing is issued that could be guessed.
fn random_hex(bytes: usize) -> Result<String, TokenError> {
    let mut raw = vec![0u8; bytes];
    fs::File::open("/dev/urandom")
        .and_then(|mut source| source.read_exact(&mut raw))
        .map_err(|error| unavailable(format!("the system gives no random bytes: {error}")))?;
    Ok(raw.iter().map(|byte| format!("{byte:02x}")).collect())
}

impl FileTokens {
    /// The store in this file. Nothing is opened or made before the first
    /// token is minted.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            to_disk: true,
        }
    }

    /// The same store, whose writes do not wait for the disk. What it holds
    /// outlives the daemon, killed at any point, and not the machine: for
    /// the tests, which kill the one and never the other.
    #[must_use]
    pub fn not_waiting_for_the_disk(mut self) -> Self {
        self.to_disk = false;
        self
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn failed(&self, what: &str, why: impl fmt::Display) -> TokenError {
        unavailable(format!("{} cannot be {what}: {why}", self.path.display()))
    }

    fn read(&self) -> Result<File, TokenError> {
        let held = match fs::symlink_metadata(&self.path) {
            Ok(held) => held,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Ok(File {
                    format: FORMAT,
                    ..File::default()
                });
            }
            Err(error) => return Err(self.failed("read", error)),
        };
        if !held.is_file() {
            return Err(self.failed("used", "it is not a file"));
        }
        if held.permissions().mode() & 0o077 != 0 {
            let why = "others than the daemon's user can read it; no token in it is a secret \
                       any more. Remove it and start the daemon again: every session and \
                       every login ends";
            return Err(self.failed("used", why));
        }
        let text = fs::read_to_string(&self.path).map_err(|error| self.failed("read", error))?;
        // The text of the file is never repeated in an error: it is tokens.
        let file: File = serde_json::from_str(&text).map_err(|error| {
            let place = format!("line {}, column {}", error.line(), error.column());
            self.failed("read as a token store", place)
        })?;
        if file.format != FORMAT {
            let why = format!("its form is {}, this daemon reads {FORMAT}", file.format);
            return Err(self.failed("read as a token store", why));
        }
        Ok(file)
    }

    fn write(&self, file: &File) -> Result<(), TokenError> {
        let text = serde_json::to_vec(file).map_err(|error| self.failed("written", error))?;
        private::replace(&self.path, &text, self.to_disk)
            .map_err(|error| self.failed("written", error))
    }
}

impl Tokens for FileTokens {
    fn mint_session(
        &mut self,
        seat: &SeatAddress,
        summon: &SummonId,
    ) -> Result<Minted, TokenError> {
        let mut file = self.read()?;
        let token = random_hex(32)?;
        let name = format!("s-{}", random_hex(8)?);
        let session: SessionId = name
            .parse()
            .map_err(|error| unavailable(format!("no session id could be made: {error}")))?;
        file.live.push(Held {
            token: token.clone(),
            session: Some(Bound {
                seat: seat.clone(),
                session: session.clone(),
                summon: summon.clone(),
            }),
        });
        self.write(&file)?;
        Ok(Minted { token, session })
    }

    fn mint_slayer(&mut self) -> Result<String, TokenError> {
        let mut file = self.read()?;
        let token = random_hex(32)?;
        file.live.push(Held {
            token: token.clone(),
            session: None,
        });
        self.write(&file)?;
        Ok(token)
    }

    fn lookup(&self, token: &str) -> Result<Lookup, TokenError> {
        let file = self.read()?;
        if file.dead.iter().any(|dead| dead == token) {
            return Ok(Lookup::Dead);
        }
        let Some(held) = file.live.into_iter().find(|held| held.token == token) else {
            return Ok(Lookup::Unknown);
        };
        Ok(Lookup::Live(match held.session {
            Some(bound) => Grant::Session(SessionGrant {
                seat: bound.seat,
                session: bound.session,
                summon: bound.summon,
            }),
            None => Grant::Slayer,
        }))
    }

    fn kill(&mut self, token: &str) -> Result<(), TokenError> {
        let mut file = self.read()?;
        let before = file.live.len();
        file.live.retain(|held| held.token != token);
        if file.live.len() == before {
            return Ok(());
        }
        file.dead.push(token.to_owned());
        self.write(&file)
    }

    fn sessions(&self) -> Result<Vec<(String, SessionGrant)>, TokenError> {
        let file = self.read()?;
        let sessions = file.live.into_iter().filter_map(|held| {
            let bound = held.session?;
            let grant = SessionGrant {
                seat: bound.seat,
                session: bound.session,
                summon: bound.summon,
            };
            Some((held.token, grant))
        });
        Ok(sessions.collect())
    }

    fn challenge(&mut self, until: Timestamp) -> Result<String, TokenError> {
        let mut file = self.read()?;
        let text = format!("vega2-challenge-{}", random_hex(24)?);
        file.challenges.push(Challenge {
            text: text.clone(),
            until,
        });
        self.write(&file)?;
        Ok(text)
    }

    fn redeem(&mut self, challenge: &str, now: Timestamp) -> Result<bool, TokenError> {
        let mut file = self.read()?;
        let Some(at) = file.challenges.iter().position(|c| c.text == challenge) else {
            return Ok(false);
        };
        let until = file.challenges.remove(at).until;
        // A challenge whose time is over goes with every look at the file.
        file.challenges.retain(|waiting| now <= waiting.until);
        self.write(&file)?;
        Ok(now <= until)
    }
}
