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
//! file holds no token: of each it keeps a mark, which is a salt made for
//! this one token and the keyed hash (HMAC-SHA256) of the token under it.
//! A mark recognises the token it was made from and gives nobody the
//! token back, so the file alone opens nothing. Marks are compared in
//! constant time, and a token is held against every mark there is: how
//! long the answer takes says nothing about how near a guess came. Of the
//! dead tokens the newest `DEAD_KEPT` are remembered.
//!
//! The file is the daemon's user's alone all the same: whoever can write
//! it can put a login of their own in, and the challenges in it are as
//! they are (a challenge opens nothing without the Slayer's signature).
//! A file that others can read is not used. Nothing here prints a token.

use std::fmt;
use std::fs;
use std::io::{ErrorKind, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use maykr_api::{
    DEAD_KEPT, Grant, Login, Lookup, Minted, SessionGrant, TokenError, Tokens, USED_STEP,
};
use maykr_core::{SeatAddress, SessionId, SummonId, Timestamp};
use ring::hmac;
use serde::{Deserialize, Serialize};

use crate::private;

/// The form this code writes. A file with another number is not read: form
/// 1 held the tokens themselves.
const FORMAT: u32 = 2;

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
    /// The dead ones, the newest last.
    #[serde(default)]
    dead: Vec<Mark>,
    #[serde(default)]
    challenges: Vec<Challenge>,
}

impl File {
    /// Makes dead what `over` picks. Gives whether there was any.
    fn end(&mut self, over: impl Fn(&Held) -> bool) -> bool {
        let (dead, live): (Vec<Held>, Vec<Held>) =
            std::mem::take(&mut self.live).into_iter().partition(over);
        self.live = live;
        let any = !dead.is_empty();
        self.dead.extend(dead.into_iter().map(|held| held.mark));
        let old = self.dead.len().saturating_sub(DEAD_KEPT);
        self.dead.drain(..old);
        any
    }
}

/// What recognises a token without holding it: the salt of this token and
/// the keyed hash of the token under it, both in hex.
#[derive(Serialize, Deserialize)]
struct Mark {
    salt: String,
    hash: String,
}

impl Mark {
    fn of(token: &str) -> Result<Self, TokenError> {
        let salt = random_hex(32)?;
        let hash = hmac::sign(&key(&salt), token.as_bytes());
        Ok(Self {
            hash: hex(hash.as_ref()),
            salt,
        })
    }

    /// Whether this is the mark of the token, found in constant time.
    fn is_of(&self, token: &str) -> bool {
        let Some(hash) = unhex(&self.hash) else {
            return false;
        };
        hmac::verify(&key(&self.salt), token.as_bytes(), &hash).is_ok()
    }
}

fn key(salt: &str) -> hmac::Key {
    hmac::Key::new(hmac::HMAC_SHA256, salt.as_bytes())
}

/// The last of these that is the mark of the token. Every one is looked
/// at, whichever it is.
fn position<'a>(marks: impl Iterator<Item = &'a Mark>, token: &str) -> Option<usize> {
    marks.enumerate().fold(
        None,
        |found, (at, mark)| {
            if mark.is_of(token) { Some(at) } else { found }
        },
    )
}

#[derive(Serialize, Deserialize)]
struct Held {
    mark: Mark,
    stands_for: Stands,
}

/// What a token stands for.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Stands {
    Session(Bound),
    Slayer(Device),
}

/// A login of the Slayer: what the device calls itself, since when, and
/// when it was last used.
#[derive(Serialize, Deserialize)]
struct Device {
    name: String,
    since: Timestamp,
    used: Timestamp,
}

#[derive(Serialize, Deserialize)]
struct Bound {
    seat: SeatAddress,
    session: SessionId,
    summon: SummonId,
}

impl From<Bound> for SessionGrant {
    fn from(bound: Bound) -> Self {
        Self {
            seat: bound.seat,
            session: bound.session,
            summon: bound.summon,
        }
    }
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
    Ok(hex(&raw))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.is_ascii() || !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok())
        .collect()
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
            let why = "others than the daemon's user can get at it, so what it says is not \
                       to be trusted. Remove it and start the daemon again: every session \
                       and every login ends";
            return Err(self.failed("used", why));
        }
        let text = fs::read_to_string(&self.path).map_err(|error| self.failed("read", error))?;
        // The text of the file is never repeated in an error: it is for
        // the daemon alone.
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

    /// Makes dead what `over` picks, in one write; without one when there
    /// is nothing to end.
    fn end(&self, over: impl Fn(&Held) -> bool) -> Result<(), TokenError> {
        let mut file = self.read()?;
        if !file.end(over) {
            return Ok(());
        }
        self.write(&file)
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
            mark: Mark::of(&token)?,
            stands_for: Stands::Session(Bound {
                seat: seat.clone(),
                session: session.clone(),
                summon: summon.clone(),
            }),
        });
        self.write(&file)?;
        Ok(Minted { token, session })
    }

    fn mint_slayer(&mut self, device: &str, now: Timestamp) -> Result<String, TokenError> {
        let mut file = self.read()?;
        let token = random_hex(32)?;
        file.live.push(Held {
            mark: Mark::of(&token)?,
            stands_for: Stands::Slayer(Device {
                name: device.to_owned(),
                since: now,
                used: now,
            }),
        });
        self.write(&file)?;
        Ok(token)
    }

    fn used(&mut self, token: &str, now: Timestamp) -> Result<(), TokenError> {
        let mut file = self.read()?;
        let Some(at) = position(file.live.iter().map(|held| &held.mark), token) else {
            return Ok(());
        };
        let Stands::Slayer(device) = &mut file.live[at].stands_for else {
            return Ok(());
        };
        // A clock that was set back is written down like one that went on.
        let gone = now.unix_millis().checked_sub(device.used.unix_millis());
        if gone.is_some_and(|gone| u128::from(gone) < USED_STEP.as_millis()) {
            return Ok(());
        }
        device.used = now;
        self.write(&file)
    }

    fn logins(&self, asking: &str) -> Result<Vec<Login>, TokenError> {
        let file = self.read()?;
        let mine = position(file.live.iter().map(|held| &held.mark), asking);
        let logins = file.live.into_iter().enumerate();
        Ok(logins
            .filter_map(|(at, held)| match held.stands_for {
                Stands::Session(_) => None,
                Stands::Slayer(device) => Some(Login {
                    device: device.name,
                    since: device.since,
                    used: device.used,
                    this: mine == Some(at),
                }),
            })
            .collect())
    }

    fn end_logins(&mut self) -> Result<u32, TokenError> {
        let mut file = self.read()?;
        let login = |held: &Held| matches!(held.stands_for, Stands::Slayer(_));
        let logins = file.live.iter().filter(|held| login(held)).count();
        file.end(login);
        file.challenges.clear();
        self.write(&file)?;
        Ok(u32::try_from(logins).unwrap_or(u32::MAX))
    }

    fn lookup(&self, token: &str) -> Result<Lookup, TokenError> {
        let mut file = self.read()?;
        let dead = position(file.dead.iter(), token);
        let live = position(file.live.iter().map(|held| &held.mark), token);
        Ok(match (dead, live) {
            (Some(_), _) => Lookup::Dead,
            (None, None) => Lookup::Unknown,
            (None, Some(at)) => Lookup::Live(match file.live.swap_remove(at).stands_for {
                Stands::Session(bound) => Grant::Session(bound.into()),
                Stands::Slayer(_) => Grant::Slayer,
            }),
        })
    }

    fn kill(&mut self, token: &str) -> Result<(), TokenError> {
        self.end(|held| held.mark.is_of(token))
    }

    fn sessions(&self) -> Result<Vec<SessionGrant>, TokenError> {
        let live = self.read()?.live.into_iter();
        Ok(live
            .filter_map(|held| match held.stands_for {
                Stands::Session(bound) => Some(bound.into()),
                Stands::Slayer(_) => None,
            })
            .collect())
    }

    fn end_session(&mut self, session: &SessionId) -> Result<(), TokenError> {
        self.end(
            |held| matches!(&held.stands_for, Stands::Session(bound) if bound.session == *session),
        )
    }

    fn challenge(&mut self, until: Timestamp) -> Result<String, TokenError> {
        let mut file = self.read()?;
        let text = format!("maykr-challenge-{}", random_hex(24)?);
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
