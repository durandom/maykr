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
//! Two parts of a profile are about the files of a host alone. The global
//! layer has them, and no Session gets them:
//!
//! - The keys somebody else writes there, and who (`Profile::held`). Such
//!   a key is neither written nor called drift, and a Session still gets
//!   what is declared for it. A profile that does not say who else writes
//!   (`None`) writes no settings of a host at all.
//! - The text of the instruction file of a host (`Profile::host_text`). The
//!   standing instructions (`Profile::instructions`) are the Sessions' and
//!   are written to no host.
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

    /// A key of a host has one owner, and so have two keys of which one lies
    /// below the other: who writes the one writes the other.
    #[error(
        "the key {key} is held by {owner:?}, and {other} by {by:?}: a key is named once, \
         under one owner"
    )]
    TwoOwners {
        key: Key,
        owner: String,
        other: Key,
        by: String,
    },

    /// A held key and a declared one of which one lies below the other:
    /// writing the one would write the other.
    #[error(
        "the key {held}, which {owner:?} holds, touches the declared key {key}: name {key} \
         itself in [{HELD}], or declare a key beside {held}"
    )]
    HeldTouch { held: Key, owner: String, key: Key },

    /// A narrower layer says which keys somebody else holds.
    #[error("the table [{HELD}] is about the files of a host: only the global layer has it")]
    NotGlobal,

    /// The file is not a profile.
    #[error("the profile is refused: {reason}")]
    Invalid { reason: String },
}

/// The text of the instruction file of a host. It is the person's: where a
/// profile is printed for whoever looks for a fault, its length is enough.
#[derive(Clone, PartialEq)]
struct HostText(String);

impl fmt::Debug for HostText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "a text of {} lines", self.0.lines().count())
    }
}

/// What one layer declares, or what all layers declare together.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Profile {
    settings: BTreeMap<Key, Setting>,
    /// The keys of a host that somebody else writes, and who. `None`:
    /// nobody has said, which is not the same as nobody.
    held: Option<BTreeMap<Key, String>>,
    /// The standing instructions, one text per layer, widest first.
    instructions: Vec<String>,
    /// The text of the instruction file of a host.
    host_text: Option<HostText>,
    skills: Vec<String>,
    plugins: Vec<String>,
    /// The model of each tier this layer says something about.
    tiers: BTreeMap<Tier, String>,
}

/// The tables and keys of a profile file.
const MANAGED: &str = "managed";
const FLEETING: &str = "fleeting";
const SECRET: &str = "secret";
const HELD: &str = "held";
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

/// Whether a text can name an owner: it is shown in reports.
fn named(owner: &str) -> Result<(), ProfileError> {
    if owner.trim().is_empty() || owner.chars().any(char::is_control) {
        return Err(invalid(format!(
            "{owner:?} is no name of an owner in [{HELD}]: it is empty, or cannot be shown"
        )));
    }
    Ok(())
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
    /// [held]                       "<owner>" = ["<key>", ...], written by
    ///                              somebody else on a host
    /// ```
    ///
    /// A key with a dot in it is written in quotes; the value under a key
    /// is the whole of it. An empty `[held]` says that nobody else writes;
    /// without the table nobody has said so.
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
                HELD => {
                    let owners = value.as_table().ok_or_else(|| {
                        invalid(format!(
                            "[{HELD}] is a table of owners, each with a list of keys"
                        ))
                    })?;
                    profile.held.get_or_insert_default();
                    for (owner, keys) in owners {
                        named(owner)?;
                        for key in texts(&format!("{owner:?} in [{HELD}]"), keys)? {
                            profile.hold(key.parse()?, owner)?;
                        }
                    }
                }
                other => {
                    return Err(invalid(format!(
                        "{other} is not a part of a profile: it has {INSTRUCTIONS}, {SKILLS}, \
                         {PLUGINS}, {SECRET}, [{MANAGED}], [{FLEETING}], [{TIERS}] and [{HELD}]"
                    )));
                }
            }
        }
        Ok(profile)
    }

    /// Declares one more setting of this layer. A key is declared once,
    /// and no key of a layer lies below another, nor above or below one
    /// that somebody else holds.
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
        let mut held = self.held.iter().flatten();
        if let Some((held, owner)) = held.find(|(held, _)| **held != key && held.touches(&key)) {
            return Err(ProfileError::HeldTouch {
                held: held.clone(),
                owner: owner.clone(),
                key,
            });
        }
        self.settings.insert(key, setting);
        Ok(())
    }

    /// Says that `owner` writes a key on the hosts, and so the daemon does
    /// not. A key has one owner. It may be a declared one, whose value is
    /// then for Sessions alone, but none above or below a declared one.
    pub fn hold(&mut self, key: Key, owner: &str) -> Result<(), ProfileError> {
        named(owner)?;
        let mut held = self.held.iter().flatten();
        if let Some((other, by)) = held.find(|(other, _)| other.touches(&key)) {
            return Err(ProfileError::TwoOwners {
                key,
                owner: owner.to_owned(),
                other: other.clone(),
                by: by.clone(),
            });
        }
        let mut declared = self.settings.keys();
        if let Some(declared) = declared.find(|other| **other != key && other.touches(&key)) {
            return Err(ProfileError::HeldTouch {
                held: key,
                owner: owner.to_owned(),
                key: declared.clone(),
            });
        }
        let table = self.held.get_or_insert_default();
        table.insert(key, owner.to_owned());
        Ok(())
    }

    /// The keys that somebody else writes on the hosts, each with who does.
    /// None in it: nobody else does. `None`: the profile does not say, and
    /// then no settings of a host are written.
    pub fn held(&self) -> Option<&BTreeMap<Key, String>> {
        self.held.as_ref()
    }

    /// Who holds a key on the hosts: the key itself, or one above or below
    /// it, since writing the one writes the other.
    pub fn holder(&self, key: &Key) -> Option<&str> {
        let mut held = self.held.iter().flatten();
        let (_, owner) = held.find(|(held, _)| held.touches(key))?;
        Some(owner)
    }

    /// Adds standing instructions to this layer. They are for Sessions.
    pub fn instruct(&mut self, text: &str) {
        self.instructions.push(text.to_owned());
    }

    /// Declares the text of the instruction file of a host. It is no part
    /// of a profile file: whoever reads the configuration has it from a
    /// file of its own.
    pub fn set_host_text(&mut self, text: &str) {
        self.host_text = Some(HostText(text.to_owned()));
    }

    /// The text of the instruction file of a host, byte for byte. `None`:
    /// none is declared, and the file is the user's.
    pub fn host_text(&self) -> Option<&str> {
        self.host_text.as_ref().map(|text| text.0.as_str())
    }

    pub fn get(&self, key: &Key) -> Option<&Setting> {
        self.settings.get(key)
    }

    /// Every declared setting, in the order of the keys.
    pub fn settings(&self) -> impl Iterator<Item = (&Key, &Setting)> {
        self.settings.iter()
    }

    /// Those that count for a host: all but what somebody else holds there.
    pub fn host_settings(&self) -> impl Iterator<Item = (&Key, &Setting)> {
        self.settings()
            .filter(|(key, _)| self.holder(key).is_none())
    }

    /// The standing instructions of a Session as one text: those of the
    /// layers, widest first, a blank line between them. Empty when there
    /// are none.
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
    /// The result is for a Session, so nothing in it is about a host: an
    /// adapter that got it for one would write no settings there.
    ///
    /// Three things are refused. A narrower layer does not give a value to
    /// what this one calls secret. Two keys that touch without being the
    /// same cannot be told apart key by key. And a narrower layer does not
    /// say what others hold on a host.
    pub fn over(&self, narrower: &Self) -> Result<Self, ProfileError> {
        if narrower.held.is_some() {
            return Err(ProfileError::NotGlobal);
        }
        let mut all = self.clone();
        (all.held, all.host_text) = (None, None);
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
    /// A managed key is not there, or a fleeting one has no value and gets
    /// its default.
    Missing,
    /// A managed key has another value.
    Changed {
        /// The value declared, as a text.
        wanted: String,
        /// The value found, as a text.
        found: String,
    },
    /// The host has a key no layer declares and nobody is said to hold.
    /// Its value is not shown: it may be a secret nobody has declared yet.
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

/// What `apply` did. Nothing in it means the host was as declared.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Applied {
    /// The managed keys that were put right.
    pub set: Vec<String>,
    /// The fleeting keys that had no value and got their default.
    pub defaulted: Vec<String>,
    /// The files that were written.
    pub written: Vec<PathBuf>,
    /// The declared keys that differ and were not written, because the
    /// profile does not say who else writes there (`Profile::held`).
    pub left: Vec<String>,
}

impl Applied {
    pub fn is_nothing(&self) -> bool {
        self.set.is_empty()
            && self.defaulted.is_empty()
            && self.written.is_empty()
            && self.left.is_empty()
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

/// Why an adapter did not do what it was asked. What it can know before
/// the first write stops it there. When a write fails later, the files that
/// were written before it stay written, and a look (`HarnessConfig::drift`)
/// says what is left to do.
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
    /// files and keys: whatever `apply` would write, a default too, and
    /// what nobody declared. A fleeting key that has a value never differs.
    /// What somebody else holds is in no answer, and a secret is never
    /// looked at. It writes nothing.
    fn drift(&self, profile: &Profile, host: &Host) -> Result<Vec<Drift>, ConfigError>;

    /// Puts the host right: writes every managed key that differs, gives
    /// every fleeting key without a value its default, puts the text of a
    /// host in place of its instruction file, and leaves everything else as
    /// it is, secrets, what somebody else holds and what no layer declares
    /// included. Safe to repeat.
    ///
    /// Of a profile that does not say who else writes (`Profile::held`) no
    /// setting is written: the answer names those it left. The text is
    /// written all the same, since its file has one owner.
    fn apply(&self, profile: &Profile, host: &Host) -> Result<Applied, ConfigError>;

    /// Makes the harness of the host trust `dir`, so that a Session
    /// started there does not stop at a question. Safe to repeat. A
    /// harness that asks no such question says so each time and leaves
    /// the host as it is.
    fn trust(&self, host: &Host, dir: &Path) -> Result<Trusted, ConfigError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(text: &str) -> Key {
        text.parse().expect("a key")
    }

    fn profile(file: &str) -> Profile {
        Profile::parse(file).unwrap_or_else(|error| panic!("{file}: {error}"))
    }

    fn refused(file: &str) -> ProfileError {
        match Profile::parse(file) {
            Err(error) => error,
            Ok(read) => panic!("{file} is taken: {read:?}"),
        }
    }

    /// The table as a list, each key with its owner. `None`: no table.
    fn held(profile: &Profile) -> Option<Vec<(String, String)>> {
        let table = profile.held()?;
        let row = |(key, owner): (&Key, &String)| (key.to_string(), owner.clone());
        Some(table.iter().map(row).collect())
    }

    const HOLDS: &str = "[managed]\nhooks = {}\n\"env.UPDATES\" = \"off\"\n[fleeting]\ntheme = \"dark\"\n\
         [held]\n\"another tool\" = [\"theme\", \"env.EDITOR\", \"plugins.its-own@home\"]\nothers = [\"hooks\"]\n";

    #[test]
    fn a_profile_names_the_keys_of_a_host_that_others_hold() {
        let read = profile(HOLDS);

        let row = |key: &str, owner: &str| (key.to_owned(), owner.to_owned());
        let all = vec![
            row("env.EDITOR", "another tool"),
            row("hooks", "others"),
            row("plugins.its-own@home", "another tool"),
            row("theme", "another tool"),
        ];
        assert_eq!(held(&read), Some(all));
        // Who holds a key holds what lies above and below it: writing one
        // would write the other.
        for (asked, holder) in [
            ("theme", Some("another tool")),
            ("hooks", Some("others")),
            ("hooks.Stop", Some("others")),
            ("env", Some("another tool")),
            ("env.UPDATES", None),
            ("plugins.other@home", None),
            ("themes", None),
        ] {
            assert_eq!(read.holder(&key(asked)), holder, "{asked}");
        }
        // What somebody else holds is declared all the same, for Sessions.
        assert_eq!(read.settings().count(), 3);
        let ours: Vec<String> = read
            .host_settings()
            .map(|(key, _)| key.to_string())
            .collect();
        assert_eq!(ours, ["env.UPDATES"]);
    }

    #[test]
    fn a_table_without_a_key_says_that_nobody_else_writes_and_no_table_says_nothing() {
        for nobody in ["[held]\n", "held = {}\n", "[held]\nothers = []\n"] {
            assert_eq!(held(&profile(nobody)), Some(Vec::new()), "{nobody}");
        }
        assert_eq!(held(&profile("[managed]\nhooks = {}\n")), None);
        assert_eq!(Profile::default().held(), None);
        assert_eq!(Profile::default().holder(&key("hooks")), None);
    }

    #[test]
    fn a_key_with_two_owners_is_refused() {
        for (file, key, other) in [
            ("a = [\"x.y\"]\nb = [\"x.y\"]\n", "x.y", "x.y"),
            // Who writes `x` writes what lies in it.
            ("a = [\"x.y\"]\nb = [\"x\"]\n", "x", "x.y"),
            ("a = [\"x\"]\nb = [\"x.y\"]\n", "x.y", "x"),
        ] {
            let refused = refused(&format!("[held]\n{file}"));
            let said = refused.to_string();
            let ProfileError::TwoOwners {
                key: second,
                owner,
                other: first,
                by,
            } = refused
            else {
                panic!("{said}");
            };
            assert_eq!((&*second.to_string(), &*first.to_string()), (key, other));
            assert_eq!((&*owner, &*by), ("b", "a"));
            assert!(
                said.contains("held by \"b\"") && said.contains("by \"a\""),
                "{said}"
            );
        }
        // Nor is it named twice by one.
        let refused = refused("[held]\na = [\"x\", \"x\"]\n");
        assert!(
            matches!(refused, ProfileError::TwoOwners { .. }),
            "{refused}"
        );
        // Keys that lie side by side are two keys.
        let both = profile("[held]\na = [\"x.y\"]\nb = [\"x.z\"]\n");
        assert_eq!(held(&both).map(|all| all.len()), Some(2));
    }

    #[test]
    fn a_held_key_above_or_below_a_declared_one_is_refused() {
        // A profile is read table by table, so either may come first.
        for kind in ["[fleeting]\nKEY = 1\n", "[managed]\nKEY = 1\n"] {
            for (declared, held, ok) in [
                ("x.y", "x", false),
                ("x.y", "x.y.z", false),
                // Its value is for the Sessions, and the host is theirs.
                ("x.y", "x.y", true),
                ("x.y", "x.z", true),
                ("x.y", "xx", true),
            ] {
                let declared = kind.replace("KEY", &format!("{declared:?}"));
                let file = format!("{declared}[held]\nothers = [{held:?}]\n");
                match Profile::parse(&file) {
                    Ok(_) => assert!(ok, "{file}"),
                    Err(error) => {
                        assert!(!ok, "{file}: {error}");
                        let ProfileError::HeldTouch {
                            held: theirs,
                            owner,
                            key: ours,
                        } = &error
                        else {
                            panic!("{file}: {error}");
                        };
                        assert_eq!((&*theirs.to_string(), &**owner), (held, "others"));
                        assert_eq!(ours.to_string(), "x.y");
                        // Both keys and who holds the one, and no value.
                        let said = error.to_string();
                        assert!(said.contains(held) && said.contains("x.y"), "{said}");
                        assert!(said.contains("\"others\""), "{said}");
                    }
                }
            }
        }
        // A login is declared too, though it is never written.
        let refused = refused("secret = [\"env.TOKEN\"]\n[held]\nothers = [\"env\"]\n");
        assert!(
            matches!(refused, ProfileError::HeldTouch { .. }),
            "{refused}"
        );
        assert!(Profile::parse("secret = [\"login\"]\n[held]\nothers = [\"login\"]\n").is_ok());
    }

    #[test]
    fn a_key_that_is_refused_leaves_the_profile_as_it_was() {
        // Above all without a table: one that is there says that nobody
        // else writes, and then the host is written.
        let mut declared = profile("[managed]\n\"x.y\" = 1\n");
        let before = declared.clone();
        assert!(declared.hold(key("x"), "others").is_err());
        assert!(declared.hold(key("z"), " ").is_err());
        assert_eq!(declared, before);
        assert_eq!(declared.held(), None);

        declared.hold(key("z.a"), "others").unwrap();
        assert_eq!(declared.holder(&key("z")), Some("others"));
        let before = declared.clone();
        assert!(declared.hold(key("z.a"), "somebody").is_err());
        let managed = Setting::Managed(Value::Integer(1));
        assert!(declared.declare(key("z"), managed.clone()).is_err());
        assert_eq!(declared, before);
        // The same key may be declared after it was held, too.
        declared.declare(key("z.a"), managed).unwrap();
    }

    #[test]
    fn a_table_of_held_keys_that_is_not_one_is_refused_and_says_what_it_is() {
        for (bad, said) in [
            ("held = [\"theme\"]\n", "[held]"),
            ("held = true\n", "[held]"),
            ("[held]\ntheme = \"another tool\"\n", "theme"),
            ("[held]\nothers = [1]\n", "others"),
            ("[held]\nothers = [\"a..b\"]\n", "a..b"),
            // An owner is shown in reports.
            ("[held]\n\"\" = [\"theme\"]\n", "owner"),
            ("[held]\n\" \" = []\n", "owner"),
            ("[held]\n\"a\\nb\" = [\"theme\"]\n", "owner"),
        ] {
            let refused = refused(bad).to_string();
            assert!(refused.contains(said), "{bad}: {refused}");
        }
        // The table is named among the parts of a profile.
        assert!(refused("[pinned]\n").to_string().contains("[held]"));
    }

    #[test]
    fn only_the_global_layer_says_what_others_hold() {
        for table in ["[held]\n", "[held]\nothers = [\"hooks\"]\n"] {
            let (mut global, mut project, mut role) = <(Layers, Layers, Layers)>::default();
            global.global = profile(table);
            project.project = profile(table);
            role.role = profile(table);
            assert!(global.effective().is_ok());
            for narrower in [project, role] {
                let refused = narrower.effective().unwrap_err();
                assert_eq!(refused, ProfileError::NotGlobal);
                assert!(refused.to_string().contains("[held]"), "{refused}");
            }
        }
    }

    #[test]
    fn what_the_layers_declare_for_a_session_says_nothing_about_a_host() {
        let mut layers = Layers {
            global: profile(HOLDS),
            // Its Sessions get what lies below a key that others hold on
            // a host.
            project: profile("[managed]\n\"plugins.its-own@home.on\" = true\n"),
            role: Profile::default(),
        };
        layers.global.set_host_text("Theirs.\n");

        let all = layers.effective().unwrap();

        assert_eq!((all.held(), all.host_text()), (None, None));
        assert_eq!(all.instructions(), "");
        // The keys are there, with the value a Session gets.
        let names: Vec<String> = all.settings().map(|(key, _)| key.to_string()).collect();
        let expected = ["env.UPDATES", "hooks", "plugins.its-own@home.on", "theme"];
        assert_eq!(names, expected);
        // So it is when no other layer declares anything.
        layers.project = Profile::default();
        let all = layers.effective().unwrap();
        assert_eq!((all.held(), all.host_text()), (None, None));
    }

    /// A panic and a test that fails print what they hold. That text is the
    /// person's.
    #[test]
    fn the_debug_form_of_a_profile_has_the_length_of_the_text_of_a_host_and_not_the_text() {
        let mut layers = Layers::default();
        layers.global.set_host_text("Theirs, one.\nTheirs, two.\n");

        let shown = format!("{layers:?} {:#?}", layers.global);

        assert!(!shown.contains("Theirs"), "{shown}");
        assert_eq!(shown.matches("a text of 2 lines").count(), 2, "{shown}");
    }

    #[test]
    fn the_text_of_a_host_and_the_instructions_of_a_session_are_apart() {
        let mut profile = profile("instructions = \"Run the check.\"\n");
        assert_eq!(profile.host_text(), None);

        // Byte for byte, and one text: the last.
        let text = "\r\n Write English.  \n\n";
        for text in ["Another.", text] {
            profile.set_host_text(text);
            assert_eq!(profile.host_text(), Some(text));
        }

        assert_eq!(profile.instructions(), "Run the check.\n");
    }
}
