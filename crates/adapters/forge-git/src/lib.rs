//! The Forge and Worktrees facades on plain git.
//!
//! A `GitForge` is one clone of a Project's repository on one host: the
//! Arena's own, which may be another one than the daemon's (`Git::on`). Git is the sync: the clone talks to the remote and to
//! nothing else. It holds two things.
//!
//! The main line (`Forge`): its base is the tip of the remote's main
//! branch, and a head lands there by a push the remote itself guards. The
//! main line goes forward to the head when the head has the base in it;
//! otherwise it gets one merge commit with the base as first parent and
//! the head as second. The merge is worked out without a working tree, so
//! a conflict changes nothing anywhere, and no checkout of anybody is
//! touched by a landing.
//!
//! The worktrees (`Worktrees`): one per seat, on a branch of the seat,
//! in a directory of their own outside every main checkout. A clone the
//! adapter makes has no main checkout at all.
//!
//! The adapter keeps no state of its own: everything it knows is in the
//! clone and on the remote, so a restarted daemon finds it all again. That
//! includes the note that a worktree is being removed: a removal that was
//! cut off is finished by whoever asks for that worktree next.

mod git;
mod lone;
pub mod provision;
mod repo;

use std::path::{Path, PathBuf};

use maykr_core::{
    BeadId, CommitId, Forge, ForgeError, LandingResult, LoneCommit, SeatAddress, Unpublished,
    Worktree, WorktreeError, Worktrees,
};
use thiserror::Error;

pub use git::{DEFAULT_PATIENCE, Failure, Git, Ran, run_bounded};
pub use lone::lone_work;
pub use repo::{Candidate, Identity, OLDEST_GIT, Put, REMOTE, Repo};

/// The first part of the name of every seat's branch, unless the adapter
/// is given another.
pub const DEFAULT_NAMESPACE: &str = "maykr";

/// The directory in the clone's git directory that holds one empty file
/// for every worktree whose removal was begun and is not finished.
const REMOVING: &str = "maykr-removing";

/// What a `GitForge` is made from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// The `git` to run and what it sees.
    pub git: Git,
    /// Where the clone is. When nothing is there, a clone without a main
    /// checkout is made.
    pub clone: PathBuf,
    /// The directory the worktrees of the seats are made in. It lies in no
    /// main checkout.
    pub worktrees: PathBuf,
    /// The address of the remote. It names no credential.
    pub remote: String,
    /// The name of the main line on the remote.
    pub base: String,
    /// The first part of the name of every seat's branch.
    pub namespace: String,
    /// Who a merge commit of a landing is by: the coordinator's identity.
    pub identity: Identity,
}

/// Why a clone cannot be used as it is configured.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ConfigError {
    #[error("the {what} is {path:?}, which is not an absolute path")]
    NotAbsolute { what: &'static str, path: PathBuf },

    #[error("{name:?} cannot be the {what}")]
    BadName { what: &'static str, name: String },

    /// The address of the remote carries a user and a secret.
    #[error("the address of the remote holds a credential; it must name none")]
    CredentialInRemote,

    #[error("git is too old: it is {found}, and {}.{} is the oldest that works", OLDEST_GIT.0, OLDEST_GIT.1)]
    GitTooOld { found: String },

    /// The clone that is there is a clone of another repository.
    #[error("the clone at {clone:?} has the remote {found:?}, not {wanted:?}")]
    OtherRemote {
        clone: PathBuf,
        found: String,
        wanted: String,
    },

    /// A seat would work inside the main checkout.
    #[error("the worktrees would lie in the main checkout {main:?}")]
    InMainCheckout { main: PathBuf },

    #[error("the clone cannot be used: {reason}")]
    Failed { reason: String },
}

impl From<Failure> for ConfigError {
    fn from(failure: Failure) -> Self {
        Self::Failed {
            reason: failure.reason,
        }
    }
}

/// Where a new worktree on the branch of a seat starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    /// The clone has the branch: the worktree goes on where it stands.
    Branch,
    /// The clone knows the branch only as it was published, here or from
    /// another Arena: under this name.
    Published { name: String },
    /// Nobody has the branch: a new one at the base as last synced.
    New { base: String },
}

/// One clone of a Project's repository: its main line and its worktrees.
#[derive(Debug, Clone)]
pub struct GitForge {
    repo: Repo,
    worktrees: PathBuf,
    namespace: String,
    identity: Identity,
    /// The main checkout of the clone, when it has one.
    main: Option<PathBuf>,
}

/// A name that can be one part of a branch name, between two slashes: it
/// starts with a letter or a digit, holds letters, digits, dashes,
/// underscores and dots, has no two dots in a row and ends neither in a dot
/// nor in `.lock`. Git takes every such name, and none of them is `.` or
/// `..`, so a directory named so stays where it is put.
pub fn plain_word(word: &str) -> bool {
    let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    let starts_plain = word.starts_with(|c: char| c.is_ascii_alphanumeric());
    let ends_plain = !word.ends_with('.') && !word.ends_with(".lock");
    starts_plain && ends_plain && word.chars().all(allowed) && !word.contains("..")
}

/// Whether an address of a remote carries a secret: `scheme://user:secret@host`.
fn holds_credential(remote: &str) -> bool {
    let Some((_, rest)) = remote.split_once("://") else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or_default();
    authority
        .rsplit_once('@')
        .is_some_and(|(user, _)| user.contains(':'))
}

/// Whether what `git version` said is a version the adapter works with.
pub fn is_new_enough(said: &str) -> bool {
    let numbers = said.split_whitespace().nth(2).unwrap_or_default();
    let mut parts = numbers.split('.').map(|part| part.parse::<u32>().ok());
    let version = (parts.next().flatten(), parts.next().flatten());
    matches!(version, (Some(major), Some(minor)) if (major, minor) >= OLDEST_GIT)
}

fn git_version(git: &Git, cwd: &Path) -> Result<(), ConfigError> {
    let found = git.run(cwd, &["version"])?.text().to_owned();
    if is_new_enough(&found) {
        return Ok(());
    }
    Err(ConfigError::GitTooOld { found })
}

impl GitForge {
    /// Opens the clone, and makes it when nothing is there: a repository
    /// without a main checkout that knows its remote and has not asked it
    /// yet. The remote is not reached here; `sync` does that.
    pub fn open(config: Config) -> Result<Self, ConfigError> {
        let Config {
            git,
            clone,
            worktrees,
            remote,
            base,
            namespace,
            identity,
        } = config;
        for (what, path) in [
            ("clone", &clone),
            ("directory of the worktrees", &worktrees),
        ] {
            if !path.is_absolute() {
                let path = path.clone();
                return Err(ConfigError::NotAbsolute { what, path });
            }
        }
        if !git.program().is_absolute() {
            let path = git.program().to_owned();
            return Err(ConfigError::NotAbsolute { what: "git", path });
        }
        if !base.split('/').all(plain_word) {
            return Err(ConfigError::BadName {
                what: "name of the main line",
                name: base,
            });
        }
        if !plain_word(&namespace) {
            return Err(ConfigError::BadName {
                what: "namespace of the branches",
                name: namespace,
            });
        }
        if holds_credential(&remote) {
            return Err(ConfigError::CredentialInRemote);
        }
        // Git names paths without the links in them.
        let worktrees = git.real_dir(&worktrees)?;
        git_version(&git, &worktrees)?;

        if !git.is_there(&clone)? {
            let parent = clone.parent().unwrap_or(Path::new("/"));
            git.real_dir(parent)?;
            // Made beside its place and moved there whole: whoever is cut
            // off in between, as by an arena that stops answering, leaves
            // no clone that knows no remote.
            let mut part = clone.clone().into_os_string();
            part.push(".part");
            let part = PathBuf::from(part);
            git.take_off(&part)?;
            let made = Repo::new(git.clone(), parent.to_owned(), base.clone());
            let path = part.as_os_str();
            let args = [
                "init".as_ref(),
                "--quiet".as_ref(),
                "--bare".as_ref(),
                "--initial-branch".as_ref(),
                base.as_ref(),
                path,
            ];
            made.done(&args)?;
            let made = Repo::new(git.clone(), part.clone(), base.clone());
            made.done(&["remote", "add", REMOTE, &remote])?;
            git.settle_dir(&part, &clone)?;
        }
        let repo = Repo::new(git, clone.clone(), base);
        let found = repo.done(&["remote", "get-url", REMOTE])?.text().to_owned();
        if found != remote {
            return Err(ConfigError::OtherRemote {
                clone,
                found,
                wanted: remote,
            });
        }
        let bare = repo.done(&["rev-parse", "--is-bare-repository"])?;
        let main = if bare.text() == "true" {
            None
        } else {
            let top = repo.done(&["rev-parse", "--show-toplevel"])?;
            Some(PathBuf::from(top.text()))
        };
        if let Some(main) = &main
            && worktrees.starts_with(main)
        {
            let main = main.clone();
            return Err(ConfigError::InMainCheckout { main });
        }
        Ok(Self {
            repo,
            worktrees,
            namespace,
            identity,
            main,
        })
    }

    /// The clone in git's own terms, for an adapter that needs more of it:
    /// the gate checks commits of it out.
    pub fn repo(&self) -> &Repo {
        &self.repo
    }

    /// The main checkout of the clone, when it has one.
    pub fn main_checkout(&self) -> Option<&Path> {
        self.main.as_deref()
    }

    /// The branch of a seat and the directory of its worktree. A seat
    /// whose role or bead cannot be part of a branch name has neither.
    pub fn place(&self, seat: &SeatAddress) -> Result<(String, PathBuf), WorktreeError> {
        let (branch, dir) = match &seat.bead {
            Some(bead) => (
                format!("{}/{}/{bead}", self.namespace, seat.role),
                self.worktrees
                    .join("bead")
                    .join(seat.role.as_str())
                    .join(bead.as_str()),
            ),
            None => (
                format!("{}/{}", self.namespace, seat.role),
                self.worktrees.join("seat").join(seat.role.as_str()),
            ),
        };
        // The role is a slug. A bead id may hold what no branch name can.
        if let Some(bead) = &seat.bead
            && !plain_word(bead.as_str())
        {
            return Err(WorktreeError::Refused {
                reason: format!("{seat} cannot have a branch: {branch:?} is no name for one"),
            });
        }
        Ok((branch, dir))
    }

    /// Whether the clone has a worktree at a directory.
    pub fn has_worktree(&self, dir: &Path) -> Result<bool, WorktreeError> {
        self.repo.prune().map_err(unavailable)?;
        let listed = self.repo.done(&["worktree", "list", "--porcelain"]);
        let listed = listed.map_err(unavailable)?;
        let mut paths = listed
            .stdout
            .lines()
            .filter_map(|line| line.strip_prefix("worktree "));
        Ok(paths.any(|path| Path::new(path) == dir))
    }

    /// Where a new worktree on a branch starts: on the branch where the
    /// clone has it, on the branch as it was published where the clone
    /// knows it only from the remote, else on a new branch at the base as
    /// last synced. The remote is not asked.
    pub fn start(&self, branch: &str) -> Result<Start, WorktreeError> {
        let repo = &self.repo;
        let known = |name: &str| repo.commit(name).map(|found| found.is_some());
        if known(&format!("refs/heads/{branch}")).map_err(unavailable)? {
            return Ok(Start::Branch);
        }
        let published = format!("refs/remotes/{REMOTE}/{branch}");
        if known(&published).map_err(unavailable)? {
            return Ok(Start::Published { name: published });
        }
        let base = repo.seen_base();
        if !known(&base).map_err(unavailable)? {
            return Err(WorktreeError::Unavailable {
                reason: "the clone has not seen the main line of its remote yet: sync first"
                    .to_owned(),
            });
        }
        Ok(Start::New { base })
    }

    /// Whether the worktree at `dir` on `branch` holds work the remote
    /// does not have: a change that is not committed, or a commit no
    /// branch of the remote has, as last synced.
    pub fn holds_unpublished(&self, branch: &str, dir: &Path) -> Result<bool, WorktreeError> {
        // Anything git does not ignore and has not committed is work.
        let changed = self.in_tree(dir, &["status", "--porcelain", "--untracked-files=normal"])?;
        // What the session committed, here or on the branch of the seat,
        // and no branch of the remote has.
        let local = format!("refs/heads/{branch}");
        let remotes = format!("--remotes={REMOTE}");
        let args = ["rev-list", "--count", "HEAD", &local, "--not", &remotes];
        let unpublished = self.in_tree(dir, &args)?;
        Ok(!changed.text().is_empty() || unpublished.text() != "0")
    }

    /// The place of the worktree of a seat that has one.
    fn existing(&self, seat: &SeatAddress) -> Result<(String, PathBuf), WorktreeError> {
        let (branch, dir) = self.place(seat)?;
        if !self.has_worktree(&dir)? {
            return Err(WorktreeError::NoWorktree { seat: seat.clone() });
        }
        Ok((branch, dir))
    }

    /// Runs `git` in a worktree and expects it to succeed.
    fn in_tree(&self, dir: &Path, args: &[&str]) -> Result<Ran, WorktreeError> {
        let ran = self.repo.git().run(dir, args).map_err(unavailable)?;
        if !ran.ok() {
            return Err(unavailable(Failure {
                reason: ran.complaint(),
            }));
        }
        Ok(ran)
    }

    /// The file that says that the removal of a worktree was begun. It lies
    /// beside the clone's own files, not in the worktree: that goes first.
    fn removal(&self, branch: &str) -> Result<PathBuf, WorktreeError> {
        let args = ["rev-parse", "--path-format=absolute", "--git-common-dir"];
        let ran = self.repo.done(&args).map_err(unavailable)?;
        let name = branch.replace('/', "+");
        Ok(Path::new(ran.text()).join(REMOVING).join(name))
    }

    /// Notes that the worktree of a seat is being removed. Whoever calls
    /// this has made sure that nothing is lost by it: from here on it is
    /// taken away whatever it looks like, by `finish_removal`.
    pub fn begin_removal(&self, seat: &SeatAddress) -> Result<(), WorktreeError> {
        let (branch, _) = self.place(seat)?;
        let note = self.removal(&branch)?;
        let git = self.repo.git();
        if let Some(dir) = note.parent() {
            git.real_dir(dir).map_err(unavailable)?;
        }
        git.mark(&note).map_err(unavailable)
    }

    /// Takes the note back: nothing was removed.
    pub fn call_off_removal(&self, seat: &SeatAddress) -> Result<(), WorktreeError> {
        let (branch, _) = self.place(seat)?;
        let note = self.removal(&branch)?;
        self.repo.git().take_off(&note).map_err(unavailable)
    }

    /// Finishes the removal of the worktree of a seat that was begun and
    /// cut off, wherever it stopped. Does nothing when none was begun.
    pub fn finish_removal(&self, seat: &SeatAddress) -> Result<(), WorktreeError> {
        let (branch, dir) = self.place(seat)?;
        let git = self.repo.git();
        let note = self.removal(&branch)?;
        if !git.is_there(&note).map_err(unavailable)? {
            return Ok(());
        }
        self.take_away(&branch, &dir)?;
        // Without its administrative file git no longer knows it, and
        // leaves the rest of the files.
        git.take_off(&dir).map_err(unavailable)?;
        self.call_off_removal(seat)
    }

    fn take_away(&self, branch: &str, dir: &Path) -> Result<(), WorktreeError> {
        if self.has_worktree(dir)? {
            let dir = dir.as_os_str();
            let args = [
                "worktree".as_ref(),
                "remove".as_ref(),
                "--force".as_ref(),
                dir,
            ];
            self.repo.done(&args).map_err(unavailable)?;
        }
        let name = format!("refs/heads/{branch}");
        if self.repo.commit(&name).map_err(unavailable)?.is_some() {
            let deleted = self.repo.done(&["branch", "--quiet", "-D", branch]);
            deleted.map_err(unavailable)?;
        }
        Ok(())
    }
}

fn unavailable(failure: Failure) -> WorktreeError {
    WorktreeError::Unavailable {
        reason: failure.reason,
    }
}

fn not_available(failure: Failure) -> ForgeError {
    ForgeError::Unavailable {
        reason: failure.reason,
    }
}

impl Forge for GitForge {
    fn base(&self) -> Result<CommitId, ForgeError> {
        self.repo.remote_base().map_err(not_available)
    }

    fn land(
        &mut self,
        bead: &BeadId,
        head: &CommitId,
        onto: &CommitId,
    ) -> Result<LandingResult, ForgeError> {
        let repo = &self.repo;
        repo.fetch().map_err(not_available)?;
        let seen = repo.seen_base();
        let Some(base) = repo.commit(&seen).map_err(not_available)? else {
            let name = repo.base_name();
            return Err(ForgeError::Unavailable {
                reason: format!("the remote has no branch {name}"),
            });
        };
        if !repo.has(head).map_err(not_available)? {
            return Err(ForgeError::Unavailable {
                reason: format!(
                    "{head} is not on the remote: the branch of {bead} is not published"
                ),
            });
        }
        // It landed before: the answer of the first time, and nothing more.
        if repo.within(head, &base).map_err(not_available)? {
            let commit = repo.landed_as(head, &base).map_err(not_available)?;
            return Ok(LandingResult::Landed { commit });
        }
        if base != *onto {
            return Err(ForgeError::BaseMoved { base });
        }
        let message = format!("Land {bead}\n\nMerge {head} onto {onto}.");
        let landing = repo.landing_commit((head, onto), &message, &self.identity);
        let Ok(commit) = landing.map_err(not_available)? else {
            return Ok(LandingResult::Conflict);
        };
        match repo.put_on_base(&commit, onto).map_err(not_available)? {
            Put::Done => Ok(LandingResult::Landed { commit }),
            Put::Refused { .. } => Ok(LandingResult::Refused),
            Put::Moved => {
                // Somebody landed between the look and the push.
                repo.fetch().map_err(not_available)?;
                let base = repo.commit(&seen).map_err(not_available)?;
                Err(ForgeError::BaseMoved {
                    base: base.unwrap_or_else(|| onto.clone()),
                })
            }
        }
    }
}

impl Worktrees for GitForge {
    fn worktree(&mut self, seat: &SeatAddress) -> Result<Worktree, WorktreeError> {
        self.finish_removal(seat)?;
        let (branch, dir) = self.place(seat)?;
        if !self.has_worktree(&dir)? {
            if self.repo.git().is_there(&dir).map_err(unavailable)? {
                return Err(WorktreeError::Refused {
                    reason: format!("{dir:?} is there and is no worktree of the clone"),
                });
            }
            let repo = &self.repo;
            let path = dir.to_str().ok_or_else(|| WorktreeError::Refused {
                reason: format!("{dir:?} is not text"),
            })?;
            let added = match self.start(&branch)? {
                Start::Branch => repo.done(&["worktree", "add", "--quiet", path, &branch]),
                Start::Published { name } => {
                    let args = ["worktree", "add", "--quiet", "-b", &branch, path, &name];
                    repo.done(&args)
                }
                Start::New { base } => {
                    let args = [
                        "worktree",
                        "add",
                        "--quiet",
                        "--no-track",
                        "-b",
                        &branch,
                        path,
                        &base,
                    ];
                    repo.done(&args)
                }
            };
            added.map_err(unavailable)?;
        }
        let head = self.in_tree(&dir, &["rev-parse", "--verify", "HEAD^{commit}"])?;
        let head = head
            .text()
            .parse()
            .map_err(|error| WorktreeError::Unavailable {
                reason: format!("the head of the worktree: {error}"),
            })?;
        Ok(Worktree {
            path: dir,
            branch,
            head,
        })
    }

    fn remove(&mut self, seat: &SeatAddress) -> Result<(), WorktreeError> {
        self.finish_removal(seat)?;
        let (branch, dir) = self.place(seat)?;
        if !self.has_worktree(&dir)? {
            return Ok(());
        }
        if self.holds_unpublished(&branch, &dir)? {
            return Err(WorktreeError::NotPublished { seat: seat.clone() });
        }
        self.begin_removal(seat)?;
        self.finish_removal(seat)
    }

    fn discard(&mut self, seat: &SeatAddress) -> Result<(), WorktreeError> {
        self.begin_removal(seat)?;
        self.finish_removal(seat)
    }

    fn unpublished(&self, seat: &SeatAddress) -> Result<Unpublished, WorktreeError> {
        let (branch, path) = self.existing(seat)?;
        let strange = |error: maykr_core::ParseError| WorktreeError::Unavailable {
            reason: format!("git listed what is no commit: {error}"),
        };
        let head = self.in_tree(&path, &["rev-parse", "--verify", "HEAD^{commit}"])?;
        let head = head.text().parse().map_err(strange)?;
        // The same two questions as `holds_unpublished`.
        let local = format!("refs/heads/{branch}");
        let remotes = format!("--remotes={REMOTE}");
        let listed = self.in_tree(
            &path,
            &[
                "log",
                "--reverse",
                "--topo-order",
                "--format=%H %s",
                "HEAD",
                &local,
                "--not",
                &remotes,
            ],
        )?;
        let commits = listed.stdout.lines().map(|line| {
            let (id, subject) = line.split_once(' ').unwrap_or((line, ""));
            let id = id.parse().map_err(strange)?;
            let subject = subject.to_owned();
            Ok(LoneCommit { id, subject })
        });
        let commits = commits.collect::<Result<_, WorktreeError>>()?;
        let changed = ["status", "--porcelain", "--untracked-files=normal"];
        let changed = self.in_tree(&path, &changed)?;
        let changes = changed.stdout.lines().map(str::to_owned).collect();
        Ok(Unpublished {
            path,
            head,
            commits,
            changes,
        })
    }

    fn sync(&mut self) -> Result<(), WorktreeError> {
        self.repo.fetch().map_err(unavailable)
    }

    fn publish(&mut self, seat: &SeatAddress) -> Result<CommitId, WorktreeError> {
        let (branch, dir) = self.existing(seat)?;
        let local = format!("refs/heads/{branch}");
        let spec = format!("{local}:{local}");
        let run = self
            .repo
            .git()
            .run(&dir, &["push", "--porcelain", REMOTE, &spec]);
        let ran = run.map_err(unavailable)?;
        if !ran.ok() {
            let rejected = ran.stdout.lines().any(|line| line.starts_with("!\t"));
            return Err(if rejected {
                WorktreeError::Refused {
                    reason: format!("the remote does not take {branch} as it is"),
                }
            } else {
                unavailable(Failure {
                    reason: ran.complaint(),
                })
            });
        }
        let head = self.repo.commit(&local).map_err(unavailable)?;
        head.ok_or_else(|| WorktreeError::NoWorktree { seat: seat.clone() })
    }

    fn published(&self, seat: &SeatAddress) -> Result<Option<CommitId>, WorktreeError> {
        let (branch, _) = self.place(seat)?;
        let name = format!("refs/remotes/{REMOTE}/{branch}");
        self.repo.commit(&name).map_err(unavailable)
    }

    fn ahead(&self, seat: &SeatAddress) -> Result<Vec<CommitId>, WorktreeError> {
        let (_, dir) = self.existing(seat)?;
        let base = self.repo.seen_base();
        let args = [
            "rev-list",
            "--reverse",
            "--topo-order",
            "HEAD",
            "--not",
            &base,
        ];
        let listed = self.in_tree(&dir, &args)?;
        let commits = listed.stdout.lines().map(str::parse);
        commits
            .collect::<Result<Vec<CommitId>, _>>()
            .map_err(|error| WorktreeError::Unavailable {
                reason: format!("git listed what is no commit: {error}"),
            })
    }
}
