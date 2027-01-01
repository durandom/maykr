//! One clone and what the adapters ask of it in git's own terms: what the
//! remote has, what a head on a base comes to, and the one way a commit
//! gets onto the main line.
//!
//! Gate and Forge share `candidate`: the gate checks exactly the tree that
//! a landing would put on the main line.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use maykr_core::{CommitId, Put};

use crate::git::{Failure, Git, Ran, without_login};

/// The name of the remote in every clone the adapter works on.
pub const REMOTE: &str = "origin";

/// The oldest `git` the adapter works with: it merges without a working
/// tree, which `git merge-tree --write-tree` does since this version.
pub const OLDEST_GIT: (u32, u32) = (2, 38);

/// A clone of the Project's repository on this host, and the name of its
/// main line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    git: Git,
    path: PathBuf,
    base: String,
}

/// What landing a head on a base comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Candidate {
    /// The head has the base in it: the main line moves forward to the
    /// head itself.
    Forward,
    /// The head lacks commits of the base and goes onto it without a
    /// conflict: a merge with this tree.
    Merge { tree: String },
    /// The head does not go onto the base as it is. The paths are the
    /// files both sides changed; there are none when the two have no
    /// history in common.
    Conflict { paths: Vec<String> },
}

/// Who a commit of the adapter is by: the coordinator's identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub name: String,
    pub email: String,
}

fn commit_id(text: &str) -> Result<CommitId, Failure> {
    let text = text.trim();
    text.parse()
        .map_err(|error| Failure::new(format!("git gave {text:?} for a commit: {error}")))
}

impl Repo {
    pub(crate) fn new(git: Git, path: PathBuf, base: String) -> Self {
        Self { git, path, base }
    }

    pub fn git(&self) -> &Git {
        &self.git
    }

    /// Where the clone is.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The name of the main line.
    pub fn base_name(&self) -> &str {
        &self.base
    }

    /// The main line as the clone last saw it on the remote.
    pub fn seen_base(&self) -> String {
        format!("refs/remotes/{REMOTE}/{}", self.base)
    }

    /// Runs `git` in the clone to its end.
    pub fn run<S: AsRef<OsStr>>(&self, args: &[S]) -> Result<Ran, Failure> {
        self.git.run(&self.path, args)
    }

    /// Runs `git` in the clone and expects it to succeed.
    pub fn done<S: AsRef<OsStr>>(&self, args: &[S]) -> Result<Ran, Failure> {
        let ran = self.run(args)?;
        if !ran.ok() {
            return Err(Failure::new(ran.complaint()));
        }
        Ok(ran)
    }

    /// The commit a name stands for in the clone, when it stands for one.
    pub fn commit(&self, name: &str) -> Result<Option<CommitId>, Failure> {
        let name = format!("{name}^{{commit}}");
        let ran = self.run(&[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &name,
        ])?;
        if !ran.ok() {
            return Ok(None);
        }
        commit_id(ran.text()).map(Some)
    }

    /// The main line as the last fetch brought it.
    pub fn fetched_base(&self) -> Result<CommitId, Failure> {
        let name = &self.base;
        let base = self.commit(&self.seen_base())?;
        base.ok_or_else(|| Failure::new(format!("the remote has no branch {name}")))
    }

    /// The id of the tree of a commit.
    pub fn tree_of(&self, commit: &CommitId) -> Result<String, Failure> {
        let name = format!("{commit}^{{tree}}");
        let ran = self.done(&["rev-parse", "--verify", "--end-of-options", &name])?;
        Ok(ran.text().to_owned())
    }

    /// Whether the clone holds a commit.
    pub fn has(&self, commit: &CommitId) -> Result<bool, Failure> {
        Ok(self.commit(commit.as_str())?.is_some())
    }

    /// Brings the clone up to date with the remote: the main line and every
    /// branch as they are there now.
    pub fn fetch(&self) -> Result<(), Failure> {
        self.done(&["fetch", "--quiet", "--prune", REMOTE])?;
        Ok(())
    }

    /// The tip of the main line as the remote has it now. The remote is
    /// asked; the clone is not changed.
    pub fn remote_base(&self) -> Result<CommitId, Failure> {
        let name = format!("refs/heads/{}", self.base);
        let ran = self.done(&["ls-remote", REMOTE, &name])?;
        let line = ran.stdout.lines().find(|line| line.ends_with(&name));
        let Some((id, _)) = line.and_then(|line| line.split_once('\t')) else {
            let base = &self.base;
            return Err(Failure::new(format!("the remote has no branch {base}")));
        };
        commit_id(id)
    }

    /// Whether `commit` is `of` or lies before it.
    pub fn within(&self, commit: &CommitId, of: &CommitId) -> Result<bool, Failure> {
        let args = ["merge-base", "--is-ancestor", commit.as_str(), of.as_str()];
        let ran = self.run(&args)?;
        match ran.code {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err(Failure::new(ran.complaint())),
        }
    }

    /// What landing `head` on `base` comes to. Nothing is changed: the
    /// merge is worked out without a working tree.
    pub fn candidate(&self, head: &CommitId, base: &CommitId) -> Result<Candidate, Failure> {
        if self.within(base, head)? {
            return Ok(Candidate::Forward);
        }
        // A head with a history of its own: git calls merging it a
        // failure. For a landing it is a head that does not go onto the
        // base, and it stays one however often it is asked.
        let common = self.run(&["merge-base", base.as_str(), head.as_str()])?;
        match common.code {
            Some(0) => {}
            Some(1) => return Ok(Candidate::Conflict { paths: Vec::new() }),
            _ => return Err(Failure::new(common.complaint())),
        }
        let args = [
            "merge-tree",
            "--write-tree",
            "--name-only",
            "--no-messages",
            base.as_str(),
            head.as_str(),
        ];
        let ran = self.run(&args)?;
        let mut lines = ran.stdout.lines();
        match ran.code {
            Some(0) => {
                let tree = lines.next().unwrap_or_default().trim().to_owned();
                if tree.is_empty() {
                    return Err(Failure::new("git gave no tree for the merge"));
                }
                Ok(Candidate::Merge { tree })
            }
            Some(1) => {
                let paths = lines.skip(1).map(str::to_owned);
                let paths = paths.filter(|path| !path.is_empty()).collect();
                Ok(Candidate::Conflict { paths })
            }
            _ => Err(Failure::new(ran.complaint())),
        }
    }

    /// Makes the commit that merges `head` into `base` with the tree given.
    /// It is on no branch: nothing is changed that anybody sees. Without a
    /// name it is by whom the git has.
    pub fn merge_commit(
        &self,
        tree: &str,
        (base, head): (&CommitId, &CommitId),
        message: &str,
        by: Option<&Identity>,
    ) -> Result<CommitId, Failure> {
        let args = [
            "commit-tree",
            tree,
            "-p",
            base.as_str(),
            "-p",
            head.as_str(),
            "-m",
            message,
        ];
        let env = by.map(|by| {
            [
                ("GIT_AUTHOR_NAME", by.name.as_str()),
                ("GIT_AUTHOR_EMAIL", by.email.as_str()),
                ("GIT_COMMITTER_NAME", by.name.as_str()),
                ("GIT_COMMITTER_EMAIL", by.email.as_str()),
            ]
        });
        let env = env.as_ref().map_or(&[][..], |env| &env[..]);
        let ran = self.git.run_with(&self.path, &args, env)?;
        if !ran.ok() {
            return Err(Failure::new(ran.complaint()));
        }
        commit_id(ran.text())
    }

    /// The commit a landing of `head` on `base` would put on the main
    /// line: the head itself, or a merge commit made for it. `None` when
    /// the head does not go onto the base; the paths say where.
    pub fn landing_commit(
        &self,
        (head, base): (&CommitId, &CommitId),
        message: &str,
        by: Option<&Identity>,
    ) -> Result<Result<CommitId, Vec<String>>, Failure> {
        Ok(match self.candidate(head, base)? {
            Candidate::Forward => Ok(head.clone()),
            Candidate::Merge { tree } => Ok(self.merge_commit(&tree, (base, head), message, by)?),
            Candidate::Conflict { paths } => Err(paths),
        })
    }

    /// Puts a commit on the main line of the remote, which must stand at
    /// `onto`: the remote itself compares and swaps, so nothing that
    /// landed in between is ever overwritten. The commit must have `onto`
    /// in it. No tag goes along, whatever the git is configured to send.
    pub fn put_on_base(&self, commit: &CommitId, onto: &CommitId) -> Result<Put, Failure> {
        let name = format!("refs/heads/{}", self.base);
        let lease = format!("--force-with-lease={name}:{onto}");
        let spec = format!("{commit}:{name}");
        let ran = self.run(&[
            "push",
            "--porcelain",
            "--no-follow-tags",
            &lease,
            REMOTE,
            &spec,
        ])?;
        if ran.ok() {
            return Ok(Put::Done);
        }
        // `!<tab><from>:<to><tab>[rejected] (stale info)` and the like.
        let verdict = ran.stdout.lines().find_map(|line| {
            let mut fields = line.strip_prefix("!\t")?.split('\t');
            fields.nth(1)
        });
        match verdict {
            Some(why) if why.starts_with("[remote rejected]") => Ok(Put::Refused {
                reason: remote_said(&ran).unwrap_or_else(|| why.to_owned()),
            }),
            Some(why) if why.starts_with("[rejected]") => Ok(Put::Moved),
            _ => Err(Failure::new(ran.complaint())),
        }
    }

    /// Where a head that the main line `tip` has in it landed: the oldest
    /// commit of the main line that has the head in it. That is the head
    /// itself when the main line went forward to it, and the merge commit
    /// when it was merged.
    pub fn landed_as(&self, head: &CommitId, tip: &CommitId) -> Result<CommitId, Failure> {
        let line = self.done(&["rev-list", "--first-parent", tip.as_str()])?;
        if line.stdout.lines().any(|commit| commit == head.as_str()) {
            return Ok(head.clone());
        }
        // The commits of the main line the head does not have, newest
        // first, and those of all commits that came out of the head.
        let range = format!("{head}..{tip}");
        let line = self.done(&["rev-list", "--first-parent", &range])?;
        let after = self.done(&["rev-list", "--ancestry-path", &range])?;
        let after: std::collections::BTreeSet<&str> = after.stdout.lines().collect();
        let oldest = line.stdout.lines().rfind(|commit| after.contains(commit));
        match oldest {
            Some(commit) => commit_id(commit),
            None => Err(Failure::new(format!(
                "{head} is in {tip}, and no commit of the main line brought it"
            ))),
        }
    }

    /// Checks a commit out into a new directory, on no branch: a clean
    /// working tree of exactly that commit, for a check to run in.
    pub fn check_out(&self, commit: &CommitId, dir: &Path) -> Result<(), Failure> {
        let dir = dir.as_os_str();
        let args: [&OsStr; 6] = [
            "worktree".as_ref(),
            "add".as_ref(),
            "--quiet".as_ref(),
            "--detach".as_ref(),
            dir,
            commit.as_str().as_ref(),
        ];
        self.done(&args)?;
        Ok(())
    }

    /// Forgets working trees whose directory is gone.
    pub fn prune(&self) -> Result<(), Failure> {
        self.done(&["worktree", "prune"])?;
        Ok(())
    }
}

/// What the remote itself said when it refused a push, without the
/// decoration of the transport.
fn remote_said(ran: &Ran) -> Option<String> {
    let said = ran.stderr.lines().filter_map(|line| {
        let line = line.strip_prefix("remote: ")?.trim();
        (!line.is_empty() && !line.starts_with("error: hook declined")).then_some(line)
    });
    let said: Vec<&str> = said.collect();
    (!said.is_empty()).then(|| without_login(&said.join("; ")))
}
