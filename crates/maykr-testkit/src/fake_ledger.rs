use std::cell::RefCell;
use std::rc::Rc;

use maykr_core::{Ledger, LedgerError, LedgerState};

use crate::Crash;

/// A ledger in memory: one plain value. It passes the contract in
/// `ledger_contract`.
///
/// A clone is a second handle to the same value, so what was saved outlives
/// whoever saved it: a test keeps one handle, hands the other to an engine,
/// drops the engine and builds a new one over the same ledger.
#[derive(Debug, Clone, Default)]
pub struct FakeLedger {
    inner: Rc<RefCell<Inner>>,
    crash: Crash,
}

#[derive(Debug, Default)]
struct Inner {
    state: LedgerState,
    /// Saves that went through.
    saved: u64,
    /// How many saves from now the one that fails is: 1 is the next.
    fail_in: Option<u64>,
    /// No load goes through.
    unreadable: bool,
}

impl FakeLedger {
    /// A ledger nothing was saved to.
    pub fn new() -> Self {
        Self::default()
    }

    /// The same ledger, counting every save that went through as a side
    /// effect for `crash`.
    pub fn crashing(mut self, crash: &Crash) -> Self {
        self.crash = crash.clone();
        self
    }

    /// The `n`-th save from now fails and changes nothing; 1 is the next
    /// one. The saves before and after it go through.
    pub fn fail_on_save(&self, n: u64) {
        assert!(n > 0, "saves are counted from one");
        self.inner.borrow_mut().fail_in = Some(n);
    }

    /// From now on the ledger cannot be read.
    pub fn fail_on_load(&self) {
        self.inner.borrow_mut().unreadable = true;
    }

    /// How many saves went through so far.
    pub fn saved(&self) -> u64 {
        self.inner.borrow().saved
    }

    /// What the ledger holds.
    pub fn state(&self) -> LedgerState {
        self.inner.borrow().state.clone()
    }

    /// Puts a state in place behind the back of whoever uses the ledger, as
    /// a restore from an older copy would.
    pub fn set(&self, state: LedgerState) {
        self.inner.borrow_mut().state = state;
    }
}

impl Ledger for FakeLedger {
    fn load(&self) -> Result<LedgerState, LedgerError> {
        if self.inner.borrow().unreadable {
            return Err(LedgerError::Unavailable {
                reason: "the test made the ledger unreadable".to_owned(),
            });
        }
        Ok(self.state())
    }

    fn save(&mut self, state: &LedgerState) -> Result<(), LedgerError> {
        {
            let mut inner = self.inner.borrow_mut();
            match inner.fail_in {
                Some(1) => {
                    inner.fail_in = None;
                    return Err(LedgerError::Unavailable {
                        reason: "the test made this save fail".to_owned(),
                    });
                }
                Some(n) => inner.fail_in = Some(n - 1),
                None => {}
            }
            inner.state = state.clone();
            inner.saved += 1;
        }
        self.crash.effect();
        Ok(())
    }
}
