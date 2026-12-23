//! Folder trust: the program asks, in its window, whether the directory
//! it is started in is trusted, and waits for the answer. A Session of
//! vega's must not wait, so the daemon gives the answer before the start.
//!
//! Read from https://code.claude.com/docs (settings, permissions,
//! worktrees), not from memory:
//!
//! - The answer is kept in the state file of the user, `~/.claude.json`,
//!   as `projects["<path>"].hasTrustDialogAccepted = true`. No flag, no
//!   variable and no settings key answers it for the terminal program.
//! - The path is the root of the repository the directory lies in; in a
//!   worktree it is the root of the main checkout; outside a repository
//!   it is the directory itself. A trusted directory covers what lies
//!   below it.
//! - Trust for the home directory is never kept.
//!
//! The writer is adapted from vega 1.0
//! (`crates/vega-herdr/src/launch.rs`, `trust_claude_in` and `set_trust`):
//! under the program's own lock, on a fresh read, it sets that one key,
//! puts the new file in place of the old one in one step and reads it
//! back. vega 1.0 saw the program (2.1.296) walk from the directory up to
//! the top of the working tree and no further, which in a worktree is the
//! worktree and not the main checkout. So both are written: the top of
//! the working tree, and for a worktree the root of its main checkout.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};
use vega_core::harness_config::{ConfigError, Host, Trusted};

use crate::host::{Lock, read_object, replace, text_of, unreadable};

/// The state file of the program, in the home of its user.
pub const STATE: &str = ".claude.json";

pub fn state_file(host: &Host) -> PathBuf {
    host.home.join(STATE)
}

/// The path with its links followed, as the program keys it (`/tmp` is
/// `/private/tmp` on a Mac). A path that is not there stays as it is.
fn real(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_owned())
}

/// The top of the working tree `dir` lies in: the nearest directory with
/// a `.git`. Outside a repository it is `dir`.
fn toplevel(dir: &Path) -> &Path {
    let top = dir.ancestors().find(|at| at.join(".git").exists());
    top.unwrap_or(dir)
}

/// The root of the main checkout, when `top` is a worktree of a normal
/// clone: its `.git` is a file that points into `<root>/.git/worktrees/`.
fn main_checkout(top: &Path) -> Option<PathBuf> {
    // A directory cannot be read as a text: a main checkout gives none.
    let text = std::fs::read_to_string(top.join(".git")).ok()?;
    let named = text.lines().find_map(|line| line.strip_prefix("gitdir:"))?;
    let gitdir = top.join(named.trim());
    let worktrees = gitdir.parent()?;
    let common = worktrees.parent()?;
    if worktrees.file_name()? != "worktrees" || common.file_name()? != ".git" {
        return None;
    }
    common.parent().map(real)
}

/// Whether the state says the path is trusted. The program looks the
/// path up as it is, so nothing is done to it here either.
pub fn trusts(state: &Map<String, Value>, path: &str) -> bool {
    let project = state.get("projects").and_then(|all| all.get(path));
    project.and_then(|project| project.get("hasTrustDialogAccepted")) == Some(&json!(true))
}

/// Marks the path trusted and leaves everything else of its entry. False
/// when the state is not shaped as the program writes it.
fn set_trust(state: &mut Map<String, Value>, path: &str) -> bool {
    let projects = state.entry("projects").or_insert_with(|| json!({}));
    let Some(projects) = projects.as_object_mut() else {
        return false;
    };
    let project = projects.entry(path).or_insert_with(|| json!({}));
    let Some(project) = project.as_object_mut() else {
        return false;
    };
    project.insert("hasTrustDialogAccepted".to_owned(), json!(true));
    true
}

fn refused(reason: String) -> ConfigError {
    ConfigError::Refused { reason }
}

/// The paths to write so that the program started in `dir` does not ask,
/// given what the state trusts already.
fn wanted(state: &Map<String, Value>, dir: &Path, home: &Path) -> Result<Vec<String>, ConfigError> {
    let text = |path: &Path| match path.to_str() {
        Some(text) => Ok(text.to_owned()),
        None => Err(refused(format!("{} is not text", path.display()))),
    };
    let top = toplevel(dir);
    if dir == home || top == home {
        let why = "the harness keeps no trust for a home directory: a session works below it";
        return Err(refused(format!("{}: {why}", dir.display())));
    }
    let mut wanted = Vec::new();
    // The program's own walk: the directory and what lies above it, up to
    // the top of the working tree.
    let mut walk = dir.ancestors().take_while(|at| at.starts_with(top));
    let trusted = walk.try_fold(false, |any, at| Ok(any || trusts(state, &text(at)?)));
    if !trusted? {
        wanted.push(text(top)?);
    }
    if let Some(main) = main_checkout(top).filter(|main| main != home) {
        let main = text(&main)?;
        if !trusts(state, &main) {
            wanted.push(main);
        }
    }
    Ok(wanted)
}

fn read(file: &Path) -> Result<Map<String, Value>, ConfigError> {
    read_object(file)?.ok_or_else(|| {
        let why = "it is not there: the harness has not been run and logged in by this user";
        unreadable(file, why)
    })
}

/// Whether the program of the user of `home` would start in `dir`
/// without asking. It reads the state file and writes nothing.
pub fn is_trusted(file: &Path, dir: &Path, home: &Path) -> Result<bool, ConfigError> {
    if !dir.is_absolute() {
        return Err(refused(format!(
            "{} is not an absolute path",
            dir.display()
        )));
    }
    Ok(wanted(&read(file)?, &real(dir), &real(home))?.is_empty())
}

/// Makes the program of the user of `home` trust `dir`. Nothing is
/// written when it does already.
pub fn trust(file: &Path, dir: &Path, home: &Path) -> Result<Trusted, ConfigError> {
    if is_trusted(file, dir, home)? {
        return Ok(Trusted::Already);
    }
    let (dir, home) = (real(dir), real(home));
    let written = {
        // The program rewrites this file whenever it likes: look again
        // under its lock, and write what was read there.
        let _lock = Lock::take(file)?;
        let mut state = read(file)?;
        let paths = wanted(&state, &dir, &home)?;
        for path in &paths {
            if !set_trust(&mut state, path) {
                let why = "its projects are not shaped as the harness writes them";
                return Err(unreadable(file, why));
            }
        }
        if !paths.is_empty() {
            replace(file, &text_of(&state), false)?;
        }
        paths
    };
    let state = read(file)?;
    if let Some(lost) = written.iter().find(|path| !trusts(&state, path)) {
        let why = format!("the trust for {lost} was lost again: another program wrote the file");
        return Err(crate::host::not_written(file, why));
    }
    Ok(Trusted::New)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;
    use crate::host::with_suffix;

    /// A throwaway directory with a home in it that the harness has run
    /// in: the state file is there.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(state: &str) -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let nth = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("v2h-trust-{}-{nth}", std::process::id());
            let path = std::env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(path.join("home")).unwrap();
            let scratch = Self(path.canonicalize().unwrap());
            fs::write(scratch.file(), state).unwrap();
            scratch
        }

        fn home(&self) -> PathBuf {
            self.0.join("home")
        }

        fn file(&self) -> PathBuf {
            self.home().join(STATE)
        }

        fn dir(&self, name: &str) -> PathBuf {
            let dir = self.0.join(name);
            fs::create_dir_all(&dir).unwrap();
            dir
        }

        fn state(&self) -> Map<String, Value> {
            read_object(&self.file()).unwrap().unwrap()
        }

        fn trust(&self, dir: &Path) -> Result<Trusted, ConfigError> {
            trust(&self.file(), dir, &self.home())
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn key(path: &Path) -> &str {
        path.to_str().unwrap()
    }

    // From vega 1.0, `trust_claude_writes_atomically_and_keeps_the_rest`.
    #[test]
    fn trust_is_written_in_one_step_and_the_rest_of_the_state_stays() {
        let scratch = Scratch::new(r#"{"b": 1, "a": {"z": 1, "y": 2}, "projects": {}}"#);
        let dir = scratch.dir("work");

        assert_eq!(scratch.trust(&dir), Ok(Trusted::New));

        let state = scratch.state();
        assert!(trusts(&state, key(&dir)));
        assert_eq!(state["b"], json!(1));
        assert_eq!(state["a"], json!({"z": 1, "y": 2}));
        // No lock, no half-written file and no copy is left behind.
        assert!(!with_suffix(&scratch.file(), ".lock").exists());
        assert_eq!(fs::read_dir(scratch.home()).unwrap().count(), 1);
        // Asked again, nothing is written.
        let before = fs::read_to_string(scratch.file()).unwrap();
        assert_eq!(scratch.trust(&dir), Ok(Trusted::Already));
        assert_eq!(fs::read_to_string(scratch.file()).unwrap(), before);
    }

    #[test]
    fn a_state_file_that_is_broken_or_strange_stays_as_it_is() {
        for strange in [
            "{broken",
            "[]",
            r#"{"projects": []}"#,
            r#"{"projects": {"X": 1}}"#,
        ] {
            let scratch = Scratch::new("{}");
            let dir = scratch.dir("work");
            let strange = strange.replace('X', key(&dir));
            fs::write(scratch.file(), &strange).unwrap();

            let refused = scratch.trust(&dir).unwrap_err();

            assert!(
                matches!(refused, ConfigError::Unreadable { .. }),
                "{refused:?}"
            );
            assert_eq!(fs::read_to_string(scratch.file()).unwrap(), strange);
            assert_eq!(fs::read_dir(scratch.home()).unwrap().count(), 1);
        }
    }

    #[test]
    fn what_the_entry_of_a_directory_held_is_kept() {
        let scratch = Scratch::new("{}");
        let dir = scratch.dir("work");
        let state = json!({"projects": {key(&dir): {
            "hasTrustDialogAccepted": false,
            "allowedTools": ["x"],
        }}});
        fs::write(scratch.file(), state.to_string()).unwrap();

        assert_eq!(scratch.trust(&dir), Ok(Trusted::New));

        let entry = &scratch.state()["projects"][key(&dir)];
        assert_eq!(entry["allowedTools"], json!(["x"]));
        assert_eq!(entry["hasTrustDialogAccepted"], json!(true));
    }

    #[test]
    fn a_user_whose_harness_never_ran_gets_no_state_file_made_up() {
        let scratch = Scratch::new("{}");
        let dir = scratch.dir("work");
        fs::remove_file(scratch.file()).unwrap();

        let refused = scratch.trust(&dir).unwrap_err();

        assert!(
            refused.to_string().contains("has not been run"),
            "{refused}"
        );
        assert!(!scratch.file().exists());
    }

    #[test]
    fn the_home_directory_and_a_path_that_is_not_absolute_are_refused() {
        let scratch = Scratch::new("{}");
        for dir in [scratch.home(), PathBuf::from("work")] {
            let refused = scratch.trust(&dir).unwrap_err();
            assert!(
                matches!(refused, ConfigError::Refused { .. }),
                "{refused:?}"
            );
        }
        assert_eq!(fs::read_to_string(scratch.file()).unwrap(), "{}");
    }

    // From vega 1.0, `claude_walk_stops_at_the_git_toplevel`.
    #[test]
    fn trust_is_keyed_on_the_top_of_the_working_tree_and_a_parent_above_it_does_not_count() {
        let scratch = Scratch::new("{}");
        let repo = scratch.dir("src/app");
        fs::create_dir(repo.join(".git")).unwrap();
        let sub = scratch.dir("src/app/crates/core");
        // The directory above the repository is trusted: that is not the
        // repository.
        let above =
            json!({"projects": {key(&scratch.dir("src")): {"hasTrustDialogAccepted": true}}});
        fs::write(scratch.file(), above.to_string()).unwrap();

        assert_eq!(scratch.trust(&sub), Ok(Trusted::New));

        let state = scratch.state();
        assert!(trusts(&state, key(&repo)));
        assert!(!trusts(&state, key(&sub)));
        // The repository covers every directory in it.
        assert_eq!(scratch.trust(&repo), Ok(Trusted::Already));
        assert_eq!(
            scratch.trust(&scratch.dir("src/app/docs")),
            Ok(Trusted::Already)
        );
    }

    #[test]
    fn a_worktree_is_trusted_as_itself_and_as_its_main_checkout() {
        let scratch = Scratch::new("{}");
        let main = scratch.dir("src/app");
        fs::create_dir_all(main.join(".git/worktrees/fix")).unwrap();
        let worktree = scratch.dir("trees/fix");
        let gitdir = main.join(".git/worktrees/fix");
        fs::write(
            worktree.join(".git"),
            format!("gitdir: {}\n", gitdir.display()),
        )
        .unwrap();

        assert_eq!(scratch.trust(&worktree), Ok(Trusted::New));

        let state = scratch.state();
        assert!(trusts(&state, key(&worktree)));
        assert!(trusts(&state, key(&main)));
        assert_eq!(scratch.trust(&worktree), Ok(Trusted::Already));

        // A submodule's `.git` is a file too, and names no main checkout.
        let module = scratch.dir("src/app/vendor/lib");
        fs::write(module.join(".git"), "gitdir: ../../.git/modules/lib\n").unwrap();
        assert_eq!(main_checkout(&module), None);
    }

    #[test]
    fn a_lock_somebody_holds_is_waited_for_and_not_broken() {
        let scratch = Scratch::new("{}");
        let lock = with_suffix(&scratch.file(), ".lock");
        fs::create_dir(&lock).unwrap();

        let held = Lock::take_within(&scratch.file(), std::time::Duration::from_millis(120));

        assert!(matches!(held, Err(ConfigError::NotWritten { .. })));
        assert!(lock.exists(), "the lock of another program stays");
        fs::remove_dir(&lock).unwrap();
        drop(Lock::take(&scratch.file()).unwrap());
        assert!(!lock.exists());
    }
}
