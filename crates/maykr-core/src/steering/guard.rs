//! The write guard: the one place that says what an actor may write to the
//! work store. Agents never steer, and neither does the daemon; a fact from
//! evidence is the daemon's alone to record.

use std::collections::{BTreeMap, BTreeSet};

use thiserror::Error;

use super::effective::{judge, path};
use super::{
    ANSWER, Action, Effective, Go, STEER_GO, Steering, below, is_reserved_label,
    is_reserved_metadata,
};
use crate::protocol::{ALARM, ALARM_ENTRY, INBOX, INBOX_ENTRY, REPLY_TO, WAITING_ON};
use crate::{
    Actor, Adopted, Adoption, Bead, BeadError, BeadFilter, BeadId, BeadKind, BeadState, BeadStore,
    BeadUpdate, Change, ChangeSeq, ClaimNumber, Fact, NewBead, OldBead, SeatAddress, Timestamp,
    field,
};

/// A write someone intends to make: one per writing verb of the Bead facade,
/// with what the guard needs to judge it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Write<'a> {
    Create {
        new: &'a NewBead,
    },
    Update {
        bead: &'a BeadId,
        update: &'a BeadUpdate,
    },
    Comment {
        bead: &'a BeadId,
    },
    AddLabel {
        bead: &'a BeadId,
        label: &'a str,
    },
    RemoveLabel {
        bead: &'a BeadId,
        label: &'a str,
    },
    AddDependency {
        bead: &'a BeadId,
        on: &'a BeadId,
    },
    RemoveDependency {
        bead: &'a BeadId,
        on: &'a BeadId,
    },
    /// Under another parent, or under none.
    Move {
        bead: &'a BeadId,
        parent: Option<&'a BeadId>,
    },
    Assign {
        bead: &'a BeadId,
        seat: &'a SeatAddress,
    },
    Claim {
        bead: &'a BeadId,
        owner: &'a SeatAddress,
    },
    Renew {
        bead: &'a BeadId,
    },
    Release {
        bead: &'a BeadId,
    },
    /// What the Slayer decided in a session, written down by its agent.
    Decided {
        bead: &'a BeadId,
        update: &'a BeadUpdate,
    },
    Close {
        bead: &'a BeadId,
    },
    Reopen {
        bead: &'a BeadId,
    },
    RecordFact {
        bead: &'a BeadId,
    },
    /// Judged as the daemon's: the verb takes no actor.
    Adopt {
        beads: &'a [OldBead],
    },
}

/// Why the guard refused a write: it would have been steering by an actor
/// that is not the Slayer, or a fact from evidence by an actor that is not
/// the daemon.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Refusal {
    /// A label of the reserved namespace, put on or taken off.
    #[error("only the Slayer steers: the label {label} is reserved")]
    ReservedLabel { label: String },

    /// A metadata entry steering uses, set or taken away.
    #[error("only the Slayer steers: the metadata entry {key} is reserved")]
    ReservedMetadata { key: String },

    /// The label that narrows a go, taken off. Putting it on is open to all.
    #[error("only the Slayer takes the label {label} off: it narrows what a go covers")]
    NarrowLabel { label: String },

    /// Another title, description or acceptance for a bead that carries a
    /// go: the go is bound to what it approved.
    #[error("bead {bead} carries a go: only the Slayer changes its {field}")]
    ApprovedContent { bead: BeadId, field: &'static str },

    /// An agent closing an epic, a task or a bug.
    #[error("an agent does not close work: it reports, and the daemon closes {bead} on evidence")]
    CloseByAgent { bead: BeadId },

    /// An agent reopening an epic, a task or a bug.
    #[error("an agent does not reopen work: {bead} stays closed")]
    ReopenByAgent { bead: BeadId },

    /// A dependency of a bead for which a go is in effect, added or removed,
    /// on one the same go does not cover.
    #[error(
        "the go on {carrier} covers {bead} and not {on}: only the Slayer changes whether {bead} \
         waits for it, with `maykr dep add|remove {bead} {on}`"
    )]
    ApprovedOrder {
        bead: BeadId,
        on: BeadId,
        /// The bead that carries the go.
        carrier: BeadId,
    },

    /// A move where a go or a hold is in effect, or would be after it: for
    /// the bead, for one below it or for the new parent.
    #[error(
        "the {steering} on {carrier} covers {covered}, and a move of {bead} would give a go or a \
         hold or take one away: only the Slayer makes it, with `maykr update {bead} {}`",
        place(parent.as_ref())
    )]
    SteeredMove {
        bead: BeadId,
        parent: Option<BeadId>,
        /// The bead that stands in the way.
        covered: BeadId,
        /// A go or a hold.
        steering: Action,
        /// The bead that carries it.
        carrier: BeadId,
    },

    /// The Inbox mark, taken off by anyone but the Slayer: what waits for
    /// the Slayer leaves the Inbox by an answer or a dismissal.
    #[error("only the Slayer takes {bead} out of the Inbox")]
    InboxMark { bead: BeadId },

    /// A reply or a notice of the Inbox, written or removed by an agent.
    #[error("an agent writes no entry of the Inbox: the metadata entry {key} is the daemon's")]
    InboxEntry { key: String },

    /// An old bead that would come to lie below a bead that came over before
    /// and that a go lets be worked on: the go would cover what the Slayer
    /// has not seen here.
    #[error(
        "old bead {bead} would come to lie below {parent}, where the go on {carrier} lets work \
         begin: put a hold on {parent} or clear that go, adopt, look at what came, and lift the \
         hold then"
    )]
    OldBeadBelowGo {
        bead: BeadId,
        parent: BeadId,
        /// The bead that carries the go.
        carrier: BeadId,
    },

    /// The seat a decision wakes, changed or removed after it was set.
    #[error("the seat that the answer to {bead} wakes is set once: only the Slayer changes it")]
    ReplyTo { bead: BeadId },

    /// The waiting state of a bead, set or cleared by an agent whose seat
    /// does not own it.
    #[error("only the seat that owns {bead} and the daemon say what its owner waits on")]
    WaitingState { bead: BeadId },

    /// A mark of an alarm, the label or an entry, set or removed by an
    /// agent. A ring wakes the coordinating role without a go, so nobody
    /// but the daemon says what the pager says.
    #[error("only the daemon writes down what the pager says: {mark} is not an agent's to change")]
    AlarmMark { mark: String },

    /// A fact from evidence, recorded by anyone but the daemon. A rule may
    /// wake a role on a fact, so nobody else may claim to have found one.
    #[error("only the daemon records a fact from evidence; {actor} may not")]
    FactNotByDaemon { actor: Actor },
}

impl Steering {
    /// Whether an actor may make a write, given what the store holds.
    ///
    /// `Ok` allows it. `BeadError::Refused` is the guard's refusal. Any other
    /// error means the store could not be asked, or does not know a bead the
    /// write names; the write must not be made then either.
    ///
    /// A fact from evidence is recorded by the daemon and by nobody else, the
    /// Slayer included. Everything else the Slayer may write. For everyone
    /// else:
    /// - no label of the reserved namespace is put on or taken off, and no
    ///   metadata entry steering uses is written, the answer to a decision
    ///   included. An agent has one way to put an answer on an open decision,
    ///   `Guarded::decided`: what the Slayer said in its session, written
    ///   down in the name of the agent;
    /// - the label that narrows a go is not taken off;
    /// - title, description and acceptance of a bead that carries a go stay
    ///   as they are, whether that go is in effect, held or void;
    /// - the bead that waits decides over its dependencies: while no go is in
    ///   effect for it, it may wait for any bead, in whatever Mission, with a
    ///   go or without. While one is, it waits only for what the same go
    ///   covers: a plan may be ordered before the Slayer says go, approved
    ///   work may not be made to wait for work that is not approved;
    /// - a bead moves below another one, or below none, only where no go and
    ///   no hold is in effect, before the move or after it, for the bead, for
    ///   what lies below it and for the new parent: both flow down, so a move
    ///   would give them or take them away;
    /// - an agent neither closes nor reopens an epic, a task or a bug. The
    ///   daemon does;
    /// - the marks the daemon relies on stay true: nobody takes a bead out
    ///   of the Inbox, an agent writes no reply or notice there, the seat a
    ///   decision wakes is set once, what an owner waits on is said by the
    ///   seat that owns the bead or by the daemon, and no agent says what
    ///   the pager says;
    /// - old beads bring no label of the reserved namespace, and none comes
    ///   to lie where a go lets work begin. One that would refuses them all.
    pub fn check(
        &self,
        store: &dyn BeadStore,
        actor: &Actor,
        write: &Write<'_>,
    ) -> Result<(), BeadError> {
        if let Write::RecordFact { .. } = write {
            return match actor {
                Actor::Daemon => Ok(()),
                other => Err(BeadError::Refused(Refusal::FactNotByDaemon {
                    actor: other.clone(),
                })),
            };
        }
        if *actor == Actor::Slayer {
            return Ok(());
        }
        let is_agent = matches!(actor, Actor::Seat { .. });
        let refusal = match *write {
            Write::AddLabel { label, .. } => {
                reserved_label(label).or_else(|| alarm_label(is_agent, label))
            }
            Write::RemoveLabel { bead, label } => reserved_label(label)
                .or_else(|| {
                    let label = label.to_owned();
                    (label == self.narrow_label()).then_some(Refusal::NarrowLabel { label })
                })
                .or_else(|| (label == INBOX).then(|| Refusal::InboxMark { bead: bead.clone() }))
                .or_else(|| alarm_label(is_agent, label)),
            Write::Update { bead, update } => match reserved_entry(update) {
                Some(refusal) => Some(refusal),
                None => {
                    let held = store.show(bead)?;
                    marks(&held, actor, update).or_else(|| rewrite(&held, update))
                }
            },
            Write::Decided { bead, update } => {
                let held = store.show(bead)?;
                let open = held.kind == BeadKind::Decision && held.state != BeadState::Closed;
                let steers = |(key, value): &(&String, &Option<String>)| {
                    let answers = key.as_str() == ANSWER && value.is_some();
                    is_reserved_metadata(key) && !(is_agent && open && answers)
                };
                let steers = update.metadata.iter().find(steers);
                steers
                    .map(|(key, _)| Refusal::ReservedMetadata { key: key.clone() })
                    .or_else(|| marks(&held, actor, update))
                    .or_else(|| rewrite(&held, update))
            }
            Write::AddDependency { bead, on } | Write::RemoveDependency { bead, on } => {
                // Both are asked before either is judged: a bead the store
                // does not know is "not found", not a refusal.
                let (waits, other) = (self.effective(store, bead)?, self.effective(store, on)?);
                match waits.go {
                    Go::InEffect { source } if lies_outside(&source, &other.go) => {
                        Some(Refusal::ApprovedOrder {
                            bead: bead.clone(),
                            on: on.clone(),
                            carrier: source,
                        })
                    }
                    _ => None,
                }
            }
            Write::Move { bead, parent } => steered_move(store, bead, parent)?,
            Write::Adopt { beads } => {
                let mut labels = beads.iter().flat_map(|bead| &bead.labels);
                match labels.find_map(|label| reserved_label(label)) {
                    Some(refusal) => Some(refusal),
                    None => self.below_go(store, beads)?,
                }
            }
            Write::Close { bead } if is_agent => {
                let work = store.show(bead)?.kind.is_work();
                work.then(|| Refusal::CloseByAgent { bead: bead.clone() })
            }
            Write::Reopen { bead } if is_agent => {
                let work = store.show(bead)?.kind.is_work();
                work.then(|| Refusal::ReopenByAgent { bead: bead.clone() })
            }
            Write::Close { .. }
            | Write::Reopen { .. }
            | Write::Create { .. }
            | Write::Comment { .. }
            | Write::Assign { .. }
            | Write::Claim { .. }
            | Write::Renew { .. }
            | Write::Release { .. }
            | Write::RecordFact { .. } => None,
        };
        match refusal {
            Some(refusal) => Err(BeadError::Refused(refusal)),
            None => Ok(()),
        }
    }

    /// The first old bead that would come to lie below a bead of the store
    /// that may be worked on. A new bead links to nothing but new beads and
    /// adopted ones, and below a new one it is that one's parent that
    /// counts.
    fn below_go(
        &self,
        store: &dyn BeadStore,
        beads: &[OldBead],
    ) -> Result<Option<Refusal>, BeadError> {
        let adoption = Adoption::of(&store.list(&BeadFilter::default())?, beads)?;
        let new: BTreeSet<&BeadId> = adoption.new.iter().map(|bead| &bead.id).collect();
        for bead in &adoption.new {
            let Some(parent) = bead.parent.as_ref().filter(|id| !new.contains(id)) else {
                continue;
            };
            let found = self.effective(store, parent)?;
            if found.may_work()
                && let Go::InEffect { source } = found.go
            {
                return Ok(Some(Refusal::OldBeadBelowGo {
                    bead: bead.id.clone(),
                    parent: parent.clone(),
                    carrier: source,
                }));
            }
        }
        Ok(None)
    }
}

/// Whether a bead lies outside what the go on `carrier` covers.
fn lies_outside(carrier: &BeadId, go: &Go) -> bool {
    !matches!(go, Go::InEffect { source } if source == carrier)
}

/// Why a move is not for an agent, if it is not: a go or a hold is in effect
/// for the bead, for one below it or for the new parent, or would be for one
/// of them after the move. That last one is a narrow go: it names its beads,
/// and one that was taken out of its reach is still named.
fn steered_move(
    store: &dyn BeadStore,
    bead: &BeadId,
    parent: Option<&BeadId>,
) -> Result<Option<Refusal>, BeadError> {
    let all = store.list(&BeadFilter::default())?;
    let by_id: BTreeMap<&BeadId, &Bead> = all.iter().map(|held| (&held.id, held)).collect();
    let now = |id: &BeadId| match by_id.get(id) {
        Some(held) => Ok((*held).clone()),
        None => Err(BeadError::NotFound { id: id.clone() }),
    };
    let held = now(bead)?;
    if let Some(parent) = parent {
        now(parent)?;
    }
    if held.parent.as_ref() == parent {
        return Ok(None);
    }
    let refused = |covered: &BeadId, found: Effective| {
        let (steering, carrier) = match found {
            Effective {
                go: Go::InEffect { source },
                ..
            } => (Action::Go, source),
            Effective { hold, .. } => (Action::Hold, hold?),
        };
        Some(Refusal::SteeredMove {
            bead: bead.clone(),
            parent: parent.cloned(),
            covered: covered.clone(),
            steering,
            carrier,
        })
    };
    let mut moved: Vec<&BeadId> = vec![bead];
    moved.extend(below(&all, bead).iter().map(|low| &low.id));
    for id in moved.iter().copied().chain(parent) {
        if let Some(refusal) = refused(id, judge(&path(&now, id)?)) {
            return Ok(Some(refusal));
        }
    }
    // The store says no to a bead below itself, and why.
    if parent.is_some_and(|parent| moved.contains(&parent)) {
        return Ok(None);
    }
    let then = |id: &BeadId| {
        let mut held = now(id)?;
        if id == bead {
            held.parent = parent.cloned();
        }
        Ok(held)
    };
    for id in moved {
        if let Some(refusal) = refused(id, judge(&path(&then, id)?)) {
            return Ok(Some(refusal));
        }
    }
    Ok(None)
}

/// The new place of a bead, as `maykr update` is told it.
fn place(parent: Option<&BeadId>) -> String {
    match parent {
        Some(parent) => format!("--parent {parent}"),
        None => "--no-parent".to_owned(),
    }
}

fn reserved_label(label: &str) -> Option<Refusal> {
    let label = label.to_owned();
    is_reserved_label(&label).then_some(Refusal::ReservedLabel { label })
}

/// The label of an alarm, put on or taken off by an agent.
fn alarm_label(is_agent: bool, label: &str) -> Option<Refusal> {
    (is_agent && label == ALARM).then(|| Refusal::AlarmMark {
        mark: format!("the label {label}"),
    })
}

/// The first metadata entry of an update that steering uses.
fn reserved_entry(update: &BeadUpdate) -> Option<Refusal> {
    let key = update
        .metadata
        .keys()
        .find(|key| is_reserved_metadata(key))?;
    Some(Refusal::ReservedMetadata { key: key.clone() })
}

/// The first mark the daemon relies on that an update by this actor, who is
/// not the Slayer, may not write: a note of the Inbox or a mark of an alarm
/// by an agent, the seat a decision wakes once it is set, the waiting state
/// by anyone but the owner seat and the daemon.
fn marks(bead: &Bead, actor: &Actor, update: &BeadUpdate) -> Option<Refusal> {
    let seat = match actor {
        Actor::Seat { seat, .. } => Some(seat),
        Actor::Slayer | Actor::Daemon => None,
    };
    for (key, value) in &update.metadata {
        if key.starts_with(INBOX_ENTRY) && seat.is_some() {
            return Some(Refusal::InboxEntry { key: key.clone() });
        }
        if key.starts_with(ALARM_ENTRY) && seat.is_some() {
            return Some(Refusal::AlarmMark {
                mark: format!("the metadata entry {key}"),
            });
        }
        if key == REPLY_TO
            && let Some(held) = bead.metadata.get(REPLY_TO)
            && value.as_ref() != Some(held)
        {
            return Some(Refusal::ReplyTo {
                bead: bead.id.clone(),
            });
        }
        let owner = bead.owner.as_ref().map(|owner| &owner.seat);
        if key == WAITING_ON && seat.is_some() && seat != owner {
            return Some(Refusal::WaitingState {
                bead: bead.id.clone(),
            });
        }
    }
    None
}

/// The first field of a bead that carries a go which an update would give
/// another text.
fn rewrite(bead: &Bead, update: &BeadUpdate) -> Option<Refusal> {
    if !bead.labels.contains(STEER_GO) {
        return None;
    }
    let fields = [
        (field::TITLE, &bead.title, &update.title),
        (field::DESCRIPTION, &bead.description, &update.description),
        (field::ACCEPTANCE, &bead.acceptance, &update.acceptance),
    ];
    let (field, ..) = fields
        .into_iter()
        .find(|(_, held, wanted)| wanted.as_ref().is_some_and(|wanted| wanted != *held))?;
    Some(Refusal::ApprovedContent {
        bead: bead.id.clone(),
        field,
    })
}

/// A work store behind the write guard. It is a work store itself, so code
/// that is handed this one has no way around the guard: every writing verb
/// asks `Steering::check` first, and a refused write never reaches the store
/// inside. Reading goes straight through.
#[derive(Debug)]
pub struct Guarded<S> {
    store: S,
    steering: Steering,
}

impl<S: BeadStore> Guarded<S> {
    /// Puts a store behind the guard. There is no way to get it back out.
    pub fn new(store: S, steering: Steering) -> Self {
        Self { store, steering }
    }

    /// The steering the guard judges by, with the Project's configuration.
    pub fn steering(&self) -> &Steering {
        &self.steering
    }

    fn check(&self, actor: &Actor, write: Write<'_>) -> Result<(), BeadError> {
        self.steering.check(&self.store, actor, &write)
    }

    /// Puts what the Slayer decided in a session on an open decision, in the
    /// name of the agent that heard it. The update holds the answer and may
    /// hold no other entry steering uses.
    pub fn decided(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        update: BeadUpdate,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        let write = Write::Decided {
            bead: id,
            update: &update,
        };
        self.check(actor, write)?;
        self.store.update(actor, id, update, at)
    }

    /// Takes a decision that has its answer out of the Inbox. One without
    /// stays there, whoever asks.
    pub fn settled(&mut self, actor: &Actor, id: &BeadId, at: Timestamp) -> Result<(), BeadError> {
        let held = self.store.show(id)?;
        if held.kind != BeadKind::Decision || !held.metadata.contains_key(ANSWER) {
            return self.remove_label(actor, id, INBOX, at);
        }
        self.store.remove_label(actor, id, INBOX, at)
    }
}

impl<S: BeadStore> BeadStore for Guarded<S> {
    fn create(&mut self, actor: &Actor, new: NewBead, at: Timestamp) -> Result<BeadId, BeadError> {
        self.check(actor, Write::Create { new: &new })?;
        self.store.create(actor, new, at)
    }

    fn show(&self, id: &BeadId) -> Result<Bead, BeadError> {
        self.store.show(id)
    }

    fn list(&self, filter: &BeadFilter) -> Result<Vec<Bead>, BeadError> {
        self.store.list(filter)
    }

    fn ready(&self) -> Result<Vec<Bead>, BeadError> {
        self.store.ready()
    }

    fn update(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        update: BeadUpdate,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        let write = Write::Update {
            bead: id,
            update: &update,
        };
        self.check(actor, write)?;
        self.store.update(actor, id, update, at)
    }

    fn comment(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        to: Option<&SeatAddress>,
        text: &str,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        self.check(actor, Write::Comment { bead: id })?;
        self.store.comment(actor, id, to, text, at)
    }

    fn add_label(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        label: &str,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        self.check(actor, Write::AddLabel { bead: id, label })?;
        self.store.add_label(actor, id, label, at)
    }

    fn remove_label(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        label: &str,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        self.check(actor, Write::RemoveLabel { bead: id, label })?;
        self.store.remove_label(actor, id, label, at)
    }

    fn add_dependency(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        on: &BeadId,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        self.check(actor, Write::AddDependency { bead: id, on })?;
        self.store.add_dependency(actor, id, on, at)
    }

    fn remove_dependency(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        on: &BeadId,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        self.check(actor, Write::RemoveDependency { bead: id, on })?;
        self.store.remove_dependency(actor, id, on, at)
    }

    fn set_parent(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        parent: Option<&BeadId>,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        self.check(actor, Write::Move { bead: id, parent })?;
        self.store.set_parent(actor, id, parent, at)
    }

    fn assign(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        seat: &SeatAddress,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        self.check(actor, Write::Assign { bead: id, seat })?;
        self.store.assign(actor, id, seat, at)
    }

    fn claim(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        owner: &SeatAddress,
        lease_until: Timestamp,
        at: Timestamp,
    ) -> Result<ClaimNumber, BeadError> {
        self.check(actor, Write::Claim { bead: id, owner })?;
        self.store.claim(actor, id, owner, lease_until, at)
    }

    fn renew(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        claim: ClaimNumber,
        lease_until: Timestamp,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        self.check(actor, Write::Renew { bead: id })?;
        self.store.renew(actor, id, claim, lease_until, at)
    }

    fn release(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        claim: ClaimNumber,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        self.check(actor, Write::Release { bead: id })?;
        self.store.release(actor, id, claim, at)
    }

    fn close(&mut self, actor: &Actor, id: &BeadId, at: Timestamp) -> Result<(), BeadError> {
        self.check(actor, Write::Close { bead: id })?;
        self.store.close(actor, id, at)
    }

    fn reopen(&mut self, actor: &Actor, id: &BeadId, at: Timestamp) -> Result<(), BeadError> {
        self.check(actor, Write::Reopen { bead: id })?;
        self.store.reopen(actor, id, at)
    }

    fn record_fact(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        fact: Fact,
        at: Timestamp,
    ) -> Result<(), BeadError> {
        self.check(actor, Write::RecordFact { bead: id })?;
        self.store.record_fact(actor, id, fact, at)
    }

    fn adopt(&mut self, beads: &[OldBead], at: Timestamp) -> Result<Adopted, BeadError> {
        self.check(&Actor::Daemon, Write::Adopt { beads })?;
        self.store.adopt(beads, at)
    }

    fn changes_since(&self, cursor: ChangeSeq) -> Result<Vec<Change>, BeadError> {
        self.store.changes_since(cursor)
    }
}
