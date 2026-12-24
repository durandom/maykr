//! Clones on a lab for the tests, and the benches of the Forge and the
//! Worktrees contract on them. Everything is in a temporary directory, the
//! remote is a bare repository beside the clone, and no `git` sees
//! anything of the host (see `maykr_git_lab`).

#![allow(dead_code)]

use std::path::PathBuf;

use maykr_core::{BeadId, CommitId, Forge, SeatAddress, Worktrees};
use maykr_forge_git::{Config, DEFAULT_NAMESPACE, Git, GitForge, Identity};
use maykr_git_lab::{Lab, MAIN};
use maykr_testkit::forge_contract::ForgeBench;
use maykr_testkit::worktrees_contract::WorktreesBench;

/// The `git` of an adapter on a lab.
pub fn git(lab: &Lab) -> Git {
    Git::new(lab.program(), lab.home())
}

/// Who lands in the tests.
pub fn coordinator() -> Identity {
    Identity {
        name: "The Coordinator".to_owned(),
        email: "uac@example.invalid".to_owned(),
    }
}

/// The configuration of a clone called `name` on a lab.
pub fn config(lab: &Lab, name: &str) -> Config {
    Config {
        git: git(lab),
        clone: lab.dir(name),
        worktrees: lab.dir(&format!("{name}-worktrees")),
        remote: lab.remote().to_str().expect("text").to_owned(),
        base: MAIN.to_owned(),
        namespace: DEFAULT_NAMESPACE.to_owned(),
        identity: coordinator(),
    }
}

/// A clone the adapter made, in step with the remote of the lab.
pub fn forge(lab: &Lab) -> GitForge {
    let mut forge = GitForge::open(config(lab, "clone")).expect("the clone opens");
    forge.sync().expect("the first sync");
    forge
}

/// A clone a person made, with a main checkout, opened by the adapter and
/// in step with the remote of the lab.
pub fn forge_with_main_checkout(lab: &Lab) -> GitForge {
    let (remote, clone) = (lab.remote(), lab.dir("clone"));
    let (remote, clone) = (
        remote.to_str().expect("text"),
        clone.to_str().expect("text"),
    );
    lab.git(&lab.dir(""), &["clone", "-q", remote, clone]);
    let mut forge = GitForge::open(config(lab, "clone")).expect("the clone opens");
    forge.sync().expect("the first sync");
    forge
}

pub fn bead(text: &str) -> BeadId {
    text.parse().expect("a bead id")
}

pub fn seat(text: &str) -> SeatAddress {
    text.parse().expect("a seat address")
}

/// The Forge contract on a lab: published heads of every kind.
pub struct ForgeLab {
    pub lab: Lab,
    pub forge: GitForge,
    landing: CommitId,
    other: CommitId,
    conflicting: CommitId,
    refused: CommitId,
}

impl ForgeLab {
    pub fn new() -> Self {
        let lab = Lab::new("forge");
        // A head that changes the line the main line changes after it.
        let start = lab.tip();
        let conflicting = lab.branch("maykr/sentinel/maykr-14", &start, "a.txt", "mine\n");
        let base = lab.land("a.txt", "two\n");
        let landing = lab.branch("maykr/sentinel/maykr-12", &base, "l.txt", "l\n");
        let other = lab.branch("maykr/sentinel/maykr-13", &base, "o.txt", "o\n");
        let refused = lab.branch("maykr/sentinel/maykr-15", &base, "r.txt", "r\n");
        lab.refuse(&refused);
        let forge = forge(&lab);
        Self {
            lab,
            forge,
            landing,
            other,
            conflicting,
            refused,
        }
    }
}

impl ForgeBench for ForgeLab {
    fn forge(&mut self) -> &mut dyn Forge {
        &mut self.forge
    }

    fn landing(&self) -> (BeadId, CommitId) {
        (bead("maykr-12"), self.landing.clone())
    }

    fn other_landing(&self) -> (BeadId, CommitId) {
        (bead("maykr-13"), self.other.clone())
    }

    fn conflicting(&self) -> (BeadId, CommitId) {
        (bead("maykr-14"), self.conflicting.clone())
    }

    fn refused(&self) -> (BeadId, CommitId) {
        (bead("maykr-15"), self.refused.clone())
    }

    fn advance(&mut self) -> CommitId {
        self.lab.advance()
    }

    fn cut_off(&mut self) {
        self.lab.cut_off();
    }
}

/// The Worktrees contract on a lab.
pub struct WorktreesLab {
    pub lab: Lab,
    pub forge: GitForge,
    files: u32,
}

impl WorktreesLab {
    /// On a clone the adapter made: it has no main checkout.
    pub fn new() -> Self {
        let lab = Lab::new("trees");
        let forge = forge(&lab);
        Self {
            lab,
            forge,
            files: 0,
        }
    }

    /// On a clone that has a main checkout.
    pub fn with_main_checkout() -> Self {
        let lab = Lab::new("trees");
        let forge = forge_with_main_checkout(&lab);
        Self {
            lab,
            forge,
            files: 0,
        }
    }

    fn path(&mut self, seat: &SeatAddress) -> PathBuf {
        self.forge.worktree(seat).expect("a worktree").path
    }
}

impl WorktreesBench for WorktreesLab {
    fn worktrees(&mut self) -> &mut dyn Worktrees {
        &mut self.forge
    }

    fn seat(&self) -> SeatAddress {
        seat("sentinel@maykr/maykr-12")
    }

    fn other_seat(&self) -> SeatAddress {
        seat("sentinel@maykr/maykr-13")
    }

    fn main_checkout(&self) -> Option<PathBuf> {
        self.forge.main_checkout().map(PathBuf::from)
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
        self.forge.begin_removal(seat).expect("the note");
        for file in ["a.txt", ".git"] {
            std::fs::remove_file(path.join(file)).expect("a file");
        }
    }
}
