//! Whether a bead can come to lie below another one. A rule on the shape of
//! the work, the same for every work store; who may move a bead is for the
//! write guard to say.

use std::collections::{BTreeMap, BTreeSet};

use crate::{Bead, BeadError, BeadId};

/// Fails when a bead of `all` cannot lie below `parent`: one of them is not
/// there, the bead would lie below itself, or it would never end. A bead
/// closes after all that lie below it, so one below cannot wait for one
/// above; and a store need not let one above wait for one below.
pub fn can_lie_below(all: &[Bead], id: &BeadId, parent: &BeadId) -> Result<(), BeadError> {
    let held: BTreeMap<&BeadId, &Bead> = all.iter().map(|bead| (&bead.id, bead)).collect();
    for asked in [id, parent] {
        if !held.contains_key(asked) {
            return Err(BeadError::NotFound { id: asked.clone() });
        }
    }
    let mut children: BTreeMap<&BeadId, Vec<&BeadId>> = BTreeMap::new();
    for bead in all {
        if let Some(above) = &bead.parent {
            children.entry(above).or_default().push(&bead.id);
        }
    }
    let above = |at: &BeadId| held.get(at).and_then(|bead| bead.parent.as_ref());
    let up = |at: &BeadId| above(at).into_iter().collect();
    let down = |at: &BeadId| children.get(at).cloned().unwrap_or_default();
    let waits = |at: &BeadId| held.get(at).map(|bead| &bead.dependencies);

    if leads(parent, id, &up, &|_| None).is_some() {
        return Err(BeadError::BelowItself {
            id: id.clone(),
            parent: parent.clone(),
        });
    }
    // The bead, or what has to close before it, waits for the new parent or
    // for one above that; or the other way round.
    let ring = leads(id, parent, &down, &waits).or_else(|| leads(parent, id, &up, &waits));
    match ring.flatten() {
        None => Ok(()),
        Some((waits, on)) => Err(BeadError::WaitsAcross {
            id: id.clone(),
            parent: parent.clone(),
            waits: waits.clone(),
            on: on.clone(),
        }),
    }
}

/// A bead and one it waits for.
type Wait<'a> = (&'a BeadId, &'a BeadId);

/// Whether a way leads from one bead to another, over the links of the tree
/// and over what a bead waits for. If so, the first wait on that way, if
/// there is one on it.
fn leads<'a>(
    from: &'a BeadId,
    to: &BeadId,
    tree: &dyn Fn(&BeadId) -> Vec<&'a BeadId>,
    waits: &dyn Fn(&BeadId) -> Option<&'a BTreeSet<BeadId>>,
) -> Option<Option<Wait<'a>>> {
    let mut seen = BTreeSet::new();
    let mut todo: Vec<(&BeadId, Option<Wait<'a>>)> = vec![(from, None)];
    while let Some((at, first)) = todo.pop() {
        if at == to {
            return Some(first);
        }
        if !seen.insert(at) {
            continue;
        }
        todo.extend(tree(at).into_iter().map(|next| (next, first)));
        let on = waits(at).into_iter().flatten();
        todo.extend(on.map(|on| (on, first.or(Some((at, on))))));
    }
    None
}
