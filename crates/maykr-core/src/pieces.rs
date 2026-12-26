//! Old beads that are too many for one request, cut into pieces that are
//! handed in one after the other.
//!
//! `Adoption::of` makes no link to a bead that has not come over. So the cut
//! is not at any place: a bead comes in the piece of its parent and of what
//! it waits for, or in a later one. Then every link is made in the request
//! that brings its later end, and nothing is left to be done at the end.
//!
//! Beads that wait for each other in a ring have no such order. The link
//! that closes the ring, in the order of the beads, does not count for the
//! cut: it is the one `Adoption::of` does not make in one request either.
//! The bead still names it, so whoever makes the links says that it was left
//! out. A parent is never given up for a dependency.

use std::collections::BTreeMap;
use std::time::Duration;

use thiserror::Error;

use crate::{BeadId, OldBead};

/// How much one piece may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// How long a work store may be at it, as `work` counts.
    pub work: Duration,
    /// How long the beads of a piece may be together, in bytes.
    pub length: usize,
    /// How long one bead may be that has a piece for itself: what a request
    /// holds.
    pub request: usize,
}

/// A bead that is too long for a request of its own.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("old bead {bead} takes {length} bytes, more than one request holds")]
pub struct TooLong {
    pub bead: BeadId,
    pub length: usize,
}

/// How long a work store is at one old bead: so much for the bead, for every
/// link and for every comment. Measured on a machine with little else to do;
/// a busy one takes several times as long. How long the texts are makes no
/// difference to it.
pub fn work(bead: &OldBead) -> Duration {
    const BEAD: Duration = Duration::from_micros(2400);
    const LINK: Duration = Duration::from_micros(2300);
    const COMMENT: Duration = Duration::from_micros(1300);
    let times = |one: Duration, n: usize| one.saturating_mul(u32::try_from(n).unwrap_or(u32::MAX));
    let links = usize::from(bead.parent.is_some()) + bead.dependencies.len();
    BEAD + times(LINK, links) + times(COMMENT, bead.comments.len())
}

/// Cuts old beads into pieces, in the order they are to be handed in. There
/// is one at least. Inside a piece the beads stand in the order given.
///
/// Beads of one id stay in one piece: only the first of them comes over.
pub fn pieces(
    beads: Vec<OldBead>,
    limits: Limits,
    length: impl Fn(&OldBead) -> usize,
) -> Result<Vec<Vec<OldBead>>, TooLong> {
    // The places of the beads of one id, by the first of them.
    let mut same: Vec<Vec<usize>> = Vec::new();
    let mut by_id: BTreeMap<&BeadId, usize> = BTreeMap::new();
    for (place, bead) in beads.iter().enumerate() {
        let next = same.len();
        let at = *by_id.entry(&bead.id).or_insert(next);
        if at == next {
            same.push(Vec::new());
        }
        same[at].push(place);
    }
    let first: Vec<&OldBead> = same.iter().map(|places| &beads[places[0]]).collect();
    let order = order(&needs(&first, &by_id));

    let mut cut: Vec<Vec<usize>> = vec![Vec::new()];
    let (mut worked, mut long) = (Duration::ZERO, 0_usize);
    for at in order {
        let (mut more_work, mut more_length) = (Duration::ZERO, 0);
        for bead in same[at].iter().map(|place| &beads[*place]) {
            more_work += work(bead);
            more_length += length(bead);
        }
        if more_length > limits.request {
            return Err(TooLong {
                bead: first[at].id.clone(),
                length: more_length,
            });
        }
        let full = worked + more_work > limits.work || long + more_length > limits.length;
        if full && cut.last().is_some_and(|piece| !piece.is_empty()) {
            cut.push(Vec::new());
            (worked, long) = (Duration::ZERO, 0);
        }
        worked += more_work;
        long += more_length;
        cut.last_mut().expect("a piece").extend(&same[at]);
    }

    let mut beads: Vec<Option<OldBead>> = beads.into_iter().map(Some).collect();
    let mut take = |mut piece: Vec<usize>| -> Vec<OldBead> {
        piece.sort_unstable();
        let taken = piece.into_iter().filter_map(|place| beads[place].take());
        taken.collect()
    };
    Ok(cut.into_iter().map(&mut take).collect())
}

/// For every bead the ones that come before it: its parent and what it waits
/// for, but for the links that would close a ring. All parents are judged
/// first, then all dependencies, as `Adoption::of` does.
fn needs(beads: &[&OldBead], by_id: &BTreeMap<&BeadId, usize>) -> Vec<Vec<usize>> {
    let mut needs = Needs {
        of: vec![Vec::new(); beads.len()],
        seen: vec![0; beads.len()],
        looks: 0,
    };
    for (at, bead) in beads.iter().enumerate() {
        needs.add(at, bead.parent.iter().filter_map(|on| by_id.get(on)));
    }
    for (at, bead) in beads.iter().enumerate() {
        needs.add(at, bead.dependencies.iter().filter_map(|on| by_id.get(on)));
    }
    needs.of
}

struct Needs {
    of: Vec<Vec<usize>>,
    /// In which look a bead was seen last.
    seen: Vec<usize>,
    looks: usize,
}

impl Needs {
    fn add<'a>(&mut self, at: usize, on: impl Iterator<Item = &'a usize>) {
        for on in on {
            if !self.leads_to(*on, at) {
                self.of[at].push(*on);
            }
        }
    }

    /// Whether `other` is `from` or has to come before it.
    fn leads_to(&mut self, from: usize, other: usize) -> bool {
        self.looks += 1;
        let mut todo = vec![from];
        while let Some(at) = todo.pop() {
            if at == other {
                return true;
            }
            if std::mem::replace(&mut self.seen[at], self.looks) != self.looks {
                todo.extend(&self.of[at]);
            }
        }
        false
    }
}

/// Every bead behind all it needs, and otherwise in the order given.
fn order(needs: &[Vec<usize>]) -> Vec<usize> {
    let mut order = Vec::with_capacity(needs.len());
    let mut begun = vec![false; needs.len()];
    for start in 0..needs.len() {
        // A bead, and how many of the ones it needs were looked at.
        let mut open = Vec::new();
        if !std::mem::replace(&mut begun[start], true) {
            open.push((start, 0));
        }
        while let Some((at, looked)) = open.last_mut() {
            match needs[*at].get(*looked) {
                Some(&next) => {
                    *looked += 1;
                    if !std::mem::replace(&mut begun[next], true) {
                        open.push((next, 0));
                    }
                }
                None => {
                    order.push(*at);
                    open.pop();
                }
            }
        }
    }
    order
}
