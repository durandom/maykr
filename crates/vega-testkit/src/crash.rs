//! A crash to come: lets a test kill whatever drives the fakes right after
//! one chosen side effect, and go on with the fakes as the crash left them.

use std::cell::Cell;
use std::panic::{self, AssertUnwindSafe};
use std::rc::Rc;

/// Counts the side effects the fakes complete and, when armed, panics right
/// after the n-th. The fakes that share one `Crash` count together.
///
/// The effect is complete when the panic comes: the fake holds what was
/// written. What dies is the caller, in the middle of its step, as a process
/// that is killed would. `Crash::catch` turns the panic back into a value.
#[derive(Debug, Clone, Default)]
pub struct Crash {
    inner: Rc<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    done: Cell<u64>,
    left: Cell<Option<u64>>,
}

/// What `Crash::catch` gives when the crash came.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Crashed;

impl Crash {
    /// A crash that never comes until it is armed. It counts all the same.
    pub fn new() -> Self {
        Self::default()
    }

    /// Arms it: the `n`-th side effect from now completes, then the caller
    /// dies. It comes once; after that the crash is disarmed.
    pub fn after(&self, n: u64) {
        assert!(
            n > 0,
            "a crash comes after a side effect, not before the first"
        );
        self.inner.left.set(Some(n));
    }

    /// Calls it off: no crash comes until it is armed again.
    pub fn disarm(&self) {
        self.inner.left.set(None);
    }

    /// Whether it is armed and has not come yet.
    pub fn is_armed(&self) -> bool {
        self.inner.left.get().is_some()
    }

    /// How many side effects were completed so far.
    pub fn effects(&self) -> u64 {
        self.inner.done.get()
    }

    /// A fake calls this when a side effect is complete and nothing of the
    /// fake is borrowed any more.
    pub fn effect(&self) {
        self.inner.done.set(self.inner.done.get() + 1);
        match self.inner.left.get() {
            None => {}
            Some(1) => {
                self.inner.left.set(None);
                panic::panic_any(Crashed);
            }
            Some(left) => self.inner.left.set(Some(left - 1)),
        }
    }

    /// Runs `run` as somebody the crash is not for: what it does is not
    /// counted, and the crash does not come in it. A test uses this for
    /// what the Slayer writes while a crash for the daemon is armed.
    pub fn outside<T>(&self, run: impl FnOnce() -> T) -> T {
        let done = self.inner.done.get();
        let left = self.inner.left.replace(None);
        let out = run();
        self.inner.done.set(done);
        self.inner.left.set(left);
        out
    }

    /// Runs `run` and says whether the crash came in it. Any other panic, a
    /// failed assertion for one, goes on as it was.
    pub fn catch<T>(run: impl FnOnce() -> T) -> Result<T, Crashed> {
        match panic::catch_unwind(AssertUnwindSafe(run)) {
            Ok(value) => Ok(value),
            Err(payload) if payload.is::<Crashed>() => Err(Crashed),
            Err(payload) => panic::resume_unwind(payload),
        }
    }
}
