//! Which harness may run for a role in its Arena.
//!
//! ```text
//! known      this maykrd has an adapter for it
//! programs   tools.toml names its program for the Arena of the role
//! line       the Project lists it, where a Project has such a line
//! profiles   harness/<name>.toml is there
//! ```
//!
//! One function answers it, for each role once, when the files of a Project
//! are read, and everybody goes by that answer: what the Slayer is offered
//! when he opens a role, the launcher before it starts a session, and
//! `maykrd check`. So no two of them say different things.
//!
//! Nothing here reads a file or asks a host. Whether the program really
//! lies where `tools.toml` says is asked at the start of a session.

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;

use maykr_core::ProjectKey;
use maykr_core::harness_config::Profile;

use crate::arenas::{ARENAS, Arena, Reach};
use crate::files::LIMITS;
use crate::profiles::is_harness_name;
use crate::programs::PROGRAMS;

/// A harness that may run, written `<harness>` or `<harness>:<provider>`:
/// an entry of a line that lists some, and the answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Allowed {
    /// The harness, by the name of its adapter.
    pub harness: String,
    /// Who it gets its models from, for a harness that has the choice. No
    /// answer names one yet.
    pub provider: Option<String>,
}

impl fmt::Display for Allowed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.harness)?;
        match &self.provider {
            Some(provider) => write!(f, ":{provider}"),
            None => Ok(()),
        }
    }
}

impl FromStr for Allowed {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let (harness, provider) = match text.split_once(':') {
            Some((harness, provider)) => (harness, Some(provider)),
            None => (text, None),
        };
        if !is_harness_name(harness) || !provider.is_none_or(is_harness_name) {
            return Err(format!(
                "{text:?} names no harness: write <harness> or <harness>:<provider>, each in \
                 lowercase letters, digits and dashes"
            ));
        }
        Ok(Self {
            harness: harness.to_owned(),
            provider: provider.map(str::to_owned),
        })
    }
}

/// A harness the daemon has an adapter for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    pub name: String,
    /// Whether it has the choice between several providers. Nothing reads
    /// this yet: such a harness may run as any other may.
    pub several: bool,
    /// The key of its configuration that says how hard a model thinks.
    /// `None`: it has none, or nobody has said which it is.
    pub effort: Option<String>,
}

/// Why a harness may not run. It is shown as what is so, where that is
/// said, and how to change it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotAllowed {
    pub harness: String,
    /// What is so, and where it is said.
    pub message: String,
    /// How to change it, as `maykrd check` prints it behind the message.
    pub fix: String,
}

impl fmt::Display for NotAllowed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut rest = self.fix.chars();
        let first = rest.next().map(|first| first.to_ascii_uppercase());
        write!(f, "{}. ", self.message)?;
        write!(f, "{}{}. ", first.unwrap_or_default(), rest.as_str())?;
        f.write_str("It counts from the next start of maykrd.")
    }
}

impl NotAllowed {
    /// No adapter runs it. `has` names those there are.
    pub(crate) fn no_adapter(harness: &str, has: &[&str]) -> Self {
        Self {
            harness: harness.to_owned(),
            message: format!("{harness} may not run: this maykrd has no adapter for it"),
            fix: format!("name one it has: {}", has.join(", ")),
        }
    }
}

/// One answer for each harness that is known or listed: first those that
/// may run, the preferred one on top.
///
/// `programs` are those of the Arena, `profiles` those of the role, one for
/// each `harness/<name>.toml` that is there. `line` is the Project's: it
/// takes away what it does not list, says the order, and brings nothing in.
/// No file has such a line yet.
pub fn harnesses(
    known: &[Known],
    arena: &Arena,
    programs: &BTreeMap<String, PathBuf>,
    profiles: &BTreeMap<String, Profile>,
    project: &ProjectKey,
    line: Option<&[Allowed]>,
) -> Vec<Result<Allowed, NotAllowed>> {
    let has: Vec<&str> = known.iter().map(|known| known.name.as_str()).collect();
    let listed = line.unwrap_or_default().iter();
    let listed = listed.map(|entry| entry.harness.as_str());
    let mut names: Vec<&str> = Vec::new();
    for name in listed.chain(has.iter().copied()) {
        if !names.contains(&name) {
            names.push(name);
        }
    }

    let answer = |name: &str| {
        if !has.contains(&name) {
            return Err(NotAllowed::no_adapter(name, &has));
        }
        let refused = |why: String, fix: String| {
            Err(NotAllowed {
                harness: name.to_owned(),
                message: format!("{name} may not run{why}"),
                fix,
            })
        };
        if !programs.contains_key(name) {
            let arena_name = &arena.name;
            let own = format!("[arena.{arena_name}.harness]");
            let table = match arena.reached() {
                // The daemon's own host or another: the file does not say.
                None => {
                    return refused(
                        format!(
                            " in the arena {arena_name}: {ARENAS} names no mux for it, and nobody \
                             can say which programs are there"
                        ),
                        format!("name its mux in {ARENAS}, and its reach if it is another host"),
                    );
                }
                // The daemon's own host needs no table, and may have one.
                Some(Reach::Here) => {
                    format!("[harness], or under {own} if that arena has a table of its own")
                }
                // Another host needs one, and it is no table of harnesses
                // alone.
                Some(_) if programs.is_empty() => format!(
                    "{own}, and above it [arena.{arena_name}] with the other programs of that \
                     host, if that table is not there"
                ),
                Some(_) => own,
            };
            return refused(
                format!(" in the arena {arena_name}: {PROGRAMS} names no program for it there"),
                format!("add {name} under {table}"),
            );
        }
        let lacks = |line: &&[Allowed]| !line.iter().any(|entry| entry.harness == name);
        if let Some(line) = line.filter(lacks) {
            let line: Vec<String> = line.iter().map(|entry| format!("\"{entry}\"")).collect();
            return refused(
                format!(
                    " for the project {project}: projects/{project}/{LIMITS} says harnesses = [{}]",
                    line.join(", ")
                ),
                format!("add \"{name}\" to that line"),
            );
        }
        if !profiles.contains_key(name) {
            return refused(
                format!(": harness/{name}.toml is not there"),
                "run `maykrd init`, which writes the shipped one, and look it over".to_owned(),
            );
        }
        Ok(Allowed {
            harness: name.to_owned(),
            provider: None,
        })
    };
    let mut answers: Vec<_> = names.into_iter().map(answer).collect();
    // It keeps the order within the two parts.
    answers.sort_by_key(Result::is_err);
    answers
}
