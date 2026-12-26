//! A repository that is no Project yet: a clone in the home of the Arena,
//! with an old store of made-up beads and a word to agents that sends them
//! to the old tool. And what the daemon keeps of an onboarding session.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::json;

use super::{Stage, below, must};

/// What the repository tells agents before it is brought in.
pub const OLD_WORD: &str = "# For agents\n\nRun `bd ready` to see what can start, and \
                            `bd close <id>` when it is done.\n";

impl Stage {
    /// The home of the first Arena: where the Slayer has their checkouts.
    pub fn arena_home(&self) -> PathBuf {
        self.path("a-ganymede/home")
    }

    /// The tool of the old store, run in a checkout as a person runs it
    /// there, with the home of the Arena for what it keeps of its own.
    fn old_tool(&self, dir: &Path, args: &[&str], rows: &str) {
        let tool = std::env::var_os("MAYKR_TEST_BD").map(PathBuf::from);
        let input = self.path("old-rows");
        fs::write(&input, rows).unwrap();
        let mut command = Command::new(tool.expect("the work store tool"));
        command
            .args(args)
            .current_dir(dir)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", self.arena_home())
            .env("BD_DISABLE_METRICS", "1")
            .env("BD_NON_INTERACTIVE", "1")
            .stdin(fs::File::open(&input).unwrap())
            .stdout(Stdio::null());
        must(&mut command);
    }

    /// A repository on the forge and its clone in the home of the Arena,
    /// as a person has it: the remote `origin`, a file that tells agents to
    /// use the old tool, and an old store with so many beads, the first of
    /// them closed. The old tool stands where a session finds it behind its
    /// shims: beside the daemon's own. Gives the clone.
    pub fn a_clone_with_an_old_store(&self, name: &str, prefix: &str, beads: usize) -> PathBuf {
        let bare = self.forge.make(name).display().to_string();
        self.seed(name, "", &bare);
        let home = self.arena_home();
        let clone = home.join("src").join(name);
        fs::create_dir_all(clone.parent().unwrap()).unwrap();
        let to = clone.display().to_string();
        self.git(&home, &["clone", "-q", &bare, &to]);
        let address = self.forge.address(name);
        self.git(&clone, &["remote", "set-url", "origin", &address]);
        fs::write(clone.join("AGENTS.md"), OLD_WORD).unwrap();
        self.git(&clone, &["add", "AGENTS.md"]);
        self.git(&clone, &["commit", "-q", "-m", "Say how agents work here"]);
        self.git(&clone, &["push", "-q", &bare, "main"]);

        let init =
            format!("init --non-interactive --quiet --skip-hooks --skip-agents --prefix {prefix}");
        self.old_tool(&clone, &init.split(' ').collect::<Vec<_>>(), "");
        let row = |n: usize| {
            let mut row = json!({
                "_type": "issue",
                "id": format!("{prefix}-{n}"),
                "title": format!("Old bead {n}"),
                "description": format!("What {n} was about."),
                "acceptance_criteria": "",
                "issue_type": "task",
                "priority": 2,
                "status": if n == 1 { "closed" } else { "open" },
                "created_at": "2026-02-01T08:00:00Z",
                "updated_at": "2026-03-01T08:00:00Z",
                "labels": [],
                "dependencies": [],
                "comments": [],
            });
            if n == 1 {
                row["closed_at"] = json!("2026-03-01T08:00:00Z");
            }
            row.to_string()
        };
        let rows: Vec<String> = (1..=beads).map(row).collect();
        self.old_tool(&clone, &["import", "-"], &(rows.join("\n") + "\n"));
        // Its last export, as a store that was in use has one: what a look
        // reads without the tool.
        self.old_tool(&clone, &["export", "-o", ".beads/issues.jsonl"], "");

        let tool = std::env::var_os("MAYKR_TEST_BD").map(PathBuf::from);
        let script = format!(
            "#!/bin/sh\nHOME='{}' BD_DISABLE_METRICS=1 BD_NON_INTERACTIVE=1 exec '{}' \"$@\"\n",
            home.display(),
            tool.expect("the work store tool").display()
        );
        let old = self.path("bin/bd");
        fs::write(&old, script).unwrap();
        fs::set_permissions(&old, fs::Permissions::from_mode(0o755)).unwrap();
        clone
    }

    /// The Slayer is logged in where the sessions of the first Arena run,
    /// as on a device of their own: the login they made is the one a
    /// program finds in the home of the mux there. An onboarding session
    /// has no token, and is the Slayer by nothing else.
    pub fn the_slayer_is_logged_in_where_the_sessions_run(&self) {
        let login = |home: PathBuf| {
            let home = home.display().to_string();
            let path = maykr_client::login::path(|name| (name == "HOME").then(|| home.clone()));
            path.expect("a place for the login")
        };
        let (made, there) = (
            login(self.path("slayer-home")),
            login(self.server_home("ganymede")),
        );
        fs::create_dir_all(there.parent().unwrap()).unwrap();
        fs::copy(&made, &there).expect("the login of the Slayer");
        fs::set_permissions(&there, fs::Permissions::from_mode(0o600)).unwrap();
    }

    /// What `git` says in a checkout of the Arena, asked by the test.
    pub fn git_in(&self, dir: &Path, args: &[&str]) -> String {
        self.git(dir, args)
    }

    /// Every file the daemon keeps of onboarding sessions: the records and
    /// what lies in the directories of the sessions.
    pub fn kept_of_onboarding(&self) -> Vec<PathBuf> {
        below(&self.state.join("onboarding"))
    }
}
