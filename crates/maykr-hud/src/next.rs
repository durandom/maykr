//! Sketch: the one thing the Slayer can do next for a mission. The phase and what is known of the
//! mission say which; the page, the list and the line of keys all show the same one.

use maykr_api::{BeadRow, InboxView};
use maykr_core::{BeadKind, SeatAddress, agreed};

use crate::board::{self, Section};
use crate::hud::Hud;
use crate::state::{self, State};

const UNREAD: &str = "Its texts are not read yet.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    /// A question stands here: who asked, and what.
    Answer(Option<SeatAddress>, String),
    /// It is his turn in the session of the agent.
    Talk(SeatAddress),
    /// Its agent ended with an error.
    Failed(SeatAddress),
    /// A task below waits or failed: its title.
    Below(String),
    /// Nobody plans it yet.
    Plan,
    /// The plan is there; what it lacks is in `lacks`.
    Go,
    Held,
    /// It goes on without him.
    Nothing,
}

/// Whether the Slayer agreed to a plan as it reads now, as an agent marked it (`maykr agreed`).
/// It is shown, and a go needs it not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Agreed {
    Yes,
    No,
    /// He did, and a text is another one since.
    Changed,
    /// A text is not read yet.
    Unread,
}

impl Agreed {
    /// What the lists say of it. `None`: it stands in nobody's way, or is not known.
    pub const fn word(self) -> Option<&'static str> {
        match self {
            Self::No => Some("not discussed yet"),
            Self::Changed => Some("changed since you agreed"),
            Self::Yes | Self::Unread => None,
        }
    }
}

impl Hud {
    pub(crate) fn state_of(&self, row: &BeadRow) -> Option<State> {
        let inbox = self.shown_inbox();
        board::state_of(self.beads(), row, inbox, self.all_sessions())
    }

    pub(crate) fn section_of(&self, row: &BeadRow) -> Section {
        let state = self.state_of(row).unwrap_or(State::Unclear);
        board::section(self.beads(), row, state)
    }

    pub(crate) fn next(&self, row: &BeadRow) -> Next {
        let state = self.state_of(row).unwrap_or(State::Unclear);
        let here = |item: &&InboxView| {
            state::asks(item) && item.about.as_ref().unwrap_or(&item.bead) == &row.id
        };
        if let Some(item) = self.shown_inbox().iter().find(here) {
            return Next::Answer(item.asked_by.clone(), item.text.clone());
        }
        if matches!(state, State::Done | State::Notice) {
            return Next::Nothing;
        }
        if state == State::OnHold {
            return Next::Held;
        }
        let own = self.session_for(&row.id);
        let own = own.map(|session| {
            let is = state::agent(session, self.shown_inbox().iter());
            (session.seat.clone(), is)
        });
        let tasks = board::tasks(self.beads(), &row.id).next().is_some();
        let mission = board::is_mission(self.beads(), row);
        let go = row.steering.as_ref().is_some_and(|says| says.go_in_effect);
        let open = !go && row.owner.is_none();
        let works = matches!(own, Some((_, State::Works)));
        // A pm that was opened to talk stays at rest: a plan that is whole comes before it.
        if open && !works && (tasks || !mission) && self.gaps(row).is_empty() {
            return Next::Go;
        }
        match own {
            Some((seat, State::WaitsForYou)) => return Next::Talk(seat),
            Some((seat, State::Failed)) => return Next::Failed(seat),
            _ => {}
        }
        if matches!(state, State::WaitsForYou | State::Failed) {
            let mut below = self.beads().iter().filter(|other| {
                other.id != row.id
                    && self.is_below(other, row)
                    && self.state_of(other) == Some(state)
            });
            if let Some(task) = below.next_back() {
                return Next::Below(task.title.clone());
            }
        }
        match (open && !works, tasks || !mission) {
            (true, true) => Next::Go,
            (true, false) => Next::Plan,
            (false, _) => Next::Nothing,
        }
    }

    fn is_below(&self, row: &BeadRow, above: &BeadRow) -> bool {
        let mut at = row.parent.as_ref();
        for _ in 0..self.beads().len() {
            match at {
                Some(id) if *id == above.id => return true,
                Some(id) => at = self.row(id).and_then(|row| row.parent.as_ref()),
                None => return false,
            }
        }
        false
    }

    /// What the mark on a bead itself says.
    fn marked(&self, row: &BeadRow) -> Agreed {
        let Some(text) = self.fresh_text_of(&row.id) else {
            return Agreed::Unread;
        };
        let now = agreed::fingerprint(&text.title, &text.description, &text.acceptance);
        match text.metadata.get(agreed::MARK) {
            None => Agreed::No,
            Some(mark) if *mark == now => Agreed::Yes,
            Some(_) => Agreed::Changed,
        }
    }

    /// A mission needs its own mark, and every open task below it one that still fits.
    pub(crate) fn agreed(&self, row: &BeadRow) -> Agreed {
        let own = self.marked(row);
        if own != Agreed::Yes {
            return own;
        }
        let below = board::open_below(self.beads(), &row.id);
        let below: Vec<Agreed> = below.map(|task| self.marked(task)).collect();
        let worst = [Agreed::Changed, Agreed::Unread, Agreed::No];
        let worst = worst.into_iter().find(|says| below.contains(says));
        worst.unwrap_or(Agreed::Yes)
    }

    /// What a go on this would lack. It warns and forbids nothing.
    pub(crate) fn lacks(&self, row: &BeadRow) -> Vec<&'static str> {
        let mut lacks = self.gaps(row);
        match self.agreed(row) {
            Agreed::Yes => {}
            Agreed::No => {
                lacks.push("Not discussed yet: no agent marked that you agreed to all of it.")
            }
            Agreed::Changed => lacks.push("Changed since you agreed: it reads different now."),
            Agreed::Unread if lacks.contains(&UNREAD) => {}
            Agreed::Unread => lacks.push("Not every text is read yet."),
        }
        lacks
    }

    /// What its texts do not say.
    pub(crate) fn gaps(&self, row: &BeadRow) -> Vec<&'static str> {
        let mut lacks = Vec::new();
        let Some(text) = self.text_of(&row.id) else {
            return vec![UNREAD];
        };
        let says = |key: &str| {
            let text = text.metadata.get(key);
            text.is_some_and(|text| !text.trim().is_empty())
        };
        if text.acceptance.trim().is_empty() && !says("done-when") {
            lacks.push("No objective: nothing says when this is done.");
        }
        if !board::is_mission(self.beads(), row) {
            return lacks;
        }
        if board::tasks(self.beads(), &row.id).next().is_none() {
            lacks.push(if row.kind == BeadKind::Idea {
                "No plan: a go on an idea wakes the pm, who proposes one. Nothing is built yet."
            } else {
                "No plan: the UAC cuts it into tasks by itself."
            });
        } else {
            if !says("plan.not-in") {
                lacks.push("The plan does not say what is not in it.");
            }
            if !says("plan.risk") {
                lacks.push("The plan does not say what can go wrong.");
            }
        }
        lacks
    }
}
