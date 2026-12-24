//! A clone on a lab with worktrees made by the real `wt`, and the bench of
//! the Worktrees contract on it. Everything is in a temporary directory:
//! the remote is a bare repository beside the clone, no `git` and no `wt`
//! sees anything of the host (see `maykr_git_lab`), and the settings and
//! approvals of worktrunk lie in the lab too. The worktrunk configuration
//! of whoever runs the tests is neither read nor written.
//!
//! `MAYKR_TEST_WT` names the `wt` to run by its whole path. Set to `skip`,
//! the tests that need `wt` are not run. Without it, `wt` is looked for
//! where a package manager puts it.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use maykr_core::{CommitId, SeatAddress, Worktrees};
use maykr_forge_git::{Config as GitConfig, DEFAULT_NAMESPACE, Git, GitForge, Identity};
use maykr_git_lab::{Lab, MAIN};
use maykr_testkit::worktrees_contract::WorktreesBench;
use maykr_worktree_wt::{Config, PLACES, Wt, WtWorktrees};

/// Names the `wt` of the tests, or leaves them out.
pub const SWITCH: &str = "MAYKR_TEST_WT";

/// The reason not to run a test that needs `wt`, when there is one.
pub fn skipped() -> Option<String> {
    let wanted = std::env::var(SWITCH).unwrap_or_default();
    (wanted == "skip").then(|| format!("{SWITCH}=skip"))
}

/// The `wt` the tests run: the one `MAYKR_TEST_WT` names, else the first
/// where a package manager puts it.
pub fn wt_program() -> PathBuf {
    let named = std::env::var(SWITCH).ok().filter(|path| !path.is_empty());
    if let Some(path) = named {
        let path = PathBuf::from(path);
        assert!(
            path.is_absolute() && path.is_file(),
            "{SWITCH} is {path:?}, which is no program by its whole path; set it to the path of wt, or to skip"
        );
        return path;
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let places = PLACES.iter().map(|place| place.replace("$HOME", &home));
    let found = places.map(PathBuf::from).find(|path| path.is_file());
    found.unwrap_or_else(|| {
        panic!("wt is not installed; set {SWITCH} to its path, or to skip to leave these tests out")
    })
}

pub fn git(lab: &Lab) -> Git {
    Git::new(lab.program(), lab.home())
}

/// Where worktrunk keeps its settings and approvals on a lab.
pub fn settings(lab: &Lab) -> PathBuf {
    lab.dir("wt-settings")
}

pub fn wt(lab: &Lab) -> Wt {
    Wt::new(wt_program(), &git(lab), settings(lab)).hook_patience(Duration::from_secs(60))
}

fn git_config(lab: &Lab) -> GitConfig {
    GitConfig {
        git: git(lab),
        clone: lab.dir("clone"),
        worktrees: lab.dir("clone-worktrees"),
        remote: lab.remote().to_str().expect("text").to_owned(),
        base: MAIN.to_owned(),
        namespace: DEFAULT_NAMESPACE.to_owned(),
        identity: Identity {
            name: "The Coordinator".to_owned(),
            email: "uac@example.invalid".to_owned(),
        },
    }
}

/// The worktrees of a clone the adapter made, in step with the remote of
/// the lab, with these hook commands approved by the Slayer.
pub fn worktrees(lab: &Lab, approved: &[&str]) -> WtWorktrees {
    worktrees_with(lab, approved, wt(lab))
}

/// The same, with this `wt`.
pub fn worktrees_with(lab: &Lab, approved: &[&str], wt: Wt) -> WtWorktrees {
    let forge = GitForge::open(git_config(lab)).expect("the clone opens");
    let config = Config {
        wt,
        approved: approved.iter().map(|text| (*text).to_owned()).collect(),
    };
    let mut trees = WtWorktrees::new(forge, config);
    trees.sync().expect("a sync");
    trees
}

pub fn seat(text: &str) -> SeatAddress {
    text.parse().expect("a seat address")
}

/// The Worktrees contract on a lab, with worktrees made by `wt`.
pub struct WtLab {
    pub lab: Lab,
    pub trees: WtWorktrees,
    files: u32,
}

impl WtLab {
    /// On a clone the adapter made: it has no main checkout.
    pub fn new() -> Self {
        let lab = Lab::new("wt-trees");
        let trees = worktrees(&lab, &[]);
        Self {
            lab,
            trees,
            files: 0,
        }
    }

    /// On a clone that has a main checkout.
    pub fn with_main_checkout() -> Self {
        let lab = Lab::new("wt-trees");
        let (remote, clone) = (lab.remote(), lab.dir("clone"));
        let (remote, clone) = (
            remote.to_str().expect("text"),
            clone.to_str().expect("text"),
        );
        lab.git(&lab.dir(""), &["clone", "-q", remote, clone]);
        let trees = worktrees(&lab, &[]);
        Self {
            lab,
            trees,
            files: 0,
        }
    }

    /// The same on a Project whose repository has hooks for its worktrees
    /// that the Slayer approved: each leaves a file git ignores.
    pub fn with_hooks() -> Self {
        let lab = Lab::new("wt-trees");
        lab.land(".gitignore", "*.mark\n");
        lab.land(
            ".config/wt.toml",
            &format!("[pre-start]\nsetup = \"{PRE}\"\n\n[post-start]\nwarm = \"{POST}\"\n\n[pre-remove]\nbye = \"{BYE}\"\n"),
        );
        let trees = worktrees(&lab, &[PRE, POST, BYE]);
        Self {
            lab,
            trees,
            files: 0,
        }
    }

    fn path(&mut self, seat: &SeatAddress) -> PathBuf {
        self.trees.worktree(seat).expect("a worktree").path
    }
}

/// The hook commands of `WtLab::with_hooks`.
pub const PRE: &str = "echo pre-start > pre-start.mark";
pub const POST: &str = "echo post-start > post-start.mark";
pub const BYE: &str = "echo pre-remove > pre-remove.mark";

impl WorktreesBench for WtLab {
    fn worktrees(&mut self) -> &mut dyn Worktrees {
        &mut self.trees
    }

    fn seat(&self) -> SeatAddress {
        seat("sentinel@maykr/maykr-12")
    }

    fn other_seat(&self) -> SeatAddress {
        seat("sentinel@maykr/maykr-13")
    }

    fn main_checkout(&self) -> Option<PathBuf> {
        self.trees.forge().main_checkout().map(PathBuf::from)
    }

    fn commit(&mut self, seat: &SeatAddress) -> CommitId {
        let path = self.path(seat);
        self.files += 1;
        let file = format!("work-{}.txt", self.files);
        self.lab.commit_in(&path, &file, "work\n")
    }

    fn edit(&mut self, seat: &SeatAddress) {
        let path = self.path(seat);
        std::fs::write(path.join("note.txt"), "not committed\n").expect("a file");
    }

    fn advance(&mut self) -> CommitId {
        self.lab.advance()
    }

    fn cut_off(&mut self) {
        self.lab.cut_off();
    }

    fn half_remove(&mut self, seat: &SeatAddress) {
        let path = self.path(seat);
        self.trees.forge().begin_removal(seat).expect("the note");
        for file in ["a.txt", ".git"] {
            std::fs::remove_file(path.join(file)).expect("a file");
        }
    }
}

/// Whether a file is there.
pub fn there(path: &Path) -> bool {
    path.exists()
}
