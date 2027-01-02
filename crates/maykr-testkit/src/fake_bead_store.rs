use std::collections::{BTreeMap, BTreeSet};

use maykr_core::protocol::ADOPTED;
use maykr_core::{
    Actor, Adopted, Adoption, Bead, BeadError, BeadFilter, BeadId, BeadState, BeadStore,
    BeadUpdate, Change, ChangeKind, ChangeSeq, ClaimNumber, Comment, Fact, NewBead, OldBead, Owner,
    SeatAddress, Timestamp, can_lie_below, field,
};

/// A work store in memory. It passes the contract in `bead_contract` and holds
/// nothing once it is dropped.
#[derive(Debug, Default)]
pub struct FakeBeadStore {
    /// In the order they were created.
    beads: Vec<Bead>,
    /// In the order they were made; a change's number is its place, from one.
    changes: Vec<Change>,
    /// The highest claim number given out so far, per bead.
    last_claim: BTreeMap<BeadId, u64>,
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

    /// Whether `bead` is `other` or waits for it, directly or through others.
    fn waits_for(&self, bead: &BeadId, other: &BeadId) -> bool {
        let mut seen = BTreeSet::new();
        let mut todo = vec![bead];
        while let Some(next) = todo.pop() {
            if next == other {
                return true;
            }
            if !seen.insert(next) {
                continue;
            }
            if let Ok(index) = self.index(next) {
                todo.extend(&self.beads[index].dependencies);
            }
        }
        false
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
        state,
        assigned,
    } = filter;
    kind.is_none_or(|kind| bead.kind == kind)
        && state.is_none_or(|state| bead.state == state)
        && assigned
            .as_ref()
            .is_none_or(|seat| bead.assigned.as_ref() == Some(seat))
        && label.as_ref().is_none_or(|l| bead.labels.contains(l))
        && parent
            .as_ref()
            .is_none_or(|p| bead.parent.as_ref() == Some(p))
}

/// The owner of a bead, if `claim` is the number of its claim.
fn current_owner(bead: &mut Bead, claim: ClaimNumber) -> Result<&mut Owner, BeadError> {
    let id = &bead.id;
    match &mut bead.owner {
        None => Err(BeadError::NotOwned { id: id.clone() }),
        Some(owner) if owner.claim != claim => Err(BeadError::StaleClaim {
            id: id.clone(),
            given: claim,
            current: owner.claim,
        }),
        Some(owner) => Ok(owner),
    }
}

impl BeadStore for FakeBeadStore {
    fn create(&mut self, actor: &Actor, new: NewBead, at: Timestamp) -> Result<BeadId, BeadError> {
        if let Some(parent) = &new.parent {
            self.index(parent)?;
        }
        // An adopted bead may have any id, also the next one.
        let id = (self.beads.len() + 1..)
            .map(|n| format!("bead-{n}").parse().expect("a bead id"))
            .find(|id| self.index(id).is_err())
            .expect("an id no bead has");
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
        let closed = |id: &BeadId| {
            let bead = self.beads.iter().find(|bead| &bead.id == id);
            bead.is_some_and(|bead| bead.state == BeadState::Closed)
        };
        // Open means: not closed and without an owner.
        let ready = |bead: &&Bead| {
            bead.kind.is_work()
                && bead.state == BeadState::Open
                && bead.dependencies.iter().all(closed)
        };
        Ok(self.beads.iter().filter(ready).cloned().collect())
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
        actor: &Actor,
        id: &BeadId,
        on: &BeadId,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        let index = self.index(id)?;
        self.index(on)?;
        if self.waits_for(on, id) {
            return Err(BeadError::DependencyCycle {
                id: id.clone(),
                on: on.clone(),
            });
        }
        if self.beads[index].dependencies.insert(on.clone()) {
            self.record(
                id,
                actor,
                at,
                ChangeKind::DependencyAdded { on: on.clone() },
            );
        }
        Ok(())
    }

    fn remove_dependency(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        on: &BeadId,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        let index = self.index(id)?;
        self.index(on)?;
        if self.beads[index].dependencies.remove(on) {
            self.record(
                id,
                actor,
                at,
                ChangeKind::DependencyRemoved { on: on.clone() },
            );
        }
        Ok(())
    }

    fn set_parent(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        parent: Option<&BeadId>,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        let index = self.index(id)?;
        if self.beads[index].parent.as_ref() == parent {
            return Ok(());
        }
        if let Some(parent) = parent {
            can_lie_below(&self.beads, id, parent)?;
        }
        let before = std::mem::replace(&mut self.beads[index].parent, parent.cloned());
        let what = ChangeKind::FieldSet {
            field: field::PARENT.to_owned(),
            before: before.map(|id| id.to_string()),
            after: parent.map(BeadId::to_string),
        };
        self.record(id, actor, at, what);
        Ok(())
    }

    fn assign(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        seat: &SeatAddress,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        let index = self.index(id)?;
        if self.beads[index].assigned.as_ref() != Some(seat) {
            self.beads[index].assigned = Some(seat.clone());
            self.record(id, actor, at, ChangeKind::Assigned { seat: seat.clone() });
        }
        Ok(())
    }

    fn claim(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        owner: &SeatAddress,
        lease_until: Timestamp,
        at: Timestamp,
    ) -> Result<ClaimNumber, BeadError> {
        let index = self.index(id)?;
        let bead = &mut self.beads[index];
        if bead.state == BeadState::Closed {
            return Err(BeadError::Closed { id: id.clone() });
        }
        if let Some(held) = &bead.owner
            && at <= held.lease_until
        {
            return Err(BeadError::AlreadyOwned {
                id: id.clone(),
                owner: held.clone(),
            });
        }
        let last = self.last_claim.entry(id.clone()).or_insert(0);
        *last += 1;
        let claim = ClaimNumber(*last);
        bead.owner = Some(Owner {
            seat: owner.clone(),
            claim,
            lease_until,
        });
        bead.state = BeadState::InProgress;
        let what = ChangeKind::Claimed {
            owner: owner.clone(),
            claim,
            lease_until,
        };
        self.record(id, actor, at, what);
        Ok(claim)
    }

    fn renew(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        claim: ClaimNumber,
        lease_until: Timestamp,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        let index = self.index(id)?;
        let owner = current_owner(&mut self.beads[index], claim)?;
        if owner.lease_until != lease_until {
            owner.lease_until = lease_until;
            self.record(id, actor, at, ChangeKind::Renewed { claim, lease_until });
        }
        Ok(())
    }

    fn release(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        claim: ClaimNumber,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        let index = self.index(id)?;
        let bead = &mut self.beads[index];
        current_owner(bead, claim)?;
        bead.owner = None;
        bead.state = BeadState::Open;
        self.record(id, actor, at, ChangeKind::Released);
        Ok(())
    }

    fn close(&mut self, actor: &Actor, id: &BeadId, at: Timestamp) -> Result<(), BeadError> {
        let index = self.index(id)?;
        if self.beads[index].state == BeadState::Closed {
            return Ok(());
        }
        let below = |bead: &&Bead| bead.parent.as_ref() == Some(id);
        let open: Vec<BeadId> = self
            .beads
            .iter()
            .filter(below)
            .filter(|bead| bead.state != BeadState::Closed)
            .map(|bead| bead.id.clone())
            .collect();
        if !open.is_empty() {
            return Err(BeadError::OpenChildren {
                id: id.clone(),
                open,
            });
        }
        if self.beads[index].owner.take().is_some() {
            self.record(id, actor, at, ChangeKind::Released);
        }
        self.beads[index].state = BeadState::Closed;
        self.record(id, actor, at, ChangeKind::Closed);
        Ok(())
    }

    fn reopen(&mut self, actor: &Actor, id: &BeadId, at: Timestamp) -> Result<(), BeadError> {
        let index = self.index(id)?;
        if self.beads[index].state == BeadState::Closed {
            self.beads[index].state = BeadState::Open;
            self.record(id, actor, at, ChangeKind::Reopened);
        }
        Ok(())
    }

    fn record_fact(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        fact: Fact,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        self.index(id)?;
        self.record(id, actor, at, fact.into());
        Ok(())
    }

    fn adopt(&mut self, beads: &[OldBead], at: Timestamp) -> Result<Adopted, BeadError> {
        let adoption = Adoption::of(&self.beads, beads)?;
        let by = Actor::Daemon;
        for old in &adoption.new {
            let mut labels = old.labels.clone();
            labels.insert(ADOPTED.to_owned());
            let state = match old.closed {
                true => BeadState::Closed,
                false => BeadState::Open,
            };
            self.beads.push(Bead {
                id: old.id.clone(),
                kind: old.kind,
                state,
                title: old.title.clone(),
                description: old.description.clone(),
                acceptance: old.acceptance.clone(),
                parent: old.parent.clone(),
                labels: labels.clone(),
                metadata: BTreeMap::from([(ADOPTED.to_owned(), old.was.clone())]),
                dependencies: old.dependencies.clone(),
                assigned: None,
                owner: None,
                comments: Vec::new(),
            });
            self.record(&old.id, &by, at, ChangeKind::Created { kind: old.kind });
            let mark = ChangeKind::FieldSet {
                field: field::metadata(ADOPTED),
                before: None,
                after: Some(old.was.clone()),
            };
            self.record(&old.id, &by, at, mark);
            for label in labels {
                self.record(&old.id, &by, at, ChangeKind::LabelAdded { label });
            }
            if old.closed {
                self.record(&old.id, &by, at, ChangeKind::Closed);
            }
        }
        for old in &adoption.new {
            for on in &old.dependencies {
                let on = on.clone();
                self.record(&old.id, &by, at, ChangeKind::DependencyAdded { on });
            }
            for comment in &old.comments {
                self.comment(&by, &old.id, None, &comment.text, comment.at)?;
            }
        }
        Ok(adoption.made())
    }

    fn changes_since(&self, cursor: ChangeSeq) -> Result<Vec<Change>, BeadError> {
        let later = self.changes.iter().filter(|change| change.seq > cursor);
        Ok(later.cloned().collect())
    }
}
