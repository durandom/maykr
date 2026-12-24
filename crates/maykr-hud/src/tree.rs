//! The beads of a Project as a tree, as plain data: which lines are shown,
//! and how deep each lies.

use std::collections::{BTreeMap, BTreeSet};

use maykr_api::BeadRow;
use maykr_core::{BeadId, BeadState};

/// What of the tree is shown.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shown {
    /// The beads whose lower beads are folded away.
    pub folded: BTreeSet<BeadId>,
    /// Closed beads too.
    pub closed: bool,
    /// Only beads whose id or title holds this, and what lies above them.
    pub filter: String,
}

impl Shown {
    /// Folds the beads below this one away, or shows them again.
    pub fn fold_or_unfold(&mut self, bead: BeadId) {
        if !self.folded.remove(&bead) {
            self.folded.insert(bead);
        }
    }
}

/// One line of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// The place of the bead in the list the tree was made of.
    pub at: usize,
    pub depth: usize,
    /// It has lower beads that would be shown.
    pub branch: bool,
    pub folded: bool,
}

/// The lines of the tree, in the order of creation below each bead. Every
/// bead that is not filtered away has one line: also one whose parent is
/// not in the list, and one that lies below itself, which no store should
/// say.
pub fn lines(beads: &[BeadRow], shown: &Shown) -> Vec<Line> {
    let known: BTreeMap<&BeadId, usize> = beads
        .iter()
        .enumerate()
        .map(|(at, bead)| (&bead.id, at))
        .collect();
    let parent = |at: usize| {
        let parent = beads[at].parent.as_ref()?;
        known.get(parent).copied()
    };
    let wanted = shown.filter.to_lowercase();
    let meets = |bead: &BeadRow| {
        (shown.closed || bead.state != BeadState::Closed)
            && (bead.id.as_str().to_lowercase().contains(&wanted)
                || bead.title.to_lowercase().contains(&wanted))
    };
    // A bead that is shown takes everything above it along.
    let mut kept = vec![false; beads.len()];
    for (at, bead) in beads.iter().enumerate() {
        let mut next = meets(bead).then_some(at);
        while let Some(above) = next.filter(|above| !kept[*above]) {
            kept[above] = true;
            next = parent(above);
        }
    }
    let mut below: Vec<Vec<usize>> = vec![Vec::new(); beads.len()];
    let mut tops = Vec::new();
    for at in (0..beads.len()).filter(|at| kept[*at]) {
        match parent(at) {
            Some(above) => below[above].push(at),
            None => tops.push(at),
        }
    }
    let mut lines = Vec::new();
    let mut seen = vec![false; beads.len()];
    // The tops first, then whatever no top leads to.
    let rest: Vec<usize> = (0..beads.len()).filter(|at| kept[*at]).collect();
    for top in tops.into_iter().chain(rest) {
        let mut open = vec![(top, 0, true)];
        while let Some((at, depth, visible)) = open.pop() {
            if std::mem::replace(&mut seen[at], true) {
                continue;
            }
            let folded = wanted.is_empty() && shown.folded.contains(&beads[at].id);
            if visible {
                lines.push(Line {
                    at,
                    depth,
                    branch: !below[at].is_empty(),
                    folded,
                });
            }
            let lower = below[at].iter().rev();
            open.extend(lower.map(|low| (*low, depth + 1, visible && !folded)));
        }
    }
    lines
}
