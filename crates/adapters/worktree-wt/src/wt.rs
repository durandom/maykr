//! How the adapter runs `wt`: which program, in which environment, and for
//! how long.
//!
//! `wt` sees what the `git` of the adapter sees (`maykr_forge_git::Git`):
//! nothing of the host's git configuration, no credential helper, no
//! prompt. Its own settings, and with them the record of approved hook
//! commands, lie in a directory the adapter is given: never in the home of
//! a person. Its input is closed, so it can ask nobody anything. It runs
//! where that `git` runs: on another Arena the program and the settings
//! are paths there.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

use maykr_forge_git::{DEFAULT_PATIENCE, Git, Ran};

/// How long the hooks of a Project may take unless told otherwise, all of
/// one phase together. The call that asks for the worktree waits for them.
pub const DEFAULT_HOOK_PATIENCE: Duration = Duration::from_secs(45);

/// The `wt` an adapter runs, and what it sees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wt {
    program: PathBuf,
    git: Git,
    settings: PathBuf,
    extra: Vec<(OsString, OsString)>,
    patience: Duration,
    hook_patience: Duration,
}

impl Wt {
    /// The `wt` at an absolute path. `git` is the git of the adapter: `wt`
    /// runs that one, in its environment. `settings` is the directory
    /// worktrunk keeps its settings and its approvals in (it is its
    /// `XDG_CONFIG_HOME`): a directory of the daemon's.
    pub fn new(program: impl Into<PathBuf>, git: &Git, settings: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            git: git.clone(),
            settings: settings.into(),
            extra: Vec::new(),
            patience: DEFAULT_PATIENCE,
            hook_patience: DEFAULT_HOOK_PATIENCE,
        }
    }

    /// One more variable for every `wt`, and so for every hook it runs:
    /// what the Project's commands need, such as a longer PATH.
    #[must_use]
    pub fn env(mut self, name: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.extra.push((name.into(), value.into()));
        self
    }

    /// How long the hooks of a Project may take before they are killed.
    #[must_use]
    pub fn hook_patience(mut self, patience: Duration) -> Self {
        self.hook_patience = patience;
        self
    }

    pub fn program(&self) -> &Path {
        &self.program
    }

    /// Where worktrunk keeps the record of the approved commands.
    pub fn approvals(&self) -> PathBuf {
        self.settings.join("worktrunk").join("approvals.toml")
    }

    /// The whole environment of a `wt` of the adapter.
    pub fn environment(&self) -> Vec<(OsString, OsString)> {
        let mut env = self.git.environment();
        env.retain(|(name, _)| name != "XDG_CONFIG_HOME");
        env.push(("XDG_CONFIG_HOME".into(), self.settings.clone().into()));
        env.push(("NO_COLOR".into(), "1".into()));
        env.extend(self.extra.iter().cloned());
        env
    }

    fn call(
        &self,
        cwd: &Path,
        args: &[&str],
        more: &[(&str, &str)],
        patience: Duration,
    ) -> Result<Ran, String> {
        let mut all: Vec<&OsStr> = vec!["-C".as_ref(), cwd.as_os_str()];
        all.extend(args.iter().map(AsRef::<OsStr>::as_ref));
        let mut env = self.environment();
        env.extend(more.iter().map(|(name, value)| (name.into(), value.into())));
        // Nobody is there to answer a question: no input is handed on.
        let ran = (self.git).run_program(&self.program, cwd, &all, &env, patience);
        ran.map_err(|failure| failure.reason)
    }

    /// Runs `wt` in a directory to its end. An exit code that says "no" is
    /// an answer, not a failure.
    pub fn run(&self, cwd: &Path, args: &[&str]) -> Result<Ran, String> {
        // What the adapter does itself runs no hook of git, as its `git`
        // runs none.
        let no_hooks = [
            ("GIT_CONFIG_COUNT", "1"),
            ("GIT_CONFIG_KEY_0", "core.hooksPath"),
            ("GIT_CONFIG_VALUE_0", "/dev/null"),
        ];
        self.call(cwd, args, &no_hooks, self.patience)
    }

    /// As `run`, for a call that runs hooks of the Project: they get the
    /// time of hooks.
    pub fn run_hooks(&self, cwd: &Path, args: &[&str]) -> Result<Ran, String> {
        self.call(cwd, args, &[], self.hook_patience)
    }
}

/// Whether `wt` stopped because a command of the Project is not approved.
pub fn needs_approval(ran: &Ran) -> bool {
    !ran.ok()
        && (ran.stderr.contains("needs approval")
            || ran.stderr.contains("Cannot prompt for approval"))
}

/// What `wt` complained about, in one line: its error line, or the first
/// thing it said.
pub fn complaint(ran: &Ran) -> String {
    let lines = ran.stderr.lines().chain(ran.stdout.lines());
    let said: Vec<&str> = lines
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let error = said.iter().find(|line| line.starts_with('✗'));
    let line = error.or(said.first()).copied();
    let line = line.unwrap_or("wt failed and said nothing");
    line.trim_start_matches(['✗', '▲', '◎', '↳', ' '])
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ran(code: i32, stderr: &str) -> Ran {
        Ran {
            code: Some(code),
            stdout: String::new(),
            stderr: stderr.to_owned(),
        }
    }

    #[test]
    fn the_complaint_of_wt_is_its_error_line() {
        let dirty = "◎ Running pre-remove project:bye\n✗ Cannot remove worktree: maykr/x has uncommitted changes\n  ?? a.txt\n";
        assert_eq!(
            complaint(&ran(2, dirty)),
            "Cannot remove worktree: maykr/x has uncommitted changes"
        );
        assert_eq!(complaint(&ran(1, "\n  something else\n")), "something else");
        assert_eq!(complaint(&ran(1, "")), "wt failed and said nothing");
    }

    #[test]
    fn a_command_that_waits_for_approval_is_told_from_every_other_failure() {
        let waits = "▲ remote needs approval to execute 1 command:\n○ pre-start setup:\n  make\n✗ Cannot prompt for approval in non-interactive environment\n";
        assert!(needs_approval(&ran(3, waits)));
        assert!(!needs_approval(&ran(2, "✗ Cannot remove worktree")));
        // What went well needs nothing, whatever it printed.
        assert!(!needs_approval(&ran(0, "needs approval")));
    }

    #[test]
    fn wt_sees_the_environment_of_the_adapters_git_and_settings_of_its_own() {
        let git =
            Git::new("/opt/git/bin/git", "/state/git-home").env("SSH_AUTH_SOCK", "/run/agent");
        let wt =
            Wt::new("/opt/wt/bin/wt", &git, "/config/worktrees").env("PATH", "/tools:/usr/bin");
        let env = wt.environment();
        let value = |name: &str| {
            let found = env.iter().rev().find(|(key, _)| key == name);
            found.map(|(_, value)| value.to_str().unwrap().to_owned())
        };
        assert_eq!(value("HOME").as_deref(), Some("/state/git-home"));
        assert_eq!(
            value("XDG_CONFIG_HOME").as_deref(),
            Some("/config/worktrees")
        );
        assert_eq!(value("GIT_CONFIG_GLOBAL").as_deref(), Some("/dev/null"));
        assert_eq!(value("GIT_TERMINAL_PROMPT").as_deref(), Some("0"));
        assert_eq!(value("SSH_AUTH_SOCK").as_deref(), Some("/run/agent"));
        // What whoever builds the adapter adds comes last, and counts.
        assert_eq!(value("PATH").as_deref(), Some("/tools:/usr/bin"));
        assert_eq!(
            env.iter()
                .filter(|(key, _)| key == "XDG_CONFIG_HOME")
                .count(),
            1
        );
        assert_eq!(
            wt.approvals(),
            Path::new("/config/worktrees/worktrunk/approvals.toml")
        );
    }
}
