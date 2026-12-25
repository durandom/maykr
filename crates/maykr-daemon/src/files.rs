//! What a Project is configured with, read from the configuration tree of
//! the daemon's home and from nowhere else.
//!
//! ```text
//! <config>/arenas.toml       the Arenas and what each can do (see `arenas`)
//! <config>/harness/           the configuration of each harness (see `profiles`)
//! <config>/projects/<project>/
//!     rules.toml           the rule file; without one, the default set
//!     limits.toml          the cap and the bounds of the daemon
//!     roles/<role>.toml    one file per role: what it needs of an Arena, its scope,
//!                          whether it claims, and what a session of it is run with:
//!                          the prompt, the harness, the model or its tier, what the
//!                          role may do
//!     harness/             the Project's and its roles' layers of a harness's
//!                          configuration
//! ```
//!
//! No function here takes the path of a repository: a rule, a role or a
//! limit that an agent could change in a branch is never read.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use maykr_core::harness::May;
use maykr_core::harness_config::Profile;
use maykr_core::rule::{RuleSet, SeatScope};
use maykr_core::{ArenaName, Models, ProjectKey, RoleName, Tier};
use maykr_engine::{
    Config, DEFAULT_HOLD_DEADLINE, DEFAULT_MAX_HOPS, DEFAULT_SILENT_AFTER, ModelChoice, RoleConfig,
};
use serde::Deserialize;
use thiserror::Error;

use crate::{Home, arenas, profiles};

/// The name of the rule file of a Project.
pub const RULES: &str = "rules.toml";

/// The name of the file with the cap and the bounds of a Project.
pub const LIMITS: &str = "limits.toml";

/// The directory with one file per role.
pub const ROLES: &str = "roles";

/// The role files maykr ships: a name and the text of its file, in the
/// order of the names. They are a start for a Project's `roles/`
/// directory, which only the Slayer changes.
pub const DEFAULT_ROLES: &[(&str, &str)] = &[
    ("pm", include_str!("../roles/pm.toml")),
    ("sentinel", include_str!("../roles/sentinel.toml")),
    ("uac", include_str!("../roles/uac.toml")),
];

/// The limits maykr ships: the text of a Project's `limits.toml` that
/// declares nothing of its own.
pub const DEFAULT_LIMITS: &str = include_str!("../limits.toml");

/// What the files of a Project say.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectFiles {
    pub rules: RuleSet,
    pub config: Config,
    /// What a session of each role is run with. A role whose file says
    /// neither a prompt nor a harness has none: no session can be started
    /// for it.
    pub setups: BTreeMap<RoleName, RoleSetup>,
}

/// What a session of a role is run with.
#[derive(Debug, Clone, PartialEq)]
pub struct RoleSetup {
    /// What the role is told about itself: what it is for, how it gets
    /// its work, how it hands it back, what it never does.
    pub prompt: String,
    /// The harness that runs it, by the name of its adapter.
    pub harness: String,
    /// What the role may do with the tools of its harness.
    pub may: Vec<May>,
    /// Whether what the role may not do is asked of the person at the
    /// window. Unless the file says so it is denied without a question:
    /// as a rule nobody is there.
    pub asks: bool,
    /// Which sessions of the role run with the checks of their harness
    /// off.
    pub yolo: Yolo,
    /// What the role needs of an Arena: it runs in the first one declared
    /// that has all of it.
    pub needs: Vec<String>,
    /// The configuration of its harness: the layers global, Project and
    /// Role, laid over one another.
    pub profile: Profile,
}

/// Which sessions of a role run with the checks of their harness off
/// (yolo): every tool call is made without a question, whatever the role
/// may do. No word makes a session the daemon starts by itself run so.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Yolo {
    /// None. A role file without the line says the same.
    #[default]
    Never,
    /// The one the Slayer opened, and no other.
    Opened,
}

impl Yolo {
    /// What a role file may say, for the refusal of anything else.
    const WORDS: &'static str = "yolo is \"never\" or \"opened\"";
}

impl<'de> Deserialize<'de> for Yolo {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        match toml::Value::deserialize(from)?.as_str() {
            Some("never") => Ok(Self::Never),
            Some("opened") => Ok(Self::Opened),
            _ => Err(serde::de::Error::custom(Self::WORDS)),
        }
    }
}

/// Why the configuration of a Project cannot be used. Nothing of a
/// configuration with a problem is used.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FilesError {
    #[error("the project has no configuration: {path:?} is not there")]
    NoProject { path: PathBuf },

    #[error("{path:?} cannot be read: {reason}")]
    Unreadable { path: PathBuf, reason: String },

    #[error("{path:?} is refused: {reason}")]
    Invalid { path: PathBuf, reason: String },
}

/// `limits.toml`. Times are in seconds.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Limits {
    cap: u32,
    receipt_deadline: u64,
    lease: u64,
    max_starts: u32,
    max_hops: Option<u32>,
    hold_deadline: Option<u64>,
    /// Zero turns the watch off.
    silent_after: Option<u64>,
}

/// `roles/<role>.toml`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Role {
    /// The exception: the role names its Arena instead of leaving it to
    /// what it needs.
    arena: Option<ArenaName>,
    scope: SeatScope,
    #[serde(default)]
    claims: bool,
    #[serde(default)]
    needs: Vec<String>,
    #[serde(default)]
    may: Vec<May>,
    #[serde(default)]
    asks: bool,
    #[serde(default)]
    yolo: Yolo,
    prompt: Option<String>,
    harness: Option<RoleHarness>,
}

/// The `[harness]` table of a role file.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RoleHarness {
    name: String,
    /// The model, as the harness names it.
    model: Option<String>,
    /// In its place: the tier, which the configuration of the harness has a
    /// model for.
    tier: Option<Tier>,
}

impl Role {
    /// What the file says about the model.
    fn model(&self) -> Result<ModelChoice, &'static str> {
        let Some(harness) = &self.harness else {
            return Ok(ModelChoice::Harness);
        };
        match (&harness.model, harness.tier) {
            (None, None) => Ok(ModelChoice::Harness),
            (Some(model), None) => Ok(ModelChoice::Named(model.clone())),
            (None, Some(tier)) => Ok(ModelChoice::Tier(tier)),
            (Some(_), Some(_)) => Err("its [harness] names a model and a tier: keep one of them"),
        }
    }

    /// What a session of the role is run with, when the file says so,
    /// without the configuration of its harness. Prompt and harness come
    /// together or not at all.
    fn setup(&mut self) -> Result<Option<RoleSetup>, &'static str> {
        let (prompt, harness) = match (self.prompt.take(), self.harness.take()) {
            (None, None) => return Ok(None),
            (Some(_), None) => return Err("it has a prompt and no [harness] to run it"),
            (None, Some(_)) => return Err("it has a [harness] and no prompt"),
            (Some(prompt), Some(harness)) => (prompt, harness),
        };
        if prompt.trim().is_empty() {
            return Err("its prompt is empty");
        }
        if !profiles::is_harness_name(&harness.name) {
            return Err("the name of its harness is not lowercase letters, digits and dashes");
        }
        Ok(Some(RoleSetup {
            prompt,
            harness: harness.name,
            may: std::mem::take(&mut self.may),
            asks: self.asks,
            yolo: self.yolo,
            needs: self.needs.clone(),
            profile: Profile::default(),
        }))
    }
}

fn read(path: &Path) -> Result<Option<String>, FilesError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(FilesError::Unreadable {
            path: path.to_owned(),
            reason: error.to_string(),
        }),
    }
}

fn invalid(path: &Path, reason: impl ToString) -> FilesError {
    FilesError::Invalid {
        path: path.to_owned(),
        reason: reason.to_string(),
    }
}

/// The model every tier stands for in the configuration of the harness of a
/// role. A role on a tier needs that table, and a table needs every tier. An
/// error prints what to add, and where.
fn models(home: &Home, setup: &RoleSetup, model: &ModelChoice) -> Result<Option<Models>, String> {
    let left_out = match (setup.profile.models(), model) {
        (Ok(None), ModelChoice::Tier(_)) => Tier::ALL.to_vec(),
        (Ok(models), _) => return Ok(models),
        (Err(left_out), _) => left_out,
    };
    let names: Vec<&str> = left_out.iter().map(|tier| tier.as_str()).collect();
    let lines = names.iter().map(|tier| format!("{tier} = \"<model>\"\n"));
    Err(format!(
        "the configuration of its harness has no model for {}, and a label on a bead may ask \
         for any tier. `maykrd init` writes {} where it is missing; otherwise this is to stand \
         in it:\n\n[tiers]\n{}",
        names.join(", "),
        profiles::global_file(home, &setup.harness).display(),
        lines.collect::<String>()
    ))
}

/// The Projects that have a directory in the configuration tree, in the
/// order of their keys. A directory whose name is no Project key is not a
/// Project.
pub fn projects(home: &Home) -> Result<Vec<ProjectKey>, FilesError> {
    let path = home.projects_config();
    let entries = match fs::read_dir(&path) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(FilesError::Unreadable {
                path,
                reason: error.to_string(),
            });
        }
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        if let (true, Some(Ok(key))) = (entry.path().is_dir(), name.to_str().map(str::parse)) {
            found.push(key);
        }
    }
    found.sort();
    Ok(found)
}

/// Reads the configuration of one Project from the daemon's home.
pub fn load(home: &Home, project: &ProjectKey) -> Result<ProjectFiles, FilesError> {
    let dir = home.project_config(project);
    if !dir.is_dir() {
        return Err(FilesError::NoProject { path: dir });
    }

    let path = dir.join(RULES);
    let rules = match read(&path)? {
        Some(text) => RuleSet::parse(&text).map_err(|error| invalid(&path, error))?,
        None => RuleSet::default_set(),
    };

    let path = dir.join(LIMITS);
    let Some(text) = read(&path)? else {
        return Err(FilesError::Unreadable {
            path,
            reason: "it is not there".to_owned(),
        });
    };
    let limits: Limits = toml::from_str(&text).map_err(|error| invalid(&path, error))?;

    let declared = arenas::load(home)?;
    let mut roles = BTreeMap::new();
    let mut setups = BTreeMap::new();
    let path = dir.join(ROLES);
    let entries = match fs::read_dir(&path) {
        Ok(entries) => entries.flatten().collect(),
        Err(error) if error.kind() == ErrorKind::NotFound => Vec::new(),
        Err(error) => {
            return Err(FilesError::Unreadable {
                path,
                reason: error.to_string(),
            });
        }
    };
    for entry in entries {
        let path = entry.path();
        if path.extension().is_none_or(|extension| extension != "toml") {
            continue;
        }
        let stem = path.file_stem().and_then(|stem| stem.to_str());
        let name: RoleName = stem
            .unwrap_or_default()
            .parse()
            .map_err(|error| invalid(&path, error))?;
        let Some(text) = read(&path)? else {
            continue;
        };
        let mut role: Role = toml::from_str(&text).map_err(|error| invalid(&path, error))?;
        let model = role.model().map_err(|error| invalid(&path, error))?;
        let mut tiers = None;
        if let Some(mut setup) = role.setup().map_err(|error| invalid(&path, error))? {
            let layers = profiles::layers(home, project, &name, &setup.harness)?;
            let laid = layers.effective();
            setup.profile = laid.map_err(|error| {
                let what = format!(
                    "the layers of the configuration of {} do not lie over one another: {error}",
                    setup.harness
                );
                invalid(&dir.join(profiles::HARNESS), what)
            })?;
            tiers = models(home, &setup, &model).map_err(|error| invalid(&path, error))?;
            setups.insert(name.clone(), setup);
        }
        let arena = arenas::place(declared.as_ref(), &role.needs, role.arena.as_ref());
        roles.insert(
            name,
            RoleConfig {
                arena: arena.map_err(|error| invalid(&path, error))?,
                scope: role.scope,
                claims: role.claims,
                model,
                tiers,
            },
        );
    }

    let config = Config {
        project: project.clone(),
        roles,
        cap: limits.cap,
        receipt_deadline: Duration::from_secs(limits.receipt_deadline),
        lease: Duration::from_secs(limits.lease),
        max_starts: limits.max_starts,
        max_hops: limits.max_hops.unwrap_or(DEFAULT_MAX_HOPS),
        hold_deadline: limits
            .hold_deadline
            .map_or(DEFAULT_HOLD_DEADLINE, Duration::from_secs),
        silent_after: limits
            .silent_after
            .map_or(DEFAULT_SILENT_AFTER, Duration::from_secs),
    };
    config.check().map_err(|error| invalid(&dir, error))?;
    Ok(ProjectFiles {
        rules,
        config,
        setups,
    })
}
