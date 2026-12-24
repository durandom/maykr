//! Whether a clone, as a whole, holds work that is nowhere else: asked
//! before a clone is removed with every worktree beside it, by somebody who
//! knows no seat and no Project any more.

use std::path::Path;

use crate::{Failure, Git};

/// What the clone at `clone` or one of its worktrees holds and no remote
/// has, as the clone last saw the remotes: in words, or `None` for nothing.
/// A clone that cannot be asked is an error, never "nothing".
pub fn lone_work(git: &Git, clone: &Path) -> Result<Option<String>, Failure> {
    let done = |cwd: &Path, args: &[&str]| {
        let ran = git.run(cwd, args)?;
        if ran.ok() {
            return Ok(ran);
        }
        let reason = ran.complaint();
        Err(Failure { reason })
    };
    // Every reference there is: the branches, a stash, a tag.
    let lone = ["rev-list", "-n", "1", "--all", "--not", "--remotes"];
    let lone = done(clone, &lone)?;
    if !lone.text().is_empty() {
        let commit = lone.text();
        return Ok(Some(format!("the commit {commit}, which is not published")));
    }
    let listed = done(clone, &["worktree", "list", "--porcelain"])?;
    for tree in listed.stdout.split("\n\n") {
        let field = |name: &str| tree.lines().find_map(|line| line.strip_prefix(name));
        let Some(path) = field("worktree ") else {
            continue;
        };
        let dir = Path::new(path);
        if tree.lines().any(|line| line == "bare") || !git.is_there(dir)? {
            continue;
        }
        let changed = ["status", "--porcelain", "--untracked-files=normal"];
        if !done(dir, &changed)?.text().is_empty() {
            return Ok(Some(format!("changes in {path} that are not committed")));
        }
        // A worktree may stand at a commit no branch names.
        let head = ["rev-list", "-n", "1", "HEAD", "--not", "--remotes"];
        let head = done(dir, &head)?;
        if !head.text().is_empty() {
            let commit = head.text();
            return Ok(Some(format!(
                "the commit {commit} in {path}, which is not published"
            )));
        }
    }
    Ok(None)
}
