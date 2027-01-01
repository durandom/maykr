//! What a Project is configured with, read from the configuration tree of
//! the daemon's home and from nowhere else.
//!
//! ```text
//! <config>/arenas.toml       the Arenas and what each can do (see `arenas`)
//! <config>/tools.toml        the program of each harness on each Arena (see `programs`)
//! <config>/harness/           the configuration of each harness (see `profiles`)
//! <config>/guard.toml        what the guard stops and lets go (see `guard_rules`)
//! <config>/prompts/          what the daemon tells a seat, for all Projects; without
//!     not-arrived.md       a file, the shipped text: a head did not arrive at the gate
//!     new-summon.md        typed into a running session: a new summon waits for its seat
//! <config>/projects/<project>/
//!     rules.toml           the rule file; without one, the default set
//!     limits.toml          the cap and the bounds of the daemon
//!     roles/<role>.toml    one file per role: what it needs of an Arena, its scope,
//!                          whether it claims, and what a session of it is run with:
//!                          the prompt, the harness, the model or its tier, what the
//!                          role may do, whether the Slayer may have one opened
//!     harness/             the Project's and its roles' layers of a harness's
//!                          configuration
//!     guard.toml           the Project's word about the guard
//!     prompts/             the Project's own texts, each in place of the one for all
//! ```
//!
//! No function here takes the path of a repository: a rule, a role or a
//! limit that an agent could change in a branch is never read.
//!
//! Which harness may run a role is asked here, once per role (see
//! `allowed`), and the answer is kept with it.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use maykr_api::MayOpen;
use maykr_core::harness::May;
use maykr_core::harness_config::Profile;
use maykr_core::rule::{RuleSet, SeatScope};
use maykr_core::{ArenaName, ProjectKey, RoleName, Tier};
use maykr_engine::{
    COMMAND, Config, DEFAULT_HOLD_DEADLINE, DEFAULT_MAX_HOPS, DEFAULT_NEW_SUMMON,
    DEFAULT_NOT_ARRIVED, DEFAULT_SILENT_AFTER, ModelChoice, RoleConfig, Tiers, WHAT,
};
use serde::Deserialize;
use thiserror::Error;

use crate::allowed::{self, Allowed, Known, NotAllowed};
use crate::arenas::{Arena, Reach};
use crate::{Home, arenas, profiles, programs};

/// The name of the rule file of a Project.
pub const RULES: &str = "rules.toml";

/// The name of the file with the cap and the bounds of a Project.
pub const LIMITS: &str = "limits.toml";

/// The directory with one file per role.
pub const ROLES: &str = "roles";

/// The directory with what the daemon tells a seat, one file per text:
/// beside the Projects for all of them, and in that of a Project for it.
pub const PROMPTS: &str = "prompts";

/// The text for a seat whose head did not arrive at the gate.
pub const NOT_ARRIVED: &str = "not-arrived.md";

/// The line for a running session that a new summon waits for.
pub const NEW_SUMMON: &str = "new-summon.md";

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
    /// The coordinating role, when its file says that it acts as the Slayer
    /// at the forge: its Sessions keep the name and the login git has on
    /// their host, and get no forge token.
    pub acts_as_slayer: Option<RoleName>,
}

impl ProjectFiles {
    /// The roles the Slayer may have a session opened for: those whose file
    /// has a table `[open]`. With each goes what may run it, and why the
    /// others may not.
    pub fn openings(&self) -> BTreeMap<RoleName, MayOpen> {
        let mut openings = BTreeMap::new();
        for (role, setup) in &self.setups {
            if let Some(may) = setup.may_open() {
                openings.insert(role.clone(), may);
            }
        }
        openings
    }
}

/// What an onboarding session is told about itself, in place of what a
/// role file tells a session in a seat. Its first message says what the
/// Slayer chose.
pub const ONBOARD_PROMPT: &str = "\
You run in maykr's onboarding session of one repository: you and the Slayer, the one human
maykr works for, bring it into maykr as a Project. The Slayer sits at this window and talks
to you here.

Your work
- `maykr guide onboard` says every step. Follow it, with what the Slayer chose: that stands
  in your first message.
- You work in the Slayer's own checkout of the repository, and not in a copy. Change only
  what the guide names, and show the Slayer every change before you make it.

What is different here
- You hold no seat: every `maykr` command you run is the Slayer's own, as if they had typed
  it. So you show a preview, and only on their yes you run the same command with `--apply`.
- There is no bead for this work, no brief and no report, and nothing leaves through mail.
  What counts is what `maykr` answers and what the Slayer says here.
- Some tools answer with a hint on stderr: a line that begins with `maykr:`. Do what it
  says. Do not work around it.

Never
- Never run a command with `--apply`, and never commit, without the Slayer's yes to what you
  showed. Never read silence as a yes.
- Never push: not to a main line and not to a branch, unless the Slayer says so for that
  one push.
- Run no program of the repository before the Slayer says so: its check command is tried
  when they named it, and not before.
- Never open another session, and never start another agent.
";

/// What an onboarding session is run with in one Arena. It belongs to no
/// Project, so no role file of one says it: it runs as the coordinating
/// role that maykr ships is opened by the Slayer, with that harness and
/// that proposal for yolo, and is told what is its own (`ONBOARD_PROMPT`).
/// What it may not do it asks the Slayer, who sits at its window.
///
/// Of the configuration of a harness only what is declared for every host
/// counts for it. Which harness may run it is asked by the programs of
/// the Arena, as for a role.
pub fn onboard(home: &Home, arena: &Arena, known: &[Known]) -> Result<RoleSetup, FilesError> {
    let rules = RuleSet::default_set();
    let coordinator = rules.coordinator();
    let shipped = PathBuf::from(format!("{ROLES}/{coordinator}.toml, as maykr ships it"));
    let mut files = DEFAULT_ROLES.iter();
    let Some((_, text)) = files.find(|(name, _)| *name == coordinator.as_str()) else {
        return Err(invalid(&shipped, "maykr ships no such file"));
    };
    let mut role = role(text).map_err(|error| invalid(&shipped, error))?;
    let setup = role.setup().map_err(|error| invalid(&shipped, error))?;
    let Some(mut setup) = setup else {
        return Err(invalid(&shipped, "it names no harness"));
    };
    setup.prompt = ONBOARD_PROMPT.to_owned();
    setup.asks = true;
    // The daemon starts none by itself.
    setup.yolo_alone.clear();
    let names = known.iter().map(|known| known.name.as_str());
    let names = names.chain([setup.harness.as_str()]);
    setup.profiles = declared_for(home, None, names)?;
    let programs = programs::load(home)?;
    let here = arena.reached() == Some(Reach::Here);
    let there = programs.as_ref().and_then(|all| all.on(&arena.name, here));
    let there = there.map(|there| there.harness).unwrap_or_default();
    // No Project has a line of harnesses for it: the key is in no answer.
    let Ok(nobody) = maykr_core::onboarding::ONBOARD.parse::<ProjectKey>() else {
        return Err(invalid(&shipped, "the word for no Project is no key"));
    };
    setup.harnesses = allowed::harnesses(known, arena, &there, &setup.profiles, &nobody, None);
    Ok(setup)
}

/// What a session of a role is run with.
#[derive(Debug, Clone, PartialEq)]
pub struct RoleSetup {
    /// What the role is told about itself: what it is for, how it gets
    /// its work, how it hands it back, what it never does.
    pub prompt: String,
    /// The harness that runs it, by the name of its adapter. The Slayer may
    /// choose another for a session he opens.
    pub harness: String,
    /// What the role may do with the tools of its harness.
    pub may: Vec<May>,
    /// Whether what the role may not do is asked of the person at the
    /// window. Unless the file says so it is denied without a question:
    /// as a rule nobody is there.
    pub asks: bool,
    /// The Slayer may have a session of the role opened, and this is what
    /// he is proposed. `None`: nobody opens the role by hand.
    pub open: Option<OpenByHand>,
    /// The harnesses on which a session the daemon starts by itself runs
    /// with the checks of the harness off (yolo): every tool call is made
    /// without a question, whatever the role may do. A name nobody has an
    /// adapter for counts for nothing.
    pub yolo_alone: Vec<String>,
    /// What the role needs of an Arena: it runs in the first one declared
    /// that has all of it.
    pub needs: Vec<String>,
    /// The configuration of each harness, by its name: the layers global,
    /// Project and Role, laid over one another. One without the file of its
    /// global layer has none.
    pub profiles: BTreeMap<String, Profile>,
    /// What may run the role in its Arena, and why the others may not: the
    /// answer of `allowed::harnesses`, one for each harness the daemon
    /// knows.
    pub harnesses: Vec<Result<Allowed, NotAllowed>>,
}

impl RoleSetup {
    /// What the Slayer is proposed when he has a session of the role
    /// opened, with what may run it and why the others may not. `None`:
    /// nobody opens the role by hand.
    pub fn may_open(&self) -> Option<MayOpen> {
        let open = self.open?;
        let mut may = MayOpen {
            harness: self.harness.clone(),
            harnesses: Vec::new(),
            yolo: open.yolo,
            interactive: open.interactive,
            refused: BTreeMap::new(),
        };
        for answer in &self.harnesses {
            match answer {
                Ok(allowed) => may.harnesses.push(allowed.harness.clone()),
                Err(not) => {
                    may.refused.insert(not.harness.clone(), not.to_string());
                }
            }
        }
        Some(may)
    }

    /// The entry of a harness that may run the role, or why it may not.
    pub fn allows(&self, harness: &str) -> Result<&Allowed, NotAllowed> {
        let named = |answer: &Result<Allowed, NotAllowed>| match answer {
            Ok(may) => may.harness == harness,
            Err(not) => not.harness == harness,
        };
        match self.harnesses.iter().find(|&answer| named(answer)) {
            Some(answer) => answer.as_ref().map_err(NotAllowed::clone),
            // Each one that is known has its answer.
            None => {
                let known = self.harnesses.iter().map(|answer| match answer {
                    Ok(may) => may.harness.as_str(),
                    Err(not) => not.harness.as_str(),
                });
                Err(NotAllowed::no_adapter(harness, &known.collect::<Vec<_>>()))
            }
        }
    }
}

/// The `[open]` table of a role file: the Slayer may have a session of the
/// role opened, to sit at.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OpenByHand {
    /// What he is proposed: a session with the checks of its harness off
    /// (yolo), or one that asks him before what its role may not do. He may
    /// choose otherwise each time.
    pub yolo: bool,
    /// Whether he talks with it at its window. Without the line it works
    /// alone there.
    pub interactive: bool,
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
    prompt: Option<String>,
    harness: Option<RoleHarness>,
    open: Option<OpenByHand>,
    /// As whom it commits and logs in at the forge, when it is not as the
    /// Project has it for its Sessions.
    acts_as: Option<ActsAs>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum ActsAs {
    Slayer,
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
    /// The harnesses on which the daemon starts the role without checks. It
    /// names them and is no flag: a role that goes to another harness does
    /// not take it along.
    #[serde(default)]
    yolo: Vec<String>,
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
    /// without what other files say: the configuration of the harnesses,
    /// and which of them may run it. Prompt and harness come together or
    /// not at all.
    fn setup(&mut self) -> Result<Option<RoleSetup>, &'static str> {
        if self.open.is_some() && self.scope != SeatScope::Project {
            return Err("[open] is for a role with one seat per Project, and its scope is another");
        }
        let (prompt, harness) = match (self.prompt.take(), self.harness.take()) {
            (None, None) if self.open.is_some() => {
                return Err(
                    "it has a table [open], and nothing says how to run what is opened: \
                     it has no prompt and no [harness]",
                );
            }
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
            open: self.open,
            yolo_alone: harness.yolo,
            needs: self.needs.clone(),
            profiles: BTreeMap::new(),
            harnesses: Vec::new(),
        }))
    }
}

/// Reads a role file. Where a file that is refused shows what was meant, the
/// refusal says what to write instead: in words, for `maykrd check` prints
/// all of it on one line.
fn role(text: &str) -> Result<Role, String> {
    toml::from_str(text).map_err(|refused: toml::de::Error| {
        let said = refused.to_string();
        match text.parse().ok().and_then(|file| instead(&file)) {
            Some(instead) => format!("{}. {instead}", said.trim_end()),
            None => said,
        }
    })
}

/// The keys of a role file that belong to no table.
const KEYS: [&str; 8] = [
    "arena", "scope", "claims", "needs", "may", "asks", "prompt", "acts_as",
];

/// What is to stand in a role file in place of what it is refused for.
///
/// Whether a session the Slayer opens has the checks of its harness off was a
/// line above the tables once (`yolo = "opened"`), and a home that was set up
/// then has it still. Here is the only code that knows of it.
fn instead(file: &toml::Table) -> Option<String> {
    let text = |key: &str| file.get(key).and_then(toml::Value::as_str);
    let table = |key: &str| file.get(key).and_then(toml::Value::as_table);

    if let Some(old) = file.get("yolo") {
        let out = "Take the line `yolo` out";
        let can_be_opened = text("scope") == Some("project") && file.contains_key("harness");
        if file.contains_key("open") || !can_be_opened {
            return Some(format!("{out}."));
        }
        let yolo = old.as_str() == Some("opened") || old.as_bool() == Some(true);
        return Some(format!(
            "{out}, and write two lines at the end of the file: `[open]`, and below it \
             `yolo = {yolo}`."
        ));
    }
    let of_the_role = |key: &String| KEYS.contains(&key.as_str());
    if table("open").is_some_and(|open| open.keys().any(of_the_role)) {
        let why = "A table takes every line below it, up to the next table.";
        let how = "Move [open] with its own line to the end of the file.";
        return Some(format!("{why} {how}"));
    }
    let listed = table("harness").and_then(|harness| harness.get("yolo"));
    if listed.is_some_and(|listed| !listed.is_array()) {
        let what = "Below [harness] `yolo` lists the harnesses on which the daemon starts the \
                    role without checks by itself.";
        let other = "What the Slayer is proposed when he opens the role is `yolo = true` or \
                     `yolo = false` below [open], the last table of the file.";
        return Some(format!("{what} {other}"));
    }
    None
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

/// What the tiers stand for on every harness a Session of a role may run on,
/// by the configuration of each. A role on a tier needs that table for the
/// harness it names, and a table needs every tier, on whichever harness it
/// stands. An error prints what to add, and where. Beside them stands how hard
/// a model thinks on each, where the configuration says it.
fn tiers(
    home: &Home,
    setup: &RoleSetup,
    model: &ModelChoice,
    known: &[Known],
) -> Result<Tiers, String> {
    let mut models = BTreeMap::new();
    for (harness, profile) in &setup.profiles {
        match profile.models() {
            Ok(table) => models.extend(table.map(|table| (harness.clone(), table))),
            Err(left_out) => return Err(no_model(home, harness, &left_out, true)),
        }
    }
    let harness = setup.harness.clone();
    if matches!(model, ModelChoice::Tier(_)) && !models.contains_key(&harness) {
        return Err(no_model(home, &harness, Tier::ALL, false));
    }
    let efforts = setup.profiles.iter().filter_map(|(harness, profile)| {
        let known = known.iter().find(|known| known.name == *harness)?;
        let wanted = known.effort.as_ref()?;
        let mut settings = profile.settings();
        let (_, setting) = settings.find(|(key, _)| key.to_string() == *wanted)?;
        Some((harness.clone(), setting.value()?.as_str()?.to_owned()))
    });
    Ok(Tiers {
        harness,
        models,
        efforts: efforts.collect(),
    })
}

/// These tiers have no model in the configuration of a harness: what to add,
/// and in which file. It is one line, for `maykrd check` prints one: what
/// stands at its end is typed as it is, but for the names of the models. With
/// `table` there is one that leaves these out, and a second is no TOML.
fn no_model(home: &Home, harness: &str, left_out: &[Tier], table: bool) -> String {
    let names: Vec<&str> = left_out.iter().map(|tier| tier.as_str()).collect();
    let models = names.iter().map(|tier| format!("{tier} = \"<model>\""));
    let models = models.collect::<Vec<_>>().join(", ");
    let add = if table {
        format!("the table [tiers] is to have, each on its own line: {models}")
    } else {
        format!("its first line is to be: tiers = {{ {models} }}")
    };
    format!(
        "the configuration of {harness} has no model for {}, and any tier may be asked for. \
         `maykrd init` writes {} where it is missing; otherwise {add}",
        names.join(", "),
        profiles::global_file(home, harness).display(),
    )
}

/// The configuration of each of these harnesses for the Sessions of a role,
/// by its name: the layers laid over one another. One whose global layer has
/// no file has none, whatever the other layers say: nobody set it up. A link
/// that leads nowhere is no missing file: something is declared, and nobody
/// can say what.
fn declared_for<'n>(
    home: &Home,
    of: Option<(&ProjectKey, &RoleName)>,
    harnesses: impl Iterator<Item = &'n str>,
) -> Result<BTreeMap<String, Profile>, FilesError> {
    let mut found = BTreeMap::new();
    for harness in harnesses {
        let global = profiles::global_file(home, harness);
        if !global.exists() && global.is_symlink() {
            return Err(FilesError::Unreadable {
                path: global,
                reason: "it is a link that leads nowhere".to_owned(),
            });
        }
        if found.contains_key(harness) || !global.exists() {
            continue;
        }
        let Some((project, role)) = of else {
            // A Session that belongs to no Project: the one layer.
            if let Some(global) = profiles::global(home, harness)? {
                found.insert(harness.to_owned(), global);
            }
            continue;
        };
        let layers = profiles::layers(home, project, role, harness)?;
        let laid = layers.effective().map_err(|error| {
            let what = format!(
                "the layers of the configuration of {harness} do not lie over one another: {error}"
            );
            invalid(&home.project_config(project).join(profiles::HARNESS), what)
        })?;
        found.insert(harness.to_owned(), laid);
    }
    Ok(found)
}

/// A text for a seat: the file of the Project, else the one for all, else
/// the text maykr ships. `place` has to be in it and stands for `what`.
fn prompt(
    home: &Home,
    project: &ProjectKey,
    (name, shipped): (&str, &str),
    (place, what): (&str, &str),
) -> Result<(PathBuf, String), FilesError> {
    for dir in [home.project_config(project), home.config().to_owned()] {
        let path = dir.join(PROMPTS).join(name);
        let Some(text) = read(&path)? else {
            continue;
        };
        if !text.contains(place) {
            let why = format!("it has no {place}, which stands for {what}");
            return Err(invalid(&path, why));
        }
        return Ok((path, text.trim().to_owned()));
    }
    Ok((PathBuf::from(name), shipped.trim().to_owned()))
}

/// What a seat is told whose head did not arrive.
fn not_arrived(home: &Home, project: &ProjectKey) -> Result<String, FilesError> {
    let file = (NOT_ARRIVED, DEFAULT_NOT_ARRIVED);
    let (_, text) = prompt(home, project, file, (WHAT, "what did not arrive"))?;
    Ok(text)
}

/// What is typed into a running session that a new summon waits for. It is
/// typed and entered, so it is one line.
fn new_summon(home: &Home, project: &ProjectKey) -> Result<String, FilesError> {
    let file = (NEW_SUMMON, DEFAULT_NEW_SUMMON);
    let (path, text) = prompt(home, project, file, (COMMAND, "the command to run"))?;
    if text.contains(char::is_control) {
        return Err(invalid(
            &path,
            "it is typed into a session: keep it on one line",
        ));
    }
    Ok(text)
}

/// An Arena no file describes: its name is all that is known.
fn undescribed(name: ArenaName) -> Arena {
    Arena {
        name,
        capabilities: Vec::new(),
        home: None,
        work: None,
        mux: None,
        reach: None,
        daemon: None,
    }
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

/// Reads the configuration of one Project from the daemon's home. `known`
/// are the harnesses the daemon has an adapter for.
///
/// A harness that may not run a role refuses nothing here: the answer is
/// kept with the role, and whoever starts sessions goes by it.
pub fn load(
    home: &Home,
    project: &ProjectKey,
    known: &[Known],
) -> Result<ProjectFiles, FilesError> {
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
    let programs = programs::load(home)?;
    let mut roles = BTreeMap::new();
    let mut setups = BTreeMap::new();
    let mut acts_as_slayer = None;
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
        let mut role = role(&text).map_err(|error| invalid(&path, error))?;
        if role.acts_as == Some(ActsAs::Slayer) {
            // An invariant: nobody else acts with the Slayer's account.
            let coordinator = rules.coordinator();
            if name != *coordinator {
                let why = format!("acts_as = \"slayer\" is for the {coordinator} alone");
                return Err(invalid(&path, why));
            }
            acts_as_slayer = Some(name.clone());
        }
        let model = role.model().map_err(|error| invalid(&path, error))?;
        let setup = role.setup().map_err(|error| invalid(&path, error))?;
        let arena = arenas::place(declared.as_ref(), &role.needs, role.arena.as_ref());
        let arena = arena.map_err(|error| invalid(&path, error))?;
        let mut stand_for = None;
        if let Some(mut setup) = setup {
            let names = known.iter().map(|known| known.name.as_str());
            let names = names.chain([setup.harness.as_str()]);
            setup.profiles = declared_for(home, Some((project, &name)), names)?;
            stand_for =
                Some(tiers(home, &setup, &model, known).map_err(|error| invalid(&path, error))?);
            let described = declared.as_ref().and_then(|arenas| arenas.get(&arena));
            let described = described.cloned();
            let described = described.unwrap_or_else(|| undescribed(arena.clone()));
            let here = described.reached() == Some(Reach::Here);
            let there = programs.as_ref().and_then(|all| all.on(&arena, here));
            let there = there.map(|there| there.harness).unwrap_or_default();
            // No file lists the harnesses of a Project yet.
            let line = None;
            setup.harnesses =
                allowed::harnesses(known, &described, &there, &setup.profiles, project, line);
            setups.insert(name.clone(), setup);
        }
        roles.insert(
            name,
            RoleConfig {
                arena,
                scope: role.scope,
                claims: role.claims,
                model,
                tiers: stand_for,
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
        not_arrived: not_arrived(home, project)?,
        new_summon: new_summon(home, project)?,
    };
    config.check().map_err(|error| invalid(&dir, error))?;
    Ok(ProjectFiles {
        rules,
        config,
        setups,
        acts_as_slayer,
    })
}
