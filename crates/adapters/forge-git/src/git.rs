//! How the adapter runs `git`: which program, in which environment, and for
//! how long.
//!
//! Nothing of the environment the daemon was started in reaches `git`: no
//! user or system configuration, no hook of the host, no credential helper,
//! no prompt, no `GIT_DIR` of a hook the daemon might run under. What a
//! `git` of the adapter sees is made here, plus what whoever builds the
//! adapter adds by name.
//!
//! One `git` is another: that of a landing (`Git::of_user`). It is the
//! user's own, with the configuration and the login the user has.
//!
//! A clone may lie on another Arena than the daemon's host (`Git::on`).
//! Then every `git`, and every look at a directory, is a command run there
//! through `maykr_core::ArenaExec`, and every path is one of that Arena.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

use maykr_bounded::Limit;
use maykr_core::{ArenaExec, ArenaName, Call};

/// How long one `git` may take unless told otherwise.
pub const DEFAULT_PATIENCE: Duration = Duration::from_secs(120);

/// The variables that tell a `git` of another repository than the one it is
/// run in, as a hook has them. Those that carry configuration are not here.
const OF_A_REPOSITORY: [&str; 12] = [
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_DIR",
    "GIT_GRAFT_FILE",
    "GIT_INDEX_FILE",
    "GIT_NAMESPACE",
    "GIT_NO_REPLACE_OBJECTS",
    "GIT_OBJECT_DIRECTORY",
    "GIT_PREFIX",
    "GIT_REPLACE_REF_BASE",
    "GIT_SHALLOW_FILE",
    "GIT_WORK_TREE",
];

/// Says to git whether a hook of its configuration runs.
const HOOK_RUNS: &str = "MAYKR_GIT_HOOK_RUNS";

/// The `git` an adapter runs, and what it sees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Git {
    program: PathBuf,
    home: PathBuf,
    extra: Vec<(OsString, OsString)>,
    patience: Duration,
    /// It is the git of the user this process runs as.
    of_user: bool,
    /// The hooks in its configuration that do not run (`hooks_off`).
    off: Vec<String>,
    /// The Arena it runs on, when that is not this host.
    there: Option<There>,
}

/// An Arena that is not this host.
#[derive(Clone)]
struct There {
    exec: Rc<dyn ArenaExec>,
    arena: ArenaName,
}

impl std::fmt::Debug for There {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "There({})", self.arena)
    }
}

impl PartialEq for There {
    fn eq(&self, other: &Self) -> bool {
        self.arena == other.arena && Rc::ptr_eq(&self.exec, &other.exec)
    }
}

impl Eq for There {}

/// `$1` is the directory, the rest the program and its arguments.
const IN_DIR: &str = r#"cd -- "$1" || exit 97
shift
exec "$@""#;

/// The exit code of `IN_DIR` for a directory that cannot be entered.
const NO_DIR: i32 = 97;

/// Makes a directory and prints it with its links followed.
const REAL_DIR: &str = r#"set -eu
umask 077
mkdir -p "$1"
cd -- "$1"
pwd -P"#;

/// What a `git` that ran to its end left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ran {
    /// The exit code; `None` when a signal ended it.
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl Ran {
    pub fn ok(&self) -> bool {
        self.code == Some(0)
    }

    /// What it printed, without the blanks around it.
    pub fn text(&self) -> &str {
        self.stdout.trim()
    }

    /// The first line of what it complained about, for a reason. No address
    /// in it names a login.
    pub fn complaint(&self) -> String {
        let lines = self.stderr.lines().chain(self.stdout.lines());
        let mut said = lines.map(str::trim).filter(|line| !line.is_empty());
        let line = said.next().unwrap_or("git failed and said nothing");
        let line = line.strip_prefix("fatal: ").unwrap_or(line);
        without_login(line.strip_prefix("error: ").unwrap_or(line))
    }
}

/// A text without the logins in the addresses it has: `https://x@host` and
/// `https://x:y@host` become `https://host`. git leaves out the password of
/// an address where it shows one, and not a token that is its user name.
pub(crate) fn without_login(text: &str) -> String {
    let mut parts = text.split("://");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let end = |sign: char| sign == '/' || sign.is_whitespace() || "'\"<>".contains(sign);
        let host = part.find(end).unwrap_or(part.len());
        let login = part[..host].rfind('@').map_or(0, |at| at + 1);
        out.push_str("://");
        out.push_str(&part[login..]);
    }
    out
}

/// Why a `git` did not run to an end the adapter can use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub reason: String,
}

impl Failure {
    pub(crate) fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.reason)
    }
}

impl Git {
    /// The `git` at an absolute path, with `home` as its home directory: a
    /// directory of the daemon's, not the home of an account, so that no
    /// configuration of a person is read.
    pub fn new(program: impl Into<PathBuf>, home: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            home: home.into(),
            extra: Vec::new(),
            patience: DEFAULT_PATIENCE,
            of_user: false,
            off: Vec::new(),
            there: None,
        }
    }

    /// The `git` of the user this process runs as, in the environment the
    /// process has: with the configuration, the name and the login that are
    /// there. It asks nobody for a login it does not find.
    pub fn of_user(program: impl Into<PathBuf>) -> Self {
        Self {
            of_user: true,
            ..Self::new(program, PathBuf::new())
        }
    }

    /// The same `git` without the hooks that stand in the configuration it
    /// reads in a directory. Since 2.54 git runs such, and `core.hooksPath`
    /// does not stop them.
    pub(crate) fn hooks_off(mut self, cwd: &Path) -> Result<Self, Failure> {
        let args = [
            "config",
            "-z",
            "--name-only",
            "--get-regexp",
            r"^hook\..*\.",
        ];
        let ran = self.run(cwd, &args)?;
        // 1: there is none.
        if !matches!(ran.code, Some(0 | 1)) {
            return Err(Failure::new(ran.complaint()));
        }
        let names = ran.stdout.split('\0').filter_map(|key| {
            let (name, _) = key.strip_prefix("hook.")?.rsplit_once('.')?;
            Some(name.to_owned())
        });
        self.off = names.collect();
        self.off.sort();
        self.off.dedup();
        Ok(self)
    }

    /// The same `git` on an Arena that is not this host. The program, the
    /// home and every directory are paths of that Arena. How long one
    /// command may take is then the limit of `exec`.
    #[must_use]
    pub fn on(mut self, exec: Rc<dyn ArenaExec>, arena: ArenaName) -> Self {
        self.there = Some(There { exec, arena });
        self
    }

    /// One more variable for every `git`: what the remote needs to be
    /// reached, such as the socket of an ssh agent. It is set after the
    /// fixed ones, so it can also replace one of them.
    pub fn env(mut self, name: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.extra.push((name.into(), value.into()));
        self
    }

    /// How long one `git` may take before it is killed.
    pub fn patience(mut self, patience: Duration) -> Self {
        self.patience = patience;
        self
    }

    pub fn program(&self) -> &Path {
        &self.program
    }

    /// The whole environment of a `git` of the adapter.
    pub fn environment(&self) -> Vec<(OsString, OsString)> {
        if self.of_user {
            let mut all: Vec<(OsString, OsString)> = std::env::vars_os()
                .filter(|(name, _)| !OF_A_REPOSITORY.iter().any(|other| name == other))
                .collect();
            all.push(("GIT_TERMINAL_PROMPT".into(), "0".into()));
            // Its words are read.
            all.push(("LC_ALL".into(), "C".into()));
            all.extend(self.extra.iter().cloned());
            return all;
        }
        let mut path = OsString::new();
        if let Some(dir) = self.program.parent().filter(|dir| dir.is_absolute()) {
            path.push(dir);
            path.push(":");
        }
        path.push("/usr/bin:/bin");
        let fixed: [(&str, OsString); 10] = [
            ("PATH", path),
            ("HOME", self.home.clone().into()),
            ("XDG_CONFIG_HOME", self.home.join("xdg").into()),
            ("GIT_CONFIG_NOSYSTEM", "1".into()),
            ("GIT_CONFIG_SYSTEM", "/dev/null".into()),
            ("GIT_CONFIG_GLOBAL", "/dev/null".into()),
            ("GIT_TERMINAL_PROMPT", "0".into()),
            ("LC_ALL", "C".into()),
            // Who writes, for the reflog too. Without it git makes an
            // address from the full name of the host, and asks the
            // resolver for that: seconds for each command when it does
            // not answer. A merge commit names its own.
            ("GIT_COMMITTER_NAME", "maykr".into()),
            ("GIT_COMMITTER_EMAIL", "maykr@localhost".into()),
        ];
        let fixed = fixed.into_iter().map(|(name, value)| (name.into(), value));
        fixed.chain(self.extra.iter().cloned()).collect()
    }

    /// Runs `git` in a directory to its end, or kills it when it takes too
    /// long. An exit code that says "no" is an answer, not a failure.
    pub fn run<S: AsRef<OsStr>>(&self, cwd: &Path, args: &[S]) -> Result<Ran, Failure> {
        self.run_with(cwd, args, &[])
    }

    /// As `run`, with more variables for this one call.
    pub fn run_with<S: AsRef<OsStr>>(
        &self,
        cwd: &Path,
        args: &[S],
        env: &[(&str, &str)],
    ) -> Result<Ran, Failure> {
        // No hook runs for anything the adapter does, whoever put it there.
        let mut all: Vec<&OsStr> = vec!["-c".as_ref(), "core.hooksPath=/dev/null".as_ref()];
        // By a variable: the name of a hook may have any sign in it.
        let off = self.off.iter();
        let off = off.map(|name| format!("--config-env=hook.{name}.enabled={HOOK_RUNS}"));
        let off: Vec<String> = off.collect();
        all.extend(off.iter().map(AsRef::<OsStr>::as_ref));
        all.extend(args.iter().map(AsRef::as_ref));
        let mut environment = self.environment();
        if !off.is_empty() {
            environment.push((HOOK_RUNS.into(), "false".into()));
        }
        let more = env.iter().map(|(name, value)| (name.into(), value.into()));
        environment.extend(more);
        self.run_program(&self.program, cwd, &all, &environment, self.patience)
    }

    /// Runs another program where this `git` runs, in a directory and with
    /// this environment and no other. On another Arena `patience` is the
    /// limit of the way there.
    pub fn run_program(
        &self,
        program: &Path,
        cwd: &Path,
        args: &[&OsStr],
        env: &[(OsString, OsString)],
        patience: Duration,
    ) -> Result<Ran, Failure> {
        let what = program.file_name().unwrap_or(program.as_os_str());
        let what = what.to_string_lossy();
        let Some(there) = &self.there else {
            let mut command = Command::new(program);
            command.env_clear().envs(env.iter().cloned());
            command.current_dir(cwd).args(args);
            return run_bounded(&mut command, patience, &what);
        };
        let mut words = vec![text(cwd.as_os_str())?, text(program.as_os_str())?];
        for arg in args {
            words.push(text(arg)?);
        }
        let mut call = Call::sh(IN_DIR, &words);
        for (name, value) in env {
            call = call.env(text(name)?, text(value)?);
        }
        let ran = there.run(&call)?;
        if ran.code == Some(NO_DIR) {
            return Err(Failure::new(ran.complaint()));
        }
        Ok(ran)
    }

    /// Whether something is at a path, where this `git` runs.
    pub fn is_there(&self, path: &Path) -> Result<bool, Failure> {
        let Some(there) = &self.there else {
            return Ok(path.exists());
        };
        let ran = there.run(&Call::sh(r#"test -e "$1""#, &[text(path.as_os_str())?]))?;
        match ran.code {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err(Failure::new(ran.complaint())),
        }
    }

    /// Makes a directory, when it is not there, and gives its path without
    /// the links in it, as git names it.
    pub fn real_dir(&self, path: &Path) -> Result<PathBuf, Failure> {
        let failed = |why: &dyn std::fmt::Display| {
            Failure::new(format!("{} cannot be made: {why}", path.display()))
        };
        let Some(there) = &self.there else {
            std::fs::create_dir_all(path).map_err(|error| failed(&error))?;
            return path.canonicalize().map_err(|error| failed(&error));
        };
        let ran = there.run(&Call::sh(REAL_DIR, &[text(path.as_os_str())?]))?;
        match ran.stdout.strip_suffix('\n') {
            Some(real) if ran.ok() && real.starts_with('/') => Ok(real.into()),
            _ => Err(failed(&ran.complaint())),
        }
    }

    /// Makes an empty file.
    pub fn mark(&self, path: &Path) -> Result<(), Failure> {
        let failed = |why: &dyn std::fmt::Display| {
            Failure::new(format!("{} cannot be written: {why}", path.display()))
        };
        let Some(there) = &self.there else {
            return std::fs::write(path, "").map_err(|error| failed(&error));
        };
        let ran = there.run(&Call::sh(r#": > "$1""#, &[text(path.as_os_str())?]))?;
        if !ran.ok() {
            return Err(failed(&ran.complaint()));
        }
        Ok(())
    }

    /// Gives a directory its place in one step. One that is there already
    /// stays.
    pub(crate) fn settle_dir(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        let failed = |why: &dyn std::fmt::Display| {
            Failure::new(format!("{} cannot be put in place: {why}", to.display()))
        };
        let Some(there) = &self.there else {
            if to.exists() {
                return self.take_off(from);
            }
            return std::fs::rename(from, to).map_err(|error| failed(&error));
        };
        let words = [text(from.as_os_str())?, text(to.as_os_str())?];
        let script = r#"if [ -e "$2" ]; then rm -rf -- "$1"; else mv -- "$1" "$2"; fi"#;
        let ran = there.run(&Call::sh(script, &words))?;
        if !ran.ok() {
            return Err(failed(&ran.complaint()));
        }
        Ok(())
    }

    /// Removes a file, or a directory with everything in it. What is not
    /// there is removed already.
    pub fn take_off(&self, path: &Path) -> Result<(), Failure> {
        let failed = |why: &dyn std::fmt::Display| {
            Failure::new(format!("{} cannot be removed: {why}", path.display()))
        };
        let Some(there) = &self.there else {
            let removed = std::fs::symlink_metadata(path).and_then(|found| {
                if found.is_dir() {
                    std::fs::remove_dir_all(path)
                } else {
                    std::fs::remove_file(path)
                }
            });
            return match removed {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(failed(&error)),
                _ => Ok(()),
            };
        };
        let ran = there.run(&Call::sh(r#"rm -rf -- "$1""#, &[text(path.as_os_str())?]))?;
        if !ran.ok() {
            return Err(failed(&ran.complaint()));
        }
        Ok(())
    }
}

/// A command for another Arena is text.
fn text(word: &OsStr) -> Result<&str, Failure> {
    let word = word.to_str();
    word.ok_or_else(|| {
        Failure::new(format!(
            "{word:?} is not text, and an arena takes only text"
        ))
    })
}

impl There {
    fn run(&self, call: &Call) -> Result<Ran, Failure> {
        let ran = self.exec.run(&self.arena, call);
        let ran = ran.map_err(|error| Failure::new(error.to_string()))?;
        Ok(Ran {
            code: ran.code,
            stdout: ran.stdout,
            stderr: ran.stderr,
        })
    }
}

/// Runs a command to its end with nobody at its input, or ends it, with
/// everything it started, when it takes longer than `patience` or than what
/// is left of the daemon's job. `what` names the program in a reason. An
/// exit code that says "no" is an answer, not a failure.
pub fn run_bounded(command: &mut Command, patience: Duration, what: &str) -> Result<Ran, Failure> {
    let program = command.get_program().to_owned();
    let ran = maykr_bounded::run(command, None, Limit::InJob(patience));
    match ran {
        Ok(ran) => Ok(Ran {
            code: ran.code,
            stdout: ran.stdout,
            stderr: ran.stderr,
        }),
        Err(maykr_bounded::Failure::NotRun(error)) => {
            Err(Failure::new(format!("{program:?} cannot be run: {error}")))
        }
        Err(maykr_bounded::Failure::GaveUp(after)) => Err(Failure::new(format!(
            "{what} did not come back within {} seconds",
            after.as_secs_f32()
        ))),
        Err(maykr_bounded::Failure::Lost(error)) => Err(Failure::new(format!(
            "{what} cannot be waited for: {error}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::{Git, OF_A_REPOSITORY, without_login};

    /// The process of a test cannot change its own environment: the test
    /// runs itself once more in another one.
    #[test]
    fn the_git_of_a_user_is_sent_to_no_repository_by_the_environment() {
        const INSIDE: &str = "MAYKR_TEST_IN_A_HOOK";
        if std::env::var_os(INSIDE).is_none() {
            let name = "git::tests::the_git_of_a_user_is_sent_to_no_repository_by_the_environment";
            let mut again = std::process::Command::new(std::env::current_exe().unwrap());
            again.args(["--exact", name]).env(INSIDE, "1");
            again.envs(OF_A_REPOSITORY.map(|name| (name, "/elsewhere")));
            let ran = again.env("GIT_CONFIG_GLOBAL", "/mine").output().unwrap();
            let said = String::from_utf8_lossy(&ran.stdout);
            assert!(ran.status.success() && said.contains("1 passed"), "{said}");
            return;
        }
        let environment = Git::of_user("git").environment();
        let has = |name: &str| environment.iter().any(|(held, _)| held == name);
        assert!(has("GIT_CONFIG_GLOBAL"), "what it is configured with stays");
        for name in OF_A_REPOSITORY {
            assert!(!has(name), "{name}");
        }
    }

    #[test]
    fn no_login_of_an_address_is_shown() {
        for (said, shown) in [
            (
                "could not read Password for 'https://a-token@forge.example': no",
                "could not read Password for 'https://forge.example': no",
            ),
            (
                "https://x:y@forge.example/a/b.git and ssh://git@other.example:22/c",
                "https://forge.example/a/b.git and ssh://other.example:22/c",
            ),
            ("https://forge.example/a@b", "https://forge.example/a@b"),
            ("mail a@b.example", "mail a@b.example"),
            ("https://", "https://"),
        ] {
            assert_eq!(without_login(said), shown);
        }
    }
}
