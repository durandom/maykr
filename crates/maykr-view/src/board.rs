//! The missions of a Project as the lines of one list: what is engaged, what is being planned,
//! and the skirmishes, single tasks that belong to no mission.

use std::collections::BTreeMap;

use maykr_api::{BeadRow, InboxView, SessionRow};
use maykr_core::{BeadId, BeadKind, BeadState, ProjectKey};

use crate::Look;
use crate::state::{self, State};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Section {
    Engaged,
    Planning,
    Skirmishes,
    Cleared,
}

impl Section {
    pub const fn title(self) -> &'static str {
        match self {
            Self::Engaged => "ENGAGED",
            Self::Planning => "PLANNING",
            Self::Skirmishes => "SKIRMISHES",
            Self::Cleared => "CLEARED",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub section: Section,
    pub state: State,
    /// Its place in the list of the beads.
    pub at: usize,
    /// How many of its tasks are done, and how many there are.
    pub done: usize,
    pub of: usize,
    /// A single task, and no mission.
    pub alone: bool,
    /// Something was said to the Slayer on it, or on a task below.
    pub note: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Entry(Entry),
    /// The one line all skirmishes fold into: how many are open, and how many of them run.
    Fold {
        open: usize,
        works: usize,
    },
}

/// What of the list is folded away, and what is looked for.
#[derive(Debug, Clone, Copy, Default)]
pub struct Shown<'a> {
    /// Only missions with this in a title or an id, or in that of a task.
    pub filter: &'a str,
    /// What is done, too.
    pub cleared: bool,
    /// The single tasks one by one.
    pub single: bool,
    /// This one is shown whatever became of it.
    pub stays: Option<&'a BeadId>,
}

/// The list, and how much of it is folded away.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Board {
    pub items: Vec<Item>,
    /// How many cleared ones are not shown.
    pub cleared: usize,
    /// How many single tasks are not shown.
    pub single: usize,
}

/// The beads the list is made of. The card of the Project is the Briefing, so it is there only
/// with something that was said on it; a question stands on the mission it is about.
pub fn listed(mut beads: Vec<BeadRow>, inbox: &[InboxView]) -> Vec<BeadRow> {
    let marked = |row: &BeadRow| inbox.iter().any(|item| item.bead == row.id);
    beads.retain(|row| match row.kind {
        BeadKind::Tracker => marked(row),
        BeadKind::Decision => row.parent.is_none(),
        _ => true,
    });
    beads
}

/// What people call a bead: its id without the name of the Project.
pub fn short(bead: &BeadId) -> &str {
    let id = bead.as_str();
    id.rsplit_once('-').map_or(id, |(_, short)| short)
}

/// The tasks right below a bead, in the order they were written.
pub fn tasks<'a>(beads: &'a [BeadRow], above: &'a BeadId) -> impl Iterator<Item = &'a BeadRow> {
    let below = move |row: &&BeadRow| row.parent.as_ref() == Some(above);
    beads
        .iter()
        .filter(below)
        .filter(|row| row.kind != BeadKind::Decision)
}

/// Every task below a bead, however deep.
fn all_below(beads: &[BeadRow], above: &BeadId) -> Vec<usize> {
    let mut found: Vec<usize> = Vec::new();
    let mut open = vec![above.clone()];
    while let Some(above) = open.pop() {
        for (at, row) in beads.iter().enumerate() {
            let below = row.parent.as_ref() == Some(&above) && row.kind != BeadKind::Decision;
            if below && !found.contains(&at) {
                found.push(at);
                open.push(row.id.clone());
            }
        }
    }
    found
}

/// Whether it is more than a single task.
pub fn is_mission(beads: &[BeadRow], row: &BeadRow) -> bool {
    matches!(row.kind, BeadKind::Idea | BeadKind::Epic) || tasks(beads, &row.id).next().is_some()
}

/// The bead on top of everything above this one.
pub fn root<'a>(beads: &'a [BeadRow], bead: &'a BeadId) -> &'a BeadId {
    let known: BTreeMap<&BeadId, &BeadRow> = beads.iter().map(|row| (&row.id, row)).collect();
    let mut top = bead;
    for _ in 0..beads.len() {
        match known.get(top).and_then(|row| row.parent.as_ref()) {
            Some(above) if known.contains_key(above) => top = above,
            _ => break,
        }
    }
    top
}

/// How far a mission is, by the tasks that are cut no further.
pub fn progress(beads: &[BeadRow], bead: &BeadId) -> (usize, usize) {
    let below = all_below(beads, bead);
    let ends = below.iter().map(|at| &beads[*at]);
    let ends = ends.filter(|row| tasks(beads, &row.id).next().is_none());
    let done = |row: &&BeadRow| row.state == BeadState::Closed;
    (ends.clone().filter(done).count(), ends.count())
}

/// What the Slayer has to know of a mission: its own state, or that of a task below that is more
/// urgent.
pub fn state_of(
    beads: &[BeadRow],
    row: &BeadRow,
    inbox: &[InboxView],
    sessions: &[SessionRow],
) -> Option<State> {
    let own = state::mission(row, inbox, sessions)?;
    if matches!(own, State::Done | State::OnHold) {
        return Some(own);
    }
    let below = all_below(beads, &row.id).into_iter();
    let below = below.filter_map(|at| state::mission(&beads[at], inbox, sessions));
    let urgent = below.filter(|state| *state <= State::Works).min();
    Some(urgent.map_or(own, |state| state.min(own)))
}

/// Every task below a bead that is not closed, however deep.
pub fn open_below<'a>(
    beads: &'a [BeadRow],
    above: &BeadId,
) -> impl Iterator<Item = &'a BeadRow> + use<'a> {
    let below = all_below(beads, above).into_iter();
    let below = below.map(|at| &beads[at]);
    below.filter(|row| row.state != BeadState::Closed)
}

/// Whether something was said to the Slayer on a bead or below it, and is not put away.
pub fn has_note(beads: &[BeadRow], row: &BeadRow, inbox: &[InboxView]) -> bool {
    let on = |bead: &BeadId| {
        let mut notes = inbox.iter().filter(|item| !state::asks(item));
        notes.any(|item| item.bead == *bead)
    };
    on(&row.id) || open_below(beads, &row.id).any(|task| on(&task.id))
}

/// The phase of a mission: it is planned, or it is built.
pub fn section(beads: &[BeadRow], row: &BeadRow, state: State) -> Section {
    let go = row.steering.as_ref().is_some_and(|says| says.go_in_effect);
    let alone = !is_mission(beads, row);
    if state == State::Done {
        Section::Cleared
    } else if alone && state != State::WaitsForYou {
        Section::Skirmishes
    } else if row.kind == BeadKind::Idea && tasks(beads, &row.id).next().is_none() {
        // A go on an idea has the pm propose a plan: that is planning still.
        Section::Planning
    } else if go || row.owner.is_some() || state == State::Works {
        Section::Engaged
    } else {
        Section::Planning
    }
}

impl Look<'_> {
    /// The lines of the list, and how many are folded away.
    pub fn board(&self, shown: Shown) -> Board {
        let (beads, inbox) = (self.beads, self.inbox);
        let wanted = shown.filter.to_lowercase();
        let holds = |row: &BeadRow| {
            row.title.to_lowercase().contains(&wanted) || row.id.as_str().contains(&wanted)
        };
        let mut board = Board::default();
        let mut entries = Vec::new();
        for (at, row) in beads.iter().enumerate() {
            if root(beads, &row.id) != &row.id {
                continue;
            }
            let Some(state) = self.state_of(row) else {
                continue;
            };
            let below = all_below(beads, &row.id);
            if !holds(row) && !below.iter().any(|at| holds(&beads[*at])) {
                continue;
            }
            let section = section(beads, row, state);
            if section == Section::Cleared && !shown.cleared && Some(&row.id) != shown.stays {
                board.cleared += 1;
                continue;
            }
            let (done, of) = progress(beads, &row.id);
            entries.push(Entry {
                section,
                state,
                at,
                done,
                of,
                alone: !is_mission(beads, row),
                note: has_note(beads, row, inbox),
            });
        }
        // Who asked comes before who only stands by.
        let said = |at: usize| {
            let bead = &beads[at].id;
            let mut items = inbox.iter().filter(|item| state::asks(item));
            items.any(|item| item.bead == *bead || item.about.as_ref() == Some(bead))
        };
        entries.sort_by_key(|entry| (entry.section, entry.state, !said(entry.at)));
        let small = entries
            .iter()
            .filter(|entry| entry.section == Section::Skirmishes)
            // The card of the Project is no work.
            .filter(|entry| entry.state != State::Notice);
        let open = small.clone().count();
        let works = small.filter(|entry| entry.state == State::Works).count();
        let mut folded = false;
        for entry in entries {
            if entry.section >= Section::Skirmishes && !folded && open > 0 {
                folded = true;
                board.items.push(Item::Fold { open, works });
            }
            let hidden = entry.section == Section::Skirmishes
                && !shown.single
                && !entry.note
                && wanted.is_empty()
                && Some(&beads[entry.at].id) != shown.stays;
            if hidden {
                board.single += 1;
            } else {
                board.items.push(Item::Entry(entry));
            }
        }
        board
    }

    /// The open questions about a bead that is closed. It is done, and they are not.
    pub fn asked_when_done(&self) -> Vec<BeadId> {
        let items = self.inbox.iter().filter(|item| state::asks(item));
        let about = items.filter_map(|item| item.about.clone());
        let closed = |bead: &BeadId| {
            self.row(bead)
                .is_some_and(|row| row.state == BeadState::Closed)
        };
        about.filter(closed).collect()
    }

    /// How many missions and single tasks wait for the Slayer, with the questions about what is
    /// done.
    pub fn waits_for_you(&self) -> usize {
        let top = |row: &&BeadRow| root(self.beads, &row.id) == &row.id;
        let rows = self.beads.iter().filter(top);
        let waits = rows.filter(|row| self.state_of(row) == Some(State::WaitsForYou));
        waits.count() + self.asked_when_done().len()
    }
}

/// How many agents of a Project work.
pub fn at_work(project: &ProjectKey, inbox: &[InboxView], sessions: &[SessionRow]) -> usize {
    let agents = sessions.iter().filter(|row| row.seat.project == *project);
    let works = agents.filter(|row| state::agent(row, inbox.iter()) == State::Works);
    works.count()
}

/// How much waits for the Slayer in a Project whose missions were not read: who asked, and the
/// agents that stand by.
pub fn waits_elsewhere(
    project: &ProjectKey,
    inbox: &[InboxView],
    sessions: &[SessionRow],
) -> usize {
    let agents = sessions.iter().filter(|row| row.seat.project == *project);
    let by = agents.filter(|row| {
        let asked = |item: &InboxView| item.asked_by.as_ref() == Some(&row.seat);
        state::agent(row, inbox.iter()) == State::WaitsForYou
            && row.seat.role.as_str() != "uac"
            && !inbox.iter().any(asked)
    });
    inbox.iter().filter(|item| state::asks(item)).count() + by.count()
}
