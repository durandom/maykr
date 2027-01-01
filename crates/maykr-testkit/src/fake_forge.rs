use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use maykr_core::{BeadId, CommitId, Forge, ForgeError, Lander, MayLand, Put, Standing};

use crate::Crash;
use crate::forge_contract::ForgeBench;

/// A forge in memory: a main line that is a list of commits. It passes the
/// contract in `forge_contract`.
///
/// A clone is a second handle to the same main line: a test keeps one and
/// gives the other away. Through its handle a test scripts what a forge
/// finds in its repository: which head meets a conflict, which one is
/// refused, and that the main line moved. A head nothing was scripted for
/// lands. The same handle is the `Lander` of a session: nothing is on the
/// main line that did not go through it.
#[derive(Debug, Clone)]
pub struct FakeForge {
    inner: Rc<RefCell<Inner>>,
    crash: Crash,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scripted {
    Conflict,
    Refused,
}

/// What the remote says to a head it refuses.
pub const REFUSED_BECAUSE: &str = "the test refuses it";

#[derive(Debug)]
struct Inner {
    /// The main line, oldest first. Never empty.
    line: Vec<CommitId>,
    /// The heads that do not land, and whether that is a conflict.
    scripted: BTreeMap<CommitId, Scripted>,
    /// Every landing that took place: the bead, its head and the commit on
    /// the main line, in order.
    landings: Vec<(BeadId, CommitId, CommitId)>,
    unavailable: bool,
}

impl Inner {
    fn reach(&self) -> Result<(), ForgeError> {
        if self.unavailable {
            return Err(ForgeError::Unavailable {
                reason: "the test cut it off".to_owned(),
            });
        }
        Ok(())
    }

    fn tip(&self) -> CommitId {
        self.line.last().cloned().expect("a main line has a tip")
    }

    /// The commit a head landed as, when it did.
    fn landed(&self, bead: &BeadId, head: &CommitId) -> Option<CommitId> {
        let same = |(landed, its, _): &&(BeadId, CommitId, CommitId)| landed == bead && its == head;
        let found = self.landings.iter().find(same);
        found.map(|(_, _, commit)| commit.clone())
    }

    /// Puts a new commit on the main line and gives it.
    fn grow(&mut self) -> CommitId {
        let commit = nth_commit(self.line.len());
        self.line.push(commit.clone());
        commit
    }
}

/// The `n`-th commit of a main line: an id no test head has.
fn nth_commit(n: usize) -> CommitId {
    format!("ba5e{n:036x}").parse().expect("a commit id")
}

impl Default for FakeForge {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeForge {
    /// A forge whose main line has one commit, and on which every head
    /// lands.
    pub fn new() -> Self {
        Self {
            inner: Rc::new(RefCell::new(Inner {
                line: vec![nth_commit(0)],
                scripted: BTreeMap::new(),
                landings: Vec::new(),
                unavailable: false,
            })),
            crash: Crash::default(),
        }
    }

    /// The same forge, counting every landing that takes place as a side
    /// effect for `crash`.
    pub fn crashing(mut self, crash: &Crash) -> Self {
        self.crash = crash.clone();
        self
    }

    /// From now on landing this head meets a conflict.
    pub fn conflict(&self, head: &CommitId) {
        let mut inner = self.inner.borrow_mut();
        inner.scripted.insert(head.clone(), Scripted::Conflict);
    }

    /// From now on the forge refuses to land this head.
    pub fn refuse(&self, head: &CommitId) {
        let mut inner = self.inner.borrow_mut();
        inner.scripted.insert(head.clone(), Scripted::Refused);
    }

    /// From now on this head lands again.
    pub fn accept(&self, head: &CommitId) {
        self.inner.borrow_mut().scripted.remove(head);
    }

    /// Moves the main line, as when somebody else lands. Gives the new tip.
    pub fn advance(&self) -> CommitId {
        self.inner.borrow_mut().grow()
    }

    /// The tip of the main line, whether the forge can be reached or not.
    pub fn tip(&self) -> CommitId {
        self.inner.borrow().tip()
    }

    /// Every landing that took place: the bead, its head and the commit on
    /// the main line, in order. A landing that was only asked for again is
    /// not among them.
    pub fn landings(&self) -> Vec<(BeadId, CommitId, CommitId)> {
        self.inner.borrow().landings.clone()
    }

    /// Cuts the forge off: nothing can be asked and nothing lands.
    pub fn make_unavailable(&self) {
        self.inner.borrow_mut().unavailable = true;
    }

    /// Brings the forge back, with its main line as it was.
    pub fn make_available(&self) {
        self.inner.borrow_mut().unavailable = false;
    }
}

impl Forge for FakeForge {
    fn base(&self) -> Result<CommitId, ForgeError> {
        let inner = self.inner.borrow();
        inner.reach()?;
        Ok(inner.tip())
    }

    fn standing(
        &self,
        bead: &BeadId,
        head: &CommitId,
        onto: &CommitId,
    ) -> Result<Standing, ForgeError> {
        let inner = self.inner.borrow();
        inner.reach()?;
        if let Some(commit) = inner.landed(bead, head) {
            return Ok(Standing::Landed { commit });
        }
        if inner.tip() != *onto {
            return Err(ForgeError::BaseMoved { base: inner.tip() });
        }
        if inner.scripted.get(head) == Some(&Scripted::Conflict) {
            return Ok(Standing::Conflict);
        }
        Ok(Standing::Ready(MayLand {
            bead: bead.clone(),
            head: head.clone(),
            onto: onto.clone(),
            tree: format!("the tree of {head} on {onto}"),
            remote: "the fake".to_owned(),
            branch: "main".to_owned(),
        }))
    }
}

impl Lander for FakeForge {
    fn land(&mut self, may: &MayLand, still: &mut dyn FnMut() -> bool) -> Result<Put, ForgeError> {
        self.inner.borrow().reach()?;
        if self.inner.borrow().landed(&may.bead, &may.head).is_some() {
            return Ok(Put::Done);
        }
        // Whoever is asked may look at the same forge.
        if !still() {
            return Ok(Put::Moved);
        }
        {
            let mut inner = self.inner.borrow_mut();
            if inner.tip() != may.onto {
                return Ok(Put::Moved);
            }
            match inner.scripted.get(&may.head) {
                Some(Scripted::Refused) => {
                    return Ok(Put::Refused {
                        reason: REFUSED_BECAUSE.to_owned(),
                    });
                }
                Some(Scripted::Conflict) => {
                    return Err(ForgeError::Unavailable {
                        reason: "a conflict".to_owned(),
                    });
                }
                None => {}
            }
            let commit = inner.grow();
            let landing = (may.bead.clone(), may.head.clone(), commit);
            inner.landings.push(landing);
        }
        self.crash.effect();
        Ok(Put::Done)
    }
}

/// The fake on the bench of the Forge contract: two heads that land, one
/// that meets a conflict and one that is refused.
#[derive(Debug)]
pub struct FakeForgeBench {
    forge: FakeForge,
}

impl FakeForgeBench {
    pub fn new() -> Self {
        let bench = Self {
            forge: FakeForge::new(),
        };
        bench.forge.conflict(&bench.conflicting().1);
        bench.forge.refuse(&bench.refused().1);
        bench
    }
}

impl Default for FakeForgeBench {
    fn default() -> Self {
        Self::new()
    }
}

/// A bead and a head made of one hex digit.
fn branch(bead: &str, digit: char) -> (BeadId, CommitId) {
    let head: String = std::iter::repeat_n(digit, 40).collect();
    let bead = bead.parse().expect("a bead id");
    (bead, head.parse().expect("a commit id"))
}

impl ForgeBench for FakeForgeBench {
    fn forge(&mut self) -> &mut dyn Forge {
        &mut self.forge
    }

    fn lander(&mut self) -> &mut dyn Lander {
        &mut self.forge
    }

    fn landing(&self) -> (BeadId, CommitId) {
        branch("maykr-12", '1')
    }

    fn other_landing(&self) -> (BeadId, CommitId) {
        branch("maykr-13", '2')
    }

    fn conflicting(&self) -> (BeadId, CommitId) {
        branch("maykr-14", '3')
    }

    fn refused(&self) -> (BeadId, CommitId) {
        branch("maykr-15", '4')
    }

    fn advance(&mut self) -> CommitId {
        self.forge.advance()
    }

    fn cut_off(&mut self) {
        self.forge.make_unavailable();
    }
}
