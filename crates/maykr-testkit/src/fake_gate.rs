use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use maykr_core::{CommitId, Gate, GateError, GateRun, GateStarted, GateStatus};

use crate::Crash;
use crate::gate_contract::GateBench;

/// A gate in memory. It passes the contract in `gate_contract`.
///
/// A clone is a second handle to the same runs: a test keeps one and gives
/// the other away. Through its handle a test scripts what a gate only
/// observes: which head fails, and when a run is over. A head nothing was
/// scripted for passes.
#[derive(Debug, Clone, Default)]
pub struct FakeGate {
    inner: Rc<RefCell<Inner>>,
    crash: Crash,
}

#[derive(Debug, Default)]
struct Inner {
    /// Every run the gate knows, with its verdict once it is over.
    runs: BTreeMap<GateRun, Option<GateStatus>>,
    /// The heads that fail, each with the pointer to its evidence.
    red: BTreeMap<CommitId, String>,
    /// The heads that did not arrive.
    lost: BTreeSet<CommitId>,
    /// Every start that started a run, in order.
    started: Vec<GateRun>,
    unavailable: bool,
}

impl Inner {
    fn reach(&self) -> Result<(), GateError> {
        if self.unavailable {
            return Err(GateError::Unavailable {
                reason: "the test cut it off".to_owned(),
            });
        }
        Ok(())
    }
}

impl FakeGate {
    /// A gate without runs, in which every head passes.
    pub fn new() -> Self {
        Self::default()
    }

    /// The same gate, counting every run it starts as a side effect for
    /// `crash`.
    pub fn crashing(mut self, crash: &Crash) -> Self {
        self.crash = crash.clone();
        self
    }

    /// From now on a run for this head ends red, with this pointer to the
    /// evidence, on whatever base. A run that is over keeps its verdict.
    pub fn fail(&self, head: &CommitId, evidence: &str) {
        let mut inner = self.inner.borrow_mut();
        inner.red.insert(head.clone(), evidence.to_owned());
    }

    /// From now on a run for this head ends green again.
    pub fn pass(&self, head: &CommitId) {
        self.inner.borrow_mut().red.remove(head);
    }

    /// From now on the gate does not find this head. A run that was started
    /// goes on.
    pub fn lose(&self, head: &CommitId) {
        self.inner.borrow_mut().lost.insert(head.clone());
    }

    /// The head arrives.
    pub fn find(&self, head: &CommitId) {
        self.inner.borrow_mut().lost.remove(head);
    }

    /// The run comes to its end, with the verdict scripted for its head.
    /// Nothing happens when the gate has no such run or the run is over.
    pub fn finish(&self, run: &GateRun) {
        let mut inner = self.inner.borrow_mut();
        let verdict = match inner.red.get(&run.head) {
            Some(evidence) => GateStatus::Red {
                evidence: evidence.clone(),
            },
            None => GateStatus::Green,
        };
        if let Some(open @ None) = inner.runs.get_mut(run) {
            *open = Some(verdict);
        }
    }

    /// Every run that is under way comes to its end.
    pub fn finish_all(&self) {
        for run in self.running() {
            self.finish(&run);
        }
    }

    /// The runs that are under way, whether the gate can be reached or not.
    pub fn running(&self) -> Vec<GateRun> {
        let inner = self.inner.borrow();
        let open = inner.runs.iter().filter(|(_, verdict)| verdict.is_none());
        open.map(|(run, _)| run.clone()).collect()
    }

    /// Every start that started a run, in order. A start that found the
    /// run there already is not among them.
    pub fn started(&self) -> Vec<GateRun> {
        self.inner.borrow().started.clone()
    }

    /// Cuts the gate off: nothing can be started and nothing is known.
    pub fn make_unavailable(&self) {
        self.inner.borrow_mut().unavailable = true;
    }

    /// Brings the gate back, with every run it had.
    pub fn make_available(&self) {
        self.inner.borrow_mut().unavailable = false;
    }
}

impl Gate for FakeGate {
    fn start(&mut self, run: &GateRun) -> Result<GateStarted, GateError> {
        {
            let mut inner = self.inner.borrow_mut();
            inner.reach()?;
            if inner.runs.contains_key(run) {
                return Ok(GateStarted::AlreadyExists);
            }
            if inner.lost.contains(&run.head) {
                return Err(GateError::HeadMissing {
                    reason: format!("the gate did not find the head {}", run.head),
                });
            }
            inner.runs.insert(run.clone(), None);
            inner.started.push(run.clone());
        }
        self.crash.effect();
        Ok(GateStarted::New)
    }

    fn status(&self, run: &GateRun) -> GateStatus {
        let inner = self.inner.borrow();
        if let Err(error) = inner.reach() {
            return GateStatus::Unknown {
                reason: error.to_string(),
            };
        }
        match inner.runs.get(run) {
            None => GateStatus::Unknown {
                reason: format!(
                    "the gate has no run for {} on {} of {}",
                    run.head, run.base, run.bead
                ),
            },
            Some(None) => GateStatus::Running,
            Some(Some(verdict)) => verdict.clone(),
        }
    }
}

/// The fake on the bench of the Gate contract: one head that passes and one
/// that fails.
#[derive(Debug)]
pub struct FakeGateBench {
    gate: FakeGate,
}

impl FakeGateBench {
    pub fn new() -> Self {
        let bench = Self {
            gate: FakeGate::new(),
        };
        let evidence = "gate/maykr-13/1.log";
        bench.gate.fail(&bench.failing().head, evidence);
        bench.gate.lose(&bench.missing().head);
        bench
    }
}

impl Default for FakeGateBench {
    fn default() -> Self {
        Self::new()
    }
}

/// A commit id made of one hex digit.
fn commit(digit: char) -> CommitId {
    let text: String = std::iter::repeat_n(digit, 40).collect();
    text.parse().expect("a commit id")
}

impl GateBench for FakeGateBench {
    fn gate(&mut self) -> &mut dyn Gate {
        &mut self.gate
    }

    fn passing(&self) -> GateRun {
        GateRun {
            bead: "maykr-12".parse().expect("a bead id"),
            head: commit('1'),
            base: commit('a'),
        }
    }

    fn failing(&self) -> GateRun {
        GateRun {
            bead: "maykr-13".parse().expect("a bead id"),
            head: commit('2'),
            base: commit('a'),
        }
    }

    fn other_base(&self) -> CommitId {
        commit('b')
    }

    fn missing(&self) -> GateRun {
        GateRun {
            bead: "maykr-14".parse().expect("a bead id"),
            head: commit('3'),
            base: commit('a'),
        }
    }

    fn finish(&mut self, run: &GateRun) {
        self.gate.finish(run);
    }

    fn cut_off(&mut self) {
        self.gate.make_unavailable();
    }
}
