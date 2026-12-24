use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use maykr_core::{
    ArenaExec, ArenaName, Backup, BackupError, Call, CheckReport, ExecError, Installed, Ran, Tool,
    ToolError, ToolVersion, Wanted,
};

use crate::tool_contract::ToolBench;

/// What tools and backups did, in order, in a test's own words: `install
/// 1.1`, `activate 1.1`, `backup`. Fakes that share one log tell a test
/// what came before what.
#[derive(Debug, Clone, Default)]
pub struct StepLog(Rc<RefCell<Vec<String>>>);

impl StepLog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&self, step: impl Into<String>) {
        self.0.borrow_mut().push(step.into());
    }

    /// Every step so far, oldest first.
    pub fn steps(&self) -> Vec<String> {
        self.0.borrow().clone()
    }
}

/// A tool in memory. It passes the contract in `tool_contract`.
///
/// A clone is a second handle to the same tool. Through its handle a test
/// scripts what a tool only finds: which versions are offered, which fail
/// their check, that a person must install it, that it cannot be asked.
#[derive(Debug, Clone, Default)]
pub struct FakeTool {
    inner: Rc<RefCell<Inner>>,
    log: StepLog,
}

#[derive(Debug, Default)]
struct Inner {
    /// What `available` answers. `None`: only "the newest".
    offered: Option<ToolVersion>,
    /// What an install of "the newest" puts on disk.
    newest: Option<ToolVersion>,
    /// The versions that can be installed.
    stock: BTreeSet<ToolVersion>,
    on_disk: BTreeSet<ToolVersion>,
    in_use: Option<ToolVersion>,
    before: Option<ToolVersion>,
    /// The versions whose check fails, each with why.
    failing: BTreeMap<ToolVersion, String>,
    /// What a person must do, when the daemon cannot install the tool.
    human: Option<String>,
    /// What lies where the version in use should be, when it is not it.
    drifted: Option<String>,
    unavailable: bool,
    /// How many pieces an install is done in before the last one.
    pieces: u32,
    /// How many of them were done of the one in hand.
    done: u32,
}

impl Inner {
    fn ask(&self) -> Result<(), ToolError> {
        if self.unavailable {
            return Err(ToolError::Unavailable {
                reason: "the test cut it off".to_owned(),
            });
        }
        Ok(())
    }
}

impl FakeTool {
    /// A tool with nothing on disk, nothing in use and nothing offered.
    pub fn new() -> Self {
        Self::default()
    }

    /// The same tool, writing its steps to a log a test shares with other
    /// fakes.
    pub fn logging(mut self, log: &StepLog) -> Self {
        self.log = log.clone();
        self
    }

    /// From now on this version can be installed and is what `available`
    /// names.
    pub fn offer(&self, version: &ToolVersion) {
        let mut inner = self.inner.borrow_mut();
        inner.stock.insert(version.clone());
        inner.offered = Some(version.clone());
        inner.newest = Some(version.clone());
    }

    /// From now on `available` says only "the newest", which is this
    /// version.
    pub fn offer_newest(&self, version: &ToolVersion) {
        let mut inner = self.inner.borrow_mut();
        inner.stock.insert(version.clone());
        inner.offered = None;
        inner.newest = Some(version.clone());
    }

    /// The version can be installed, without being the one offered.
    pub fn stock(&self, version: &ToolVersion) {
        self.inner.borrow_mut().stock.insert(version.clone());
    }

    /// From now on the check of this version fails, with this reason.
    pub fn fail(&self, version: &ToolVersion, why: &str) {
        let mut inner = self.inner.borrow_mut();
        inner.failing.insert(version.clone(), why.to_owned());
    }

    /// From now on the daemon cannot install this tool: `install` says
    /// what a person must do.
    pub fn human_only(&self, instruction: &str) {
        self.inner.borrow_mut().human = Some(instruction.to_owned());
    }

    /// A person installs a version: it is on disk, and it is what
    /// `available` names.
    pub fn put(&self, version: &ToolVersion) {
        let mut inner = self.inner.borrow_mut();
        inner.on_disk.insert(version.clone());
        inner.offered = Some(version.clone());
    }

    /// What is in use was changed past the daemon: it says `found` now.
    /// It stays so until a version is taken into use.
    pub fn drift(&self, found: &str) {
        self.inner.borrow_mut().drifted = Some(found.to_owned());
    }

    /// An install is done in one piece and so many before it.
    pub fn in_pieces(&self, before: u32) {
        self.inner.borrow_mut().pieces = before;
    }

    /// Cuts the tool off: nothing can be asked and nothing is done.
    pub fn make_unavailable(&self) {
        self.inner.borrow_mut().unavailable = true;
    }

    pub fn make_available(&self) {
        self.inner.borrow_mut().unavailable = false;
    }

    /// The versions on disk, in order.
    pub fn on_disk(&self) -> Vec<ToolVersion> {
        self.inner.borrow().on_disk.iter().cloned().collect()
    }

    /// The version in use, whether the tool can be asked or not.
    pub fn in_use(&self) -> Option<ToolVersion> {
        self.inner.borrow().in_use.clone()
    }
}

impl Tool for FakeTool {
    fn installed(&self) -> Result<Option<ToolVersion>, ToolError> {
        let inner = self.inner.borrow();
        inner.ask()?;
        if let (Some(expected), Some(found)) = (&inner.in_use, &inner.drifted) {
            return Err(ToolError::Drifted {
                expected: expected.clone(),
                found: found.clone(),
            });
        }
        Ok(inner.in_use.clone())
    }

    fn available(&self) -> Result<Wanted, ToolError> {
        let inner = self.inner.borrow();
        inner.ask()?;
        Ok(inner
            .offered
            .clone()
            .map_or(Wanted::Newest, Wanted::Version))
    }

    fn install_piece(&mut self, wanted: &Wanted) -> Result<Option<Installed>, ToolError> {
        {
            let mut inner = self.inner.borrow_mut();
            if inner.unavailable {
                inner.done = 0;
            }
            inner.ask()?;
            if inner.done < inner.pieces {
                inner.done += 1;
                return Ok(None);
            }
            inner.done = 0;
        }
        self.install(wanted).map(Some)
    }

    fn install(&mut self, wanted: &Wanted) -> Result<Installed, ToolError> {
        let mut inner = self.inner.borrow_mut();
        inner.ask()?;
        let version = match wanted {
            Wanted::Version(version) => Some(version.clone()),
            Wanted::Newest => inner.newest.clone(),
        };
        if let Some(version) = &version
            && inner.on_disk.contains(version)
        {
            return Ok(Installed::AlreadyThere(version.clone()));
        }
        if let Some(human) = &inner.human {
            return Ok(Installed::NotPossible {
                human: human.clone(),
            });
        }
        let Some(version) = version.filter(|version| inner.stock.contains(version)) else {
            return Err(ToolError::Failed {
                reason: format!("nobody offers {wanted}"),
            });
        };
        inner.on_disk.insert(version.clone());
        self.log.push(format!("install {version}"));
        Ok(Installed::New(version))
    }

    fn check(&self, version: &ToolVersion) -> Result<CheckReport, ToolError> {
        let inner = self.inner.borrow();
        inner.ask()?;
        if !inner.on_disk.contains(version) {
            return Err(ToolError::NotInstalled {
                version: version.clone(),
            });
        }
        self.log.push(format!("check {version}"));
        let mut report = CheckReport::new();
        report.case("says its version", Ok(()));
        let works = match inner.failing.get(version) {
            Some(why) => Err(why.clone()),
            None => Ok(()),
        };
        report.case("does what the adapter needs", works);
        Ok(report)
    }

    fn activate(&mut self, version: &ToolVersion) -> Result<(), ToolError> {
        let mut inner = self.inner.borrow_mut();
        inner.ask()?;
        if !inner.on_disk.contains(version) {
            return Err(ToolError::NotInstalled {
                version: version.clone(),
            });
        }
        if inner.in_use.as_ref() == Some(version) && inner.drifted.is_none() {
            return Ok(());
        }
        inner.drifted = None;
        if inner.in_use.as_ref() != Some(version) {
            inner.before = inner.in_use.replace(version.clone());
        }
        self.log.push(format!("activate {version}"));
        Ok(())
    }

    fn rollback(&mut self) -> Result<ToolVersion, ToolError> {
        let mut inner = self.inner.borrow_mut();
        inner.ask()?;
        let Some(before) = inner.before.take() else {
            return Err(ToolError::NoPrevious);
        };
        inner.before = inner.in_use.replace(before.clone());
        self.log.push(format!("rollback to {before}"));
        Ok(before)
    }
}

fn version(text: &str) -> ToolVersion {
    text.parse().expect("a tool version")
}

/// The fake on the bench of the Tool contract: three versions in stock,
/// one of which fails its check.
#[derive(Debug)]
pub struct FakeToolBench {
    tool: FakeTool,
}

impl FakeToolBench {
    pub fn new() -> Self {
        let bench = Self {
            tool: FakeTool::new(),
        };
        bench.tool.stock(&bench.other());
        bench.tool.stock(&bench.bad());
        bench.tool.fail(&bench.bad(), "it answers nothing");
        bench.tool.offer(&bench.good());
        bench
    }
}

impl Default for FakeToolBench {
    fn default() -> Self {
        Self::new()
    }
}

impl ToolBench for FakeToolBench {
    fn tool(&mut self) -> &mut dyn Tool {
        &mut self.tool
    }

    fn good(&self) -> ToolVersion {
        version("1.1.0")
    }

    fn other(&self) -> ToolVersion {
        version("1.2.0")
    }

    fn bad(&self) -> ToolVersion {
        version("1.3.0-broken")
    }

    fn missing(&self) -> ToolVersion {
        version("9.9.9")
    }

    fn cut_off(&mut self) {
        self.tool.make_unavailable();
    }
}

/// A backup in memory: a test scripts whether the copy can be made and
/// whether it restores.
#[derive(Debug, Clone, Default)]
pub struct FakeBackup {
    inner: Rc<RefCell<BackupInner>>,
    log: StepLog,
}

#[derive(Debug, Default)]
struct BackupInner {
    taken: u32,
    verified: Vec<String>,
    cannot_copy: bool,
    cannot_restore: bool,
    /// How many pieces a copy is made in before the last one.
    pieces: u32,
    /// How many of them were done of the one in hand.
    done: u32,
}

impl FakeBackup {
    pub fn new() -> Self {
        Self::default()
    }

    /// A copy is made in one piece and so many before it.
    pub fn in_pieces(&self, before: u32) {
        self.inner.borrow_mut().pieces = before;
    }

    /// The same backup, writing its steps to a shared log.
    pub fn logging(mut self, log: &StepLog) -> Self {
        self.log = log.clone();
        self
    }

    /// From now on no copy can be made.
    pub fn fail_to_copy(&self) {
        self.inner.borrow_mut().cannot_copy = true;
    }

    /// From now on a copy does not restore to the work.
    pub fn fail_to_restore(&self) {
        self.inner.borrow_mut().cannot_restore = true;
    }

    /// How many copies were made.
    pub fn taken(&self) -> u32 {
        self.inner.borrow().taken
    }

    /// The copies that were restored and found good, in order.
    pub fn verified(&self) -> Vec<String> {
        self.inner.borrow().verified.clone()
    }
}

impl Backup for FakeBackup {
    fn take_piece(&mut self) -> Result<Option<String>, BackupError> {
        {
            let mut inner = self.inner.borrow_mut();
            if inner.done < inner.pieces {
                inner.done += 1;
                return Ok(None);
            }
            inner.done = 0;
        }
        self.take().map(Some)
    }

    fn take(&mut self) -> Result<String, BackupError> {
        let mut inner = self.inner.borrow_mut();
        if inner.cannot_copy {
            return Err(BackupError::Failed {
                reason: "the test took the disk away".to_owned(),
            });
        }
        inner.taken += 1;
        self.log.push("backup");
        Ok(format!("backup-{}", inner.taken))
    }

    fn verify(&self, backup: &str) -> Result<(), BackupError> {
        let mut inner = self.inner.borrow_mut();
        self.log.push(format!("restore {backup}"));
        if inner.cannot_restore {
            return Err(BackupError::NotRestorable {
                backup: backup.to_owned(),
                reason: "the test spoiled it".to_owned(),
            });
        }
        inner.verified.push(backup.to_owned());
        Ok(())
    }
}

/// What a fake Arena answers to one command.
type Answer = Box<dyn Fn(&ArenaName, &Call) -> Ran>;

/// "Run this command on that Arena", in memory: nothing is run. Every
/// call is kept for the test to read, and answered as the test scripts.
#[derive(Clone, Default)]
pub struct FakeArenaExec {
    inner: Rc<RefCell<ExecInner>>,
}

#[derive(Default)]
struct ExecInner {
    calls: Vec<(ArenaName, Call)>,
    answer: Option<Answer>,
    unreachable: BTreeSet<ArenaName>,
}

impl std::fmt::Debug for FakeArenaExec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let inner = self.inner.borrow();
        f.debug_struct("FakeArenaExec")
            .field("calls", &inner.calls)
            .field("unreachable", &inner.unreachable)
            .finish_non_exhaustive()
    }
}

impl FakeArenaExec {
    /// An Arena on which every command ends well and says nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// From now on every command is answered by `answer`.
    pub fn answering(&self, answer: impl Fn(&ArenaName, &Call) -> Ran + 'static) {
        self.inner.borrow_mut().answer = Some(Box::new(answer));
    }

    /// Every command that was run, in order, with its Arena.
    pub fn calls(&self) -> Vec<(ArenaName, Call)> {
        self.inner.borrow().calls.clone()
    }

    /// Takes the Arena off the network: no command runs there.
    pub fn make_unreachable(&self, arena: &ArenaName) {
        self.inner.borrow_mut().unreachable.insert(arena.clone());
    }
}

/// A command that ended well and wrote this.
pub fn ran(stdout: &str) -> Ran {
    Ran {
        code: Some(0),
        stdout: stdout.to_owned(),
        stderr: String::new(),
    }
}

/// A command that ended with this exit code and wrote this to its
/// standard error.
pub fn ran_failed(code: i32, stderr: &str) -> Ran {
    Ran {
        code: Some(code),
        stdout: String::new(),
        stderr: stderr.to_owned(),
    }
}

impl ArenaExec for FakeArenaExec {
    fn run(&self, arena: &ArenaName, call: &Call) -> Result<Ran, ExecError> {
        let mut inner = self.inner.borrow_mut();
        if inner.unreachable.contains(arena) {
            return Err(ExecError::Unreachable {
                arena: arena.clone(),
                reason: "the test took it off the network".to_owned(),
            });
        }
        inner.calls.push((arena.clone(), call.clone()));
        Ok(match &inner.answer {
            Some(answer) => answer(arena, call),
            None => ran(""),
        })
    }
}
