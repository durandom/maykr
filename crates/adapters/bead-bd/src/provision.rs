//! How `bd` gets onto the daemon's host, how a version of it is checked
//! before it is used, and the backup that goes before a change of it.
//!
//! - It comes from its makers' release host: one archive per platform,
//!   with a file of sha256 sums beside it. The archive is compared with
//!   its sum before anything is unpacked, and only the member `bd` is.
//! - The adapter offers one version: the newest it was written and tested
//!   against. Nobody names another one from outside.
//! - The check of a version is the adapter itself at work on a store in a
//!   throwaway directory (`smoke`): the verbs it uses, a backup and a
//!   restore. A binary of a version the adapter does not accept fails at
//!   the first step.
//! - Usage metrics are off in every call, the one that asks for the
//!   version included.
//!
//! `bd` lives on the daemon's own host and nowhere else: the work stores
//! are there. So the check and the backup run `bd` as processes of the
//! daemon (`Tool`), not through a connection to an Arena.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use maykr_core::{
    Actor, Backup, BackupError, Bead, BeadError, BeadFilter, BeadId, BeadKind, BeadState,
    BeadStore, BeadUpdate, Call, Change, ChangeSeq, CheckReport, Fact, NewBead, OldBead,
    OldComment, ProjectKey, SeatAddress, Timestamp, ToolError, ToolVersion,
};
use maykr_daemon::backups::Copies;
use maykr_daemon::tools::{Arch, ArchiveSource, Download, Os, Platform, Recipe, Site};

use crate::{ACCEPTED_VERSIONS, BdStore, StoreError, Tool, is_store};

/// The name of the tool, as the daemon lists it.
pub const TOOL_NAME: &str = "bd";

/// Where the releases lie.
pub const RELEASES: &str = "https://github.com/gastownhall/beads/releases/download";

/// The file of the tool inside the archive and inside the directory of a
/// version.
const BINARY: &str = "bd";

/// The name of the archive of a version for a platform, as the release
/// host and the file of checksums name it.
pub fn archive_name(version: &str, platform: Platform) -> String {
    let os = match platform.os {
        Os::Linux => "linux",
        Os::MacOs => "darwin",
    };
    let arch = match platform.arch {
        Arch::X64 => "amd64",
        Arch::Arm64 => "arm64",
    };
    format!("beads_{version}_{os}_{arch}.tar.gz")
}

/// Reads the version out of what `bd version` writes:
/// `bd version 1.4.2 (581c4b783: 581c4b783230)`.
pub fn read_version(said: &str) -> Option<String> {
    let mut words = said.split_whitespace();
    match (words.next(), words.next(), words.next()) {
        (Some("bd"), Some("version"), Some(version)) => Some(version.to_owned()),
        _ => None,
    }
}

/// What the daemon needs to know to install `bd` and to check a version
/// of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BdRelease {
    base: String,
    accepted: Vec<String>,
    /// The home `bd` may write to, as `Tool` wants it.
    home: PathBuf,
    /// Where the stores of the checks are made and removed again.
    scratch: PathBuf,
}

impl BdRelease {
    /// `home` is the home `bd` itself is given; `scratch` is a directory
    /// of the daemon's for the throwaway stores of the checks. Both are
    /// absolute paths on the daemon's host.
    pub fn new(home: impl Into<PathBuf>, scratch: impl Into<PathBuf>) -> Self {
        Self {
            base: RELEASES.to_owned(),
            accepted: ACCEPTED_VERSIONS.iter().map(|v| (*v).to_owned()).collect(),
            home: home.into(),
            scratch: scratch.into(),
        }
    }

    /// The same, fetching from a mirror of the release host: an address
    /// that holds `v<version>/<archive>` and `v<version>/checksums.txt`.
    #[must_use]
    pub fn from_mirror(mut self, base: &str) -> Self {
        base.trim_end_matches('/').clone_into(&mut self.base);
        self
    }

    /// The same, for an adapter that accepts these versions; the last one
    /// is the one it offers. The versions the adapter was tested against
    /// are `ACCEPTED_VERSIONS`: this is for the tests, which let a
    /// stand-in play the version after them.
    #[must_use]
    pub fn accepting(mut self, versions: &[&str]) -> Self {
        self.accepted = versions.iter().map(|v| (*v).to_owned()).collect();
        self
    }

    /// The binary at `program`, run as the adapter runs it.
    pub fn tool_at(&self, program: impl Into<PathBuf>) -> Result<Tool, StoreError> {
        let accepted: Vec<&str> = self.accepted.iter().map(String::as_str).collect();
        Ok(Tool::new(program, &self.home)?.accepting(&accepted))
    }

    /// The tool in use at a site: what the stores are opened with. `None`
    /// when no version was taken into use yet.
    pub fn tool_in_use(&self, site: &Site) -> Result<Option<Tool>, ToolError> {
        let Some(version) = site.in_use(self)? else {
            return Ok(None);
        };
        let tool = self.tool_at(site.binary(self, &version));
        tool.map(Some).map_err(|error| ToolError::Failed {
            reason: error.to_string(),
        })
    }

    /// The backups of the work stores below `stores` (one directory per
    /// Project, the store in `beads` inside it), kept below `backups`.
    pub fn backups(&self, site: Site, stores: &Path, backups: &Path) -> StoreBackups {
        StoreBackups {
            release: self.clone(),
            site,
            stores: stores.to_owned(),
            backups: backups.to_owned(),
            unmanaged: None,
            copying: None,
        }
    }

    /// A new directory for one check or one test restore.
    fn throwaway(&self, what: &str) -> PathBuf {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        self.scratch
            .join(format!("{what}-{}-{n}", std::process::id()))
    }
}

impl Recipe for BdRelease {
    fn binary(&self) -> &str {
        BINARY
    }

    fn version_call(&self, binary: &str) -> Call {
        Call::new(binary, &["version"])
            .env("BD_DISABLE_METRICS", "1")
            .env("BD_NON_INTERACTIVE", "1")
    }

    fn read_version(&self, said: &str) -> Option<String> {
        read_version(said)
    }

    fn check(&self, _: &Site, binary: &str, _: &ToolVersion) -> CheckReport {
        let dir = self.throwaway("check");
        let report = match self.tool_at(binary) {
            Ok(tool) => smoke(&tool, &dir),
            Err(error) => {
                let mut report = CheckReport::new();
                report.case(CREATE, Err(error.to_string()));
                report
            }
        };
        let _ = std::fs::remove_dir_all(&dir);
        report
    }
}

impl ArchiveSource for BdRelease {
    fn offered(&self) -> ToolVersion {
        let newest = self.accepted.last().map_or("", String::as_str);
        newest
            .parse()
            .expect("the versions the adapter accepts are versions")
    }

    fn archive(&self, version: &ToolVersion, platform: Platform) -> Result<Download, String> {
        let file = archive_name(version.as_str(), platform);
        Ok(Download {
            url: format!("{}/v{version}/{file}", self.base),
            file,
        })
    }

    fn checksums(&self, version: &ToolVersion) -> String {
        format!("{}/v{version}/checksums.txt", self.base)
    }
}

// The check.

const CREATE: &str = "a store is created and opened";
const WRITE: &str = "beads are created, changed, labelled, linked and commented";
const CLAIM: &str = "a claim is taken, renewed and released, and an old claim number is refused";
const CLOSE: &str = "a bead is closed and opened again, and a fact is recorded";
const ADOPT: &str = "old beads come over with their ids, links and comments, and take a child";
/// The clean after an import may take nothing away that is in use. That it
/// did not shows in the two cases after this one.
const CLEAN: &str = "the store is cleaned after old beads, and keeps one closed long ago";
const JOURNAL: &str = "the journal gives every change, and the store opened again reads the same";
const BACKUP: &str = "a backup restores into a new directory with every bead and the whole journal";

/// The cases of the check, in the order they are run. A case that fails
/// ends the check: the ones after it build on it.
pub const SMOKE_CASES: &[&str] = &[CREATE, WRITE, CLAIM, CLOSE, ADOPT, CLEAN, JOURNAL, BACKUP];

/// A time in the throwaway store.
const fn t(seconds: u64) -> Timestamp {
    Timestamp::from_unix_millis(1_800_000_000_000 + seconds * 1000)
}

fn said(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn must(holds: bool, what: &str) -> Result<(), String> {
    if holds { Ok(()) } else { Err(what.to_owned()) }
}

/// The adapter at work on a store of its own in `dir`, which must not
/// exist yet: the verbs the daemon uses, each at least once.
///
/// What it does not cover: stores of the size and age of a real one, two
/// processes at one store, a store an older version wrote (the backup
/// before an upgrade is the answer to that), and how long a call takes.
pub fn smoke(tool: &Tool, dir: &Path) -> CheckReport {
    let mut report = CheckReport::new();
    let mut steps = SMOKE_CASES.iter();
    let mut run = |report: &mut CheckReport, result: Result<(), String>| -> bool {
        let name = steps.next().expect("a case for every step");
        let passed = result.is_ok();
        report.case(name, result);
        passed
    };
    let project: ProjectKey = "smoke".parse().expect("a project key");
    let store_dir = dir.join("store/beads");

    let mut store = match BdStore::create(tool, &store_dir, &project) {
        Ok(store) => {
            run(&mut report, Ok(()));
            store
        }
        Err(error) => {
            run(&mut report, Err(said(error)));
            return report;
        }
    };
    let mut state = None;
    if !run(
        &mut report,
        write(&mut store).map(|made| state = Some(made)),
    ) {
        return report;
    }
    let (epic, task) = state.expect("the beads of the step before");
    if !run(&mut report, claim(&mut store, &task)) {
        return report;
    }
    if !run(&mut report, close(&mut store, &epic, &task)) {
        return report;
    }
    if !run(&mut report, adopt(&mut store)) {
        return report;
    }
    if !run(&mut report, clean(tool, &mut store)) {
        return report;
    }
    if !run(&mut report, journal(tool, &store)) {
        return report;
    }
    run(&mut report, backup(tool, &store, &project, dir));
    report
}

type Step<T = ()> = Result<T, String>;

fn seat() -> SeatAddress {
    "sentinel@smoke/smoke-1".parse().expect("a seat address")
}

fn agent() -> Actor {
    Actor::Seat {
        seat: seat(),
        session: None,
    }
}

fn write(store: &mut BdStore) -> Step<(BeadId, BeadId)> {
    let slayer = Actor::Slayer;
    let new = NewBead::new(BeadKind::Epic, "Epic");
    let epic = store.create(&slayer, new, t(1)).map_err(said)?;
    let new = NewBead::new(BeadKind::Task, "Task").parent(epic.clone());
    let task = store.create(&slayer, new, t(2)).map_err(said)?;
    let new = NewBead::new(BeadKind::Task, "Other");
    let other = store.create(&slayer, new, t(3)).map_err(said)?;

    let update = BeadUpdate::new().set_metadata("head", "abc");
    store.update(&slayer, &task, update, t(4)).map_err(said)?;
    store
        .add_label(&slayer, &task, "risky", t(5))
        .map_err(said)?;
    store
        .add_dependency(&slayer, &task, &other, t(6))
        .map_err(said)?;
    store
        .comment(&agent(), &task, None, "Hello.", t(7))
        .map_err(said)?;
    store.assign(&slayer, &task, &seat(), t(8)).map_err(said)?;

    let held = store.show(&task).map_err(said)?;
    must(held.parent.as_ref() == Some(&epic), "the parent is lost")?;
    must(
        held.labels.iter().any(|l| l == "risky"),
        "the label is lost",
    )?;
    must(
        held.metadata.get("head").map(String::as_str) == Some("abc"),
        "the metadata is lost",
    )?;
    let all = store.list(&BeadFilter::default()).map_err(said)?;
    must(all.len() == 3, "the list does not hold the three beads")?;
    // The task waits for the other one: only that one and the epic are ready.
    let ready = store.ready().map_err(said)?;
    must(
        !ready.iter().any(|bead| bead.id == task),
        "a bead that waits for another is ready",
    )?;
    store
        .remove_dependency(&slayer, &task, &other, t(9))
        .map_err(said)?;
    store
        .remove_label(&slayer, &task, "risky", t(10))
        .map_err(said)?;
    store.close(&slayer, &other, t(11)).map_err(said)?;
    Ok((epic, task))
}

fn claim(store: &mut BdStore, task: &BeadId) -> Step {
    let number = store
        .claim(&agent(), task, &seat(), t(600), t(12))
        .map_err(said)?;
    let second = store.claim(&agent(), task, &seat(), t(700), t(13));
    must(
        matches!(second, Err(BeadError::AlreadyOwned { .. })),
        "a bead that is owned was claimed again",
    )?;
    store
        .renew(&agent(), task, number, t(1200), t(14))
        .map_err(said)?;
    store.release(&agent(), task, number, t(15)).map_err(said)?;
    let next = store
        .claim(&agent(), task, &seat(), t(1800), t(16))
        .map_err(said)?;
    must(next > number, "the claim number did not grow")?;
    let old = store.renew(&agent(), task, number, t(2400), t(17));
    must(
        matches!(old, Err(BeadError::StaleClaim { .. })),
        "an old claim number was taken",
    )?;
    store.release(&agent(), task, next, t(18)).map_err(said)
}

fn close(store: &mut BdStore, epic: &BeadId, task: &BeadId) -> Step {
    let open = store.close(&Actor::Slayer, epic, t(19));
    must(
        matches!(open, Err(BeadError::OpenChildren { .. })),
        "a bead with an open child was closed",
    )?;
    store
        .record_fact(&Actor::Daemon, task, Fact::TimerFired, t(20))
        .map_err(said)?;
    store.close(&Actor::Slayer, task, t(21)).map_err(said)?;
    store.reopen(&Actor::Slayer, task, t(22)).map_err(said)?;
    let held = store.show(task).map_err(said)?;
    must(held.state != BeadState::Closed, "the bead stayed closed")
}

/// The ids begin with another prefix than the store's, as old ones do.
fn adopt(store: &mut BdStore) -> Step {
    let id = |text: &str| text.parse::<BeadId>().expect("a bead id");
    let comment = OldComment {
        at: t(1),
        text: "Said before.".to_owned(),
    };
    let done = OldBead {
        closed: true,
        parent: Some(id("old-1")),
        comments: vec![comment.clone()],
        ..OldBead::new(id("old-1.1"), BeadKind::Task, "Old, done")
    };
    let open = OldBead {
        dependencies: [id("old-1.1")].into(),
        ..OldBead::new(id("old-2"), BeadKind::Bug, "Old, open")
    };
    let epic = OldBead::new(id("old-1"), BeadKind::Epic, "Old epic");
    let came = store.adopt(&[epic, done, open], t(23)).map_err(said)?;
    must(
        came.new.len() == 3 && came.dropped.is_empty(),
        "not every old bead and link came over",
    )?;
    let held = store.show(&id("old-1.1")).map_err(said)?;
    must(
        held.state == BeadState::Closed && held.parent == Some(id("old-1")),
        "an old bead is not what it was",
    )?;
    must(
        matches!(&held.comments[..], [one] if one.at == comment.at && one.text == comment.text),
        "an old comment is not what it was",
    )?;
    let held = store.show(&id("old-2")).map_err(said)?;
    must(
        held.dependencies.contains(&id("old-1.1")),
        "an old dependency is lost",
    )?;
    let new = NewBead::new(BeadKind::Task, "New below old").parent(id("old-1"));
    store.create(&Actor::Slayer, new, t(24)).map_err(said)?;
    Ok(())
}

/// A bead that was closed three years before is what the tool's clean takes
/// away when nobody tells it not to.
fn clean(tool: &Tool, store: &mut BdStore) -> Step {
    let id: BeadId = "old-3".parse().expect("a bead id");
    let done = OldBead {
        closed: true,
        ..OldBead::new(id.clone(), BeadKind::Task, "Old, done long ago")
    };
    let long_ago = Timestamp::from_unix_millis(1_700_000_000_000);
    let came = store.adopt(&[done], long_ago).map_err(said)?;
    if let Some(why) = came.not_cleaned {
        return Err(format!("the store was not cleaned: {why}"));
    }
    let again = BdStore::open(tool, store.dir()).map_err(said)?;
    let held = again.show(&id).map_err(said)?;
    must(
        held.state == BeadState::Closed,
        "the bead closed long ago is not closed",
    )
}

fn journal(tool: &Tool, store: &BdStore) -> Step {
    let changes = store.changes_since(ChangeSeq(0)).map_err(said)?;
    let [.., before, last] = changes.as_slice() else {
        return Err("the journal holds no changes".to_owned());
    };
    let after = store.changes_since(before.seq).map_err(said)?;
    must(
        after.as_slice() == std::slice::from_ref(last),
        "the changes after a cursor are not the ones after it",
    )?;
    must(
        store.changes_since(last.seq).map_err(said)?.is_empty(),
        "there are changes after the last one",
    )?;
    let again = BdStore::open(tool, store.dir()).map_err(said)?;
    must(
        again.changes_since(ChangeSeq(0)).map_err(said)? == changes,
        "the store opened again reads another journal",
    )?;
    let filter = BeadFilter::default();
    must(
        again.list(&filter).map_err(said)? == store.list(&filter).map_err(said)?,
        "the store opened again reads other beads",
    )
}

fn backup(tool: &Tool, store: &BdStore, project: &ProjectKey, dir: &Path) -> Step {
    let copy = dir.join("backup");
    store.backup(&copy).map_err(said)?;
    let restored = BdStore::restore(tool, &dir.join("restored/beads"), project, &copy);
    same_work(store, &restored.map_err(said)?)
}

/// The beads and the journal of a store at one moment.
#[derive(Debug)]
struct Work {
    beads: Vec<Bead>,
    journal: Vec<Change>,
}

fn work_of(store: &BdStore) -> Step<Work> {
    Ok(Work {
        beads: store.list(&BeadFilter::default()).map_err(said)?,
        journal: store.changes_since(ChangeSeq(0)).map_err(said)?,
    })
}

/// Whether a store holds this work and nothing else.
fn holds(store: &BdStore, work: &Work) -> Step {
    let held = work_of(store)?;
    must(held.beads == work.beads, "the store holds other beads")?;
    must(
        held.journal == work.journal,
        "the store holds another journal",
    )
}

/// Whether two stores hold the same beads and the same journal.
pub(crate) fn same_work(store: &BdStore, other: &BdStore) -> Step {
    holds(other, &work_of(store)?)
}

// The backup before a change of the tool.

/// The backups of every Project's work store, made with the `bd` in use.
///
/// ```text
/// <backups>/<number>/<project>/     what `bd backup` wrote for one store
/// ```
///
/// A backup counts once it was restored into a throwaway directory and
/// the store made there holds the same beads and the same journal as the
/// store it was made of. Nothing may be written between the two steps.
///
/// The daemon uses it as `Copies`, one Project at a time, and has
/// `maykr_daemon::Backups` name, keep and ship what comes of it. As a
/// `Backup` of its own it names its copies by number and keeps them all.
#[derive(Debug)]
pub struct StoreBackups {
    release: BdRelease,
    site: Site,
    stores: PathBuf,
    backups: PathBuf,
    /// The tool the stores are opened with while no version is in use at
    /// the site.
    unmanaged: Option<Tool>,
    /// The copy that is being made, between two pieces of it.
    copying: Option<Copying>,
}

/// A copy that was made and is not proven yet.
#[derive(Debug)]
struct Copying {
    project: ProjectKey,
    to: PathBuf,
    /// What the store held when the copy was made.
    work: Work,
    /// The directory of the throwaway store.
    scratch: PathBuf,
    /// The tool the copy was made with.
    tool: Tool,
    next: Next,
}

#[derive(Debug, Clone, Copy)]
enum Next {
    MakeRoom,
    Fill,
    Compare,
}

fn not_made(reason: impl Into<String>) -> BackupError {
    BackupError::Failed {
        reason: reason.into(),
    }
}

impl StoreBackups {
    /// Where the backup of that name lies.
    pub fn dir(&self, backup: &str) -> PathBuf {
        self.backups.join(backup)
    }

    /// The same, made with this tool while no version is in use at the
    /// site: the one the daemon opens the stores with then.
    #[must_use]
    pub fn or_with(mut self, tool: Tool) -> Self {
        self.unmanaged = Some(tool);
        self
    }

    fn tool(&self) -> Result<Tool, String> {
        match self.release.tool_in_use(&self.site) {
            Ok(Some(tool)) => Ok(tool),
            Ok(None) => self
                .unmanaged
                .clone()
                .ok_or_else(|| "no version of the tool is in use to make it with".to_owned()),
            Err(error) => Err(error.to_string()),
        }
    }

    /// The Projects that have a work store, by name, sorted.
    fn projects(&self) -> Result<Vec<ProjectKey>, String> {
        let entries = match std::fs::read_dir(&self.stores) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(format!("{:?} cannot be read: {error}", self.stores)),
        };
        let mut found = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|error| format!("{:?}: {error}", self.stores))?;
            if !is_store(&entry.path().join("beads")) {
                continue;
            }
            let name = entry.file_name();
            let key = name.to_string_lossy().parse();
            found.push(key.map_err(|error| format!("{name:?} is no project: {error}"))?);
        }
        found.sort();
        Ok(found)
    }

    /// Lets go of a copy nobody goes on with.
    fn let_go(&mut self) {
        if let Some(copying) = self.copying.take() {
            let _ = std::fs::remove_dir_all(&copying.scratch);
        }
    }

    fn store_dir(&self, project: &ProjectKey) -> PathBuf {
        self.stores.join(project.as_str()).join("beads")
    }

    /// The name of the next backup: one more than the highest there is.
    fn next_name(&self) -> String {
        let entries = std::fs::read_dir(&self.backups).into_iter().flatten();
        let numbers = entries
            .flatten()
            .filter_map(|entry| entry.file_name().to_string_lossy().parse::<u32>().ok());
        format!("{:04}", numbers.max().unwrap_or(0) + 1)
    }
}

impl Copies for StoreBackups {
    fn projects(&self) -> Result<Vec<ProjectKey>, String> {
        Self::projects(self)
    }

    fn copy(&mut self, project: &ProjectKey, to: &Path) -> Result<(), String> {
        self.let_go();
        while !self.copy_piece(project, to)? {}
        Ok(())
    }

    /// Four pieces: the copy, the throwaway store it is restored into (that
    /// one call of the tool takes longer than all others together), the
    /// restore, and the look whether it holds the work. That is the work
    /// as it was when the copy was made: it is read in the same piece.
    fn copy_piece(&mut self, project: &ProjectKey, to: &Path) -> Result<bool, String> {
        let going = self.copying.take();
        let Some(mut copying) = going.filter(|it| it.project == *project && it.to == to) else {
            self.let_go();
            let tool = self.tool()?;
            let store = BdStore::open(&tool, &self.store_dir(project)).map_err(said)?;
            store.backup(to).map_err(said)?;
            self.copying = Some(Copying {
                project: project.clone(),
                to: to.to_owned(),
                work: work_of(&store)?,
                scratch: self.release.throwaway("restore"),
                tool,
                next: Next::MakeRoom,
            });
            return Ok(false);
        };
        let dir = copying.scratch.join("beads");
        let tool = &copying.tool;
        let done = match copying.next {
            Next::MakeRoom => {
                copying.next = Next::Fill;
                BdStore::make_room(tool, &dir, project, to).map_err(said)
            }
            Next::Fill => {
                copying.next = Next::Compare;
                BdStore::fill(tool, &dir, project, to).map_err(said)
            }
            Next::Compare => {
                let restored = BdStore::open(tool, &dir).map_err(said);
                let same = restored.and_then(|restored| holds(&restored, &copying.work));
                let _ = std::fs::remove_dir_all(&copying.scratch);
                return same.map(|()| true);
            }
        };
        if done.is_err() {
            let _ = std::fs::remove_dir_all(&copying.scratch);
        } else {
            self.copying = Some(copying);
        }
        done.map(|()| false)
    }
}

impl Backup for StoreBackups {
    fn take(&mut self) -> Result<String, BackupError> {
        let tool = self.tool().map_err(not_made)?;
        let projects = self.projects().map_err(not_made)?;
        let name = self.next_name();
        let dir = self.dir(&name);
        std::fs::create_dir_all(&dir)
            .map_err(|error| not_made(format!("{dir:?} cannot be made: {error}")))?;
        for project in &projects {
            let store = BdStore::open(&tool, &self.store_dir(project));
            let store = store.map_err(|error| not_made(error.to_string()))?;
            store
                .backup(&dir.join(project.as_str()))
                .map_err(|error| not_made(error.to_string()))?;
        }
        Ok(name)
    }

    fn verify(&self, backup: &str) -> Result<(), BackupError> {
        let refused = |reason: String| BackupError::NotRestorable {
            backup: backup.to_owned(),
            reason,
        };
        let plain = !backup.is_empty() && backup.chars().all(|c| c.is_ascii_digit());
        let dir = self.dir(backup);
        if !plain || !dir.is_dir() {
            return Err(refused("there is no such backup".to_owned()));
        }
        let tool = self.tool().map_err(refused)?;
        let projects = self.projects().map_err(refused)?;
        let scratch = self.release.throwaway("restore");
        let restore = || -> Result<(), String> {
            for project in &projects {
                let from = dir.join(project.as_str());
                if !from.is_dir() {
                    return Err(format!("it holds nothing of project {project}"));
                }
                let live = BdStore::open(&tool, &self.store_dir(project)).map_err(said)?;
                let to = scratch.join(project.as_str()).join("beads");
                let restored = BdStore::restore(&tool, &to, project, &from).map_err(said)?;
                same_work(&live, &restored).map_err(|why| format!("project {project}: {why}"))?;
            }
            Ok(())
        };
        let done = restore();
        let _ = std::fs::remove_dir_all(&scratch);
        done.map_err(refused)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn on(os: Os, arch: Arch) -> Platform {
        Platform { os, arch }
    }

    fn release() -> BdRelease {
        BdRelease::new(
            "/var/lib/maykr/tools/.bd-home",
            "/var/lib/maykr/tools/.scratch",
        )
    }

    #[test]
    fn the_archive_of_a_version_is_named_by_platform_as_the_release_host_names_it() {
        for (platform, name) in [
            (on(Os::Linux, Arch::X64), "beads_1.4.2_linux_amd64.tar.gz"),
            (on(Os::Linux, Arch::Arm64), "beads_1.4.2_linux_arm64.tar.gz"),
            (
                on(Os::MacOs, Arch::Arm64),
                "beads_1.4.2_darwin_arm64.tar.gz",
            ),
            (on(Os::MacOs, Arch::X64), "beads_1.4.2_darwin_amd64.tar.gz"),
        ] {
            assert_eq!(archive_name("1.4.2", platform), name);
        }
    }

    #[test]
    fn the_archive_and_its_checksums_lie_under_the_tag_of_the_version() {
        let version: ToolVersion = "1.4.2".parse().unwrap();
        let archive = release().archive(&version, on(Os::Linux, Arch::Arm64));
        assert_eq!(
            archive,
            Ok(Download {
                url: "https://github.com/gastownhall/beads/releases/download/v1.4.2/beads_1.4.2_linux_arm64.tar.gz"
                    .to_owned(),
                file: "beads_1.4.2_linux_arm64.tar.gz".to_owned(),
            })
        );
        assert_eq!(
            release().checksums(&version),
            "https://github.com/gastownhall/beads/releases/download/v1.4.2/checksums.txt"
        );
        // A mirror holds the same two files under the same names.
        let mirror = release().from_mirror("file:///srv/mirror/beads/");
        assert_eq!(
            mirror.checksums(&version),
            "file:///srv/mirror/beads/v1.4.2/checksums.txt"
        );
    }

    #[test]
    fn the_adapter_offers_the_newest_version_it_accepts_and_no_other() {
        let newest = ACCEPTED_VERSIONS.last().unwrap();
        assert_eq!(release().offered().as_str(), *newest);
        let next = release().accepting(&["1.4.2", "1.5.0"]);
        assert_eq!(next.offered().as_str(), "1.5.0");
    }

    #[test]
    fn the_version_is_read_from_what_the_tool_says() {
        let said = "bd version 1.4.2 (581c4b783: 581c4b783230)\n";
        assert_eq!(read_version(said).as_deref(), Some("1.4.2"));
        assert_eq!(read_version("bd version\n"), None);
        assert_eq!(read_version("beads 1.4.2\n"), None);
        assert_eq!(read_version(""), None);
    }

    #[test]
    fn usage_metrics_are_off_in_the_call_that_asks_for_the_version_too() {
        let call = release().version_call("/var/lib/maykr/tools/bd/1.4.2/bd");
        assert_eq!(call.program, "/var/lib/maykr/tools/bd/1.4.2/bd");
        assert_eq!(call.args, ["version"]);
        let metrics = call.env.get("BD_DISABLE_METRICS");
        assert_eq!(metrics.map(String::as_str), Some("1"));
    }
}
