//! The Bead facade: what maykr needs from a work store, and nothing a product
//! happens to offer.

use std::collections::{BTreeMap, BTreeSet};

use thiserror::Error;

use crate::steering::Refusal;
use crate::{
    Actor, Adopted, BeadId, BeadKind, BeadState, Change, ChangeSeq, ClaimNumber, Fact, OldBead,
    SeatAddress, Timestamp,
};

/// The names a `FieldSet` change gives the fields of a bead.
pub mod field {
    pub const TITLE: &str = "title";
    pub const DESCRIPTION: &str = "description";
    pub const ACCEPTANCE: &str = "acceptance";
    /// The bead it lies below, by its id. Only a move writes it.
    pub const PARENT: &str = "parent";

    /// What the field name of every metadata entry starts with.
    pub const METADATA_PREFIX: &str = "metadata.";

    /// The field name of the metadata entry `key`: `metadata.<key>`. The prefix
    /// keeps an entry called `title` apart from the title.
    pub fn metadata(key: &str) -> String {
        format!("{METADATA_PREFIX}{key}")
    }
}

/// A unit of work, as the work store holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bead {
    /// Given by the store at creation. An adopted bead keeps the one it had.
    pub id: BeadId,
    /// Set at creation, never changed.
    pub kind: BeadKind,
    /// Derived, never set: closed after `close`, in progress exactly while the
    /// bead has an owner, open otherwise.
    pub state: BeadState,
    pub title: String,
    pub description: String,
    /// What must be true for the bead to count as done.
    pub acceptance: String,
    /// The bead this one lies below. Set at creation, changed by `set_parent`.
    pub parent: Option<BeadId>,
    pub labels: BTreeSet<String>,
    pub metadata: BTreeMap<String, String>,
    /// The beads this one waits for.
    pub dependencies: BTreeSet<BeadId>,
    /// The seat the bead was handed to. Not the owner: that takes a claim.
    pub assigned: Option<SeatAddress>,
    pub owner: Option<Owner>,
    /// The log, oldest first.
    pub comments: Vec<Comment>,
}

/// Who owns a bead: the seat, the number of its claim and the end of its lease.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owner {
    pub seat: SeatAddress,
    pub claim: ClaimNumber,
    /// The lease holds up to and including this time.
    pub lease_until: Timestamp,
}

/// One entry in the log of a bead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    /// The number of the change that added it. Comment order is change order.
    pub seq: ChangeSeq,
    pub author: Actor,
    pub at: Timestamp,
    /// The seat the comment is addressed to, if any.
    pub to: Option<SeatAddress>,
    pub text: String,
}

/// What `create` needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewBead {
    pub kind: BeadKind,
    pub title: String,
    pub description: String,
    pub acceptance: String,
    pub parent: Option<BeadId>,
}

impl NewBead {
    /// A bead with a kind and a title, nothing else.
    pub fn new(kind: BeadKind, title: impl Into<String>) -> Self {
        Self {
            kind,
            title: title.into(),
            description: String::new(),
            acceptance: String::new(),
            parent: None,
        }
    }

    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    pub fn acceptance(mut self, acceptance: impl Into<String>) -> Self {
        self.acceptance = acceptance.into();
        self
    }

    pub fn parent(mut self, parent: BeadId) -> Self {
        self.parent = Some(parent);
        self
    }
}

/// What `update` shall change. A field left out stays as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BeadUpdate {
    pub title: Option<String>,
    pub description: Option<String>,
    pub acceptance: Option<String>,
    /// Per key: a value sets the entry, `None` removes it.
    pub metadata: BTreeMap<String, Option<String>>,
}

impl BeadUpdate {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn acceptance(mut self, acceptance: impl Into<String>) -> Self {
        self.acceptance = Some(acceptance.into());
        self
    }

    pub fn set_metadata(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.metadata.insert(key.into(), Some(value.into()));
        self
    }

    pub fn remove_metadata(mut self, key: impl Into<String>) -> Self {
        self.metadata.insert(key.into(), None);
        self
    }
}

/// Which beads `list` returns: those that meet every condition given. The
/// default has no condition and lists all.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BeadFilter {
    pub kind: Option<BeadKind>,
    /// The bead carries this label.
    pub label: Option<String>,
    /// The bead lies directly below this one.
    pub parent: Option<BeadId>,
    pub state: Option<BeadState>,
    /// The bead is assigned to this seat.
    pub assigned: Option<SeatAddress>,
}

/// Why the work store did not do what it was asked.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BeadError {
    /// The store holds no bead with this id.
    #[error("there is no bead {id}")]
    NotFound { id: BeadId },

    /// Someone else owns the bead and the lease still holds.
    #[error(
        "bead {id} is owned by {} under claim {} until {}",
        owner.seat, owner.claim, owner.lease_until.unix_millis()
    )]
    AlreadyOwned { id: BeadId, owner: Owner },

    /// The claim number given is not the current one: the fence against an
    /// old owner.
    #[error("claim {given} on bead {id} is not the current one, {current} is")]
    StaleClaim {
        id: BeadId,
        given: ClaimNumber,
        current: ClaimNumber,
    },

    /// The bead has no owner, so there is no claim to renew or release.
    #[error("bead {id} has no owner")]
    NotOwned { id: BeadId },

    /// A closed bead takes no owner.
    #[error("bead {id} is closed")]
    Closed { id: BeadId },

    /// The bead has children that are not closed.
    #[error("bead {id} has children that are not closed: {}", join(open))]
    OpenChildren { id: BeadId, open: Vec<BeadId> },

    /// With this dependency the bead would wait for itself, directly or
    /// through others, and never become ready.
    #[error("bead {id} cannot depend on {on}: it would wait for itself")]
    DependencyCycle { id: BeadId, on: BeadId },

    /// The bead would come to lie below itself, directly or through others.
    #[error("bead {id} cannot lie below {parent}: it would lie below itself")]
    BelowItself { id: BeadId, parent: BeadId },

    /// The bead, or one below it, and the new parent, or one above that,
    /// would wait for each other. `waits` is the bead that waits for `on`
    /// now.
    #[error(
        "bead {id} cannot lie below {parent}: {waits} waits for {on}, and a bead and one below it \
         cannot wait for each other; take that dependency away first"
    )]
    WaitsAcross {
        id: BeadId,
        parent: BeadId,
        waits: BeadId,
        on: BeadId,
    },

    /// A tracker among old beads: a Project has one, and it is not old.
    #[error("old bead {id} is a tracker: a Project has one, and the daemon made it")]
    SecondTracker { id: BeadId },

    /// The write guard in front of the store refused the write: the actor
    /// may not make it. A store without the guard never gives this.
    #[error(transparent)]
    Refused(#[from] Refusal),

    /// The store could not be asked, or gave an answer that cannot be read.
    /// Nothing is known about what it holds: unknown stops.
    #[error("the work store is not available: {reason}")]
    Unavailable { reason: String },
}

fn join(ids: &[BeadId]) -> String {
    let ids: Vec<&str> = ids.iter().map(BeadId::as_str).collect();
    ids.join(", ")
}

/// The Bead facade: the work store as maykr sees it.
///
/// The store holds no policy. It does not know who may steer, who may close,
/// who may claim for whom or who may record a fact: it stores a `steer:` label
/// from any actor, and it records whatever actor it is handed. The layers above decide what an actor
/// may do before they call. What the store does guard is the shape of the
/// work itself: one owner per bead, claim numbers that only rise, no
/// dependency that waits for itself, no bead below itself, no closing above
/// open children.
///
/// It never reads a clock. Every writing verb is handed the time, which is
/// stamped on the changes it makes; `claim` also judges the lease by it.
///
/// Every writing verb records what it did as numbered changes, one or more,
/// and none when nothing changed (adding a label that is already there). A
/// refused verb changes nothing and records nothing. The verbs return only
/// what the caller cannot know beforehand; the changes are read with
/// `changes_since`.
pub trait BeadStore {
    /// Creates a bead and returns the id the store gave it. A parent must
    /// exist.
    fn create(&mut self, actor: &Actor, new: NewBead, at: Timestamp) -> Result<BeadId, BeadError>;

    fn show(&self, id: &BeadId) -> Result<Bead, BeadError>;

    /// The beads that meet the filter, in the order they were created. A
    /// filter that names a parent or a seat nobody knows finds nothing; that
    /// is not an error.
    fn list(&self, filter: &BeadFilter) -> Result<Vec<Bead>, BeadError>;

    /// The beads work could start on, in the order they were created: work
    /// kinds only, open, without an owner, and waiting for no bead that is not
    /// closed. An owner whose lease has run out is still an owner here.
    fn ready(&self) -> Result<Vec<Bead>, BeadError>;

    /// Changes the fields named in `update`. Records one `FieldSet` per field
    /// that got another value: title, description, acceptance, then the
    /// metadata entries in the order of their keys.
    fn update(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        update: BeadUpdate,
        at: Timestamp,
    ) -> Result<(), BeadError>;

    /// Appends a comment to the log, addressed to a seat or to nobody.
    fn comment(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        to: Option<&SeatAddress>,
        text: &str,
        at: Timestamp,
    ) -> Result<(), BeadError>;

    fn add_label(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        label: &str,
        at: Timestamp,
    ) -> Result<(), BeadError>;

    fn remove_label(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        label: &str,
        at: Timestamp,
    ) -> Result<(), BeadError>;

    /// Makes `id` wait for `on`. Refused when `id` would then wait for itself.
    fn add_dependency(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        on: &BeadId,
        at: Timestamp,
    ) -> Result<(), BeadError>;

    fn remove_dependency(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        on: &BeadId,
        at: Timestamp,
    ) -> Result<(), BeadError>;

    /// Puts the bead, with all that lies below it, below `parent`, or below
    /// none. Its id stays as it is, and so does its place in the order of
    /// creation: a bead may stand before the one it lies below. Records one
    /// `FieldSet` of `field::PARENT`, on this bead alone.
    ///
    /// Refused as `can_lie_below` says. A closed bead moves too, and a
    /// closed one takes an open bead below it.
    fn set_parent(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        parent: Option<&BeadId>,
        at: Timestamp,
    ) -> Result<(), BeadError>;

    /// Hands the bead to a seat, in place of the seat it was handed to
    /// before. This does not make the seat the owner.
    fn assign(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        seat: &SeatAddress,
        at: Timestamp,
    ) -> Result<(), BeadError>;

    /// Makes `owner` the one owner of the bead until `lease_until`, and
    /// returns the number of the claim. It is greater than every earlier
    /// claim number on this bead.
    ///
    /// Refused with `AlreadyOwned` while the bead has an owner, whoever asks,
    /// unless that owner's lease has run out: `at` is later than its
    /// `lease_until`. Then the claim succeeds and the old number is dead.
    fn claim(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        owner: &SeatAddress,
        lease_until: Timestamp,
        at: Timestamp,
    ) -> Result<ClaimNumber, BeadError>;

    /// Gives the lease a new end. Needs the current claim number. The number
    /// is the only fence: a renewal after the lease ran out succeeds as long
    /// as nobody else has claimed.
    fn renew(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        claim: ClaimNumber,
        lease_until: Timestamp,
        at: Timestamp,
    ) -> Result<(), BeadError>;

    /// Gives the bead up: it has no owner afterwards and can be claimed at
    /// once. Needs the current claim number.
    fn release(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        claim: ClaimNumber,
        at: Timestamp,
    ) -> Result<(), BeadError>;

    /// Closes the bead. Refused with `OpenChildren` while a bead directly
    /// below it is not closed; nothing is closed along with it. Closing an
    /// owned bead ends the claim first.
    fn close(&mut self, actor: &Actor, id: &BeadId, at: Timestamp) -> Result<(), BeadError>;

    /// Opens a closed bead again. It comes back without an owner.
    fn reopen(&mut self, actor: &Actor, id: &BeadId, at: Timestamp) -> Result<(), BeadError>;

    /// Records a fact found from evidence on a bead: one change of the
    /// fact's kind, by the actor given. The bead itself stays as it is: a
    /// lease that expired still has its owner, a session that ended still
    /// holds its claim. The same fact recorded twice is two changes.
    fn record_fact(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        fact: Fact,
        at: Timestamp,
    ) -> Result<(), BeadError>;

    /// Copies beads of an old store into this one. `Adoption::of` says which
    /// of them come over and which of their links are made.
    ///
    /// A new bead keeps its id and says what it said. It gets the label and
    /// the metadata entry `protocol::ADOPTED`, has no owner and was handed
    /// to nobody. A closed one is closed from the start, also above one that
    /// is not. A bead that is there already is never touched.
    ///
    /// It takes no actor: the changes are the daemon's, all of the time
    /// `at`, but for a comment, which keeps the time it was written at. The
    /// new beads stand behind all others in the order of creation, and in
    /// no order among themselves.
    ///
    /// An error may leave some of the new beads here. The same beads handed
    /// in again bring the rest.
    ///
    /// More beads than one call can take are handed in as `pieces` cuts them,
    /// one piece a call: that comes to the same as one call with all of them.
    fn adopt(&mut self, beads: &[OldBead], at: Timestamp) -> Result<Adopted, BeadError>;

    /// The changes with a number greater than `cursor`, in order. Numbers
    /// start above zero, so `ChangeSeq(0)` gives every change there is.
    fn changes_since(&self, cursor: ChangeSeq) -> Result<Vec<Change>, BeadError>;
}
