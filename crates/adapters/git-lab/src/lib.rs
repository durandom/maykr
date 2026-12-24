//! Throwaway git repositories for the tests of the adapters.
//!
//! A `Lab` is a new temporary directory with a bare repository that plays
//! the remote, and a clone of it in which the lab writes commits as the
//! rest of the world would. Every `git` it runs is the one of the system,
//! named by its absolute path, in an environment that is made here and
//! holds nothing of the host: no user configuration, no system
//! configuration, no credential helper, no hooks, no prompt. Nothing
//! leaves the machine: the remote is a directory.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard};

use maykr_core::CommitId;

/// Names another `git` than the system's for the tests, by absolute path.
pub const GIT_ENV: &str = "MAYKR_TEST_GIT";

static NEXT: AtomicU32 = AtomicU32::new(0);

/// One lab at a time in a test process. Every step of a test on a lab is a
/// `git` process or several; on a machine that looks at every new process
/// and file, many of them at once take far longer than one after the other.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// A throwaway directory below the temporary directory of the system. It
/// is removed when the value is dropped.
#[derive(Debug)]
pub struct Scratch {
    path: PathBuf,
}

impl Scratch {
    /// A new, empty directory.
    pub fn new(what: &str) -> Self {
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let name = format!("v2-{what}-{}-{n}", std::process::id());
        // The real path: git prints paths without the links in them.
        let root = std::env::temp_dir();
        let root = root.canonicalize().unwrap_or(root);
        let path = root.join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("a scratch directory");
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// The `git` of the system, by absolute path: never one that a `PATH`
/// finds, which on a developer machine may be a wrapper.
pub fn git_program() -> PathBuf {
    if let Some(named) = std::env::var_os(GIT_ENV).filter(|named| !named.is_empty()) {
        let named = PathBuf::from(named);
        assert!(named.is_absolute(), "{GIT_ENV} must be an absolute path");
        return named;
    }
    let places = [
        "/usr/bin/git",
        "/usr/local/bin/git",
        "/opt/homebrew/bin/git",
    ];
    let found = places.iter().map(Path::new).find(|place| place.is_file());
    let Some(found) = found else {
        panic!("no git in {places:?}; name one with {GIT_ENV}");
    };
    found.to_owned()
}

/// The whole environment of a `git` that knows nothing of its host. `home`
/// is an empty directory of the test.
pub fn clean_env(home: &Path) -> Vec<(OsString, OsString)> {
    let pairs: [(&str, OsString); 12] = [
        ("PATH", "/usr/bin:/bin".into()),
        ("HOME", home.into()),
        ("XDG_CONFIG_HOME", home.join("xdg").into()),
        ("GIT_CONFIG_NOSYSTEM", "1".into()),
        ("GIT_CONFIG_SYSTEM", "/dev/null".into()),
        ("GIT_CONFIG_GLOBAL", "/dev/null".into()),
        ("GIT_TERMINAL_PROMPT", "0".into()),
        ("GIT_AUTHOR_NAME", "A Test".into()),
        ("GIT_AUTHOR_EMAIL", "test@example.invalid".into()),
        ("GIT_COMMITTER_NAME", "A Test".into()),
        ("GIT_COMMITTER_EMAIL", "test@example.invalid".into()),
        ("LC_ALL", "C".into()),
    ];
    pairs
        .into_iter()
        .map(|(name, value)| (name.into(), value))
        .collect()
}

/// A bare remote in a temporary directory, with a main line of one commit,
/// and the means to change it as the rest of the world would.
#[derive(Debug)]
pub struct Lab {
    scratch: Scratch,
    git: PathBuf,
    /// Held as long as the lab lives. Declared last: it is let go after
    /// the directory is removed.
    _turn: MutexGuard<'static, ()>,
}

/// The name of the main line in every lab.
pub const MAIN: &str = "main";

impl Lab {
    /// A new lab. `what` is a short word for the name of its directory.
    pub fn new(what: &str) -> Self {
        // A test that failed on its lab still let the next one have a turn.
        let turn = ONE_AT_A_TIME
            .lock()
            .unwrap_or_else(|failed| failed.into_inner());
        let lab = Self {
            scratch: Scratch::new(what),
            git: git_program(),
            _turn: turn,
        };
        fs::create_dir_all(lab.home()).expect("a home");
        let (remote, author) = (lab.remote(), lab.author());
        let (remote, author) = (
            remote.to_str().expect("text"),
            author.to_str().expect("text"),
        );
        let root = lab.scratch.path().to_owned();
        lab.git(&root, &["init", "-q", "--bare", "-b", MAIN, remote]);
        lab.git(&root, &["init", "-q", "-b", MAIN, author]);
        lab.git(&lab.author(), &["remote", "add", "origin", remote]);
        fs::write(lab.author().join("a.txt"), "one\n").expect("a file");
        lab.git(&lab.author(), &["add", "."]);
        lab.git(&lab.author(), &["commit", "-q", "-m", "The first commit"]);
        lab.git(&lab.author(), &["push", "-q", "origin", MAIN]);
        lab
    }

    /// The `git` every command of the lab runs.
    pub fn program(&self) -> &Path {
        &self.git
    }

    /// The empty home of every `git` of the lab.
    pub fn home(&self) -> PathBuf {
        self.scratch.path().join("home")
    }

    /// The bare repository that plays the remote.
    pub fn remote(&self) -> PathBuf {
        self.scratch.path().join("remote.git")
    }

    /// The clone in which the lab writes its commits.
    fn author(&self) -> PathBuf {
        self.scratch.path().join("author")
    }

    /// A path in the lab's directory, for whatever a test puts there.
    pub fn dir(&self, name: &str) -> PathBuf {
        self.scratch.path().join(name)
    }

    /// A `git` command in the clean environment, in a directory.
    pub fn command(&self, cwd: &Path) -> Command {
        let mut command = Command::new(&self.git);
        command.env_clear().envs(clean_env(&self.home()));
        command.current_dir(cwd);
        command
    }

    /// Runs `git` and gives what came of it, whatever that is.
    pub fn try_git(&self, cwd: &Path, args: &[&str]) -> Output {
        let run = self.command(cwd).args(args).output();
        run.unwrap_or_else(|error| panic!("{:?} cannot be run: {error}", self.git))
    }

    /// Runs `git`, expects it to succeed and gives what it printed, without
    /// the blanks around it.
    pub fn git(&self, cwd: &Path, args: &[&str]) -> String {
        let output = self.try_git(cwd, args);
        assert!(
            output.status.success(),
            "git {args:?} in {cwd:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    /// The commit a name stands for in a repository.
    pub fn commit_of(&self, repository: &Path, name: &str) -> CommitId {
        let name = format!("{name}^{{commit}}");
        let id = self.git(repository, &["rev-parse", "--verify", &name]);
        id.parse().expect("a commit id")
    }

    /// The tip of the main line on the remote.
    pub fn tip(&self) -> CommitId {
        self.commit_of(&self.remote(), MAIN)
    }

    /// The head of a branch on the remote, when it is there.
    pub fn on_remote(&self, branch: &str) -> Option<CommitId> {
        let name = format!("refs/heads/{branch}^{{commit}}");
        let output = self.try_git(&self.remote(), &["rev-parse", "--verify", "-q", &name]);
        let text = String::from_utf8_lossy(&output.stdout);
        output
            .status
            .success()
            .then(|| text.trim().parse().expect("a commit id"))
    }

    /// Writes a file in a working tree and commits it. Gives the commit.
    /// The file may lie in a directory that is not there yet.
    pub fn commit_in(&self, tree: &Path, file: &str, text: &str) -> CommitId {
        let path = tree.join(file);
        fs::create_dir_all(path.parent().expect("a file in a tree")).expect("a directory");
        fs::write(path, text).expect("a file");
        self.git(tree, &["add", "--", file]);
        let message = format!("Change {file}");
        self.git(tree, &["commit", "-q", "-m", &message]);
        self.commit_of(tree, "HEAD")
    }

    /// Makes a commit that sets `file` to `text` on top of `at`, and puts
    /// it on the remote as `branch`. Gives the commit: a head somebody
    /// published.
    pub fn branch(&self, branch: &str, at: &CommitId, file: &str, text: &str) -> CommitId {
        let author = self.author();
        self.git(&author, &["fetch", "-q", "origin"]);
        self.git(&author, &["checkout", "-q", "-B", branch, at.as_str()]);
        let head = self.commit_in(&author, file, text);
        let spec = format!("+{branch}:refs/heads/{branch}");
        self.git(&author, &["push", "-q", "origin", &spec]);
        head
    }

    /// Puts a commit with a history of its own on the remote as `branch`:
    /// a head that has nothing in common with the main line. Gives it.
    pub fn orphan(&self, branch: &str, file: &str, text: &str) -> CommitId {
        let author = self.author();
        self.git(&author, &["checkout", "-q", "--orphan", branch]);
        self.git(&author, &["rm", "-q", "-r", "-f", "--ignore-unmatch", "."]);
        let head = self.commit_in(&author, file, text);
        let spec = format!("+{branch}:refs/heads/{branch}");
        self.git(&author, &["push", "-q", "origin", &spec]);
        head
    }

    /// Moves the main line on the remote by a commit that sets `file` to
    /// `text`, as when somebody else lands. Gives the new tip.
    pub fn land(&self, file: &str, text: &str) -> CommitId {
        let tip = self.tip();
        self.branch(MAIN, &tip, file, text)
    }

    /// Moves the main line on the remote by a commit that touches a file
    /// of its own. Gives the new tip.
    pub fn advance(&self) -> CommitId {
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        self.land(&format!("advance-{n}.txt"), "moved\n")
    }

    /// From now on the remote cannot be reached: it is not where it was.
    pub fn cut_off(&self) {
        let gone = self.scratch.path().join("remote.gone");
        fs::rename(self.remote(), gone).expect("the remote is moved away");
    }

    /// Brings the remote back as it was.
    pub fn restore(&self) {
        let gone = self.scratch.path().join("remote.gone");
        fs::rename(gone, self.remote()).expect("the remote is moved back");
    }

    /// From now on the remote takes no push to its main line that brings
    /// this commit, as a ruleset of a hosted forge would.
    pub fn refuse(&self, commit: &CommitId) {
        use std::io::Write;
        use std::os::unix::fs::PermissionsExt;

        let remote = self.remote();
        let mut list = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(remote.join("refused"))
            .expect("the list of refused commits");
        writeln!(list, "{commit}").expect("the list is written");
        let hook = remote.join("hooks").join("update");
        fs::create_dir_all(remote.join("hooks")).expect("the hooks of the remote");
        fs::write(&hook, REFUSING_HOOK).expect("the hook");
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).expect("the hook runs");
    }
}

/// The `update` hook of a remote that refuses commits: it is asked for
/// every branch a push moves, and says no for the main line when the push
/// brings a commit of the list.
const REFUSING_HOOK: &str = r#"#!/bin/sh
[ "$1" = refs/heads/main ] || exit 0
for commit in $(git rev-list "$2..$3"); do
    if grep -qx "$commit" refused; then
        echo "the ruleset of the main line refuses $commit" >&2
        exit 1
    fi
done
exit 0
"#;
