//! The Work view: the work that is not closed, by what stands in its way.
//!
//! Go, hold, readiness and ownership are four facts, and each line shows
//! all four. A group is only where a line is put.

use maykr_api::{BeadRow, SteeringView};
use maykr_core::{BeadKind, BeadState};

/// Where a bead is put, by the first of these that is so.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    /// A hold is in effect. Also when a session still has the bead: that
    /// is what the Slayer wants to see.
    Held,
    /// A seat owns it.
    AtWork,
    /// It has a go and waits for nothing.
    MayRun,
    /// It has a go and waits for another bead.
    Waits,
    /// No go is in effect.
    NoGo,
}

impl Group {
    /// In the order they are shown.
    pub const ALL: [Self; 5] = [
        Self::Held,
        Self::AtWork,
        Self::MayRun,
        Self::Waits,
        Self::NoGo,
    ];

    pub const fn title(self) -> &'static str {
        match self {
            Self::Held => "Held",
            Self::AtWork => "At work",
            Self::MayRun => "May run",
            Self::Waits => "Waits for another bead",
            Self::NoGo => "Without a go",
        }
    }
}

/// The group of a bead. `None`: it is closed, nothing the Slayer would say
/// go on, or what steering makes of it is not known.
pub fn group(bead: &BeadRow) -> Option<Group> {
    let on_its_own = matches!(bead.kind, BeadKind::Tracker | BeadKind::Decision);
    if on_its_own || bead.state == BeadState::Closed {
        return None;
    }
    let steering = bead.steering.as_ref()?;
    Some(if steering.hold.is_some() {
        Group::Held
    } else if bead.owner.is_some() {
        Group::AtWork
    } else if steering.would_run {
        Group::MayRun
    } else if steering.go_in_effect {
        Group::Waits
    } else {
        Group::NoGo
    })
}

/// The lines of the view: the group and the place of the bead in the list,
/// group by group, each in the order of creation.
pub fn lines(beads: &[BeadRow]) -> Vec<(Group, usize)> {
    let mut lines: Vec<(Group, usize)> = beads
        .iter()
        .enumerate()
        .filter_map(|(at, bead)| Some((group(bead)?, at)))
        .collect();
    lines.sort_by_key(|(group, _)| *group);
    lines
}

/// What steering makes of a bead, as the lines of a list mark it: each for itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Marks {
    pub go: bool,
    pub hold: bool,
    /// For how many beads that are not closed it waits.
    pub waits_for: usize,
}

pub fn marks(says: &SteeringView) -> Marks {
    Marks {
        go: says.go_in_effect,
        hold: says.hold.is_some(),
        waits_for: says.blocked_by.len(),
    }
}
