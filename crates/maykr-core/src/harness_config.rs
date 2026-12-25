//! The configuration of a harness, as the daemon declares and manages it.
//!
//! The daemon manages the whole configuration of every harness it
//! supports: for the Sessions it starts and, host by host, for the
//! Slayer's own use of the harness. What it manages is declared in its
//! configuration tree, as a profile per harness, in three layers that lie
//! over one another, the narrower one winning: global, Project, Role.
//!
//! Every setting has one of three kinds:
//!
//! - managed: the daemon writes it. A change by hand is drift, which is
//!   reported and put right.
//! - fleeting: the daemon sets at most a default and leaves it alone
//!   afterwards, such as a light or dark theme.
//! - secret: a login. It has no value in a profile, is never written and
//!   never shown.
//!
//! A profile also says which model of the harness each tier stands for
//! (`tier`). That is no setting: the daemon reads it when it chooses the
//! model of a Session, and no file of the harness holds it.
//!
//! The facade (`HarnessConfig`) is what an adapter does with a profile:
//! render it for one Session, say what on a host differs from it, put
//! that right, and trust a directory. The key of a setting is the
//! harness's own name for it; the core does not read it.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use thiserror::Error;

use crate::harness::{Ask, PlanFile};
use crate::{Models, Tier};

/// The value of a setting: what a file of the configuration tree can say.
/// A table is names with values.
pub use toml::{Table, Value};

text_enum!(
    /// How the daemon treats a setting.
    Kind, "kind of a harness setting" {
        /// The daemon writes it; a change by hand is drift.
        Managed => "managed",
        /// The daemon sets a default once and leaves it alone.
        Fleeting => "fleeting",
        /// A login: never in the configuration, never written, never
        /// shown.
        Secret => "secret",
    }
);

/// The key of a setting: names with dots between them, as in
/// `permissions.deny`. A key stands for everything below it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Key(Vec<String>);

impl Key {
    /// The names, outermost first.
    pub fn names(&self) -> &[String] {
        &self.0
    }

    /// Whether the two keys are the same, or one lies below the other:
    /// whether writing one would write the other.
    pub fn touches(&self, other: &Self) -> bool {
        let shared = self.0.len().min(other.0.len());
        self.0[..shared] == other.0[..shared]
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.join("."))
    }
}

impl FromStr for Key {
    type Err = ProfileError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let bad = |reason: &'static str| ProfileError::BadKey {
            key: text.to_owned(),
            reason,
        };
        let names: Vec<String> = text.split('.').map(str::to_owned).collect();
        if names.iter().any(String::is_empty) {
            return Err(bad("a name in it is empty"));
        }
        if text.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(bad("it has a blank or a control character in it"));
        }
        Ok(Self(names))
    }
}

/// One declared setting. A secret has no value: there is no place in a
/// profile to put one.
#[derive(Debug, Clone, PartialEq)]
pub enum Setting {
    Managed(Value),
    /// The default.
    Fleeting(Value),
    Secret,
}

impl Setting {
    pub const fn kind(&self) -> Kind {
        match self {
            Self::Managed(_) => Kind::Managed,
            Self::Fleeting(_) => Kind::Fleeting,
            Self::Secret => Kind::Secret,
        }
    }

    /// The value the daemon writes, or the default it sets. A secret has
    /// none.
    pub const fn value(&self) -> Option<&Value> {
        match self {
            Self::Managed(value) | Self::Fleeting(value) => Some(value),
            Self::Secret => None,
        }
    }
}

/// Why a profile is refused. No message holds a value: a value put where
/// a secret is named would be shown with it.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ProfileError {
    #[error("{key:?} is no key of a setting: {reason}")]
    BadKey { key: String, reason: &'static str },

    /// One layer declares the key more than once.
    #[error("the key {key} is declared twice")]
    Twice { key: Key },

    /// Two keys of which one lies below the other: writing one would
    /// write the other.
    #[error(
        "the key {key} touches the key {other}: declare one of them, or the same key in both layers"
    )]
    Touch { key: Key, other: Key },

    /// A narrower layer gives a value to what a wider layer calls secret.
    #[error("the key {key} is given a value, and {secret} is declared secret by a wider layer")]
    SecretValued { key: Key, secret: Key },

    /// The file is not a profile.
    #[error("the profile is refused: {reason}")]
    Invalid { reason: String },
}

/// What one layer declares, or what all layers declare together.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Profile {
    settings: BTreeMap<Key, Setting>,
    /// The standing instructions, one text per layer, widest first.
    instructions: Vec<String>,
    skills: Vec<String>,
    plugins: Vec<String>,
    /// The model of each tier this layer says something about.
    tiers: BTreeMap<Tier, String>,
}

/// The tables and keys of a profile file.
const MANAGED: &str = "managed";
const FLEETING: &str = "fleeting";
const SECRET: &str = "secret";
const INSTRUCTIONS: &str = "instructions";
const SKILLS: &str = "skills";
const PLUGINS: &str = "plugins";
const TIERS: &str = "tiers";

fn invalid(reason: impl ToString) -> ProfileError {
    ProfileError::Invalid {
        reason: reason.to_string(),
    }
}

/// A list of texts under `name` in a profile file.
fn texts(name: &str, value: &Value) -> Result<Vec<String>, ProfileError> {
    let wrong = || invalid(format!("{name} is a list of texts"));
    let list = value.as_array().ok_or_else(wrong)?;
    let text = |item: &Value| item.as_str().map(str::to_owned).ok_or_else(wrong);
    list.iter().map(text).collect()
}

impl Profile {
    /// Reads one layer from its file.
    ///
    /// ```text
    /// instructions = "..."         standing instructions, a text
    /// skills = ["<directory>"]     the skills a Session may load
    /// plugins = ["<directory>"]    the plugins a Session loads
    /// secret = ["<key>", ...]      keys only: a secret has no value here
    ///
    /// [managed]                    "<key>" = <value>, written by the daemon
    /// [fleeting]                   "<key>" = <default>, set once
    /// [tiers]                      <tier> = "<model>", as the harness names it
    /// ```
    ///
    /// A key with a dot in it is written in quotes; the value under a key
    /// is the whole of it.
    pub fn parse(file: &str) -> Result<Self, ProfileError> {
        let table: toml::Table = file.parse().map_err(|error: toml::de::Error| {
            // The message of the parser, without the excerpt of the file:
            // nothing of a file that failed is repeated.
            invalid(error.message())
        })?;
        let mut profile = Self::default();
        for (name, value) in &table {
            match name.as_str() {
                INSTRUCTIONS => {
                    let text = value.as_str();
                    let text = text.ok_or_else(|| invalid(format!("{INSTRUCTIONS} is a text")))?;
                    profile.instructions.push(text.to_owned());
                }
                SKILLS => profile.skills = texts(SKILLS, value)?,
                PLUGINS => profile.plugins = texts(PLUGINS, value)?,
                SECRET => {
                    for key in texts(SECRET, value).map_err(|_| {
                        invalid(format!(
                            "{SECRET} is a list of keys: a secret has no value in a profile"
                        ))
                    })? {
                        profile.declare(key.parse()?, Setting::Secret)?;
                    }
                }
                MANAGED | FLEETING => {
                    let entries = value.as_table();
                    let entries =
                        entries.ok_or_else(|| invalid(format!("{name} is a table of keys")))?;
                    for (key, value) in entries {
                        let setting = if name == MANAGED {
                            Setting::Managed(value.clone())
                        } else {
                            Setting::Fleeting(value.clone())
                        };
                        profile.declare(key.parse()?, setting)?;
                    }
                }
                TIERS => {
                    let entries = value.as_table();
                    let entries = entries
                        .ok_or_else(|| invalid(format!("[{TIERS}] is a table of models")))?;
                    for (tier, model) in entries {
                        let tier: Tier = tier.parse().map_err(invalid)?;
                        let model = model.as_str().filter(|model| !model.trim().is_empty());
                        let model = model.ok_or_else(|| {
                            invalid(format!("{tier} in [{TIERS}] is the name of a model"))
                        })?;
                        profile.tiers.insert(tier, model.to_owned());
                    }
                }
                other => {
                    return Err(invalid(format!(
                        "{other} is not a part of a profile: it has {INSTRUCTIONS}, {SKILLS}, \
                         {PLUGINS}, {SECRET}, [{MANAGED}], [{FLEETING}] and [{TIERS}]"
                    )));
                }
            }
        }
        Ok(profile)
    }

    /// Declares one more setting of this layer. A key is declared once,
    /// and no key of a layer lies below another.
    pub fn declare(&mut self, key: Key, setting: Setting) -> Result<(), ProfileError> {
        if self.settings.contains_key(&key) {
            return Err(ProfileError::Twice { key });
        }
        if let Some(other) = self.settings.keys().find(|other| other.touches(&key)) {
            return Err(ProfileError::Touch {
                key,
                other: other.clone(),
            });
        }
        self.settings.insert(key, setting);
        Ok(())
    }

    /// Adds standing instructions to this layer.
    pub fn instruct(&mut self, text: &str) {
        self.instructions.push(text.to_owned());
    }

    pub fn get(&self, key: &Key) -> Option<&Setting> {
        self.settings.get(key)
    }

    /// Every declared setting, in the order of the keys.
    pub fn settings(&self) -> impl Iterator<Item = (&Key, &Setting)> {
        self.settings.iter()
    }

    /// The standing instructions as one text: those of the layers, widest
    /// first, a blank line between them. Empty when there are none.
    pub fn instructions(&self) -> String {
        let mut all = String::new();
        for text in &self.instructions {
            if !all.is_empty() {
                all.push('\n');
            }
            all.push_str(text.trim_end());
            all.push('\n');
        }
        all
    }

    pub fn skills(&self) -> &[String] {
        &self.skills
    }

    pub fn plugins(&self) -> &[String] {
        &self.plugins
    }

    /// The model of every tier. `Ok(None)`: the profile names none. One
    /// that names some of them is an error with the tiers it leaves out.
    pub fn models(&self) -> Result<Option<Models>, Vec<Tier>> {
        if self.tiers.is_empty() {
            return Ok(None);
        }
        let named = |tier: Tier| self.tiers.get(&tier).cloned();
        let all = [Tier::Flagship, Tier::Balanced, Tier::Budget].map(named);
        if let [Some(flagship), Some(balanced), Some(budget)] = all {
            return Ok(Some(Models {
                flagship,
                balanced,
                budget,
            }));
        }
        let left_out = |tier: &Tier| !self.tiers.contains_key(tier);
        Err(Tier::ALL.iter().copied().filter(left_out).collect())
    }

    /// This layer with a narrower one laid over it. A key of the narrower
    /// layer replaces the same key here, with its kind, and so does the
    /// model of a tier. Instructions and lists add up, the wider layer's
    /// first.
    ///
    /// Two things are refused. A narrower layer does not give a value to
    /// what this one calls secret. And two keys that touch without being
    /// the same cannot be told apart key by key.
    pub fn over(&self, narrower: &Self) -> Result<Self, ProfileError> {
        let mut all = self.clone();
        for (key, setting) in &narrower.settings {
            let touching = self.settings.iter().filter(|(other, _)| other.touches(key));
            for (other, wider) in touching {
                if *wider == Setting::Secret && *setting != Setting::Secret {
                    return Err(ProfileError::SecretValued {
                        key: key.clone(),
                        secret: other.clone(),
                    });
                }
                if other != key {
                    return Err(ProfileError::Touch {
                        key: key.clone(),
                        other: other.clone(),
                    });
                }
            }
            all.settings.insert(key.clone(), setting.clone());
        }
        all.instructions
            .extend(narrower.instructions.iter().cloned());
        for (mine, theirs) in [
            (&mut all.skills, &narrower.skills),
            (&mut all.plugins, &narrower.plugins),
        ] {
            for item in theirs {
                if !mine.contains(item) {
                    mine.push(item.clone());
                }
            }
        }
        let theirs = narrower.tiers.iter();
        all.tiers
            .extend(theirs.map(|(tier, model)| (*tier, model.clone())));
        Ok(all)
    }
}

/// The three layers of the configuration of one harness for one Session.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Layers {
    /// For every host and every Session.
    pub global: Profile,
    /// For the Sessions of one Project.
    pub project: Profile,
    /// For the Sessions of one Role of that Project.
    pub role: Profile,
}

impl Layers {
    /// The layers laid over one another: the narrower one wins.
    pub fn effective(&self) -> Result<Profile, ProfileError> {
        self.global.over(&self.project)?.over(&self.role)
    }
}

/// The home directory of the user whose harness files are meant. An
/// adapter knows where below it its harness keeps what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    pub home: PathBuf,
}

/// Something of the host that reaches a Session though the daemon did not
/// declare it, and that the adapter cannot keep out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leak {
    /// What it is: a file by its path, or a thing by its name.
    pub what: String,
    /// What of it still applies, and why it cannot be kept out.
    pub why: String,
}

/// The configuration of one Session, rendered: what its program is
/// started with so that it reads this and nothing else.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rendered {
    /// Written before the program starts, each below the session's
    /// directory.
    pub files: Vec<PlanFile>,
    /// Arguments for the program.
    pub args: Vec<String>,
    /// Variables for the program.
    pub env: BTreeMap<String, String>,
    /// The standing instructions, for the head of the first message.
    pub instructions: String,
    pub leaks: Vec<Leak>,
}

/// How a host differs from what is declared, for one key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Differs {
    /// A managed key is not there.
    Missing,
    /// A managed key has another value.
    Changed {
        /// The value declared, as a text.
        wanted: String,
        /// The value found, as a text.
        found: String,
    },
    /// The host has a key no layer declares. Its value is not shown: it
    /// may be a secret nobody has declared yet.
    Undeclared,
}

/// One difference between a host and what is declared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drift {
    /// The file of the host the difference is in.
    pub file: PathBuf,
    /// The key, or the name of the thing when the whole file is one.
    pub key: String,
    pub how: Differs,
}

/// What `apply` changed. Nothing in it means the host was as declared.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Applied {
    /// The managed keys that were put right.
    pub set: Vec<String>,
    /// The fleeting keys that had no value and got their default.
    pub defaulted: Vec<String>,
    /// The files that were written.
    pub written: Vec<PathBuf>,
}

impl Applied {
    pub fn is_nothing(&self) -> bool {
        self.set.is_empty() && self.defaulted.is_empty() && self.written.is_empty()
    }
}

/// What `trust` found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trusted {
    /// The directory is trusted now.
    New,
    /// It was trusted already. Nothing was written.
    Already,
    /// The harness asks nobody about a directory, so there is nothing to
    /// trust. Nothing was written.
    NotAsked,
}

/// Why an adapter did not do what it was asked. Nothing was changed.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ConfigError {
    /// The profile asks for what the harness cannot be given this way.
    #[error("the configuration cannot be rendered: {reason}")]
    Refused { reason: String },

    /// A file of the host is not what the harness writes: it is left as
    /// it is.
    #[error("{path:?} is left as it is: {reason}")]
    Unreadable { path: PathBuf, reason: String },

    #[error("{path:?} cannot be written: {reason}")]
    NotWritten { path: PathBuf, reason: String },
}

/// What an adapter does with the declared configuration of its harness.
pub trait HarnessConfig {
    /// The configuration of one Session: the profile of `ask`, and what
    /// its role may do. A secret is in nothing it gives back. What it
    /// cannot render it refuses; it drops nothing silently.
    fn render(&self, ask: &Ask) -> Result<Rendered, ConfigError>;

    /// What on the host differs from the profile, in the order of the
    /// files and keys. A fleeting key never differs; a secret is never
    /// looked at. It writes nothing.
    fn drift(&self, profile: &Profile, host: &Host) -> Result<Vec<Drift>, ConfigError>;

    /// Puts the host right: writes every managed key that differs, gives
    /// every fleeting key without a value its default, and leaves
    /// everything else as it is, secrets and what no layer declares
    /// included. Safe to repeat.
    fn apply(&self, profile: &Profile, host: &Host) -> Result<Applied, ConfigError>;

    /// Makes the harness of the host trust `dir`, so that a Session
    /// started there does not stop at a question. Safe to repeat. A
    /// harness that asks no such question says so each time and leaves
    /// the host as it is.
    fn trust(&self, host: &Host, dir: &Path) -> Result<Trusted, ConfigError>;
}
