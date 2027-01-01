//! The landing: what may land is put on the remote's main line with the git
//! of the user who runs it, and so with that user's name and login.
//!
//! It is made in a repository of its own in the temporary directory, which
//! is gone afterwards. It borrows the objects of the repository it is run
//! in, where there is one, so only what is missing there is fetched. That
//! repository is only read: no file of its working tree, no index, no
//! branch and no object of it changes, and nothing it configures, a hook or
//! another remote, takes part. No hook the user has configured runs either.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use std::{fs, io};

use maykr_core::{ForgeError, Lander, MayLand, Put};

use crate::not_available;
use crate::repo::REMOTE;
use crate::{Failure, Git, Repo};

/// Tells the repositories of one process apart.
static NEXT: AtomicU32 = AtomicU32::new(0);

/// Lands with the git of the user this process runs as.
#[derive(Debug)]
pub struct UserLander {
    git: Git,
    /// Where it is run.
    here: PathBuf,
}

/// A repository for one landing, removed when it is dropped.
struct Own {
    dir: PathBuf,
}

impl Drop for Own {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Own {
    fn new() -> io::Result<Self> {
        use std::os::unix::fs::DirBuilderExt;
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let now = now.unwrap_or_default().as_nanos();
        let name = format!("maykr-land-{}-{now}-{n}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        // Not one that is there: it is this landing's alone.
        fs::DirBuilder::new().mode(0o700).create(&dir)?;
        Ok(Self { dir })
    }
}

impl UserLander {
    /// `git` is the program, `here` the directory the landing is run in.
    pub fn new(git: impl Into<PathBuf>, here: impl Into<PathBuf>) -> Self {
        Self {
            git: Git::of_user(git),
            here: here.into(),
        }
    }

    /// One more variable for every `git`.
    #[must_use]
    pub fn env(mut self, name: &str, value: impl Into<std::ffi::OsString>) -> Self {
        self.git = self.git.env(name, value);
        self
    }

    /// How long one `git` may take before it is killed.
    #[must_use]
    pub fn patience(mut self, patience: Duration) -> Self {
        self.git = self.git.patience(patience);
        self
    }

    /// The objects of the repository it is run in. `None`: there is none, or
    /// not all of its history is there, and git would take what is for whole.
    fn objects_here(&self) -> Option<PathBuf> {
        let args = [
            "rev-parse",
            "--path-format=absolute",
            "--is-shallow-repository",
            "--git-path",
            "objects",
        ];
        let ran = self
            .git
            .run(&self.here, &args)
            .ok()
            .filter(|ran| ran.ok())?;
        let (shallow, objects) = ran.text().split_once('\n')?;
        let partial = ["config", "--get-regexp", r"^remote\..*\.promisor$"];
        let partial = self.git.run(&self.here, &partial).ok()?;
        let whole = shallow == "false" && partial.text().is_empty();
        whole.then(|| PathBuf::from(objects))
    }

    fn repository(&self, own: &Own, may: &MayLand) -> Result<Repo, Failure> {
        // No hook that is only in the user's configuration runs either.
        let git = self.git.clone().hooks_off(&own.dir)?;
        let repo = Repo::new(git.clone(), own.dir.clone(), may.branch.clone());
        // Not a bare one: a user may forbid git to find such by itself.
        let branch = may.branch.as_str();
        repo.done(&["init", "--quiet", "--template=", "--initial-branch", branch])?;
        repo.done(&["remote", "add", REMOTE, &may.remote])?;
        // What is configured for this remote or this place counts by now.
        let git = git.hooks_off(&own.dir)?;
        let repo = Repo::new(git, own.dir.clone(), may.branch.clone());
        if let Some(objects) = self.objects_here() {
            borrow(&own.dir, &objects).map_err(|error| Failure {
                reason: format!("the objects at hand cannot be borrowed: {error}"),
            })?;
        }
        Ok(repo)
    }

    fn put(&self, may: &MayLand, still: &mut dyn FnMut() -> bool) -> Result<Put, Failure> {
        let MayLand {
            bead, head, onto, ..
        } = may;
        let own = Own::new().map_err(|error| Failure {
            reason: format!("no directory for the landing can be made: {error}"),
        })?;
        let repo = self.repository(&own, may)?;
        repo.fetch()?;
        let base = repo.fetched_base()?;
        if !repo.has(head)? {
            let reason = format!("{head} is not on the remote");
            return Err(Failure { reason });
        }
        if repo.within(head, &base)? {
            return Ok(Put::Done);
        }
        if base != *onto {
            return Ok(Put::Moved);
        }
        let message = format!("Land {bead}\n\nMerge {head} onto {onto}.");
        let Ok(commit) = repo.landing_commit((head, onto), &message, None)? else {
            let reason = format!("{head} does not go onto {onto} here");
            return Err(Failure { reason });
        };
        let tree = repo.tree_of(&commit)?;
        if tree != may.tree {
            let reason = format!(
                "the git here makes the tree {tree} of {head} on {onto}, and the gate judged {}",
                may.tree
            );
            return Err(Failure { reason });
        }
        if !still() {
            return Ok(Put::Moved);
        }
        repo.put_on_base(&commit, onto)
    }
}

/// Lets a repository read the objects of another beside its own.
fn borrow(dir: &Path, objects: &Path) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let info = dir.join(".git/objects/info");
    fs::create_dir_all(&info)?;
    let mut line = objects.as_os_str().as_bytes().to_vec();
    line.push(b'\n');
    fs::write(info.join("alternates"), line)
}

impl Lander for UserLander {
    fn land(&mut self, may: &MayLand, still: &mut dyn FnMut() -> bool) -> Result<Put, ForgeError> {
        self.put(may, still).map_err(not_available)
    }
}
