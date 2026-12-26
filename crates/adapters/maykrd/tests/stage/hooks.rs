//! The worktrees on the stage: that each is set up once and goes when its
//! time is over, and, with the worktree tool, what becomes of a Project's
//! hooks that nobody approved or that never end.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use maykr_core::{Ledger, Timestamp};
use maykr_daemon::FileLedger;

use super::hosted::TRACES;
use super::{Slayer, Stage, alive, must, text};

/// How long a Project's hook may take on the stage, in seconds. The hooks
/// that are meant to end take a moment, on a busy host too.
pub const PATIENCE: u64 = 20;

/// A hook that notes the worktree it runs in.
fn noting(traces: &Path, name: &str) -> String {
    format!("pwd >> '{}'", traces.join(name).display())
}

/// The hooks of the Project of the play: at the making and the removal.
fn own(root: &Path) -> [(&'static str, String); 2] {
    let traces = root.join(TRACES);
    [
        ("pre-start", noting(&traces, "set-up.log")),
        ("pre-remove", noting(&traces, "removed.log")),
    ]
}

fn table(hooks: &[(&str, &str, &str)]) -> String {
    let each = hooks
        .iter()
        .map(|(phase, name, command)| format!("[{phase}]\n{name} = \"{command}\"\n"));
    each.collect()
}

/// The Slayer's written list for a Project.
fn approve(project: &Path, commands: &[&str]) {
    let list = commands.iter().map(|command| format!("\"{command}\""));
    let list = list.collect::<Vec<_>>().join(", ");
    fs::write(
        project.join("worktrees.toml"),
        format!("approved = [{list}]\n"),
    )
    .unwrap();
}

/// The file with the hooks of the play, for its repository.
pub fn own_file(root: &Path) -> String {
    let [make, remove] = own(root);
    table(&[(make.0, "note", &make.1), (remove.0, "note", &remove.1)])
}

pub fn approve_own(root: &Path, project: &Path) {
    let [make, remove] = own(root);
    approve(project, &[&make.1, &remove.1]);
}

/// The worktrees that lie below a directory: each has a `.git`.
fn trees(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.join(".git").exists() {
            found.push(path);
        } else if path.is_dir() {
            found.extend(trees(&path));
        }
    }
    found
}

impl Stage {
    /// Ends the daemon in order, for it reads its configuration when it
    /// starts. A daemon that is killed leaves its last call of the store's
    /// tool behind, beside the first of the next one.
    pub(super) fn end_daemon(&mut self) {
        let mut daemon = self.daemon.take().expect("a daemon to end");
        must(Command::new("/bin/kill").args(["-TERM", &daemon.id().to_string()]));
        assert!(daemon.wait().unwrap().success());
    }

    fn noted(&self, name: &str) -> Vec<PathBuf> {
        let text = fs::read_to_string(self.path(TRACES).join(name)).unwrap_or_default();
        text.lines().map(PathBuf::from).collect()
    }

    fn worktrees(&self) -> BTreeSet<PathBuf> {
        let arenas = self.servers.iter();
        let of = |arena: &str| trees(&self.arena_work(arena).join("widget/worktrees"));
        arenas.flat_map(|(arena, _)| of(arena)).collect()
    }

    /// The approved hook ran in every worktree there is, and once, however
    /// often a session of its seat was started.
    pub fn every_worktree_was_set_up_once(&self) {
        let there = self.worktrees();
        let noted = self.noted("set-up.log");
        if self.worktree_tool.is_none() {
            assert_eq!(noted, Vec::<PathBuf>::new(), "plain git runs no hook");
            return;
        }
        let once: BTreeSet<PathBuf> = noted.iter().cloned().collect();
        assert_eq!(once.len(), noted.len(), "a hook ran twice: {noted:#?}");
        assert_eq!(once, there);
        println!(
            "rehearsal: the approved hook ran once in each of {} worktrees",
            there.len()
        );
    }

    /// The time the worktrees of the tasks are kept is over: the daemon,
    /// started again, removes them, and those of the Project's seats stay.
    pub fn the_worktrees_of_the_tasks_go(&mut self, tasks: &[String]) {
        let of_tasks = |stage: &Self| -> Vec<PathBuf> {
            let all = stage.worktrees().into_iter();
            all.filter(|dir| tasks.iter().any(|task| dir.ends_with(task)))
                .collect()
        };
        let before = of_tasks(self);
        assert_eq!(before.len(), tasks.len(), "{before:#?}");
        let mut ledger = FileLedger::new(self.state.join("projects/widget/ledger.json"));
        self.wait(
            "the worktrees to be out of use",
            Duration::from_secs(120),
            || {
                let state = ledger.load().unwrap();
                let kept = state.worktrees.values();
                (kept.clone().count() == tasks.len() && kept.clone().all(|k| k.until.is_some()))
                    .then_some(())
            },
        );
        // A day later, by the only clock there is: the ledger is told that
        // it was yesterday.
        self.end_daemon();
        let mut state = ledger.load().unwrap();
        for kept in state.worktrees.values_mut() {
            kept.until = Some(Timestamp::from_unix_millis(1));
        }
        ledger.save(&state).unwrap();
        self.start_daemon();
        self.wait(
            "the worktrees of the tasks to go",
            Duration::from_secs(120),
            || {
                let noted = ledger.load().unwrap().worktrees.len();
                (noted == 0 && of_tasks(self).is_empty()).then_some(())
            },
        );
        assert!(!self.worktrees().is_empty(), "those of the seats stay");
        let mut removed = self.noted("removed.log");
        removed.sort();
        if self.worktree_tool.is_some() {
            assert_eq!(removed, before, "the hook of the removal ran once in each");
        } else {
            assert_eq!(removed, Vec::<PathBuf>::new());
        }
        println!("rehearsal: {} worktrees removed", before.len());
    }

    /// A Project of its own with one more hook, and a Mission in it the
    /// Slayer says go on: its coordinating role needs a worktree.
    fn project_with(&self, name: &str, hooks: &str, approved: &[&str]) -> PathBuf {
        let bare = self.forge.make(name).display().to_string();
        self.seed(name, hooks, &bare);
        must(&mut self.maykrd(&["init", "--project", name]));
        let project = self.config.join("projects").join(name);
        let widget = self.config.join("projects/widget");
        fs::copy(widget.join("gate.toml"), project.join("gate.toml")).unwrap();
        let limits = "cap = 1\nreceipt_deadline = 60\nlease = 600\nmax_starts = 1\n";
        fs::write(project.join("limits.toml"), limits).unwrap();
        let remote = format!("remote = \"{}\"\n", self.forge.address(name));
        fs::write(project.join("forge.toml"), remote).unwrap();
        approve(&project, approved);
        project
    }

    /// A second Project beside the one of the play, with no hook.
    pub fn has_another_project(&self, name: &str) {
        self.project_with(name, "", &[]);
    }

    fn wake(&self, slayer: &Slayer) {
        let mission = text(&slayer.ok(&["create", "epic", "Look at the hooks"])["bead"]);
        slayer.steer("go", &mission);
    }

    fn sessions_of(&self, project: &str) -> usize {
        let seat = format!("uac@{project}");
        let started = |line: &&super::Line| line.seat == seat && line.what.starts_with("started");
        self.standin().iter().filter(started).count()
    }

    /// A hook nobody approved: nothing of the Project runs, no session is
    /// started, and the daemon names the command. Once the Slayer has
    /// written it down, the next session starts. Then a hook that never
    /// ends: it is given up on, and nothing of it is left.
    pub fn hooks_are_refused_and_given_up_on(&mut self, slayer: &Slayer) {
        if self.worktree_tool.is_none() {
            println!("rehearsal: no hook was looked at: plain git runs none");
            return;
        }
        let traces = self.path(TRACES);
        let (known, sly) = (noting(&traces, "known.log"), noting(&traces, "sly.log"));
        let hooks = table(&[("pre-start", "known", &known), ("post-start", "sly", &sly)]);
        let project = self.project_with("strict", &hooks, &[&known]);
        let strict = slayer.on("strict");
        strict.ok(&["project", "add", "strict"]);
        self.wake(&strict);
        self.wait(
            "the worktree with an unapproved hook to be refused",
            Duration::from_secs(120),
            || (self.logged("has not approved 1 of the Project's hook commands") > 0).then_some(()),
        );
        assert!(self.logged(&sly) >= 1, "the daemon names the command");
        assert_eq!(self.logged(&known), 0, "and not the one that is approved");
        assert_eq!(self.noted("sly.log"), Vec::<PathBuf>::new());
        assert_eq!(self.noted("known.log"), Vec::<PathBuf>::new());
        assert_eq!(self.sessions_of("strict"), 0);

        approve(&project, &[&known, &sly]);
        self.end_daemon();
        self.start_daemon();
        self.wake(&strict);
        self.wait(
            "a session once the hook is approved",
            Duration::from_secs(120),
            || (self.sessions_of("strict") > 0).then_some(()),
        );
        assert_eq!(self.noted("sly.log").len(), 1);
        assert_eq!(self.noted("known.log"), self.noted("sly.log"));

        // It ends when it is let go, or by itself after some minutes.
        let (pid, go, late) = (
            traces.join("slow.pid"),
            traces.join("go"),
            traces.join("late"),
        );
        let slow = format!(
            "echo $$ > '{}'; n=0; until test -f '{}' || test $n -ge 3000; do n=$((n+1)); sleep 0.1; done; echo late > '{}'",
            pid.display(),
            go.display(),
            late.display()
        );
        let hooks = table(&[("pre-start", "slow", &slow)]);
        self.project_with("slow", &hooks, &[&slow]);
        let slayer = slayer.on("slow");
        slayer.ok(&["project", "add", "slow"]);
        self.wake(&slayer);
        self.wait(
            "a hook that never ends to be given up on",
            Duration::from_secs(180),
            || {
                (self.logged("the pre-start hooks of the Project: wt did not come back") > 0)
                    .then_some(())
            },
        );
        let ran: u32 = fs::read_to_string(&pid)
            .expect("the hook was started")
            .trim()
            .parse()
            .unwrap();
        assert!(!alive(ran), "the hook still runs");
        // Whatever were left of it would go on now.
        fs::write(&go, "").unwrap();
        std::thread::sleep(Duration::from_secs(2));
        assert!(!late.exists(), "something of the hook ran on");
        assert_eq!(self.sessions_of("slow"), 0);
        println!(
            "rehearsal: an unapproved hook was refused by name and ran once it was approved; \
             a hook that never ends was stopped (process {ran} is gone)"
        );
    }
}
