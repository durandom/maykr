use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;

use maykr_core::{
    CommitId, LoneCommit, SeatAddress, Unpublished, Worktree, WorktreeError, Worktrees,
};

use crate::Crash;
use crate::worktrees_contract::WorktreesBench;

/// A clone with worktrees in memory, and its remote. It passes the contract
/// in `worktrees_contract`.
///
/// A clone is a second handle to the same repository: a test keeps one and
/// gives the other away. Through its handle a test does what a session and
/// the rest of the world do past the facade: commit in a worktree, leave a
/// change there, and move the main line on the remote.
#[derive(Debug, Clone)]
pub struct FakeWorktrees {
    inner: Rc<RefCell<Inner>>,
    crash: Crash,
}

#[derive(Debug)]
struct Tree {
    head: CommitId,
    /// Whether it holds a change that is not committed.
    edited: bool,
    /// A removal was begun and cut off: what is left is no worktree.
    half: bool,
}

#[derive(Debug)]
struct Inner {
    /// Every commit with the one before it. The first has none.
    parents: BTreeMap<CommitId, Option<CommitId>>,
    /// The main line and the branches as the remote has them.
    remote_main: CommitId,
    remote_branches: BTreeMap<String, CommitId>,
    /// The same as the clone last saw them.
    seen_main: CommitId,
    seen_branches: BTreeMap<String, CommitId>,
    worktrees: BTreeMap<SeatAddress, Tree>,
    unavailable: bool,
}

/// The branch of a seat.
pub fn branch_of(seat: &SeatAddress) -> String {
    match &seat.bead {
        Some(bead) => format!("maykr/{}/{bead}", seat.role),
        None => format!("maykr/{}", seat.role),
    }
}

impl Inner {
    fn reach(&self) -> Result<(), WorktreeError> {
        if self.unavailable {
            return Err(WorktreeError::Unavailable {
                reason: "the test cut the remote off".to_owned(),
            });
        }
        Ok(())
    }

    /// A new commit on top of another.
    fn grow(&mut self, onto: Option<&CommitId>) -> CommitId {
        let commit: CommitId = format!("c0de{:036x}", self.parents.len())
            .parse()
            .expect("a commit id");
        self.parents.insert(commit.clone(), onto.cloned());
        commit
    }

    /// Whether `commit` is `of` or lies before it.
    fn within(&self, commit: &CommitId, of: &CommitId) -> bool {
        let mut at = Some(of);
        while let Some(here) = at {
            if here == commit {
                return true;
            }
            at = self.parents.get(here).and_then(Option::as_ref);
        }
        false
    }

    fn tree(&self, seat: &SeatAddress) -> Result<&Tree, WorktreeError> {
        let none = || WorktreeError::NoWorktree { seat: seat.clone() };
        let whole = self.worktrees.get(seat).filter(|tree| !tree.half);
        whole.ok_or_else(none)
    }
}

impl Default for FakeWorktrees {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeWorktrees {
    /// A clone in step with its remote, whose main line has one commit.
    pub fn new() -> Self {
        let mut inner = Inner {
            parents: BTreeMap::new(),
            remote_main: "0".repeat(40).parse().expect("a commit id"),
            remote_branches: BTreeMap::new(),
            seen_main: "0".repeat(40).parse().expect("a commit id"),
            seen_branches: BTreeMap::new(),
            worktrees: BTreeMap::new(),
            unavailable: false,
        };
        let first = inner.grow(None);
        inner.remote_main = first.clone();
        inner.seen_main = first;
        Self {
            inner: Rc::new(RefCell::new(inner)),
            crash: Crash::new(),
        }
    }

    /// The same clone, whose removals count as side effects for `crash`:
    /// one when a worktree is half removed, one when it is gone.
    pub fn crashing(mut self, crash: &Crash) -> Self {
        self.crash = crash.clone();
        self
    }

    /// The seats something is there of, whole or half removed.
    pub fn there(&self) -> Vec<SeatAddress> {
        self.inner.borrow().worktrees.keys().cloned().collect()
    }

    /// Takes the worktree away in two steps, as a real one goes file by
    /// file.
    fn take_away(&mut self, seat: &SeatAddress) {
        let half = |tree: &mut Tree| tree.half = true;
        let known = self.inner.borrow_mut().worktrees.get_mut(seat).map(half);
        if known.is_some() {
            self.crash.effect();
            self.inner.borrow_mut().worktrees.remove(seat);
            self.crash.effect();
        }
    }

    /// Where the main checkout of the clone is.
    pub fn main_checkout(&self) -> PathBuf {
        PathBuf::from("/arena/clone")
    }

    /// The session of a seat commits in its worktree. Gives the commit.
    /// Panics when the seat has no worktree.
    pub fn commit(&self, seat: &SeatAddress) -> CommitId {
        let mut inner = self.inner.borrow_mut();
        let head = inner.tree(seat).expect("a worktree").head.clone();
        let commit = inner.grow(Some(&head));
        let tree = inner.worktrees.get_mut(seat).expect("a worktree");
        tree.head = commit.clone();
        commit
    }

    /// The session of a seat leaves a change it does not commit. Panics
    /// when the seat has no worktree.
    pub fn edit(&self, seat: &SeatAddress) {
        let mut inner = self.inner.borrow_mut();
        inner.worktrees.get_mut(seat).expect("a worktree").edited = true;
    }

    /// Somebody takes the change that was not committed out again.
    pub fn settle(&self, seat: &SeatAddress) {
        let mut inner = self.inner.borrow_mut();
        inner.worktrees.get_mut(seat).expect("a worktree").edited = false;
    }

    /// Moves the main line on the remote. Gives the new tip.
    pub fn advance(&self) -> CommitId {
        let mut inner = self.inner.borrow_mut();
        let tip = inner.remote_main.clone();
        let commit = inner.grow(Some(&tip));
        inner.remote_main = commit.clone();
        commit
    }

    /// The head of a seat's branch on the remote as it is, whether the
    /// clone has seen it or not.
    pub fn on_remote(&self, seat: &SeatAddress) -> Option<CommitId> {
        self.inner
            .borrow()
            .remote_branches
            .get(&branch_of(seat))
            .cloned()
    }

    /// Cuts the remote off: nothing is synced and nothing published.
    pub fn make_unavailable(&self) {
        self.inner.borrow_mut().unavailable = true;
    }

    /// Brings the remote back as it was.
    pub fn make_available(&self) {
        self.inner.borrow_mut().unavailable = false;
    }
}

impl Worktrees for FakeWorktrees {
    fn worktree(&mut self, seat: &SeatAddress) -> Result<Worktree, WorktreeError> {
        let mut inner = self.inner.borrow_mut();
        let branch = branch_of(seat);
        inner
            .worktrees
            .retain(|there, tree| there != seat || !tree.half);
        if !inner.worktrees.contains_key(seat) {
            let seen = inner.seen_branches.get(&branch);
            let head = seen.unwrap_or(&inner.seen_main).clone();
            let tree = Tree {
                head,
                edited: false,
                half: false,
            };
            inner.worktrees.insert(seat.clone(), tree);
        }
        Ok(Worktree {
            path: PathBuf::from(format!("/arena/worktrees/{seat}")),
            head: inner.tree(seat)?.head.clone(),
            branch,
        })
    }

    fn remove(&mut self, seat: &SeatAddress) -> Result<(), WorktreeError> {
        let inner = self.inner.borrow();
        let Some(tree) = inner.worktrees.get(seat) else {
            return Ok(());
        };
        let seen = inner.seen_branches.get(&branch_of(seat));
        let on_remote = inner.within(&tree.head, &inner.seen_main)
            || seen.is_some_and(|seen| inner.within(&tree.head, seen));
        if !tree.half && (tree.edited || !on_remote) {
            return Err(WorktreeError::NotPublished { seat: seat.clone() });
        }
        drop(inner);
        self.take_away(seat);
        Ok(())
    }

    fn discard(&mut self, seat: &SeatAddress) -> Result<(), WorktreeError> {
        self.take_away(seat);
        Ok(())
    }

    fn unpublished(&self, seat: &SeatAddress) -> Result<Unpublished, WorktreeError> {
        let inner = self.inner.borrow();
        let tree = inner.tree(seat)?;
        let seen = std::iter::once(&inner.seen_main).chain(inner.seen_branches.values());
        let seen: Vec<&CommitId> = seen.collect();
        let mut commits = Vec::new();
        let mut at = Some(&tree.head);
        while let Some(here) = at.filter(|here| !seen.iter().any(|seen| inner.within(here, seen))) {
            commits.push(LoneCommit {
                id: here.clone(),
                subject: format!("work {}", &here.as_str()[36..]),
            });
            at = inner.parents.get(here).and_then(Option::as_ref);
        }
        commits.reverse();
        let changes = if tree.edited {
            vec!["?? edited".to_owned()]
        } else {
            Vec::new()
        };
        Ok(Unpublished {
            path: PathBuf::from(format!("/arena/worktrees/{seat}")),
            head: tree.head.clone(),
            commits,
            changes,
        })
    }

    fn sync(&mut self) -> Result<(), WorktreeError> {
        let mut inner = self.inner.borrow_mut();
        inner.reach()?;
        inner.seen_main = inner.remote_main.clone();
        inner.seen_branches = inner.remote_branches.clone();
        Ok(())
    }

    fn publish(&mut self, seat: &SeatAddress) -> Result<CommitId, WorktreeError> {
        let mut inner = self.inner.borrow_mut();
        let head = inner.tree(seat)?.head.clone();
        inner.reach()?;
        let branch = branch_of(seat);
        if let Some(there) = inner.remote_branches.get(&branch)
            && !inner.within(there, &head)
        {
            return Err(WorktreeError::Refused {
                reason: format!("the remote has {branch} at {there}, which the worktree lacks"),
            });
        }
        inner.remote_branches.insert(branch.clone(), head.clone());
        inner.seen_branches.insert(branch, head.clone());
        Ok(head)
    }

    fn published(&self, seat: &SeatAddress) -> Result<Option<CommitId>, WorktreeError> {
        Ok(self
            .inner
            .borrow()
            .seen_branches
            .get(&branch_of(seat))
            .cloned())
    }

    fn ahead(&self, seat: &SeatAddress) -> Result<Vec<CommitId>, WorktreeError> {
        let inner = self.inner.borrow();
        let mut ahead = Vec::new();
        let mut at = Some(&inner.tree(seat)?.head);
        while let Some(here) = at {
            if inner.within(here, &inner.seen_main) {
                break;
            }
            ahead.push(here.clone());
            at = inner.parents.get(here).and_then(Option::as_ref);
        }
        ahead.reverse();
        Ok(ahead)
    }
}

/// The fake on the bench of the Worktrees contract.
#[derive(Debug, Default)]
pub struct FakeWorktreesBench {
    clone: FakeWorktrees,
}

impl FakeWorktreesBench {
    pub fn new() -> Self {
        Self::default()
    }
}

impl WorktreesBench for FakeWorktreesBench {
    fn worktrees(&mut self) -> &mut dyn Worktrees {
        &mut self.clone
    }

    fn seat(&self) -> SeatAddress {
        "sentinel@maykr/maykr-12".parse().expect("a seat address")
    }

    fn other_seat(&self) -> SeatAddress {
        "sentinel@maykr/maykr-13".parse().expect("a seat address")
    }

    fn main_checkout(&self) -> Option<PathBuf> {
        Some(self.clone.main_checkout())
    }

    fn commit(&mut self, seat: &SeatAddress) -> CommitId {
        self.clone.commit(seat)
    }

    fn edit(&mut self, seat: &SeatAddress) {
        self.clone.edit(seat);
    }

    fn advance(&mut self) -> CommitId {
        self.clone.advance()
    }

    fn cut_off(&mut self) {
        self.clone.make_unavailable();
    }

    fn half_remove(&mut self, seat: &SeatAddress) {
        let mut inner = self.clone.inner.borrow_mut();
        inner.worktrees.get_mut(seat).expect("a worktree").half = true;
    }
}
