//! The Secrets facade: the keys of the tools a Session calls, given to one
//! command and never to a Session.
//!
//! The Slayer declares each secret: its name, the variable a command gets
//! it in, what it is for and the Arenas whose Sessions may be given it. The
//! value is set apart from that, and no verb shows it. Who asks, and from
//! which Arena, is what the daemon knows and never what the caller says.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use thiserror::Error;

use crate::text::check_slug;
use crate::{ArenaName, ParseError, Secret, Timestamp};

text_newtype!(
    /// The name of a secret. A slug.
    SecretName,
    "secret name",
    check_slug
);

text_newtype!(
    /// What a secret is for: the word a command asks with, as a rule the
    /// name of the program that needs it. A slug.
    Purpose,
    "purpose",
    check_slug
);

text_newtype!(
    /// The name of the variable a command gets a secret in: capital
    /// letters, digits and underscores, no digit first. maykr's own
    /// variables are none.
    VariableName,
    "variable name",
    check_variable
);

/// What every variable of maykr itself starts with (`env`).
const OWN: &str = "MAYKR_";

fn check_variable(what: &'static str, text: &str) -> Result<(), ParseError> {
    if text.is_empty() {
        return Err(ParseError::Empty { what });
    }
    if text.starts_with(OWN) {
        return Err(ParseError::Reserved { what, prefix: OWN });
    }
    let allowed = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_';
    let bad = match text.chars().next() {
        Some(first) if first.is_ascii_digit() => Some(first),
        _ => text.chars().find(|c| !allowed(*c)),
    };
    bad.map_or(Ok(()), |found| Err(ParseError::BadChar { what, found }))
}

/// Who asks for secrets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asker {
    Slayer,
    /// A Session, by the Arena its seat runs in.
    Session {
        arena: ArenaName,
    },
}

/// A secret as the Slayer declared it. Its value is not in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declared {
    pub name: SecretName,
    pub variable: VariableName,
    pub purposes: BTreeSet<Purpose>,
    /// The Arenas whose Sessions may be given it. Without one it is for the
    /// Slayer alone.
    pub arenas: BTreeSet<ArenaName>,
}

impl Declared {
    /// Whether whoever asks may be given it.
    pub fn is_for(&self, asker: &Asker) -> bool {
        match asker {
            Asker::Slayer => true,
            Asker::Session { arena } => self.arenas.contains(arena),
        }
    }
}

text_enum!(
    /// What a store can say of a secret to whoever asks.
    SecretState, "state of a secret" {
        /// It would be given.
        Ok => "ok",
        /// Nobody set a value yet.
        NoValue => "no_value",
        /// There is a value, and it cannot be read.
        Unreadable => "unreadable",
        /// It is not for the Arena of whoever asks.
        NotForArena => "not_for_arena",
    }
);

/// One line of the list: everything but the value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretEntry {
    pub declared: Declared,
    /// When its value was set.
    pub set: Option<Timestamp>,
    pub state: SecretState,
}

/// What a command is given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Given {
    pub variables: BTreeMap<VariableName, Secret>,
    /// The secrets for the same purpose that are for other Arenas only.
    pub elsewhere: Vec<SecretName>,
}

/// Why nothing was given, or a value was not kept. None of it holds a value.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SecretsError {
    #[error("no secret is declared for {purpose}")]
    NoneFor { purpose: Purpose },

    #[error("no secret for {purpose} is for the arena {arena}")]
    NotForArena { purpose: Purpose, arena: ArenaName },

    /// One of the secrets that are due has no value. The others are not
    /// given either: a command that runs without one of its keys leaves
    /// something out and does not say so.
    #[error("the secret {secret} has no value yet")]
    NoValue { secret: SecretName },

    #[error("no secret {secret} is declared")]
    NotDeclared { secret: SecretName },

    /// The store could not be read or written, or a value that is due
    /// cannot be read.
    #[error("{reason}")]
    Unavailable { reason: String },
}

/// The Secrets facade. See the head of this file.
pub trait Secrets: fmt::Debug {
    /// Every secret that is declared, in the order of the names, and what
    /// whoever asks would get of it.
    fn list(&self, asker: &Asker) -> Result<Vec<SecretEntry>, SecretsError>;

    /// The secrets for one purpose, as [`secrets_for`] chooses them: all
    /// that are due, or none and the reason.
    fn give(&self, purpose: &Purpose, asker: &Asker) -> Result<Given, SecretsError>;

    /// Sets the value of a secret that is declared, in place of the one it
    /// had.
    fn set(
        &mut self,
        secret: &SecretName,
        value: &Secret,
        now: Timestamp,
    ) -> Result<(), SecretsError>;
}

/// The secrets for a purpose that are due to whoever asks, and the names of
/// those that are for other Arenas only. The rule of every store. There is
/// always one that is due: a purpose with none is an error.
pub fn secrets_for<'a>(
    declared: impl IntoIterator<Item = &'a Declared>,
    purpose: &Purpose,
    asker: &Asker,
) -> Result<(Vec<&'a Declared>, Vec<SecretName>), SecretsError> {
    let (due, elsewhere): (Vec<_>, Vec<_>) = declared
        .into_iter()
        .filter(|secret| secret.purposes.contains(purpose))
        .partition(|secret| secret.is_for(asker));
    let purpose = purpose.clone();
    match asker {
        Asker::Session { arena } if due.is_empty() && !elsewhere.is_empty() => {
            let arena = arena.clone();
            Err(SecretsError::NotForArena { purpose, arena })
        }
        _ if due.is_empty() => Err(SecretsError::NoneFor { purpose }),
        _ => {
            let elsewhere = elsewhere.iter().map(|secret| secret.name.clone());
            Ok((due, elsewhere.collect()))
        }
    }
}
