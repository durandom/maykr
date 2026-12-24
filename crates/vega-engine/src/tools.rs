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
//! These are code, not configuration. The manager is plain code over the
//! facades and does no IO of its own; whatever a tool is, is behind
//! `vega_core::Tool`.

use thiserror::Error;
use vega_core::{
    ArenaName, Backup, CheckCase, CheckReport, Installed, Mux, SummonId, Tool, ToolError, ToolName,
    ToolVersion, Wanted,
};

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
    let failed = |error: vega_core::BackupError| Upgrade::BackupFailed {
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
/// `switch`, and goes on with both; or goes on with neither. The switch is
/// one step and the last one that can fail: before it the old version is
/// in use, after it the new one is, and the work fits the one in use.
fn switched<T>(
    work: Held<'_>,
    version: Option<&ToolVersion>,
    step: &'static str,
    switch: impl FnOnce() -> Result<T, ToolError>,
) -> Result<T, Upgrade> {
    let Some(work) = work else {
        return switch().map_err(|error| failed(step, &error));
    };
    work.prepare(version)
        .map_err(|reason| not_done("reopen", reason))?;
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

    fn upgrade(&mut self, sessions: &dyn Sessions, work: Held<'_>) -> Upgrade {
        let now = match in_use(&*self.tool) {
            Ok(now) => now,
            Err(error) => return failed("installed", &error),
        };
        let wanted = match self.tool.available() {
            Ok(wanted) => wanted,
            Err(error) => return failed("available", &error),
        };
        if let (Some(version), Wanted::Version(offered)) = (&now.version, &wanted)
            && version == offered
        {
            return Upgrade::UpToDate {
                version: version.clone(),
            };
        }
        // Before anything is fetched: an installer may touch what a
        // session uses.
        if let Some(stop) = stopped(sessions) {
            return stop;
        }
        let version = match self.tool.install(&wanted) {
            Ok(Installed::New(version) | Installed::AlreadyThere(version)) => version,
            Ok(Installed::NotPossible { human }) => return Upgrade::NeedsHuman { human },
            Err(error) => return failed("install", &error),
        };
        if now.version.as_ref() == Some(&version) {
            return Upgrade::UpToDate { version };
        }
        // The rule: no version is taken into use unless its check passed.
        let report = match self.tool.check(&version) {
            Ok(report) => report,
            Err(error) => return failed("check", &error),
        };
        if !report.passed() {
            return Upgrade::CheckFailed {
                version,
                failed: report.failures(),
                in_use: now.version,
            };
        }
        // The rule: the work is copied, and the copy restored once,
        // before the tool that holds it is changed. Where no version was
        // ever in use there is no work yet, unless it was made with a
        // tool from elsewhere: then whoever holds it says so.
        let any = match work.as_ref().map(|work| work.any()) {
            None => false,
            Some(Ok(any)) => any,
            Some(Err(reason)) => return not_done("reopen", reason),
        };
        let backup = match &mut self.backup {
            Some(backup) if now.ever || any => match backed_up(&mut **backup) {
                Ok(name) => Some(name),
                Err(outcome) => return outcome,
            },
            _ => None,
        };
        // Fetching and checking took their time: ask again.
        if let Some(stop) = stopped(sessions) {
            return stop;
        }
        let tool = &mut self.tool;
        match switched(work, Some(&version), "activate", || tool.activate(&version)) {
            Ok(()) => Upgrade::Upgraded {
                from: now.version,
                to: version,
                backup,
            },
            Err(outcome) => outcome,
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

    /// The Arenas a tool is on, or the one that is meant.
    pub fn arenas(&self, name: &ToolName, only: Option<&ArenaName>) -> Vec<ArenaName> {
        let meant =
            |tool: &&ManagedTool| tool.name == *name && only.is_none_or(|only| tool.arena == *only);
        let found = self.tools.iter().filter(meant);
        found.map(|tool| tool.arena.clone()).collect()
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
        let found = Self::named(&mut self.tools, name, arena)?;
        let done = found.into_iter().map(|tool| ToolUpgrade {
            name: tool.name.clone(),
            arena: tool.arena.clone(),
            outcome: tool.upgrade(sessions, Self::work(&mut self.held, name)),
        });
        Ok(done.collect())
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
