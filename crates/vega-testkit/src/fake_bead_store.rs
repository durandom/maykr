use std::collections::{BTreeMap, BTreeSet};

use vega_core::{
    Actor, Bead, BeadError, BeadFilter, BeadId, BeadState, BeadStore, BeadUpdate, Change,
    ChangeKind, ChangeSeq, ClaimNumber, Comment, NewBead, SeatAddress, Timestamp, field,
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

    /// Where the bead lies in `beads`.
    fn index(&self, id: &BeadId) -> Result<usize, BeadError> {
        self.beads
            .iter()
            .position(|bead| &bead.id == id)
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

/// Whether a bead meets every condition of a filter.
fn meets(bead: &Bead, filter: &BeadFilter) -> bool {
    let BeadFilter {
        kind,
        label,
        parent,
        state: _,
        assigned: _,
    } = filter;
    kind.is_none_or(|kind| bead.kind == kind)
        && label.as_ref().is_none_or(|l| bead.labels.contains(l))
        && parent
            .as_ref()
            .is_none_or(|p| bead.parent.as_ref() == Some(p))
}

fn not_built<T>() -> Result<T, BeadError> {
    Err(BeadError::Unavailable {
        reason: "not built yet".to_owned(),
    })
}

impl BeadStore for FakeBeadStore {
    fn create(&mut self, actor: &Actor, new: NewBead, at: Timestamp) -> Result<BeadId, BeadError> {
        if let Some(parent) = &new.parent {
            self.index(parent)?;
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
        Ok(self.beads[self.index(id)?].clone())
    }

    fn list(&self, filter: &BeadFilter) -> Result<Vec<Bead>, BeadError> {
        let wanted = |bead: &&Bead| meets(bead, filter);
        Ok(self.beads.iter().filter(wanted).cloned().collect())
    }

    fn ready(&self) -> Result<Vec<Bead>, BeadError> {
        not_built()
    }

    fn update(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        update: BeadUpdate,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        let index = self.index(id)?;
        let bead = &mut self.beads[index];
        let mut done = Vec::new();

        let plain = [
            (field::TITLE, &mut bead.title, update.title),
            (
                field::DESCRIPTION,
                &mut bead.description,
                update.description,
            ),
            (field::ACCEPTANCE, &mut bead.acceptance, update.acceptance),
        ];
        for (name, held, wanted) in plain {
            let Some(wanted) = wanted.filter(|wanted| wanted != held) else {
                continue;
            };
            let before = std::mem::replace(held, wanted.clone());
            done.push(ChangeKind::FieldSet {
                field: name.to_owned(),
                before: Some(before),
                after: Some(wanted),
            });
        }
        for (key, wanted) in update.metadata {
            let before = bead.metadata.get(&key).cloned();
            if before == wanted {
                continue;
            }
            match &wanted {
                Some(value) => bead.metadata.insert(key.clone(), value.clone()),
                None => bead.metadata.remove(&key),
            };
            done.push(ChangeKind::FieldSet {
                field: field::metadata(&key),
                before,
                after: wanted,
            });
        }

        for what in done {
            self.record(id, actor, at, what);
        }
        Ok(())
    }

    fn comment(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        to: Option<&SeatAddress>,
        text: &str,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        let index = self.index(id)?;
        let to = to.cloned();
        let seq = self.record(id, actor, at, ChangeKind::CommentAdded { to: to.clone() });
        self.beads[index].comments.push(Comment {
            seq,
            author: actor.clone(),
            at,
            to,
            text: text.to_owned(),
        });
        Ok(())
    }

    fn add_label(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        label: &str,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        let index = self.index(id)?;
        if self.beads[index].labels.insert(label.to_owned()) {
            let label = label.to_owned();
            self.record(id, actor, at, ChangeKind::LabelAdded { label });
        }
        Ok(())
    }

    fn remove_label(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        label: &str,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        let index = self.index(id)?;
        if self.beads[index].labels.remove(label) {
            let label = label.to_owned();
            self.record(id, actor, at, ChangeKind::LabelRemoved { label });
        }
        Ok(())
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
