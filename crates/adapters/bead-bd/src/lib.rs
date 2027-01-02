//! The Bead facade (`maykr_core::BeadStore`) over `bd` with its embedded
//! engine: one store directory per Project, in the daemon's home.
//!
//! - Every verb that writes is one call of `bd`, and so one transaction.
//! - The adapter keeps nothing on disk. Beads and changes are read from the
//!   journal of `bd` (`journal`), again from its first record when a store
//!   is opened. A write that the adapter never saw the answer of is found
//!   there like any other.
//! - Every verb answers from what was read, and reads the journal first
//!   when the adapter has written since. `changes_since` always reads it up
//!   to its head: that is where a write that went around the adapter shows.
//! - What `bd` has no field for rides in the issue's metadata (owner, claim
//!   number, end of the lease, the fact recorded last) and in the actor of
//!   the call (`envelope`: the facade's actor, the time, an addressee).
//!
//! The adapter runs the binary it is told to run, in the home it is told
//! to use, on the directory it is told to use, and never one it found.

mod adopt;
mod envelope;
mod journal;
mod projects;
mod provision;
mod tool;

use std::cell::{Cell, Ref, RefCell};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use maykr_core::{
    Actor, Adopted, Bead, BeadError, BeadFilter, BeadId, BeadState, BeadStore, BeadUpdate, Change,
    ChangeKind, ChangeSeq, ClaimNumber, Fact, NewBead, OldBead, ProjectKey, SeatAddress, Timestamp,
    can_lie_below,
};
use thiserror::Error;

use envelope::Envelope;
use journal::{Held, KeptFact, KeptOwner, PER_RECORD, Projection, data_metadata};
pub use projects::{BdProjects, OpenStore, Reopening, STORE_DIR, recover_stores, store_dir};
pub use provision::{
    BdRelease, RELEASES, SMOKE_CASES, StoreBackups, TOOL_NAME, archive_name, read_version, smoke,
};
pub use tool::{ACCEPTED_VERSIONS, Tool};
use tool::{HOUSEKEEPING, absolute};

/// The kinds of bead `bd` does not have of its own.
const OWN_KINDS: &str = "idea,tracker";

/// Why a store could not be created, opened, backed up or asked.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum StoreError {
    #[error("{what} is {path:?}, which is not an absolute path")]
    NotAbsolute { what: &'static str, path: PathBuf },

    /// The binary is of a version the adapter was not tested against.
    #[error(
        "{program:?} is bd {found}; this adapter accepts {accepted} and works with no other version"
    )]
    Version {
        program: PathBuf,
        found: String,
        accepted: String,
    },

    #[error("there is no work store at {dir:?}")]
    NoStore { dir: PathBuf },

    /// A restore needs a place where nothing is.
    #[error("there is something at {dir:?} already")]
    Occupied { dir: PathBuf },

    #[error("there is no backup at {dir:?}")]
    NoBackup { dir: PathBuf },

    #[error("the work store at {dir:?} is the one of project {found:?}, not of {wanted}")]
    OtherProject {
        dir: PathBuf,
        found: String,
        wanted: ProjectKey,
    },

    /// `bd` could not be run, did not come back, or said no.
    #[error("{reason}")]
    Tool { reason: String },

    /// The store is there and what it holds cannot be told.
    #[error("the work store at {dir:?} cannot be read: {reason}")]
    Unreadable { dir: PathBuf, reason: String },
}

impl From<StoreError> for BeadError {
    fn from(error: StoreError) -> Self {
        Self::Unavailable {
            reason: error.to_string(),
        }
    }
}

fn unavailable(reason: impl Into<String>) -> BeadError {
    BeadError::Unavailable {
        reason: reason.into(),
    }
}

/// The work store of one Project: a directory of `bd`'s, with its embedded
/// engine.
#[derive(Debug)]
pub struct BdStore {
    tool: Tool,
    dir: PathBuf,
    read: RefCell<Projection>,
    /// The adapter has written since it last read the journal.
    behind: Cell<bool>,
}

impl BdStore {
    /// Creates the work store of a Project in `dir` and opens it. Where
    /// there is one already, it is opened; its settings are set again.
    ///
    /// `dir` is the store itself and must be absolute. `bd` also writes a
    /// lock file beside it, `<dir>.gate.lock`.
    pub fn create(tool: &Tool, dir: &Path, project: &ProjectKey) -> Result<Self, StoreError> {
        absolute("the store directory", dir)?;
        tool.check_version()?;
        if !is_store(dir) {
            init(tool, dir, project)?;
        }
        settle(tool, dir, project)?;
        Self::open(tool, dir)
    }

    /// Opens the work store in `dir`. Fails when there is none: nothing is
    /// created and nothing is migrated.
    pub fn open(tool: &Tool, dir: &Path) -> Result<Self, StoreError> {
        absolute("the store directory", dir)?;
        if !is_store(dir) {
            return Err(StoreError::NoStore {
                dir: dir.to_owned(),
            });
        }
        tool.check_version()?;
        one_database(dir)?;
        let store = Self {
            tool: tool.clone(),
            dir: dir.to_owned(),
            read: RefCell::default(),
            behind: Cell::new(true),
        };
        store.catch_up()?;
        // An import that a daemon before this one began may still write:
        // then the journal has more to tell than when it was read.
        while let Err(error) = store.check_covered() {
            let head = store.read.borrow().head();
            store.catch_up()?;
            if store.read.borrow().head() == head {
                return Err(error);
            }
        }
        Ok(store)
    }

    /// Copies the store into `to`, a directory outside it, with history
    /// and journal. A second backup into the same directory brings it up
    /// to date.
    pub fn backup(&self, to: &Path) -> Result<(), StoreError> {
        absolute("the backup directory", to)?;
        let failed = |error: std::io::Error| StoreError::Tool {
            reason: format!("the backup directory {to:?} cannot be made: {error}"),
        };
        std::fs::create_dir_all(to).map_err(failed)?;
        let to = text(to)?;
        self.call(HOUSEKEEPING, &["backup", "init", to], None)?;
        self.call(HOUSEKEEPING, &["backup", "sync"], None)?;
        Ok(())
    }

    /// Makes a store in `dir`, where nothing is yet, from the backup in
    /// `from`, and opens it.
    pub fn restore(
        tool: &Tool,
        dir: &Path,
        project: &ProjectKey,
        from: &Path,
    ) -> Result<Self, StoreError> {
        Self::make_room(tool, dir, project, from)?;
        Self::fill(tool, dir, project, from)?;
        Self::open(tool, dir).inspect_err(|_| forget(dir))
    }

    /// The first step of `restore`, and the one that takes longest: the
    /// store in `dir` that the backup in `from` will be restored into.
    pub(crate) fn make_room(
        tool: &Tool,
        dir: &Path,
        project: &ProjectKey,
        from: &Path,
    ) -> Result<(), StoreError> {
        absolute("the store directory", dir)?;
        absolute("the backup directory", from)?;
        if dir.exists() {
            return Err(StoreError::Occupied {
                dir: dir.to_owned(),
            });
        }
        if !from.is_dir() {
            return Err(StoreError::NoBackup {
                dir: from.to_owned(),
            });
        }
        tool.check_version()?;
        init(tool, dir, project).inspect_err(|_| forget(dir))
    }

    /// The second step: the backup goes into the store made for it, which
    /// can be opened then.
    pub(crate) fn fill(
        tool: &Tool,
        dir: &Path,
        project: &ProjectKey,
        from: &Path,
    ) -> Result<(), StoreError> {
        let args = ["backup", "restore", "--force", text(from)?];
        tool.run(Some(dir), HOUSEKEEPING, &args, None)
            // The settings lie in a file beside the engine. A backup does
            // not hold them.
            .and_then(|_| settle(tool, dir, project))
            .inspect_err(|_| forget(dir))
    }

    /// The number of the last record of the journal.
    pub fn journal_head(&self) -> Result<u64, StoreError> {
        self.catch_up()?;
        Ok(self.read.borrow().head())
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// One call of the tool on this store. Refused when the directory is
    /// no store: `bd` would go looking for another one.
    fn call(&self, actor: &str, args: &[&str], stdin: Option<&str>) -> Result<String, StoreError> {
        if !is_store(&self.dir) {
            return Err(StoreError::NoStore {
                dir: self.dir.clone(),
            });
        }
        self.tool.run(Some(&self.dir), actor, args, stdin)
    }

    /// Reads the records of the journal the adapter has not read yet.
    /// Until that has worked, every verb tries it again before it answers
    /// or writes: nothing is written on top of what could not be read.
    fn catch_up(&self) -> Result<(), StoreError> {
        self.behind.set(true);
        let since = self.read.borrow().head().to_string();
        let args = ["events", "tail", "--since", &since, "--json"];
        let lines = self.call(HOUSEKEEPING, &args, None)?;
        let unreadable = |reason| StoreError::Unreadable {
            dir: self.dir.clone(),
            reason,
        };
        self.read.borrow_mut().read(&lines).map_err(unreadable)?;
        self.behind.set(false);
        Ok(())
    }

    /// Fails when the store does not hold the beads the journal tells of:
    /// one more from before the journal was switched on, or from records
    /// that are gone.
    fn check_covered(&self) -> Result<(), StoreError> {
        #[derive(serde::Deserialize)]
        struct Counted {
            count: usize,
        }
        #[derive(serde::Deserialize)]
        struct Listed {
            id: String,
        }
        let unreadable = |reason: String| StoreError::Unreadable {
            dir: self.dir.clone(),
            reason,
        };
        let read = self.read.borrow();
        let known: BTreeSet<&str> = read.ids().into_iter().map(BeadId::as_str).collect();

        // Counting is the cheaper question. Only when the numbers differ
        // are the beads asked for by name, to say which.
        let said = self.call(HOUSEKEEPING, &["count", "--json"], None)?;
        let counted: Counted = serde_json::from_str(&said)
            .map_err(|error| unreadable(format!("its count of beads is no answer: {error}")))?;
        if counted.count == known.len() {
            return Ok(());
        }
        let args = ["list", "--all", "--limit", "0", "--json"];
        let said = self.call(HOUSEKEEPING, &args, None)?;
        let listed: Vec<Listed> = serde_json::from_str(&said)
            .map_err(|error| unreadable(format!("its list of beads is no answer: {error}")))?;
        let listed: BTreeSet<&str> = listed.iter().map(|bead| bead.id.as_str()).collect();
        let apart: Vec<&str> = listed.symmetric_difference(&known).copied().collect();
        Err(unreadable(format!(
            "its journal tells of {} beads and the store holds {}: {}",
            known.len(),
            counted.count,
            apart.join(", ")
        )))
    }

    /// What was read, after the journal was read up to its head: so a
    /// write that went around the adapter is found.
    fn latest(&self) -> Result<Ref<'_, Projection>, BeadError> {
        self.catch_up()?;
        Ok(self.read.borrow())
    }

    /// What was read, brought up to date when the adapter itself has
    /// written since. The daemon is the only writer: it sees every change
    /// because it made it.
    fn current(&self) -> Result<Ref<'_, Projection>, BeadError> {
        if self.behind.get() {
            self.catch_up()?;
        }
        Ok(self.read.borrow())
    }

    /// One writing call, as `actor` at the time `at`.
    fn write(
        &self,
        envelope: Envelope,
        args: &[&str],
        stdin: Option<&str>,
    ) -> Result<String, BeadError> {
        let actor = envelope.text().map_err(unavailable)?;
        // Whatever comes of the call, the journal may have a new record.
        self.behind.set(true);
        Ok(self.call(&actor, args, stdin)?)
    }

    /// Changes an issue with `bd update`.
    fn update_issue(
        &self,
        actor: &Actor,
        at: Timestamp,
        id: &BeadId,
        flags: &[String],
    ) -> Result<(), BeadError> {
        let mut args = vec!["update", id.as_str()];
        args.extend(flags.iter().map(String::as_str));
        self.write(Envelope::new(actor, at), &args, None)?;
        Ok(())
    }
}

/// A file `bd` writes beside a store: the name of the store's directory
/// with an ending.
fn beside_of(dir: &Path, ending: &str) -> PathBuf {
    let mut name = dir.file_name().unwrap_or_default().to_owned();
    name.push(ending);
    dir.with_file_name(name)
}

fn is_store(dir: &Path) -> bool {
    dir.join("metadata.json").is_file()
}

/// Takes away what a restore that failed made: nothing was there before,
/// and an empty store must not pass for the restored one. A copy that was
/// only made to try something goes the same way.
fn forget(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
    for beside in [".gate.lock", ".gate.lock.info"] {
        let _ = std::fs::remove_file(beside_of(dir, beside));
    }
}

fn text(path: &Path) -> Result<&str, StoreError> {
    path.to_str().ok_or_else(|| StoreError::Tool {
        reason: format!("{path:?} is not a text the tool can be given"),
    })
}

/// Makes an empty store in `dir`, for the beads of `project`.
fn init(tool: &Tool, dir: &Path, project: &ProjectKey) -> Result<(), StoreError> {
    if let Some(parent) = dir.parent() {
        std::fs::create_dir_all(parent).map_err(|error| StoreError::Tool {
            reason: format!("{parent:?} cannot be made: {error}"),
        })?;
    }
    let args = [
        "init",
        "--non-interactive",
        "--quiet",
        "--skip-hooks",
        "--skip-agents",
        "--prefix",
        project.as_str(),
        "--init-if-missing",
    ];
    tool.run(Some(dir), HOUSEKEEPING, &args, None)?;
    Ok(())
}

/// Sets what the adapter needs of a store, and checks whose it is. The
/// adapter's own calls switch the journal on by themselves; the settings
/// make a call that goes around the adapter leave a record too.
fn settle(tool: &Tool, dir: &Path, project: &ProjectKey) -> Result<(), StoreError> {
    let config = |args: &[&str]| tool.run(Some(dir), HOUSEKEEPING, args, None);
    let found = config(&["config", "get", "issue_prefix"])?;
    if found.trim() != project.as_str() {
        return Err(StoreError::OtherProject {
            dir: dir.to_owned(),
            found: found.trim().to_owned(),
            wanted: project.clone(),
        });
    }
    for (key, value) in [
        ("events-journal", "true"),
        ("events-journal-retain-days", "0"),
        ("events-journal-retain-rows", "0"),
        ("types.custom", OWN_KINDS),
    ] {
        config(&["config", "set", key, value])?;
    }
    Ok(())
}

/// Fails when the engine's directory holds another database than the
/// store's own. bd 1.4.2 can create one beside it when a call misses the
/// store's settings; nothing is in it, and the beads written there are
/// missing here.
fn one_database(dir: &Path) -> Result<(), StoreError> {
    #[derive(serde::Deserialize)]
    struct Settings {
        dolt_database: String,
    }
    let unreadable = |reason: String| StoreError::Unreadable {
        dir: dir.to_owned(),
        reason,
    };
    let settings = std::fs::read_to_string(dir.join("metadata.json"))
        .map_err(|error| unreadable(format!("its metadata.json: {error}")))?;
    let settings: Settings = serde_json::from_str(&settings)
        .map_err(|error| unreadable(format!("its metadata.json: {error}")))?;
    let engine = dir.join("embeddeddolt");
    let entries = std::fs::read_dir(&engine)
        .map_err(|error| unreadable(format!("its engine directory: {error}")))?;
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| unreadable(format!("its engine directory: {error}")))?;
        // The engine keeps directories of its own beside the databases,
        // such as the one for what a restore replaced. Their names begin
        // with a dot.
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.path().is_dir() && !name.starts_with('.') {
            found.push(name);
        }
    }
    found.sort();
    if found != [settings.dolt_database.as_str()] {
        return Err(unreadable(format!(
            "its engine holds the databases {found:?}, and there should be {:?} alone",
            settings.dolt_database
        )));
    }
    Ok(())
}

fn not_found(id: &BeadId) -> BeadError {
    BeadError::NotFound { id: id.clone() }
}

fn find<'a>(read: &'a Projection, id: &BeadId) -> Result<&'a Held, BeadError> {
    read.get(id).ok_or_else(|| not_found(id))
}

/// Whether a bead meets every condition of a filter.
fn meets(bead: &Bead, filter: &BeadFilter) -> bool {
    let BeadFilter {
        kind,
        label,
        parent,
        state,
        assigned,
    } = filter;
    kind.is_none_or(|kind| bead.kind == kind)
        && state.is_none_or(|state| bead.state == state)
        && assigned
            .as_ref()
            .is_none_or(|seat| bead.assigned.as_ref() == Some(seat))
        && label.as_ref().is_none_or(|l| bead.labels.contains(l))
        && parent
            .as_ref()
            .is_none_or(|p| bead.parent.as_ref() == Some(p))
}

/// Whether `bead` is `other` or waits for it, directly or through others.
fn waits_for(read: &Projection, bead: &BeadId, other: &BeadId) -> bool {
    let mut seen = BTreeSet::new();
    let mut todo = vec![bead];
    while let Some(next) = todo.pop() {
        if next == other {
            return true;
        }
        if !seen.insert(next) {
            continue;
        }
        if let Some(held) = read.get(next) {
            todo.extend(&held.bead.dependencies);
        }
    }
    false
}

/// Whether `bead` lies below `above`, directly or through others.
fn lies_below(read: &Projection, bead: &BeadId, above: &BeadId) -> bool {
    let mut seen = BTreeSet::new();
    let mut at = read.get(bead).and_then(|held| held.bead.parent.as_ref());
    while let Some(parent) = at {
        if parent == above {
            return true;
        }
        if !seen.insert(parent) {
            return false;
        }
        at = read.get(parent).and_then(|held| held.bead.parent.as_ref());
    }
    false
}

/// A label as one value of a flag of `bd` that takes several, separated by
/// commas: in quotes, so a comma in it separates nothing.
fn one_value(label: &str) -> String {
    format!("\"{}\"", label.replace('"', "\"\""))
}

/// `bd` cuts the blanks off both ends of a label and takes no empty one.
/// Such a label would not be stored as given, so it is not stored at all.
fn check_label(label: &str) -> Result<(), BeadError> {
    if label.is_empty() || label.trim() != label {
        return Err(unavailable(format!(
            "the tool keeps no label that is empty or begins or ends with a blank: {label:?}"
        )));
    }
    Ok(())
}

fn check_title(title: &str) -> Result<(), BeadError> {
    if title.trim().is_empty() {
        return Err(unavailable("the tool keeps no bead without a title"));
    }
    Ok(())
}

/// The owner of a bead, if `claim` is the number of its claim.
fn current_owner(held: &Held, claim: ClaimNumber) -> Result<&KeptOwner, BeadError> {
    let id = &held.bead.id;
    match &held.kept.owner {
        None => Err(BeadError::NotOwned { id: id.clone() }),
        Some(owner) if owner.claim != claim.0 => Err(BeadError::StaleClaim {
            id: id.clone(),
            given: claim,
            current: ClaimNumber(owner.claim),
        }),
        Some(owner) => Ok(owner),
    }
}

impl BeadStore for BdStore {
    fn create(&mut self, actor: &Actor, new: NewBead, at: Timestamp) -> Result<BeadId, BeadError> {
        #[derive(serde::Deserialize)]
        struct Created {
            id: String,
        }
        if let Some(parent) = &new.parent {
            find(&*self.current()?, parent)?;
        }
        check_title(&new.title)?;
        let mut args = vec![
            "create".to_owned(),
            format!("--title={}", new.title),
            format!("--type={}", new.kind),
            // A child of `bd`'s takes the labels of its parent otherwise.
            "--no-inherit-labels".to_owned(),
            "--json".to_owned(),
        ];
        if !new.description.is_empty() {
            args.push(format!("--description={}", new.description));
        }
        if !new.acceptance.is_empty() {
            args.push(format!("--acceptance={}", new.acceptance));
        }
        if let Some(parent) = &new.parent {
            args.push(format!("--parent={parent}"));
            // A child gets the prefix of its parent, and an adopted parent
            // may have another one than the store.
            args.push("--force".to_owned());
        }
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let said = self.write(Envelope::new(actor, at), &args, None)?;
        let created: Created = serde_json::from_str(&said).map_err(|error| {
            unavailable(format!(
                "the tool created a bead and did not say which: {error}"
            ))
        })?;
        let id = created.id.parse();
        id.map_err(|_| {
            unavailable(format!(
                "the tool gave the id {:?}, which is none",
                created.id
            ))
        })
    }

    fn show(&self, id: &BeadId) -> Result<Bead, BeadError> {
        Ok(find(&*self.current()?, id)?.bead.clone())
    }

    fn list(&self, filter: &BeadFilter) -> Result<Vec<Bead>, BeadError> {
        let read = self.current()?;
        let wanted = |bead: &&Bead| meets(bead, filter);
        Ok(read.beads().filter(wanted).cloned().collect())
    }

    fn ready(&self) -> Result<Vec<Bead>, BeadError> {
        let read = self.current()?;
        let closed = |id: &BeadId| {
            read.get(id)
                .is_some_and(|held| held.bead.state == BeadState::Closed)
        };
        let ready = |bead: &&Bead| {
            bead.kind.is_work()
                && bead.state == BeadState::Open
                && bead.dependencies.iter().all(closed)
        };
        Ok(read.beads().filter(ready).cloned().collect())
    }

    fn update(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        update: BeadUpdate,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        let mut flags = Vec::new();
        let fields;
        {
            let read = self.current()?;
            let bead = &find(&read, id)?.bead;
            if let Some(title) = update.title.filter(|title| *title != bead.title) {
                check_title(&title)?;
                flags.push(format!("--title={title}"));
            }
            if let Some(text) = update.description.filter(|text| *text != bead.description) {
                flags.push(format!("--description={text}"));
            }
            if let Some(text) = update.acceptance.filter(|text| *text != bead.acceptance) {
                flags.push(format!("--acceptance={text}"));
            }
            let mut data = bead.metadata.clone();
            for (key, wanted) in update.metadata {
                match wanted {
                    Some(value) => data.insert(key, value),
                    None => data.remove(&key),
                };
            }
            let keys: BTreeSet<&String> = data.keys().chain(bead.metadata.keys()).collect();
            let other = |key: &&String| data.get(*key) != bead.metadata.get(*key);
            fields = (flags.len() + keys.into_iter().filter(other).count()) as u64;
            if data != bead.metadata {
                flags.push(format!("--metadata={}", data_metadata(&data)));
            }
        }
        if flags.is_empty() {
            return Ok(());
        }
        if fields >= PER_RECORD {
            return Err(unavailable(format!(
                "one update changes at most {} fields",
                PER_RECORD - 1
            )));
        }
        self.update_issue(actor, at, id, &flags)
    }

    fn comment(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        to: Option<&SeatAddress>,
        text: &str,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        find(&*self.current()?, id)?;
        if text.trim().is_empty() {
            return Err(unavailable("the tool keeps no comment without a text"));
        }
        let envelope = Envelope::new(actor, at).to(to);
        self.write(envelope, &["comment", id.as_str(), "--stdin"], Some(text))?;
        Ok(())
    }

    fn add_label(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        label: &str,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        if find(&*self.current()?, id)?.bead.labels.contains(label) {
            return Ok(());
        }
        check_label(label)?;
        let flag = format!("--add-label={}", one_value(label));
        self.update_issue(actor, at, id, &[flag])
    }

    fn remove_label(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        label: &str,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        if !find(&*self.current()?, id)?.bead.labels.contains(label) {
            return Ok(());
        }
        let flag = format!("--remove-label={}", one_value(label));
        self.update_issue(actor, at, id, &[flag])
    }

    fn add_dependency(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        on: &BeadId,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        let cycle = || BeadError::DependencyCycle {
            id: id.clone(),
            on: on.clone(),
        };
        {
            let read = self.current()?;
            let held = find(&read, id)?;
            find(&read, on)?;
            // A bead that waits for a bead above it waits for itself: that
            // one cannot be closed before this one is.
            if waits_for(&read, on, id) || lies_below(&read, id, on) {
                return Err(cycle());
            }
            if held.bead.dependencies.contains(on) {
                return Ok(());
            }
            if lies_below(&read, on, id) {
                return Err(unavailable(format!(
                    "the tool lets no bead wait for a bead below it, and {on} lies below {id}"
                )));
            }
        }
        let args = ["dep", "add", id.as_str(), on.as_str(), "--type=blocks"];
        match self.write(Envelope::new(actor, at), &args, None) {
            Ok(_) => Ok(()),
            // The tool counts more as a cycle than the facade does.
            Err(BeadError::Unavailable { reason })
                if reason.contains("cycle") || reason.contains("deadlock") =>
            {
                Err(cycle())
            }
            Err(error) => Err(error),
        }
    }

    fn remove_dependency(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        on: &BeadId,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        {
            let read = self.current()?;
            let held = find(&read, id)?;
            find(&read, on)?;
            if !held.bead.dependencies.contains(on) {
                return Ok(());
            }
        }
        let args = ["dep", "remove", id.as_str(), on.as_str()];
        self.write(Envelope::new(actor, at), &args, None)?;
        Ok(())
    }

    fn set_parent(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        parent: Option<&BeadId>,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        {
            let read = self.current()?;
            if find(&read, id)?.bead.parent.as_ref() == parent {
                return Ok(());
            }
            if let Some(parent) = parent {
                // The tool would let a bead come below one that a bead below
                // it waits for.
                let all: Vec<Bead> = read.beads().cloned().collect();
                can_lie_below(&all, id, parent)?;
            }
        }
        // An empty one is none.
        let flag = format!("--parent={}", parent.map_or("", BeadId::as_str));
        self.update_issue(actor, at, id, &[flag])
    }

    fn assign(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        seat: &SeatAddress,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        if find(&*self.current()?, id)?.bead.assigned.as_ref() == Some(seat) {
            return Ok(());
        }
        // `bd` takes its assignee for the one who works on an issue in
        // progress, and lets nobody else change it unless forced. For the
        // facade being handed a bead and owning it are two things.
        let flags = [format!("--assignee={seat}"), "--force".to_owned()];
        self.update_issue(actor, at, id, &flags)
    }

    fn claim(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        owner: &SeatAddress,
        lease_until: Timestamp,
        at: Timestamp,
    ) -> Result<ClaimNumber, BeadError> {
        let mut kept;
        {
            let read = self.current()?;
            let held = find(&read, id)?;
            if held.bead.state == BeadState::Closed {
                return Err(BeadError::Closed { id: id.clone() });
            }
            if let Some(owner) = &held.bead.owner
                && at <= owner.lease_until
            {
                return Err(BeadError::AlreadyOwned {
                    id: id.clone(),
                    owner: owner.clone(),
                });
            }
            kept = held.kept.clone();
        }
        kept.claims += 1;
        kept.owner = Some(KeptOwner {
            seat: owner.clone(),
            claim: kept.claims,
            lease_until: lease_until.unix_millis().to_string(),
        });
        let flags = [
            "--status=in_progress".to_owned(),
            format!("--metadata={}", kept.metadata()),
        ];
        self.update_issue(actor, at, id, &flags)?;
        Ok(ClaimNumber(kept.claims))
    }

    fn renew(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        claim: ClaimNumber,
        lease_until: Timestamp,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        let mut kept;
        {
            let read = self.current()?;
            let held = find(&read, id)?;
            let until = lease_until.unix_millis().to_string();
            if current_owner(held, claim)?.lease_until == until {
                return Ok(());
            }
            kept = held.kept.clone();
            if let Some(owner) = &mut kept.owner {
                owner.lease_until = until;
            }
        }
        let flags = [format!("--metadata={}", kept.metadata())];
        self.update_issue(actor, at, id, &flags)
    }

    fn release(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        claim: ClaimNumber,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        let mut kept;
        {
            let read = self.current()?;
            let held = find(&read, id)?;
            current_owner(held, claim)?;
            kept = held.kept.clone();
        }
        kept.owner = None;
        let flags = [
            "--status=open".to_owned(),
            format!("--metadata={}", kept.metadata()),
        ];
        self.update_issue(actor, at, id, &flags)
    }

    fn close(&mut self, actor: &Actor, id: &BeadId, at: Timestamp) -> Result<(), BeadError> {
        // `bd` refuses to close above open children as well, and also to
        // close a bead that still waits for another one. The facade knows
        // only the first rule, so the adapter checks it and forces the
        // close.
        let mut flags = vec!["--status=closed".to_owned(), "--force".to_owned()];
        {
            let read = self.current()?;
            let held = find(&read, id)?;
            if held.bead.state == BeadState::Closed {
                return Ok(());
            }
            let below = |bead: &&Bead| bead.parent.as_ref() == Some(id);
            let open: Vec<BeadId> = read
                .beads()
                .filter(below)
                .filter(|bead| bead.state != BeadState::Closed)
                .map(|bead| bead.id.clone())
                .collect();
            if !open.is_empty() {
                return Err(BeadError::OpenChildren {
                    id: id.clone(),
                    open,
                });
            }
            if held.kept.owner.is_some() {
                let mut kept = held.kept.clone();
                kept.owner = None;
                flags.push(format!("--metadata={}", kept.metadata()));
            }
        }
        self.update_issue(actor, at, id, &flags)
    }

    fn reopen(&mut self, actor: &Actor, id: &BeadId, at: Timestamp) -> Result<(), BeadError> {
        if find(&*self.current()?, id)?.bead.state != BeadState::Closed {
            return Ok(());
        }
        self.update_issue(actor, at, id, &["--status=open".to_owned()])
    }

    fn record_fact(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        fact: Fact,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        let mut kept = find(&*self.current()?, id)?.kept.clone();
        let what: ChangeKind = fact.into();
        let n = kept.fact.map_or(0, |fact| fact.n) + 1;
        kept.fact = Some(KeptFact { n, what });
        let flags = [format!("--metadata={}", kept.metadata())];
        self.update_issue(actor, at, id, &flags)
    }

    fn adopt(&mut self, beads: &[OldBead], at: Timestamp) -> Result<Adopted, BeadError> {
        self.bring(beads, at)
    }

    fn changes_since(&self, cursor: ChangeSeq) -> Result<Vec<Change>, BeadError> {
        Ok(self.latest()?.changes_since(cursor))
    }
}
