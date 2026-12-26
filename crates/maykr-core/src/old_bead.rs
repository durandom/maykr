//! Old beads: the beads of another store that are copied once into the work
//! store of a Project.
//!
//! `BeadStore::adopt` brings them. Which of them come over and which of
//! their links are made is worked out here, by one function without a store
//! behind it, so every work store decides the same. What the old store's
//! own format looks like is not known here: an adapter reads it into these
//! types.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::protocol::ADOPTED;
use crate::{Bead, BeadError, BeadId, BeadKind, Timestamp};

/// A bead of an old store, as it may come over. It has no field for an
/// owner, a seat, a metadata entry or an addressee, so none can come in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OldBead {
    /// The id it had there. It keeps it.
    pub id: BeadId,
    pub kind: BeadKind,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub closed: bool,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub acceptance: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<BeadId>,
    /// The beads it waited for.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub dependencies: BTreeSet<BeadId>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub labels: BTreeSet<String>,
    /// The log, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub comments: Vec<OldComment>,
    /// What has no field here, as one line of words for people: the kind
    /// and the state it had, its dates, other links. Never empty: it is the
    /// text of the mark an adopted bead carries.
    pub was: String,
}

/// One entry in the log of an old bead. Who wrote it stands in its text:
/// nobody can say here who that was to maykr.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OldComment {
    pub at: Timestamp,
    pub text: String,
}

impl OldBead {
    /// An open bead with a kind and a title, nothing else.
    pub fn new(id: BeadId, kind: BeadKind, title: impl Into<String>) -> Self {
        Self {
            id,
            kind,
            closed: false,
            title: title.into(),
            description: String::new(),
            acceptance: String::new(),
            parent: None,
            dependencies: BTreeSet::new(),
            labels: BTreeSet::new(),
            comments: Vec::new(),
            was: kind.to_string(),
        }
    }
}

/// What an old store holds for a Project, and what of it stays behind.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Backlog {
    pub beads: Vec<OldBead>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<LeftOut>,
}

/// So many things of one sort that do not come over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeftOut {
    /// In words, such as `steering labels`.
    pub what: String,
    pub count: u32,
}

/// A link from one bead to another: the bead lies below the other or waits
/// for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub from: BeadId,
    pub to: BeadId,
}

/// What came of an adoption.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Adopted {
    /// The beads that were made, in the order they were given.
    pub new: Vec<BeadId>,
    /// The ones that came over before. They were not touched.
    pub there: Vec<BeadId>,
    /// The ones whose id another bead has. That bead was not touched, and
    /// the old one did not come over.
    pub taken: Vec<BeadId>,
    /// The links that were not made: of new beads, and of the ones that came
    /// over before where such a link still cannot be made.
    pub dropped: Vec<Link>,
    /// Why the store could not be cleaned after the beads were made. They
    /// are all there; it only takes more room than it needs.
    pub not_cleaned: Option<String>,
}

/// An adoption worked out before anything is written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Adoption {
    /// The beads to make. The links they name are the links to make.
    pub new: Vec<OldBead>,
    pub there: Vec<BeadId>,
    pub taken: Vec<BeadId>,
    pub dropped: Vec<Link>,
}

/// Whether a bead came over from an old store.
fn came_over(bead: &Bead) -> bool {
    bead.metadata.contains_key(ADOPTED)
}

impl Adoption {
    /// Sorts old beads against the beads a store holds.
    ///
    /// A bead whose id the store does not know is new. One the store knows
    /// and that carries the mark is there. Any other id is taken, also the
    /// one of a second old bead with the id of a first.
    ///
    /// Every link of a new bead is judged, all parents first and then all
    /// dependencies, both in the order of the beads. A link is dropped when
    /// - its other end did not come over, now or before;
    /// - the bead would lie below itself;
    /// - the bead would wait for itself, over others or because it waits
    ///   for a bead above or below it.
    ///
    /// A bead that is there is not touched, and a link it lacks is named by
    /// the same rule: whoever brings the rest after a stop never saw the
    /// answers from before. One that was taken away here since is not.
    ///
    /// A tracker among the old beads refuses all of them.
    pub fn of(held: &[Bead], old: &[OldBead]) -> Result<Self, BeadError> {
        if let Some(tracker) = old.iter().find(|bead| bead.kind == BeadKind::Tracker) {
            return Err(BeadError::SecondTracker {
                id: tracker.id.clone(),
            });
        }
        let held: BTreeMap<&BeadId, &Bead> = held.iter().map(|bead| (&bead.id, bead)).collect();
        let mut done = Self::default();
        let mut new = BTreeSet::new();
        let mut before = BTreeMap::new();
        for bead in old {
            match held.get(&bead.id) {
                Some(here) if came_over(here) => {
                    done.there.push(bead.id.clone());
                    before.entry(&bead.id).or_insert((bead, *here));
                }
                Some(_) => done.taken.push(bead.id.clone()),
                None if new.insert(&bead.id) => done.new.push(bead.clone()),
                None => done.taken.push(bead.id.clone()),
            }
        }

        let came = |id: &BeadId| new.contains(id) || held.get(id).is_some_and(|b| came_over(b));
        let mut links = Links::of(&held);
        for bead in &mut done.new {
            let Some(parent) = bead.parent.take() else {
                continue;
            };
            if came(&parent) && !links.at_or_below(&parent, &bead.id) {
                links.above.insert(bead.id.clone(), parent.clone());
                bead.parent = Some(parent);
            } else {
                let from = bead.id.clone();
                done.dropped.push(Link { from, to: parent });
            }
        }
        for bead in &mut done.new {
            for on in std::mem::take(&mut bead.dependencies) {
                let from = bead.id.clone();
                let made = came(&on)
                    && !links.at_or_below(&from, &on)
                    && !links.at_or_below(&on, &from)
                    && !links.waits_for(&on, &from);
                if made {
                    links.waits.entry(from).or_default().insert(on.clone());
                    bead.dependencies.insert(on);
                } else {
                    done.dropped.push(Link { from, to: on });
                }
            }
        }
        for (bead, here) in before.into_values() {
            for on in bead.parent.iter().chain(&bead.dependencies) {
                let made = here.parent.as_ref() == Some(on) || here.dependencies.contains(on);
                if !made && (!came(on) || leads_to(&held, on, &bead.id)) {
                    let (from, to) = (bead.id.clone(), on.clone());
                    done.dropped.push(Link { from, to });
                }
            }
        }
        Ok(done)
    }

    /// What came of it, when all of it was made.
    pub fn made(self) -> Adopted {
        Adopted {
            new: self.new.into_iter().map(|bead| bead.id).collect(),
            there: self.there,
            taken: self.taken,
            dropped: self.dropped,
            not_cleaned: None,
        }
    }
}

/// Whether a bead of the store is `other`, lies below it or waits for it,
/// directly or through others.
fn leads_to(held: &BTreeMap<&BeadId, &Bead>, from: &BeadId, other: &BeadId) -> bool {
    let mut seen = BTreeSet::new();
    let mut todo = vec![from];
    while let Some(id) = todo.pop() {
        if id == other {
            return true;
        }
        if let Some(bead) = held.get(id).filter(|_| seen.insert(id)) {
            todo.extend(bead.parent.iter().chain(&bead.dependencies));
        }
    }
    false
}

/// The links between beads, as far as they matter to a new one.
struct Links {
    /// The parent of a bead.
    above: BTreeMap<BeadId, BeadId>,
    /// What the new beads wait for. A bead of the store waits for none of
    /// them, so its dependencies lead to no ring.
    waits: BTreeMap<BeadId, BTreeSet<BeadId>>,
}

impl Links {
    fn of(held: &BTreeMap<&BeadId, &Bead>) -> Self {
        let parent = |bead: &&Bead| Some((bead.id.clone(), bead.parent.clone()?));
        Self {
            above: held.values().filter_map(parent).collect(),
            waits: BTreeMap::new(),
        }
    }

    /// Whether `bead` is `other` or lies below it, directly or through
    /// others.
    fn at_or_below(&self, bead: &BeadId, other: &BeadId) -> bool {
        let mut seen = BTreeSet::new();
        let mut at = Some(bead);
        while let Some(id) = at {
            if id == other {
                return true;
            }
            if !seen.insert(id) {
                return false;
            }
            at = self.above.get(id);
        }
        false
    }

    /// Whether `bead` waits for `other`, directly or through others.
    fn waits_for(&self, bead: &BeadId, other: &BeadId) -> bool {
        let mut seen = BTreeSet::new();
        let mut todo = vec![bead];
        while let Some(id) = todo.pop() {
            if id == other {
                return true;
            }
            if seen.insert(id) {
                todo.extend(self.waits.get(id).into_iter().flatten());
            }
        }
        false
    }
}
