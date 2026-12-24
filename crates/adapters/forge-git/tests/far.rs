//! A clone on an Arena that is not the daemon's host: the same contract,
//! with every `git` and every look at a directory run over there. The
//! Arena is a double with a file system of its own (`FarArena`): a path of
//! it that is used on this host is not there, and a path of this host that
//! is sent to it fails the test. The remote is the one place both know.

mod support;

use std::path::{Path, PathBuf};
use std::rc::Rc;

use support::{coordinator, seat};
use vega_core::{ArenaName, CommitId, SeatAddress, WorktreeError, Worktrees};
use vega_daemon::tools::LocalExec;
use vega_forge_git::{Config, DEFAULT_NAMESPACE, Git, GitForge};
use vega_git_lab::{Lab, MAIN};
use vega_testkit::FarArena;
use vega_testkit::worktrees_contract::WorktreesBench;

fn triton() -> ArenaName {
    "triton".parse().expect("an arena name")
}

struct FarLab {
    lab: Lab,
    far: FarArena,
    forge: GitForge,
    files: u32,
}

/// An Arena with a `git` of its own below `far/` of the lab.
fn far(lab: &Lab) -> FarArena {
    let root = lab.dir("far");
    std::fs::create_dir_all(root.join("home")).unwrap();
    std::fs::create_dir_all(root.join("bin")).unwrap();
    std::os::unix::fs::symlink(lab.program(), root.join("bin/git")).unwrap();
    let exec = LocalExec::new(triton(), root.join("home"));
    let prefix = format!("/vega2-far-git-{}", std::process::id());
    FarArena::new(Rc::new(exec), &root, &prefix)
        .forbid(&lab.home())
        .forbid(&lab.dir("daemon"))
}

fn config(lab: &Lab, far: &FarArena) -> Config {
    let git = Git::new(far.path("bin/git"), far.path("work/git-home"));
    Config {
        git: git.on(Rc::new(far.clone()), triton()),
        clone: far.path("work/clone"),
        worktrees: far.path("work/worktrees"),
        remote: lab.remote().to_str().expect("text").to_owned(),
        base: MAIN.to_owned(),
        namespace: DEFAULT_NAMESPACE.to_owned(),
        identity: coordinator(),
    }
}

impl FarLab {
    fn new() -> Self {
        let lab = Lab::new("far");
        let far = far(&lab);
        let mut forge = GitForge::open(config(&lab, &far)).expect("the clone opens");
        forge.sync().expect("the first sync");
        Self {
            lab,
            far,
            forge,
            files: 0,
        }
    }

    /// Where the worktree of a seat really is.
    fn path(&mut self, seat: &SeatAddress) -> PathBuf {
        let path = self.forge.worktree(seat).expect("a worktree").path;
        assert!(path.starts_with(self.far.path("work")), "{path:?}");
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
        &mut self.forge
    }

    fn seat(&self) -> SeatAddress {
        seat("sentinel@vega/vega-12")
    }

    fn other_seat(&self) -> SeatAddress {
        seat("sentinel@vega/vega-13")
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

vega_testkit::worktrees_contract!(|| Box::new(FarLab::new()));

#[test]
fn a_directory_in_the_way_there_is_seen_there() {
    let mut lab = FarLab::new();
    let first = seat("sentinel@vega/vega-12");
    let (_, dir) = lab.forge.place(&first).unwrap();
    std::fs::create_dir_all(lab.far.real(&dir)).unwrap();
    let refused = lab.forge.worktree(&first);
    assert!(
        matches!(&refused, Err(WorktreeError::Refused { reason }) if reason.contains("no worktree of the clone")),
        "{refused:?}"
    );
}

#[test]
fn an_arena_that_is_away_is_unavailable_and_never_a_no() {
    let mut lab = FarLab::new();
    let first = seat("sentinel@vega/vega-12");
    lab.forge.worktree(&first).unwrap();
    lab.far.away(true);
    for result in [
        lab.forge.sync(),
        lab.forge.worktree(&first).map(|_| ()),
        lab.forge.remove(&first),
        lab.forge.published(&first).map(|_| ()),
    ] {
        assert!(
            matches!(result, Err(WorktreeError::Unavailable { .. })),
            "{result:?}"
        );
    }
    // A directory that cannot be entered is no answer of git either.
    lab.far.away(false);
    let git = lab.forge.repo().git().clone();
    assert!(git.run(Path::new("/no/such/dir"), &["version"]).is_err());
}
