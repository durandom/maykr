//! The place of a work store in Projects that hold everything but the
//! work: the store's own adapter stands in front of them and puts the
//! real store there. Nothing ever asks this one; should something, it
//! says that it holds no work, and unknown stops.

use maykr_core::{
    Actor, Adopted, Bead, BeadError, BeadFilter, BeadId, BeadStore, BeadUpdate, Change, ChangeSeq,
    ClaimNumber, Fact, NewBead, OldBead, SeatAddress, Timestamp,
};

/// See the head of this file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NoStore;

fn none<T>() -> Result<T, BeadError> {
    Err(BeadError::Unavailable {
        reason: "this is the place of a work store, not one: the daemon was put together \
                 without the work store's adapter in front of its Projects"
            .to_owned(),
    })
}

impl BeadStore for NoStore {
    fn create(&mut self, _: &Actor, _: NewBead, _: Timestamp) -> Result<BeadId, BeadError> {
        none()
    }

    fn show(&self, _: &BeadId) -> Result<Bead, BeadError> {
        none()
    }

    fn list(&self, _: &BeadFilter) -> Result<Vec<Bead>, BeadError> {
        none()
    }

    fn ready(&self) -> Result<Vec<Bead>, BeadError> {
        none()
    }

    fn update(
        &mut self,
        _: &Actor,
        _: &BeadId,
        _: BeadUpdate,
        _: Timestamp,
    ) -> Result<(), BeadError> {
        none()
    }

    fn comment(
        &mut self,
        _: &Actor,
        _: &BeadId,
        _: Option<&SeatAddress>,
        _: &str,
        _: Timestamp,
    ) -> Result<(), BeadError> {
        none()
    }

    fn add_label(&mut self, _: &Actor, _: &BeadId, _: &str, _: Timestamp) -> Result<(), BeadError> {
        none()
    }

    fn remove_label(
        &mut self,
        _: &Actor,
        _: &BeadId,
        _: &str,
        _: Timestamp,
    ) -> Result<(), BeadError> {
        none()
    }

    fn add_dependency(
        &mut self,
        _: &Actor,
        _: &BeadId,
        _: &BeadId,
        _: Timestamp,
    ) -> Result<(), BeadError> {
        none()
    }

    fn remove_dependency(
        &mut self,
        _: &Actor,
        _: &BeadId,
        _: &BeadId,
        _: Timestamp,
    ) -> Result<(), BeadError> {
        none()
    }

    fn set_parent(
        &mut self,
        _: &Actor,
        _: &BeadId,
        _: Option<&BeadId>,
        _: Timestamp,
    ) -> Result<(), BeadError> {
        none()
    }

    fn assign(
        &mut self,
        _: &Actor,
        _: &BeadId,
        _: &SeatAddress,
        _: Timestamp,
    ) -> Result<(), BeadError> {
        none()
    }

    fn claim(
        &mut self,
        _: &Actor,
        _: &BeadId,
        _: &SeatAddress,
        _: Timestamp,
        _: Timestamp,
    ) -> Result<ClaimNumber, BeadError> {
        none()
    }

    fn renew(
        &mut self,
        _: &Actor,
        _: &BeadId,
        _: ClaimNumber,
        _: Timestamp,
        _: Timestamp,
    ) -> Result<(), BeadError> {
        none()
    }

    fn release(
        &mut self,
        _: &Actor,
        _: &BeadId,
        _: ClaimNumber,
        _: Timestamp,
    ) -> Result<(), BeadError> {
        none()
    }

    fn close(&mut self, _: &Actor, _: &BeadId, _: Timestamp) -> Result<(), BeadError> {
        none()
    }

    fn reopen(&mut self, _: &Actor, _: &BeadId, _: Timestamp) -> Result<(), BeadError> {
        none()
    }

    fn record_fact(
        &mut self,
        _: &Actor,
        _: &BeadId,
        _: Fact,
        _: Timestamp,
    ) -> Result<(), BeadError> {
        none()
    }

    fn adopt(&mut self, _: &[OldBead], _: Timestamp) -> Result<Adopted, BeadError> {
        none()
    }

    fn changes_since(&self, _: ChangeSeq) -> Result<Vec<Change>, BeadError> {
        none()
    }
}
