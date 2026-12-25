//! The history: a view over the changes of one Project or of several, by
//! time. It keeps nothing.

use std::collections::{BTreeMap, BTreeSet};

use maykr_core::steering::below;
use maykr_core::{
    Actor, Bead, BeadError, BeadFilter, BeadId, BeadStore, Change, ChangeKind, ChangeSeq,
    ProjectKey, SeatAddress, Timestamp, field,
};

use super::{Api, count, open, refuse};
use crate::projects::{ProjectError, Projects};
use crate::response::{ApiError, EntryView, ErrorCode, Reply};
use crate::{SlayerProof, Tokens};

/// What is looked for in the history. Every filter that is given must hold.
pub(super) struct Wanted<'a> {
    pub bead: Option<&'a BeadId>,
    pub who: Option<&'a Actor>,
    pub since: Option<Timestamp>,
}

impl<P: Projects, T: Tokens, V: SlayerProof> Api<P, T, V> {
    /// The newest of the wanted changes, the oldest of them first, and how
    /// many are wanted. A Project that cannot be read fails the answer: a
    /// part must not pass for the whole.
    pub(super) fn history(
        &mut self,
        projects: &[ProjectKey],
        wanted: &Wanted<'_>,
        limit: Option<u32>,
    ) -> Result<Reply, ApiError> {
        let mut entries = Vec::new();
        let mut held = false;
        for project in projects {
            let shop = open(&self.projects, &mut self.tokens, project)?;
            let read = read(shop.engine.store()).map_err(|error| {
                let (project, reason) = (project.clone(), error.to_string());
                ProjectError::Unavailable { project, reason }
            });
            let (changes, beads) = read?;
            held |= beads.iter().any(|bead| wanted.bead == Some(&bead.id));
            entries.extend(wanted.entries(project, &changes, &beads));
        }
        if let Some(bead) = wanted.bead
            && !held
        {
            return refuse(ErrorCode::NotFound, format!("there is no bead {bead}"));
        }
        // The sort is stable: at one moment the changes of a Project stay
        // in the order of their numbers.
        entries.sort_by_key(|entry| entry.change.at);
        let total = count(entries.len());
        if let Some(limit) = limit {
            entries.drain(..entries.len().saturating_sub(limit as usize));
        }
        Ok(Reply::History { total, entries })
    }
}

/// Every change of a work store, and every bead. The changes first: the
/// beads they name are in the list then.
fn read(store: &impl BeadStore) -> Result<(Vec<Change>, Vec<Bead>), BeadError> {
    let changes = store.changes_since(ChangeSeq(0))?;
    Ok((changes, store.list(&BeadFilter::default())?))
}

impl Wanted<'_> {
    /// The wanted changes of a Project.
    fn entries(&self, project: &ProjectKey, changes: &[Change], beads: &[Bead]) -> Vec<EntryView> {
        let inside: Option<BTreeSet<&BeadId>> = self.bead.map(|top| {
            let beads = below(beads, top).into_iter();
            beads.map(|bead| &bead.id).collect()
        });
        let wanted = changes.iter().filter(|change| {
            inside.as_ref().is_none_or(|ids| ids.contains(&change.bead))
                && self.who.is_none_or(|who| concerns(change, who))
                && self.since.is_none_or(|since| change.at >= since)
        });
        let texts = texts(changes, beads);
        let entry = |change: &Change| EntryView {
            project: project.clone(),
            change: change.clone(),
            text: texts.get(&change.seq).map(|&text| text.to_owned()),
        };
        wanted.map(entry).collect()
    }
}

/// The words a change came with and does not hold itself, by its number:
/// the text of a comment, and the title a bead was made with. A question
/// is the title of its decision.
fn texts<'a>(changes: &'a [Change], beads: &'a [Bead]) -> BTreeMap<ChangeSeq, &'a str> {
    let comments = beads.iter().flat_map(|bead| &bead.comments);
    let mut texts: BTreeMap<ChangeSeq, &str> = comments
        .map(|comment| (comment.seq, comment.text.as_str()))
        .collect();
    let mut titles: BTreeMap<&BeadId, &str> = beads
        .iter()
        .map(|bead| (&bead.id, bead.title.as_str()))
        .collect();
    // Back from the titles of today: what a change of a title replaced was
    // the title until then.
    for change in changes.iter().rev() {
        match &change.what {
            ChangeKind::FieldSet {
                field,
                before: Some(before),
                ..
            } if field == field::TITLE => {
                titles.insert(&change.bead, before);
            }
            ChangeKind::Created { .. } => {
                if let Some(title) = titles.get(&change.bead) {
                    texts.insert(change.seq, title);
                }
            }
            _ => {}
        }
    }
    texts
}

/// Whether a change is one of this actor: what it did, and for a seat
/// without a session what any session of it did and what names the seat.
fn concerns(change: &Change, who: &Actor) -> bool {
    let Actor::Seat {
        seat,
        session: None,
    } = who
    else {
        return change.actor == *who;
    };
    matches!(&change.actor, Actor::Seat { seat: by, .. } if by == seat)
        || named(&change.what) == Some(seat)
}

/// The seat a change names. Every kind is named: a new one must say
/// whether it holds a seat.
fn named(what: &ChangeKind) -> Option<&SeatAddress> {
    match what {
        ChangeKind::CommentAdded { to } => to.as_ref(),
        ChangeKind::Assigned { seat } | ChangeKind::SessionEnded { seat, .. } => Some(seat),
        ChangeKind::Claimed { owner, .. } => Some(owner),
        ChangeKind::Created { .. }
        | ChangeKind::FieldSet { .. }
        | ChangeKind::LabelAdded { .. }
        | ChangeKind::LabelRemoved { .. }
        | ChangeKind::DependencyAdded { .. }
        | ChangeKind::DependencyRemoved { .. }
        | ChangeKind::Renewed { .. }
        | ChangeKind::Released
        | ChangeKind::Closed
        | ChangeKind::Reopened
        | ChangeKind::GateVerdict { .. }
        | ChangeKind::LandingResult { .. }
        | ChangeKind::LeaseExpired
        | ChangeKind::TimerFired
        | ChangeKind::BecameReady => None,
    }
}
