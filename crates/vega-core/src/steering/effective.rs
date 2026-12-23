//! What is in effect on a bead, and where it comes from.

use std::fmt;

use super::{STEER_GO, STEER_HOLD, Steering, key};
use crate::rule::MatchContext;
use crate::{Bead, BeadError, BeadId, BeadStore, field};

/// Whether go is in effect for a bead, and the bead that says so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Go {
    /// Neither the bead nor a bead above it carries a go.
    Missing,
    /// Go is in effect. The source is the bead that carries it: the bead
    /// itself, or the nearest bead above it that does.
    InEffect { source: BeadId },
    /// The nearest go is a narrow one and the bead was not in its preview.
    NotCovered { source: BeadId },
    /// The nearest go does not count any more.
    Void { source: BeadId, why: Void },
}

/// Why a go does not count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Void {
    /// The bead that carries the go no longer reads as it did when the go was
    /// applied. The fields that differ: `kind`, `title`, `description`,
    /// `acceptance`.
    ContentChanged { fields: Vec<&'static str> },
    /// The label is there, the record of what was approved is not, or not all
    /// of it: nobody can say what the go was for. Unknown stops.
    NoRecord,
}

impl fmt::Display for Void {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ContentChanged { .. } => f.write_str("go void: content changed"),
            Self::NoRecord => f.write_str("go void: no record of what was approved"),
        }
    }
}

impl fmt::Display for Go {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => f.write_str("no go"),
            Self::InEffect { source } => write!(f, "go from {source}"),
            Self::NotCovered { source } => {
                write!(f, "the go on {source} covers only the beads of its preview")
            }
            Self::Void { source, why } => write!(f, "{why} on {source}"),
        }
    }
}

/// What steering says about one bead. Go and hold are two facts; neither is
/// folded into the other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Effective {
    pub go: Go,
    /// The bead a hold in effect comes from: the bead itself, or the nearest
    /// bead above it that carries one.
    pub hold: Option<BeadId>,
}

impl Effective {
    pub fn go_in_effect(&self) -> bool {
        matches!(self.go, Go::InEffect { .. })
    }

    pub fn hold_in_effect(&self) -> bool {
        self.hold.is_some()
    }

    /// Steering lets the bead be worked on: go is in effect and no hold is.
    /// Hold always wins.
    pub fn may_work(&self) -> bool {
        self.go_in_effect() && !self.hold_in_effect()
    }

    /// Hands the two facts to the rule matcher.
    pub fn fill(&self, context: &mut MatchContext) {
        context.go = self.go_in_effect();
        context.hold = self.hold_in_effect();
    }
}

impl Steering {
    /// What is in effect on a bead, from the bead and the beads above it.
    ///
    /// A hold comes from the nearest bead on that way that carries one. A go
    /// comes from the nearest bead that carries one, and that bead decides
    /// alone: when its go is void or does not cover the bead asked for, a go
    /// further up does not step in.
    pub fn effective(&self, store: &dyn BeadStore, bead: &BeadId) -> Result<Effective, BeadError> {
        Ok(judge(&path(&|id| store.show(id), bead)?))
    }
}

/// The bead and the beads above it, the bead first and the top last.
pub(super) fn path(
    lookup: &dyn Fn(&BeadId) -> Result<Bead, BeadError>,
    bead: &BeadId,
) -> Result<Vec<Bead>, BeadError> {
    let mut path: Vec<Bead> = Vec::new();
    let mut next = Some(bead.clone());
    while let Some(id) = next {
        if path.iter().any(|seen| seen.id == id) {
            // A store that says so cannot be trusted with the question.
            return Err(BeadError::Unavailable {
                reason: format!("bead {id} lies below itself"),
            });
        }
        let bead = lookup(&id)?;
        next = bead.parent.clone();
        path.push(bead);
    }
    Ok(path)
}

/// What is in effect on the first bead of a path.
pub(super) fn judge(path: &[Bead]) -> Effective {
    let asked = &path[0].id;
    let carries = |label: &'static str| move |bead: &&Bead| bead.labels.contains(label);
    let hold = path.iter().find(carries(STEER_HOLD));
    let go = match path.iter().find(carries(STEER_GO)) {
        None => Go::Missing,
        Some(carrier) => {
            let source = carrier.id.clone();
            match void(carrier) {
                Some(why) => Go::Void { source, why },
                None if covers(carrier, asked) => Go::InEffect { source },
                None => Go::NotCovered { source },
            }
        }
    };
    Effective {
        go,
        hold: hold.map(|bead| bead.id.clone()),
    }
}

/// What a go on a bead approves: the key it is recorded under, the name of
/// the field, and what the bead says there now.
pub(super) fn content(bead: &Bead) -> [(&'static str, &'static str, &str); 4] {
    [
        (key::GO_KIND, "kind", bead.kind.as_str()),
        (key::GO_TITLE, field::TITLE, &bead.title),
        (key::GO_DESCRIPTION, field::DESCRIPTION, &bead.description),
        (key::GO_ACCEPTANCE, field::ACCEPTANCE, &bead.acceptance),
    ]
}

/// Why the go a bead carries does not count, if it does not.
fn void(carrier: &Bead) -> Option<Void> {
    let mut changed = Vec::new();
    for (key, name, now) in content(carrier) {
        match carrier.metadata.get(key) {
            None => return Some(Void::NoRecord),
            Some(approved) if approved != now => changed.push(name),
            Some(_) => {}
        }
    }
    (!changed.is_empty()).then_some(Void::ContentChanged { fields: changed })
}

/// Whether the go a bead carries reaches down to `bead`.
fn covers(carrier: &Bead, bead: &BeadId) -> bool {
    match carrier.metadata.get(key::GO_COVERS) {
        None => true,
        Some(listed) => listed.split(' ').any(|id| id == bead.as_str()),
    }
}
