use std::collections::{BTreeMap, BTreeSet};

use vega_core::{
    Actor, Bead, BeadError, BeadFilter, BeadId, BeadState, BeadStore, BeadUpdate, Change,
    ChangeKind, ChangeSeq, ClaimNumber, NewBead, SeatAddress, Timestamp,
};

/// A work store in memory. It passes the contract in `bead_contract` and holds
/// nothing once it is dropped.
#[derive(Debug, Default)]
pub struct FakeBeadStore {
    /// In the order they were created.
    beads: Vec<Bead>,
    /// In the order they were made; a change's number is its place, from one.
    changes: Vec<Change>,
}

impl FakeBeadStore {
    /// A store without beads and without changes.
    pub fn new() -> Self {
        Self::default()
    }

    fn find(&self, id: &BeadId) -> Result<&Bead, BeadError> {
        self.beads
            .iter()
            .find(|bead| &bead.id == id)
            .ok_or_else(|| BeadError::NotFound { id: id.clone() })
    }

    fn record(&mut self, id: &BeadId, actor: &Actor, at: Timestamp, what: ChangeKind) -> ChangeSeq {
        let seq = ChangeSeq(self.changes.len() as u64 + 1);
        self.changes.push(Change {
            seq,
            bead: id.clone(),
            actor: actor.clone(),
            at,
            what,
        });
        seq
    }
}

fn not_built<T>() -> Result<T, BeadError> {
    Err(BeadError::Unavailable {
        reason: "not built yet".to_owned(),
    })
}

impl BeadStore for FakeBeadStore {
    fn create(&mut self, actor: &Actor, new: NewBead, at: Timestamp) -> Result<BeadId, BeadError> {
        if let Some(parent) = &new.parent {
            self.find(parent)?;
        }
        let id: BeadId = format!("bead-{}", self.beads.len() + 1)
            .parse()
            .expect("a bead id");
        self.beads.push(Bead {
            id: id.clone(),
            kind: new.kind,
            state: BeadState::Open,
            title: new.title,
            description: new.description,
            acceptance: new.acceptance,
            parent: new.parent,
            labels: BTreeSet::new(),
            metadata: BTreeMap::new(),
            dependencies: BTreeSet::new(),
            assigned: None,
            owner: None,
            comments: Vec::new(),
        });
        self.record(&id, actor, at, ChangeKind::Created { kind: new.kind });
        Ok(id)
    }

    fn show(&self, id: &BeadId) -> Result<Bead, BeadError> {
        self.find(id).cloned()
    }

    fn list(&self, filter: &BeadFilter) -> Result<Vec<Bead>, BeadError> {
        let wanted = |bead: &&Bead| {
            filter.kind.is_none_or(|kind| bead.kind == kind)
                && filter
                    .parent
                    .as_ref()
                    .is_none_or(|p| bead.parent.as_ref() == Some(p))
        };
        Ok(self.beads.iter().filter(wanted).cloned().collect())
    }

    fn ready(&self) -> Result<Vec<Bead>, BeadError> {
        not_built()
    }

    fn update(
        &mut self,
        _: &Actor,
        _: &BeadId,
        _: BeadUpdate,
        _: Timestamp,
    ) -> Result<(), BeadError> {
        not_built()
    }

    fn comment(
        &mut self,
        _: &Actor,
        _: &BeadId,
        _: Option<&SeatAddress>,
        _: &str,
        _: Timestamp,
    ) -> Result<(), BeadError> {
        not_built()
    }

    fn add_label(&mut self, _: &Actor, _: &BeadId, _: &str, _: Timestamp) -> Result<(), BeadError> {
        not_built()
    }

    fn remove_label(
        &mut self,
        _: &Actor,
        _: &BeadId,
        _: &str,
        _: Timestamp,
    ) -> Result<(), BeadError> {
        not_built()
    }

    fn add_dependency(
        &mut self,
        _: &Actor,
        _: &BeadId,
        _: &BeadId,
        _: Timestamp,
    ) -> Result<(), BeadError> {
        not_built()
    }

    fn remove_dependency(
        &mut self,
        _: &Actor,
        _: &BeadId,
        _: &BeadId,
        _: Timestamp,
    ) -> Result<(), BeadError> {
        not_built()
    }

    fn assign(
        &mut self,
        _: &Actor,
        _: &BeadId,
        _: &SeatAddress,
        _: Timestamp,
    ) -> Result<(), BeadError> {
        not_built()
    }

    fn claim(
        &mut self,
        _: &Actor,
        _: &BeadId,
        _: &SeatAddress,
        _: Timestamp,
        _: Timestamp,
    ) -> Result<ClaimNumber, BeadError> {
        not_built()
    }

    fn renew(
        &mut self,
        _: &Actor,
        _: &BeadId,
        _: ClaimNumber,
        _: Timestamp,
        _: Timestamp,
    ) -> Result<(), BeadError> {
        not_built()
    }

    fn release(
        &mut self,
        _: &Actor,
        _: &BeadId,
        _: ClaimNumber,
        _: Timestamp,
    ) -> Result<(), BeadError> {
        not_built()
    }

    fn close(&mut self, _: &Actor, _: &BeadId, _: Timestamp) -> Result<(), BeadError> {
        not_built()
    }

    fn reopen(&mut self, _: &Actor, _: &BeadId, _: Timestamp) -> Result<(), BeadError> {
        not_built()
    }

    fn changes_since(&self, cursor: ChangeSeq) -> Result<Vec<Change>, BeadError> {
        let later = self.changes.iter().filter(|change| change.seq > cursor);
        Ok(later.cloned().collect())
    }
}
