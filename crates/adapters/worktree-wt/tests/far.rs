//! The worktrees of a clone on an Arena that is not the daemon's host,
//! made there with the real `wt`: the same contract, on a Project with
//! approved hooks, against a double with a file system of its own.
//!
//! `MAYKR_TEST_WT=skip` leaves these tests out, for a machine without wt.

mod support;

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use maykr_core::{ArenaName, CommitId, SeatAddress, Worktrees};
use maykr_daemon::tools::LocalExec;
use maykr_forge_git::{Config as GitConfig, DEFAULT_NAMESPACE, Git, GitForge, Identity};
use maykr_git_lab::{Lab, MAIN};
use maykr_testkit::FarArena;
use maykr_testkit::worktrees_contract::WorktreesBench;
use maykr_worktree_wt::{Config, Wt, WtWorktrees};
use support::{BYE, POST, PRE, seat, skipped, wt_program};

struct FarLab {
    lab: Lab,
    far: FarArena,
    trees: WtWorktrees,
    files: u32,
}

impl FarLab {
    fn new() -> Self {
        let triton: ArenaName = "triton".parse().unwrap();
        let lab = Lab::new("wt-far");
        lab.land(".gitignore", "*.mark\n");
        lab.land(
            ".config/wt.toml",
            &format!("[pre-start]\nsetup = \"{PRE}\"\n\n[post-start]\nwarm = \"{POST}\"\n\n[pre-remove]\nbye = \"{BYE}\"\n"),
        );
        let root = lab.dir("far");
        std::fs::create_dir_all(root.join("home")).unwrap();
        std::fs::create_dir_all(root.join("bin")).unwrap();
        std::os::unix::fs::symlink(lab.program(), root.join("bin/git")).unwrap();
        std::os::unix::fs::symlink(wt_program(), root.join("bin/wt")).unwrap();
        let exec = LocalExec::new(triton.clone(), root.join("home"));
        let prefix = format!("/maykr-far-wt-{}", std::process::id());
        let far = FarArena::new(Rc::new(exec), &root, &prefix).forbid(&lab.home());

        let git = Git::new(far.path("bin/git"), far.path("work/git-home"));
        let git = git.on(Rc::new(far.clone()), triton);
        let forge = GitForge::open(GitConfig {
            git: git.clone(),
            clone: far.path("work/clone"),
            worktrees: far.path("work/worktrees"),
            remote: lab.remote().to_str().expect("text").to_owned(),
            base: MAIN.to_owned(),
            namespace: DEFAULT_NAMESPACE.to_owned(),
            identity: Identity {
                name: "The Coordinator".to_owned(),
                email: "uac@example.invalid".to_owned(),
            },
        });
        let wt = Wt::new(far.path("bin/wt"), &git, far.path("work/wt-settings"))
            .hook_patience(Duration::from_secs(60));
        let approved = [PRE, POST, BYE].map(str::to_owned).to_vec();
        let mut trees = WtWorktrees::new(forge.expect("the clone"), Config { wt, approved });
        trees.sync().expect("a sync");
        Self {
            lab,
            far,
            trees,
            files: 0,
        }
    }

    fn path(&mut self, seat: &SeatAddress) -> PathBuf {
        let path = self.trees.worktree(seat).expect("a worktree").path;
        self.far.real(&path)
    }
}

impl Drop for FarLab {
    fn drop(&mut self) {
        assert!(!self.far.leaked(), "a path of the arena was made here");
    }
}

impl WorktreesBench for FarLab {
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
        None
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

maykr_testkit::worktrees_contract!(#[ignore = "full check: needs the real wt"] || Box::new(FarLab::new()), unless skipped);

#[test]
#[ignore = "full check: needs the real wt"]
fn the_projects_hooks_run_there_once() {
    if let Some(reason) = skipped() {
        return maykr_testkit::not_run(&reason);
    }
    let mut lab = FarLab::new();
    let first = seat("sentinel@maykr/maykr-12");
    let real = lab.path(&first);
    for mark in ["pre-start.mark", "post-start.mark"] {
        assert!(real.join(mark).is_file(), "{mark}");
        std::fs::remove_file(real.join(mark)).unwrap();
    }
    assert_eq!(lab.path(&first), real);
    assert!(!real.join("pre-start.mark").exists());
    // The record of the approvals lies there too.
    let record = lab.far.path("work/wt-settings/worktrunk/approvals.toml");
    assert!(lab.far.real(&record).is_file());
}
