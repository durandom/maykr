//! The tool manager: the rules by which a tool an adapter drives is taken
//! into use.
//!
//! - A version is taken into use only after its check passed.
//! - No verb here removes a version: the one before stays on disk.
//! - Nothing is changed while a Session runs, or while an Arena cannot be
//!   asked whether one does. Unknown stops.
//! - Before the tool that holds the work is changed, the work is copied,
//!   and the copy is restored once to prove it.
//! - The order for that tool: no Session runs, the version is fetched and
//!   passes its check, the work is backed up, still no Session runs, all of
//!   the work is opened with the new version and found the same, and as the
//!   last step the version is taken into use. If any step fails, the
//!   version before and the work as it was stay in use.
//! - Where the daemon cannot install a tool, it says what a person must
//!   do, and still tells which version is in use and whether it passes.
//!
//! An upgrade takes minutes, and requests wait for whatever the daemon has
//! in hand. So it is done in pieces (`Upgrading`): one step, one part of an
//! install, one Project's backup or one Project's store at a time, with a
//! look at the requests in between. While it goes on the work is not written to (`Closed`), and it
//! stays all or nothing: the pieces are those a crash may come between.
//!
//! These are code, not configuration. The manager is plain code over the
//! facades and does no IO of its own; whatever a tool is, is behind
//! `maykr_core::Tool`.

use std::collections::VecDeque;

use maykr_core::{
    ArenaName, Backup, CheckCase, CheckReport, Installed, Mux, SummonId, Tool, ToolError, ToolName,
    ToolVersion, Wanted,
};
use thiserror::Error;

/// One tool on one Arena, as the manager holds it.
pub struct ManagedTool {
    pub name: ToolName,
    /// The Arena the tool lives on.
    pub arena: ArenaName,
    pub tool: Box<dyn Tool>,
    /// The backup of the work, for the tool that holds the work. `None`
    /// for every other tool.
    pub backup: Option<Box<dyn Backup>>,
}

impl std::fmt::Debug for ManagedTool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ManagedTool")
            .field("name", &self.name)
            .field("arena", &self.arena)
            .field("holds_work", &self.backup.is_some())
            .finish_non_exhaustive()
    }
}

/// The work a tool holds, as the daemon has it open with that tool. It is
/// opened anew with every version that is taken into use, and it goes back
/// with the tool when a step fails.
pub trait HeldWork {
    /// Whether there is any work yet.
    fn any(&self) -> Result<bool, String>;

    /// Opens all of the work with a version that is on disk and not in use
    /// yet, finds it the same as before, and puts it in place. `None`: with
    /// the version before the one in use. Until `settle` the work as it was
    /// is kept beside it. When this fails, the work is as it was.
    fn prepare(&mut self, version: Option<&ToolVersion>) -> Result<(), String>;

    /// The same in pieces: does one and says whether it was the last. The
    /// caller sees to it that the work is not written to from the first
    /// piece on. Where nothing says otherwise there is one piece.
    fn prepare_piece(&mut self, version: Option<&ToolVersion>) -> Result<bool, String> {
        self.prepare(version).map(|()| true)
    }

    /// Whether the work is between two versions, between two pieces: what
    /// lies in place is not opened with it any more.
    fn in_between(&self) -> bool {
        false
    }

    /// The version is in use: the daemon goes on with the work as it was
    /// opened with it.
    fn settle(&mut self);

    /// The version was not taken into use: puts the work as it was back.
    fn undo(&mut self) -> Result<(), String>;
}

/// A session that runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Running {
    pub arena: ArenaName,
    pub session: SummonId,
}

/// Who runs now, on every Arena of the factory.
pub trait Sessions {
    /// The sessions that run. When an Arena cannot be asked, the answer
    /// is the reason: a session may run there.
    fn running(&self) -> Result<Vec<Running>, String>;
}

/// The sessions a mux knows on a list of Arenas.
#[derive(Debug)]
pub struct MuxSessions<'a, M> {
    mux: &'a M,
    arenas: Vec<ArenaName>,
}

impl<'a, M: Mux> MuxSessions<'a, M> {
    pub fn new(mux: &'a M, arenas: impl IntoIterator<Item = ArenaName>) -> Self {
        Self {
            mux,
            arenas: arenas.into_iter().collect(),
        }
    }
}

impl<M: Mux> Sessions for MuxSessions<'_, M> {
    fn running(&self) -> Result<Vec<Running>, String> {
        let mut running = Vec::new();
        for arena in &self.arenas {
            let sessions = self.mux.list(arena).map_err(|error| error.to_string())?;
            running.extend(sessions.into_iter().filter(|s| s.running).map(|s| Running {
                arena: arena.clone(),
                session: s.id,
            }));
        }
        Ok(running)
    }
}

/// How a tool stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolState {
    /// The version in use is the one that could be installed.
    UpToDate,
    /// Another version could be installed, or only "the newest" is known.
    Behind,
    /// No version is in use.
    NotInUse,
    /// The tool could not be asked, or what is there is not what was
    /// taken into use.
    Unknown,
}

impl ToolState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UpToDate => "up_to_date",
            Self::Behind => "behind",
            Self::NotInUse => "not_in_use",
            Self::Unknown => "unknown",
        }
    }
}

/// What is known about one tool on one Arena.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolStatus {
    pub name: ToolName,
    pub arena: ArenaName,
    pub in_use: Option<ToolVersion>,
    /// What could be installed. `None` when the tool could not say.
    pub available: Option<Wanted>,
    pub state: ToolState,
    /// Why something is not known.
    pub problem: Option<String>,
}

/// What the check of the version in use found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCheck {
    pub name: ToolName,
    pub arena: ArenaName,
    /// The version that was checked: the one in use.
    pub version: Option<ToolVersion>,
    pub report: Option<CheckReport>,
    /// Why there is no report.
    pub problem: Option<String>,
}

impl ToolCheck {
    /// Whether the version in use passed. No report is no pass.
    pub fn passed(&self) -> bool {
        self.report.as_ref().is_some_and(CheckReport::passed)
    }
}

/// What came of an upgrade or of going back. Only `Upgraded` and
/// `RolledBack` changed what is in use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Upgrade {
    /// The version in use is the one that could be installed.
    UpToDate { version: ToolVersion },
    /// `to` passed its check and is in use now. `from` stays on disk.
    Upgraded {
        from: Option<ToolVersion>,
        to: ToolVersion,
        /// The backup of the work that was made and restored before.
        backup: Option<String>,
    },
    /// The version before is in use again. `from` stays on disk.
    RolledBack {
        from: ToolVersion,
        to: ToolVersion,
        backup: Option<String>,
    },
    /// The version is on disk and failed its check. It was not taken into
    /// use.
    CheckFailed {
        version: ToolVersion,
        failed: Vec<CheckCase>,
        in_use: Option<ToolVersion>,
    },
    /// Sessions run. Nothing was changed.
    SessionsRunning { sessions: Vec<Running> },
    /// Whether a session runs could not be told. Nothing was changed.
    SessionsUnknown { reason: String },
    /// The daemon cannot install this tool here. Nothing was changed.
    NeedsHuman { human: String },
    /// The work could not be copied, or the copy did not restore. Nothing
    /// was changed.
    BackupFailed { reason: String },
    /// A step failed. Nothing was taken into use.
    Failed { step: &'static str, reason: String },
}

impl Upgrade {
    /// The outcome in one word, for a caller that reads no prose.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::UpToDate { .. } => "up_to_date",
            Self::Upgraded { .. } => "upgraded",
            Self::RolledBack { .. } => "rolled_back",
            Self::CheckFailed { .. } => "check_failed",
            Self::SessionsRunning { .. } => "sessions_running",
            Self::SessionsUnknown { .. } => "sessions_unknown",
            Self::NeedsHuman { .. } => "needs_human",
            Self::BackupFailed { .. } => "backup_failed",
            Self::Failed { .. } => "failed",
        }
    }

    /// Whether the tool is as it should be after this: up to date, or
    /// changed as asked.
    pub const fn good(&self) -> bool {
        matches!(
            self,
            Self::UpToDate { .. } | Self::Upgraded { .. } | Self::RolledBack { .. }
        )
    }
}

/// What came of an upgrade of one tool on one Arena.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolUpgrade {
    pub name: ToolName,
    pub arena: ArenaName,
    pub outcome: Upgrade,
}

/// The manager has no tool of that name, or none on the Arena named.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{}", no_such(.name, .arena.as_ref()))]
pub struct NoSuchTool {
    pub name: ToolName,
    pub arena: Option<ArenaName>,
}

fn no_such(name: &ToolName, arena: Option<&ArenaName>) -> String {
    match arena {
        Some(arena) => format!("the daemon manages no tool {name} on the arena {arena}"),
        None => format!("the daemon manages no tool {name}"),
    }
}

/// Where the upgrade of one tool on one Arena stands: what comes next.
#[derive(Debug)]
enum At {
    Begin,
    Install {
        now: InUse,
        wanted: Wanted,
    },
    Check {
        now: InUse,
        version: ToolVersion,
    },
    Backup {
        now: InUse,
        version: ToolVersion,
    },
    Reopen {
        now: InUse,
        version: ToolVersion,
        backup: Option<String>,
    },
    Over(Upgrade),
}

/// An upgrade that is under way, in pieces. Dropped before its end it has
/// changed nothing that `HeldWork` does not put right at the next start.
#[derive(Debug)]
pub struct Upgrading {
    name: ToolName,
    /// The tools that are left, by their place; the first is in hand.
    left: VecDeque<usize>,
    at: At,
    done: Vec<ToolUpgrade>,
}

impl Upgrading {
    pub const fn name(&self) -> &ToolName {
        &self.name
    }

    /// What came of it, one entry per Arena.
    pub fn into_done(self) -> Vec<ToolUpgrade> {
        self.done
    }

    /// What is done next, in one word.
    pub const fn next(&self) -> &'static str {
        match self.at {
            At::Begin => "begin",
            At::Install { .. } => "install",
            At::Check { .. } => "check",
            At::Backup { .. } => "backup",
            At::Reopen { .. } => "reopen",
            At::Over(_) => "over",
        }
    }
}

/// What must not be asked of the work between two pieces of an upgrade.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Closed {
    Nothing,
    /// Copies of the work are being made: what is written now would be
    /// lost with the store it is written to.
    Writes,
    /// The stores are moving.
    Everything,
}

/// Every tool the daemon manages.
#[derive(Default)]
pub struct Tools {
    tools: Vec<ManagedTool>,
    /// The work that is opened with a tool, by the name of the tool.
    held: Vec<(ToolName, Box<dyn HeldWork>)>,
}

impl std::fmt::Debug for Tools {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let held: Vec<&ToolName> = self.held.iter().map(|(name, _)| name).collect();
        f.debug_struct("Tools")
            .field("tools", &self.tools)
            .field("held", &held)
            .finish()
    }
}

/// What `installed` gave, read for the manager: the version in use when
/// it can be trusted, and whether anything was ever taken into use.
#[derive(Debug)]
struct InUse {
    version: Option<ToolVersion>,
    /// A version was taken into use once, trusted or not: there may be
    /// work that was written with it.
    ever: bool,
}

fn in_use(tool: &dyn Tool) -> Result<InUse, ToolError> {
    match tool.installed() {
        Ok(version) => Ok(InUse {
            ever: version.is_some(),
            version,
        }),
        // What is there is not what was checked: nothing in use is
        // trusted, and the way forward is to check what is there.
        Err(ToolError::Drifted { .. }) => Ok(InUse {
            version: None,
            ever: true,
        }),
        Err(error) => Err(error),
    }
}

fn stopped(sessions: &dyn Sessions) -> Option<Upgrade> {
    match sessions.running() {
        Ok(running) if running.is_empty() => None,
        Ok(running) => Some(Upgrade::SessionsRunning { sessions: running }),
        Err(reason) => Some(Upgrade::SessionsUnknown { reason }),
    }
}

/// Copies the work and restores the copy once. The name of the backup, or
/// why there is none.
fn backed_up(backup: &mut dyn Backup) -> Result<String, Upgrade> {
    let failed = |error: maykr_core::BackupError| Upgrade::BackupFailed {
        reason: error.to_string(),
    };
    let name = backup.take().map_err(failed)?;
    backup.verify(&name).map_err(failed)?;
    Ok(name)
}

fn failed(step: &'static str, error: &ToolError) -> Upgrade {
    not_done(step, error.to_string())
}

const fn not_done(step: &'static str, reason: String) -> Upgrade {
    Upgrade::Failed { step, reason }
}

/// The work a tool holds, if it holds any.
type Held<'a> = Option<&'a mut Box<dyn HeldWork>>;

/// Opens the work with a version, takes the version into use with
/// `switch`, and goes on with both; or goes on with neither.
fn switched<T>(
    mut work: Held<'_>,
    version: Option<&ToolVersion>,
    step: &'static str,
    switch: impl FnOnce() -> Result<T, ToolError>,
) -> Result<T, Upgrade> {
    if let Some(work) = &mut work {
        work.prepare(version)
            .map_err(|reason| not_done("reopen", reason))?;
    }
    taken(work, step, switch)
}

/// The work is open with the new version: takes the version into use with
/// `switch`, and the work with it. The switch is one step and the last one
/// that can fail: before it the old version is in use, after it the new one
/// is, and the work fits the one in use.
fn taken<T>(
    work: Held<'_>,
    step: &'static str,
    switch: impl FnOnce() -> Result<T, ToolError>,
) -> Result<T, Upgrade> {
    let Some(work) = work else {
        return switch().map_err(|error| failed(step, &error));
    };
    match switch() {
        Ok(done) => {
            work.settle();
            Ok(done)
        }
        Err(error) => Err(match work.undo() {
            Ok(()) => failed(step, &error),
            Err(also) => not_done(
                step,
                format!(
                    "{error}; and the work as it was could not be put back: {also}. The daemon \
                     does that when it is started again"
                ),
            ),
        }),
    }
}

impl ManagedTool {
    fn status(&self) -> ToolStatus {
        let mut status = ToolStatus {
            name: self.name.clone(),
            arena: self.arena.clone(),
            in_use: None,
            available: None,
            state: ToolState::Unknown,
            problem: None,
        };
        let installed = self.tool.installed();
        match &installed {
            Ok(version) => status.in_use.clone_from(version),
            Err(error) => status.problem = Some(error.to_string()),
        }
        match self.tool.available() {
            Ok(wanted) => status.available = Some(wanted),
            Err(error) => {
                status.problem.get_or_insert(error.to_string());
            }
        }
        status.state = match (&installed, &status.available) {
            (Err(_), _) | (_, None) => ToolState::Unknown,
            (Ok(None), _) => ToolState::NotInUse,
            (Ok(Some(version)), Some(Wanted::Version(offered))) if version == offered => {
                ToolState::UpToDate
            }
            (Ok(Some(_)), Some(_)) => ToolState::Behind,
        };
        status
    }

    fn check(&self) -> ToolCheck {
        let mut checked = ToolCheck {
            name: self.name.clone(),
            arena: self.arena.clone(),
            version: None,
            report: None,
            problem: None,
        };
        match self.tool.installed() {
            Ok(Some(version)) => {
                match self.tool.check(&version) {
                    Ok(report) => checked.report = Some(report),
                    Err(error) => checked.problem = Some(error.to_string()),
                }
                checked.version = Some(version);
            }
            Ok(None) => checked.problem = Some("no version is in use".to_owned()),
            Err(error) => checked.problem = Some(error.to_string()),
        }
        checked
    }

    /// Does one piece of the upgrade and says where it stands then.
    fn piece(&mut self, at: At, sessions: &dyn Sessions, work: Held<'_>) -> At {
        match at {
            At::Begin => self.begin(sessions),
            At::Install { now, wanted } => match self.tool.install_piece(&wanted) {
                Ok(None) => At::Install { now, wanted },
                Ok(Some(Installed::New(version) | Installed::AlreadyThere(version))) => {
                    if now.version.as_ref() == Some(&version) {
                        return At::Over(Upgrade::UpToDate { version });
                    }
                    At::Check { now, version }
                }
                Ok(Some(Installed::NotPossible { human })) => {
                    At::Over(Upgrade::NeedsHuman { human })
                }
                Err(error) => At::Over(failed("install", &error)),
            },
            At::Check { now, version } => {
                self.checked(now, version, sessions, work.as_ref().map(|work| &***work))
            }
            At::Backup { now, version } => {
                let Some(backup) = &mut self.backup else {
                    return self.ready(now, version, None, sessions);
                };
                let failed = |error: maykr_core::BackupError| {
                    At::Over(Upgrade::BackupFailed {
                        reason: error.to_string(),
                    })
                };
                match backup.take_piece() {
                    Ok(None) => At::Backup { now, version },
                    Ok(Some(name)) => match backup.verify(&name) {
                        Ok(()) => self.ready(now, version, Some(name), sessions),
                        Err(error) => failed(error),
                    },
                    Err(error) => failed(error),
                }
            }
            At::Reopen {
                now,
                version,
                backup,
            } => {
                let mut work = work;
                if let Some(work) = &mut work {
                    match work.prepare_piece(Some(&version)) {
                        Ok(true) => {}
                        Ok(false) => {
                            return At::Reopen {
                                now,
                                version,
                                backup,
                            };
                        }
                        Err(reason) => return At::Over(not_done("reopen", reason)),
                    }
                }
                let tool = &mut self.tool;
                At::Over(match taken(work, "activate", || tool.activate(&version)) {
                    Ok(()) => Upgrade::Upgraded {
                        from: now.version,
                        to: version,
                        backup,
                    },
                    Err(outcome) => outcome,
                })
            }
            At::Over(outcome) => At::Over(outcome),
        }
    }

    fn begin(&self, sessions: &dyn Sessions) -> At {
        let now = match in_use(&*self.tool) {
            Ok(now) => now,
            Err(error) => return At::Over(failed("installed", &error)),
        };
        let wanted = match self.tool.available() {
            Ok(wanted) => wanted,
            Err(error) => return At::Over(failed("available", &error)),
        };
        if let (Some(version), Wanted::Version(offered)) = (&now.version, &wanted)
            && version == offered
        {
            return At::Over(Upgrade::UpToDate {
                version: version.clone(),
            });
        }
        // Before anything is fetched: an installer may touch what a
        // session uses.
        match stopped(sessions) {
            Some(stop) => At::Over(stop),
            None => At::Install { now, wanted },
        }
    }

    fn checked(
        &self,
        now: InUse,
        version: ToolVersion,
        sessions: &dyn Sessions,
        work: Option<&dyn HeldWork>,
    ) -> At {
        // The rule: no version is taken into use unless its check passed.
        let report = match self.tool.check(&version) {
            Ok(report) => report,
            Err(error) => return At::Over(failed("check", &error)),
        };
        if !report.passed() {
            return At::Over(Upgrade::CheckFailed {
                version,
                failed: report.failures(),
                in_use: now.version,
            });
        }
        // The rule: the work is copied, and the copy restored once,
        // before the tool that holds it is changed. Where no version was
        // ever in use there is no work yet, unless it was made with a
        // tool from elsewhere: then whoever holds it says so.
        let any = match work.map(|work| work.any()) {
            None => false,
            Some(Ok(any)) => any,
            Some(Err(reason)) => return At::Over(not_done("reopen", reason)),
        };
        if self.backup.is_some() && (now.ever || any) {
            return At::Backup { now, version };
        }
        self.ready(now, version, None, sessions)
    }

    /// Everything is there for the switch. Fetching, checking and copying
    /// took their time: whether a session runs is asked again.
    fn ready(
        &self,
        now: InUse,
        version: ToolVersion,
        backup: Option<String>,
        sessions: &dyn Sessions,
    ) -> At {
        match stopped(sessions) {
            Some(stop) => At::Over(stop),
            None => At::Reopen {
                now,
                version,
                backup,
            },
        }
    }

    fn rollback(&mut self, sessions: &dyn Sessions, work: Held<'_>) -> Upgrade {
        let from = match self.tool.installed() {
            Ok(Some(version)) => version,
            Ok(None) => return failed("rollback", &ToolError::NoPrevious),
            Err(error) => return failed("installed", &error),
        };
        if let Some(stop) = stopped(sessions) {
            return stop;
        }
        let backup = match &mut self.backup {
            Some(backup) => match backed_up(&mut **backup) {
                Ok(name) => Some(name),
                Err(outcome) => return outcome,
            },
            None => None,
        };
        let tool = &mut self.tool;
        match switched(work, None, "rollback", || tool.rollback()) {
            Ok(to) => Upgrade::RolledBack { from, to, backup },
            Err(outcome) => outcome,
        }
    }
}

impl Tools {
    /// A manager without tools.
    pub fn new() -> Self {
        Self::default()
    }

    /// The same manager with one more tool.
    #[must_use]
    pub fn with(mut self, tool: ManagedTool) -> Self {
        self.tools.push(tool);
        self
    }

    /// The same manager, which opens this work anew with every version of
    /// the tool of that name before it takes the version into use.
    #[must_use]
    pub fn holding(mut self, name: ToolName, work: Box<dyn HeldWork>) -> Self {
        self.held.retain(|(held, _)| *held != name);
        self.held.push((name, work));
        self
    }

    fn work<'a>(held: &'a mut [(ToolName, Box<dyn HeldWork>)], name: &ToolName) -> Held<'a> {
        let mut named = held.iter_mut().filter(|(held, _)| held == name);
        named.next().map(|(_, work)| work)
    }

    /// The tools of a name, on one Arena or on all.
    fn named<'a>(
        tools: &'a mut [ManagedTool],
        name: &ToolName,
        arena: Option<&ArenaName>,
    ) -> Result<Vec<&'a mut ManagedTool>, NoSuchTool> {
        let meant = |tool: &&mut ManagedTool| {
            tool.name == *name && arena.is_none_or(|arena| tool.arena == *arena)
        };
        let found: Vec<&mut ManagedTool> = tools.iter_mut().filter(meant).collect();
        if found.is_empty() {
            return Err(NoSuchTool {
                name: name.clone(),
                arena: arena.cloned(),
            });
        }
        Ok(found)
    }

    /// The Arenas an upgrade is about, those that are done included.
    pub fn concerned(&self, upgrading: &Upgrading) -> Vec<ArenaName> {
        let done = upgrading.done.iter().map(|done| &done.arena);
        let left = upgrading.left.iter().filter_map(|at| self.tools.get(*at));
        done.chain(left.map(|tool| &tool.arena)).cloned().collect()
    }

    /// What is known about every tool, in the order they were added.
    /// Nothing is installed and nothing is checked.
    pub fn list(&self) -> Vec<ToolStatus> {
        self.tools.iter().map(ManagedTool::status).collect()
    }

    /// Runs the check of the version in use, for a tool on one Arena or
    /// on every Arena that has it. Nothing is changed.
    pub fn check(
        &self,
        name: &ToolName,
        arena: Option<&ArenaName>,
    ) -> Result<Vec<ToolCheck>, NoSuchTool> {
        let meant = |tool: &&ManagedTool| {
            tool.name == *name && arena.is_none_or(|arena| tool.arena == *arena)
        };
        let found: Vec<ToolCheck> = self
            .tools
            .iter()
            .filter(meant)
            .map(ManagedTool::check)
            .collect();
        if found.is_empty() {
            return Err(NoSuchTool {
                name: name.clone(),
                arena: arena.cloned(),
            });
        }
        Ok(found)
    }

    /// Brings a tool to the version that could be installed, on one Arena
    /// or on every Arena that has it, by the rules at the head of this
    /// file. Every outcome says what was done; most say that nothing was.
    pub fn upgrade(
        &mut self,
        name: &ToolName,
        arena: Option<&ArenaName>,
        sessions: &dyn Sessions,
    ) -> Result<Vec<ToolUpgrade>, NoSuchTool> {
        let mut upgrading = self.begin(name, arena)?;
        while !self.go_on(&mut upgrading, sessions) {}
        Ok(upgrading.done)
    }

    /// Begins the same upgrade in pieces. Nothing is done yet.
    pub fn begin(
        &self,
        name: &ToolName,
        arena: Option<&ArenaName>,
    ) -> Result<Upgrading, NoSuchTool> {
        let meant = |tool: &ManagedTool| {
            tool.name == *name && arena.is_none_or(|arena| tool.arena == *arena)
        };
        let tools = self.tools.iter().enumerate();
        let left: VecDeque<usize> = tools
            .filter(|(_, tool)| meant(tool))
            .map(|(at, _)| at)
            .collect();
        if left.is_empty() {
            return Err(NoSuchTool {
                name: name.clone(),
                arena: arena.cloned(),
            });
        }
        Ok(Upgrading {
            name: name.clone(),
            left,
            at: At::Begin,
            done: Vec::new(),
        })
    }

    /// Does one piece of an upgrade. Says whether it was the last.
    pub fn go_on(&mut self, upgrading: &mut Upgrading, sessions: &dyn Sessions) -> bool {
        let first = upgrading.left.front().copied();
        let Some(tool) = first.and_then(|at| self.tools.get_mut(at)) else {
            return true;
        };
        let at = std::mem::replace(&mut upgrading.at, At::Begin);
        let work = Self::work(&mut self.held, &upgrading.name);
        match tool.piece(at, sessions, work) {
            At::Over(outcome) => {
                upgrading.done.push(ToolUpgrade {
                    name: tool.name.clone(),
                    arena: tool.arena.clone(),
                    outcome,
                });
                upgrading.left.pop_front();
            }
            at => upgrading.at = at,
        }
        upgrading.left.is_empty()
    }

    /// What of the work is closed between two pieces of an upgrade.
    pub fn closed(&self, upgrading: &Upgrading) -> Closed {
        let mut held = self.held.iter().filter(|(name, _)| *name == upgrading.name);
        if held.any(|(_, work)| work.in_between()) {
            return Closed::Everything;
        }
        match upgrading.at {
            At::Backup { .. } | At::Reopen { .. } => Closed::Writes,
            _ => Closed::Nothing,
        }
    }

    /// Takes the version before the one in use into use again, by the
    /// same rules: no session runs, and the work is copied first.
    pub fn rollback(
        &mut self,
        name: &ToolName,
        arena: Option<&ArenaName>,
        sessions: &dyn Sessions,
    ) -> Result<Vec<ToolUpgrade>, NoSuchTool> {
        let found = Self::named(&mut self.tools, name, arena)?;
        let done = found.into_iter().map(|tool| ToolUpgrade {
            name: tool.name.clone(),
            arena: tool.arena.clone(),
            outcome: tool.rollback(sessions, Self::work(&mut self.held, name)),
        });
        Ok(done.collect())
    }
}
