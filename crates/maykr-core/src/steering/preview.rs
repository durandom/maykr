//! Preview and apply: the one way steering gets onto a bead.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

use thiserror::Error;

use super::effective::{content, judge, path};
use super::{Effective, Go, STEER_GO, STEER_HOLD, Steering, Void, key};
use crate::{
    Actor, Bead, BeadError, BeadFilter, BeadId, BeadStore, BeadUpdate, ParseError, SeatAddress,
    Timestamp,
};

text_enum!(
    /// What the Slayer can do to a bead. Clearing comes in two forms, since a
    /// hold lies on top of a go: taking the hold away leaves the go.
    Action, "steering action" {
        Go => "go",
        Hold => "hold",
        ClearGo => "clear_go",
        ClearHold => "clear_hold",
    }
);

/// What an action would do, before anything is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    pub action: Action,
    /// The bead the action is applied to.
    pub bead: BeadId,
    /// Only for a go: it covers exactly the affected beads and nothing that
    /// is added below later. So it is on a bead that carries the Project's
    /// narrowing label, and on a bead that is not work, where it covers the
    /// bead alone.
    pub narrow: bool,
    /// The bead and everything below it, in the order of creation, whether
    /// the action changes its state or not.
    pub affected: Vec<Affected>,
    /// Stands for exactly this preview. `apply` takes it.
    pub token: PreviewToken,
}

/// One bead of a preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Affected {
    pub bead: BeadId,
    /// The seat that owns the bead: whose session a hold stops.
    pub owner: Option<SeatAddress>,
    pub before: Effective,
    pub after: Effective,
}

/// Names one preview: the action, the bead and a digest of what was shown.
///
/// The digest covers, for every affected bead, its id, kind, title,
/// description, acceptance, the seat that owns it, and what is in effect on
/// it before and after. A change to any of these, a bead more or a bead less
/// gives another token. Notes, comments, other labels and the end of a lease
/// do not.
///
/// Its text is `<action>:<digest>:<bead>`, the digest as sixteen lowercase
/// hex digits, for example `go:00c0ffee00c0ffee:maykr-12`. It is how a
/// preview made in one call is applied in another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewToken {
    action: Action,
    bead: BeadId,
    digest: u64,
}

impl PreviewToken {
    pub fn action(&self) -> Action {
        self.action
    }

    pub fn bead(&self) -> &BeadId {
        &self.bead
    }
}

impl fmt::Display for PreviewToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{:016x}:{}", self.action, self.digest, self.bead)
    }
}

impl FromStr for PreviewToken {
    type Err = ParseError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let what = "preview token";
        let no_colon = ParseError::MissingSeparator { what, missing: ':' };
        let (action, rest) = text.split_once(':').ok_or(no_colon.clone())?;
        let (digest, bead) = rest.split_once(':').ok_or(no_colon)?;
        // One token, one text: sixteen lowercase hex digits, nothing else.
        let hex = |c: char| c.is_ascii_digit() || ('a'..='f').contains(&c);
        if digest.len() != 16 || !digest.chars().all(hex) {
            return Err(ParseError::BadNumber { what });
        }
        let digest = u64::from_str_radix(digest, 16).map_err(|_| ParseError::BadNumber { what })?;
        Ok(Self {
            action: action.parse()?,
            bead: bead.parse()?,
            digest,
        })
    }
}

/// Why steering was not applied.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SteeringError {
    /// Only the Slayer steers.
    #[error("only the Slayer steers; {actor} may not")]
    NotSlayer { actor: Actor },

    /// The token names a preview that would look different now. A hold is
    /// never refused for this.
    #[error("the preview is stale: what it showed has changed; preview again")]
    Stale,

    #[error(transparent)]
    Store(#[from] BeadError),
}

impl Steering {
    /// What an action on a bead would do. Writes nothing.
    pub fn preview(
        &self,
        store: &dyn BeadStore,
        action: Action,
        bead: &BeadId,
    ) -> Result<Preview, BeadError> {
        Ok(self.plan(store, action, bead)?.0)
    }

    /// Does what a preview showed, as the Slayer.
    ///
    /// Refused for every other actor. A go and both clears are refused when
    /// the preview would look different now. A hold is not: the brake is
    /// never stale. It needs only its bead to exist and takes effect on
    /// whatever lies below the bead when it is applied, shown or not. A
    /// refusal writes nothing.
    pub fn apply(
        &self,
        store: &mut dyn BeadStore,
        token: &PreviewToken,
        actor: &Actor,
        at: Timestamp,
    ) -> Result<(), SteeringError> {
        if *actor != Actor::Slayer {
            return Err(SteeringError::NotSlayer {
                actor: actor.clone(),
            });
        }
        let (preview, writes) = self.plan(store, token.action, &token.bead)?;
        if token.action != Action::Hold && preview.token != *token {
            return Err(SteeringError::Stale);
        }
        let Writes {
            record,
            add,
            remove,
        } = writes;
        // In an order that never leaves a go behind which the record does
        // not carry: the label comes last and goes first.
        if let Some(label) = remove {
            store.remove_label(actor, &token.bead, label, at)?;
        }
        if record != BeadUpdate::new() {
            store.update(actor, &token.bead, record, at)?;
        }
        if let Some(label) = add {
            store.add_label(actor, &token.bead, label, at)?;
        }
        Ok(())
    }

    /// The preview of an action and the writes that carry it out.
    fn plan(
        &self,
        store: &dyn BeadStore,
        action: Action,
        bead: &BeadId,
    ) -> Result<(Preview, Writes), BeadError> {
        let all = store.list(&BeadFilter::default())?;
        let Some(target) = all.iter().find(|held| &held.id == bead) else {
            return Err(BeadError::NotFound { id: bead.clone() });
        };

        // A go on a bead that is not work means "look into this", not "build
        // what hangs below": it covers the bead alone.
        let alone = action == Action::Go && !target.kind.is_work();
        let narrow = action == Action::Go && (alone || target.labels.contains(self.narrow_label()));
        let affected: Vec<&Bead> = if alone {
            vec![target]
        } else {
            below(&all, bead)
        };

        let writes = Writes::of(action, target, narrow.then_some(&affected));
        let after = writes.done_to(target);
        let by_id: BTreeMap<&BeadId, &Bead> = all.iter().map(|held| (&held.id, held)).collect();
        let now = |id: &BeadId| match by_id.get(id) {
            Some(held) => Ok((*held).clone()),
            None => Err(BeadError::NotFound { id: id.clone() }),
        };
        let then = |id: &BeadId| {
            if id == bead {
                Ok(after.clone())
            } else {
                now(id)
            }
        };

        let mut digest = Digest::new();
        digest.text(action.as_str());
        digest.text(bead.as_str());
        digest.text(if narrow { "narrow" } else { "wide" });
        let mut rows = Vec::new();
        for held in affected {
            let row = Affected {
                bead: held.id.clone(),
                owner: held.owner.as_ref().map(|owner| owner.seat.clone()),
                before: judge(&path(&now, &held.id)?),
                after: judge(&path(&then, &held.id)?),
            };
            digest.text(held.id.as_str());
            for (_, _, text) in content(held) {
                digest.text(text);
            }
            let owner = row.owner.as_ref().map(SeatAddress::to_string);
            digest.text(&owner.unwrap_or_default());
            digest.effective(&row.before);
            digest.effective(&row.after);
            rows.push(row);
        }

        let preview = Preview {
            action,
            bead: bead.clone(),
            narrow,
            affected: rows,
            token: PreviewToken {
                action,
                bead: bead.clone(),
                digest: digest.0,
            },
        };
        Ok((preview, writes))
    }
}

/// A bead and everything below it, in the order of `all`: the beads of a
/// Project.
pub fn below<'a>(all: &'a [Bead], top: &BeadId) -> Vec<&'a Bead> {
    let mut inside: BTreeSet<&BeadId> = BTreeSet::from([top]);
    // A store lists a bead after the bead it lies below, so one pass finds
    // all. The loop does not rely on it.
    loop {
        let size = inside.len();
        for bead in all {
            if bead
                .parent
                .as_ref()
                .is_some_and(|parent| inside.contains(parent))
            {
                inside.insert(&bead.id);
            }
        }
        if inside.len() == size {
            break;
        }
    }
    all.iter()
        .filter(|bead| inside.contains(&bead.id))
        .collect()
}

/// What an action writes to its bead.
struct Writes {
    /// The record of what a go approved, set or taken away.
    record: BeadUpdate,
    add: Option<&'static str>,
    remove: Option<&'static str>,
}

impl Writes {
    /// `covered` are the beads a narrow go covers; a wide go has none.
    fn of(action: Action, target: &Bead, covered: Option<&Vec<&Bead>>) -> Self {
        let mut record = BeadUpdate::new();
        let (add, remove) = match action {
            Action::Go => {
                for (key, _, text) in content(target) {
                    record = record.set_metadata(key, text);
                }
                record = match covered {
                    Some(beads) => {
                        let ids: Vec<&str> = beads.iter().map(|bead| bead.id.as_str()).collect();
                        record.set_metadata(key::GO_COVERS, ids.join(" "))
                    }
                    None => record.remove_metadata(key::GO_COVERS),
                };
                (Some(STEER_GO), None)
            }
            Action::ClearGo => {
                for (key, _, _) in content(target) {
                    record = record.remove_metadata(key);
                }
                record = record.remove_metadata(key::GO_COVERS);
                (None, Some(STEER_GO))
            }
            Action::Hold => (Some(STEER_HOLD), None),
            Action::ClearHold => (None, Some(STEER_HOLD)),
        };
        Self {
            record,
            add,
            remove,
        }
    }

    /// The bead as it will be once the writes are made.
    fn done_to(&self, target: &Bead) -> Bead {
        let mut bead = target.clone();
        for (key, value) in &self.record.metadata {
            match value {
                Some(value) => bead.metadata.insert(key.clone(), value.clone()),
                None => bead.metadata.remove(key),
            };
        }
        if let Some(label) = self.add {
            bead.labels.insert(label.to_owned());
        }
        if let Some(label) = self.remove {
            bead.labels.remove(label);
        }
        bead
    }
}

/// A digest that gives the same number for the same input in every process
/// and every build (FNV-1a, 64 bits). It tells previews apart; it is no
/// defence against someone who looks for a collision.
pub(crate) struct Digest(u64);

impl Digest {
    pub(crate) fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    pub(crate) fn number(&self) -> u64 {
        self.0
    }

    fn bytes(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= u64::from(*byte);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    /// The length goes in first, so two texts never read as one.
    pub(crate) fn text(&mut self, text: &str) {
        self.bytes(&(text.len() as u64).to_le_bytes());
        self.bytes(text.as_bytes());
    }

    fn effective(&mut self, effective: &Effective) {
        match &effective.go {
            Go::Missing => self.text("missing"),
            Go::InEffect { source } => {
                self.text("in effect");
                self.text(source.as_str());
            }
            Go::NotCovered { source } => {
                self.text("not covered");
                self.text(source.as_str());
            }
            Go::Void { source, why } => {
                self.text("void");
                self.text(source.as_str());
                match why {
                    Void::NoRecord => self.text("no record"),
                    Void::ContentChanged { fields } => {
                        self.text("content changed");
                        self.text(&fields.join(" "));
                    }
                }
            }
        }
        match &effective.hold {
            None => self.text("no hold"),
            Some(source) => {
                self.text("hold");
                self.text(source.as_str());
            }
        }
    }
}
