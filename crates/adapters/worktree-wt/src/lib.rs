//! The Worktrees facade on worktrunk (`wt`).
//!
//! The worktree of a seat is made and removed with `wt`, so the Project's
//! own worktree hooks (`.config/wt.toml` in the repository) run: what a
//! person gets from `wt switch --create`, a session gets too. Everything
//! else is the plain git adapter (`maykr_forge_git::GitForge`): the clone,
//! the branch and the directory of a seat, the sync, the publishing.
//! Landing stays with the daemon's Forge; `wt merge` is not used.
//!
//! # How it is made
//!
//! `wt switch` makes the worktree at the place the git adapter names, with
//! `--no-hooks`. The hooks are run after it, from inside the new worktree:
//! worktrunk reads a Project's hooks from the worktree a command runs in,
//! and the clone of an Arena has no main checkout to read them from. The
//! phases are `pre-start` and `post-start`, the second in the foreground,
//! so the worktree is ready when `worktree` answers. A worktree whose
//! hooks ran is marked in its own git directory and never set up again.
//!
//! # Who approves a Project's hooks
//!
//! A hook is a shell command out of the repository. worktrunk runs none
//! that was not approved, keeps the approvals by Project and by the text
//! of the command, and asks at a terminal. The daemon has no terminal and
//! never asks. The approval is the Slayer's, and it is explicit:
//!
//! - `Config::approved` lists the commands the Slayer approved, by their
//!   whole text. It comes from the daemon's configuration.
//! - Before the hooks of a new worktree run, the adapter asks worktrunk
//!   which commands of the Project are not approved yet. When every one
//!   of them is in the Slayer's list, they are recorded with worktrunk
//!   (`wt config approvals add --yes`), in the settings directory of the
//!   adapter (`Config::settings`): that file is the record. When one is
//!   not, nothing is recorded and nothing is run: `worktree` answers
//!   `Refused` with the commands that wait for the Slayer, and sets the
//!   worktree up when it is asked again after they were approved.
//! - The hooks themselves are always run without `--yes`: worktrunk
//!   checks each command against the record when it runs it, so a command
//!   that changed since is not run.
//! - Approvals are recorded only for a worktree no session has worked in.
//!   On removal the adapter records nothing: `remove` answers `Refused`
//!   when a hook of the removal is not approved, and `discard` removes
//!   without the hooks then.
//!
//! No call of `wt` can ask a question: its input is closed.

mod provision;
mod wt;

use std::path::{Path, PathBuf};

use maykr_core::{CommitId, SeatAddress, Unpublished, Worktree, WorktreeError, Worktrees};
use maykr_forge_git::{GitForge, Start};
use serde_json::Value;

pub use provision::{PLACES, TOOL_NAME, USED, WtRelease, WtTool, read_version};
pub use wt::{DEFAULT_HOOK_PATIENCE, Wt};

/// The file in the git directory of a worktree that says its hooks ran.
const READY: &str = "maykr-worktree-ready";

/// What a `WtWorktrees` is made from, besides the clone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// The `wt` to run and what it sees.
    pub wt: Wt,
    /// The commands of the Project's hooks the Slayer approved, each by
    /// its whole text as the Project's `.config/wt.toml` has it.
    pub approved: Vec<String>,
}

/// One command of a Project's hooks, as worktrunk lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookCommand {
    /// When it runs: `pre-start`, `post-start`, `pre-remove`, ...
    pub phase: String,
    /// Its name in the Project's configuration.
    pub name: String,
    /// The command, as the Project wrote it.
    pub template: String,
    /// Whether worktrunk has it on record as approved.
    pub approved: bool,
}

/// The worktrees of one clone, made and removed with worktrunk.
#[derive(Debug, Clone)]
pub struct WtWorktrees {
    forge: GitForge,
    wt: Wt,
    approved: Vec<String>,
}

fn unavailable(reason: impl Into<String>) -> WorktreeError {
    WorktreeError::Unavailable {
        reason: reason.into(),
    }
}

fn refused(reason: impl Into<String>) -> WorktreeError {
    WorktreeError::Refused {
        reason: reason.into(),
    }
}

/// The commands that wait for an approval, in words.
fn named(commands: &[&HookCommand]) -> String {
    let each = commands
        .iter()
        .map(|command| format!("{} {}: {:?}", command.phase, command.name, command.template));
    each.collect::<Vec<_>>().join("; ")
}

impl WtWorktrees {
    /// The worktrees of the clone of `forge`, made with worktrunk.
    pub fn new(forge: GitForge, config: Config) -> Self {
        Self {
            forge,
            wt: config.wt,
            approved: config.approved,
        }
    }

    /// The plain git adapter on the same clone: its main line and its
    /// landing.
    pub fn forge(&self) -> &GitForge {
        &self.forge
    }

    pub fn forge_mut(&mut self) -> &mut GitForge {
        &mut self.forge
    }

    /// The commands of the Project's hooks as the worktree at `dir` has
    /// them, and whether each is approved.
    pub fn hooks(&self, dir: &Path) -> Result<Vec<HookCommand>, WorktreeError> {
        let args = ["config", "approvals", "list", "--format=json"];
        let ran = self.wt.run(dir, &args).map_err(unavailable)?;
        if !ran.ok() {
            return Err(unavailable(format!(
                "wt does not list the hooks: {}",
                wt::complaint(&ran)
            )));
        }
        let listed: Value = serde_json::from_str(&ran.stdout)
            .map_err(|error| unavailable(format!("wt listed what is no JSON: {error}")))?;
        let commands = listed.get("commands").and_then(Value::as_array);
        let commands = commands.ok_or_else(|| unavailable("wt listed no commands"))?;
        let text = |command: &Value, key: &str| {
            let found = command.get(key).and_then(Value::as_str);
            found
                .map(str::to_owned)
                .ok_or_else(|| unavailable(format!("a command wt listed has no {key}")))
        };
        let mut hooks = Vec::new();
        for command in commands {
            let approved = command.get("approved").and_then(Value::as_bool);
            hooks.push(HookCommand {
                phase: text(command, "phase")?,
                name: command
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                template: text(command, "template")?,
                // What is not said to be approved is not.
                approved: approved == Some(true),
            });
        }
        Ok(hooks)
    }

    /// The file that marks a worktree whose hooks ran. It lies in the git
    /// directory of that worktree alone and goes with it.
    fn marker(&self, dir: &Path) -> Result<PathBuf, WorktreeError> {
        let git = self.forge.repo().git();
        let ran = git
            .run(dir, &["rev-parse", "--absolute-git-dir"])
            .map_err(|failure| unavailable(failure.reason))?;
        if !ran.ok() {
            return Err(unavailable(ran.complaint()));
        }
        Ok(PathBuf::from(ran.text()).join(READY))
    }

    /// Whether something is at a path, where the clone is.
    fn is_there(&self, path: &Path) -> Result<bool, WorktreeError> {
        let there = self.forge.repo().git().is_there(path);
        there.map_err(|failure| unavailable(failure.reason))
    }

    /// Runs the hooks of a new worktree, when the Slayer approved every
    /// command of the Project that waits for an approval.
    fn set_up(&self, seat: &SeatAddress, dir: &Path) -> Result<(), WorktreeError> {
        let hooks = self.hooks(dir)?;
        let waiting: Vec<&HookCommand> = hooks.iter().filter(|hook| !hook.approved).collect();
        if !waiting.is_empty() {
            let by_slayer = |hook: &&HookCommand| self.approved.contains(&hook.template);
            let missing: Vec<&HookCommand> = waiting
                .iter()
                .copied()
                .filter(|hook| !by_slayer(hook))
                .collect();
            if !missing.is_empty() {
                return Err(refused(format!(
                    "the worktree of {seat} is made, and its hooks did not run: the Slayer has not approved {} of the Project's hook commands ({}). They run once they are approved",
                    missing.len(),
                    named(&missing)
                )));
            }
            // Every command that waits is one the Slayer approved: it is
            // put on worktrunk's record, and worktrunk is asked again.
            let args = ["config", "approvals", "add", "--yes"];
            let ran = self.wt.run(dir, &args).map_err(unavailable)?;
            if !ran.ok() {
                return Err(unavailable(format!(
                    "wt does not record the approvals: {}",
                    wt::complaint(&ran)
                )));
            }
            // `add` records whatever the Project declares when it runs.
            // What it recorded must be what was looked at.
            let now = self.hooks(dir)?;
            let known =
                |hook: &&HookCommand| hooks.iter().any(|seen| seen.template == hook.template);
            let slipped: Vec<&HookCommand> = now.iter().filter(|hook| !known(hook)).collect();
            let still: Vec<&HookCommand> = now.iter().filter(|hook| !hook.approved).collect();
            if !slipped.is_empty() || !still.is_empty() {
                let record = self.wt.approvals();
                return Err(refused(format!(
                    "the hook commands of the Project changed while they were approved, and none was run. Look at the record in {record:?}: {}",
                    named(&[slipped, still].concat())
                )));
            }
        }
        for phase in ["pre-start", "post-start"] {
            if !hooks.iter().any(|hook| hook.phase == phase) {
                continue;
            }
            let mut args = vec!["hook", phase];
            if phase == "post-start" {
                // The worktree is ready when `worktree` answers.
                args.push("--foreground");
            }
            let ran = self.wt.run_hooks(dir, &args).map_err(|reason| {
                unavailable(format!("the {phase} hooks of the Project: {reason}"))
            })?;
            if wt::needs_approval(&ran) {
                return Err(refused(format!(
                    "the {phase} hooks of the Project are not approved as they are now"
                )));
            }
            if !ran.ok() {
                return Err(unavailable(format!(
                    "the {phase} hooks of the Project failed: {}",
                    wt::complaint(&ran)
                )));
            }
        }
        let marker = self.marker(dir)?;
        let git = self.forge.repo().git();
        git.mark(&marker)
            .map_err(|failure| unavailable(failure.reason))
    }

    /// Removes a worktree and its branch with `wt`. `force` takes what is
    /// not committed with it.
    fn take_away(&self, dir: &Path, force: bool) -> Result<(), WorktreeError> {
        let mut args = vec!["remove", "--foreground", "--format=json", "-D"];
        if force {
            args.push("--force");
        }
        let ran = self.wt.run_hooks(dir, &args).map_err(unavailable)?;
        if wt::needs_approval(&ran) {
            if !force {
                return Err(refused(
                    "the worktree is not removed: the Slayer has not approved the Project's hooks of a removal as they are in it",
                ));
            }
            // Whatever is in it goes, and so do hooks nobody approved.
            args.push("--no-hooks");
            let ran = self.wt.run(dir, &args).map_err(unavailable)?;
            if !ran.ok() {
                return Err(unavailable(wt::complaint(&ran)));
            }
            return Ok(());
        }
        if !ran.ok() {
            return Err(unavailable(wt::complaint(&ran)));
        }
        Ok(())
    }
}

impl Worktrees for WtWorktrees {
    fn worktree(&mut self, seat: &SeatAddress) -> Result<Worktree, WorktreeError> {
        self.forge.finish_removal(seat)?;
        let (branch, dir) = self.forge.place(seat)?;
        if !self.forge.has_worktree(&dir)? {
            if self.is_there(&dir)? {
                return Err(refused(format!(
                    "{dir:?} is there and is no worktree of the clone"
                )));
            }
            let path = dir
                .to_str()
                .ok_or_else(|| refused(format!("{dir:?} is not text")))?;
            let mut args = vec!["switch"];
            let base;
            if let Start::New { base: seen } = self.forge.start(&branch)? {
                base = seen;
                args.extend(["--create", "--base", &base]);
            }
            args.extend([
                branch.as_str(),
                "--path",
                path,
                "--no-hooks",
                "--no-cd",
                "--format=json",
            ]);
            let clone = self.forge.repo().path().to_owned();
            let ran = self.wt.run(&clone, &args).map_err(unavailable)?;
            if !ran.ok() || !self.forge.has_worktree(&dir)? {
                return Err(unavailable(format!(
                    "wt made no worktree for {seat}: {}",
                    wt::complaint(&ran)
                )));
            }
        }
        if !self.is_there(&self.marker(&dir)?)? {
            self.set_up(seat, &dir)?;
        }
        // The head, as the plain git adapter reads it.
        self.forge.worktree(seat)
    }

    fn remove(&mut self, seat: &SeatAddress) -> Result<(), WorktreeError> {
        self.forge.finish_removal(seat)?;
        let (branch, dir) = self.forge.place(seat)?;
        if !self.forge.has_worktree(&dir)? {
            return Ok(());
        }
        if self.forge.holds_unpublished(&branch, &dir)? {
            return Err(WorktreeError::NotPublished { seat: seat.clone() });
        }
        self.forge.begin_removal(seat)?;
        if let Err(error) = self.take_away(&dir, false) {
            // `wt` answered that it did not remove it: a hook of the
            // Project may have said no. That stands.
            self.forge.call_off_removal(seat)?;
            return Err(error);
        }
        self.forge.finish_removal(seat)
    }

    fn unpublished(&self, seat: &SeatAddress) -> Result<Unpublished, WorktreeError> {
        self.forge.unpublished(seat)
    }

    fn discard(&mut self, seat: &SeatAddress) -> Result<(), WorktreeError> {
        self.forge.finish_removal(seat)?;
        let (_, dir) = self.forge.place(seat)?;
        if self.forge.has_worktree(&dir)? {
            self.take_away(&dir, true)?;
        }
        // What `wt` left of the branch, and a branch without a worktree.
        self.forge.discard(seat)
    }

    fn sync(&mut self) -> Result<(), WorktreeError> {
        self.forge.sync()
    }

    fn publish(&mut self, seat: &SeatAddress) -> Result<CommitId, WorktreeError> {
        self.forge.publish(seat)
    }

    fn published(&self, seat: &SeatAddress) -> Result<Option<CommitId>, WorktreeError> {
        self.forge.published(seat)
    }

    fn ahead(&self, seat: &SeatAddress) -> Result<Vec<CommitId>, WorktreeError> {
        self.forge.ahead(seat)
    }
}
