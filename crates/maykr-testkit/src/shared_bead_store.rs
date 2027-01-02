use std::cell::{Cell, RefCell};
use std::rc::Rc;

use maykr_core::{
    Actor, Adopted, Bead, BeadError, BeadFilter, BeadId, BeadStore, BeadUpdate, Change, ChangeSeq,
    ClaimNumber, Fact, NewBead, OldBead, SeatAddress, Timestamp,
};

use crate::{Crash, FakeBeadStore};

/// A handle to a `FakeBeadStore` that several owners share. It is a work
/// store itself and passes the Bead contract.
///
/// A clone is a second handle to the same store, so the store outlives
/// whoever was given a handle: a test keeps one, hands the other to an
/// engine, drops the engine and builds a new one over the same beads.
#[derive(Debug, Clone, Default)]
pub struct SharedBeadStore {
    /// How many `show`s from now the one that fails is: 1 is the next.
    fail_in: Rc<Cell<Option<u64>>>,
    store: Rc<RefCell<FakeBeadStore>>,
    crash: Crash,
    /// Why no comment can be written, while none can.
    no_comment: Rc<RefCell<Option<String>>>,
    unavailable: Rc<Cell<bool>>,
}

impl SharedBeadStore {
    /// A handle to a new, empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// The same store, counting every write that was not refused as a side
    /// effect for `crash`.
    pub fn crashing(mut self, crash: &Crash) -> Self {
        self.crash = crash.clone();
        self
    }

    /// From now on no comment can be written, for this reason; `None` ends
    /// it. Every other write goes on.
    pub fn refuse_comments(&self, reason: Option<&str>) {
        *self.no_comment.borrow_mut() = reason.map(str::to_owned);
    }

    /// From now on the store answers nothing, through no handle.
    pub fn make_unavailable(&self) {
        self.unavailable.set(true);
    }

    fn answers(&self) -> Result<(), BeadError> {
        if self.unavailable.get() {
            let reason = "the test took it away".to_owned();
            return Err(BeadError::Unavailable { reason });
        }
        Ok(())
    }

    fn write<T>(
        &mut self,
        verb: impl FnOnce(&mut FakeBeadStore) -> Result<T, BeadError>,
    ) -> Result<T, BeadError> {
        self.answers()?;
        let result = verb(&mut self.store.borrow_mut());
        if result.is_ok() {
            self.crash.effect();
        }
        result
    }

    /// The `n`-th `show` from now fails, as of a store that cannot be asked
    /// just then; 1 is the next one. The ones before and after it go
    /// through, on every handle.
    pub fn fail_on_show(&self, n: u64) {
        assert!(n > 0, "shows are counted from one");
        self.fail_in.set(Some(n));
    }

    /// Whether the `show` that is to fail is still to come.
    pub fn will_fail_a_show(&self) -> bool {
        self.fail_in.get().is_some()
    }
}

impl BeadStore for SharedBeadStore {
    fn create(&mut self, actor: &Actor, new: NewBead, at: Timestamp) -> Result<BeadId, BeadError> {
        self.write(|store| store.create(actor, new, at))
    }

    fn show(&self, id: &BeadId) -> Result<Bead, BeadError> {
        self.answers()?;
        match self.fail_in.get() {
            Some(1) => {
                self.fail_in.set(None);
                return Err(BeadError::Unavailable {
                    reason: "the test made this show fail".to_owned(),
                });
            }
            Some(n) => self.fail_in.set(Some(n - 1)),
            None => {}
        }
        self.store.borrow().show(id)
    }

    fn list(&self, filter: &BeadFilter) -> Result<Vec<Bead>, BeadError> {
        self.answers()?;
        self.store.borrow().list(filter)
    }

    fn ready(&self) -> Result<Vec<Bead>, BeadError> {
        self.answers()?;
        self.store.borrow().ready()
    }

    fn update(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        update: BeadUpdate,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        self.write(|store| store.update(actor, id, update, at))
    }

    fn comment(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        to: Option<&SeatAddress>,
        text: &str,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        if let Some(reason) = self.no_comment.borrow().clone() {
            return Err(BeadError::Unavailable { reason });
        }
        self.write(|store| store.comment(actor, id, to, text, at))
    }

    fn add_label(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        label: &str,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        self.write(|store| store.add_label(actor, id, label, at))
    }

    fn remove_label(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        label: &str,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        self.write(|store| store.remove_label(actor, id, label, at))
    }

    fn add_dependency(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        on: &BeadId,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        self.write(|store| store.add_dependency(actor, id, on, at))
    }

    fn remove_dependency(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        on: &BeadId,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        self.write(|store| store.remove_dependency(actor, id, on, at))
    }

    fn set_parent(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        parent: Option<&BeadId>,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        self.write(|store| store.set_parent(actor, id, parent, at))
    }

    fn assign(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        seat: &SeatAddress,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        self.write(|store| store.assign(actor, id, seat, at))
    }

    fn claim(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        owner: &SeatAddress,
        lease_until: Timestamp,
        at: Timestamp,
    ) -> Result<ClaimNumber, BeadError> {
        self.write(|store| store.claim(actor, id, owner, lease_until, at))
    }

    fn renew(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        claim: ClaimNumber,
        lease_until: Timestamp,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        self.write(|store| store.renew(actor, id, claim, lease_until, at))
    }

    fn release(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        claim: ClaimNumber,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        self.write(|store| store.release(actor, id, claim, at))
    }

    fn close(&mut self, actor: &Actor, id: &BeadId, at: Timestamp) -> Result<(), BeadError> {
        self.write(|store| store.close(actor, id, at))
    }

    fn reopen(&mut self, actor: &Actor, id: &BeadId, at: Timestamp) -> Result<(), BeadError> {
        self.write(|store| store.reopen(actor, id, at))
    }

    fn record_fact(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        fact: Fact,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        self.write(|store| store.record_fact(actor, id, fact, at))
    }

    fn adopt(&mut self, beads: &[OldBead], at: Timestamp) -> Result<Adopted, BeadError> {
        self.write(|store| store.adopt(beads, at))
    }

    fn changes_since(&self, cursor: ChangeSeq) -> Result<Vec<Change>, BeadError> {
        self.answers()?;
        self.store.borrow().changes_since(cursor)
    }
}
