//! The one thing the Slayer can do next for a mission. The phase and what is known of the mission
//! say which; the page, the list, the line of keys and the CLI all say the same one.

use maykr_api::{BeadRow, InboxView, SessionRow};
use maykr_core::agreed::{self, Agreed};
use maykr_core::{BeadId, BeadKind, BeadState, SeatAddress};

use crate::Look;
use crate::board::{self, Section};
use crate::page::{done_when, plan};
use crate::state::{self, State};

const UNREAD: &str = "Its texts are not read yet.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    /// A question stands here: who asked, and what.
    Answer(Option<SeatAddress>, String),
    /// It is the Slayer's turn in the session of the agent.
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
    /// It goes on without the Slayer.
    Nothing,
}

/// What the lists say of an agreement. `None`: it stands in nobody's way, or is not known.
pub const fn agreed_word(agreed: Agreed) -> Option<&'static str> {
    match agreed {
        Agreed::No => Some("not discussed yet"),
        Agreed::Changed => Some("changed since you agreed"),
        Agreed::Yes | Agreed::Unread => None,
    }
}

/// How a sentence is meant. The HUD has a colour for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    /// It is the Slayer's turn.
    Yours,
    Failed,
    Ready,
    Warns,
    Quiet,
    /// As the state is.
    As(State),
}

/// One thing in a few words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Says {
    pub text: String,
    pub mood: Mood,
}

/// What the line of a task says on the page of its mission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskSays {
    /// The go is for the whole mission and stands there.
    Nothing,
    /// It waits for another one: its title.
    After(String),
    Says(Says),
}

/// Where a mission stands, as the head of its page says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    OnHold,
    Mission(Section),
    /// A single task has no phase but its state.
    Task(State),
}

impl Phase {
    pub const fn word(self) -> &'static str {
        match self {
            Self::OnHold => "ON HOLD",
            Self::Mission(section) => section.title(),
            Self::Task(state) => state.word(),
        }
    }
}

/// How whoever shows a text calls a seat.
pub type Name<'a> = &'a dyn Fn(&SeatAddress) -> String;

/// A text of several lines as one.
fn one_line(text: &str) -> String {
    text.lines().collect::<Vec<_>>().join(" ")
}

/// Whether an item of the Inbox is an open question about this bead.
pub fn asks_about(item: &InboxView, bead: &BeadId) -> bool {
    state::asks(item) && item.about.as_ref().unwrap_or(&item.bead) == bead
}

impl<'a> Look<'a> {
    /// `None`: it is the card of the Project, which is no work.
    pub fn state_of(&self, row: &BeadRow) -> Option<State> {
        board::state_of(self.beads, row, self.inbox, self.sessions)
    }

    pub fn section_of(&self, row: &BeadRow) -> Section {
        let state = self.state_of(row).unwrap_or(State::Unclear);
        board::section(self.beads, row, state)
    }

    pub fn phase(&self, row: &BeadRow) -> Phase {
        let state = self.state_of(row).unwrap_or(State::Unclear);
        if state == State::OnHold {
            Phase::OnHold
        } else if board::is_mission(self.beads, row) {
            Phase::Mission(self.section_of(row))
        } else {
            Phase::Task(state)
        }
    }

    /// The one thing that is next for it.
    pub fn next(&self, row: &BeadRow) -> Next {
        let state = self.state_of(row).unwrap_or(State::Unclear);
        let mut here = self.inbox.iter().filter(|item| asks_about(item, &row.id));
        if let Some(item) = here.next() {
            return Next::Answer(item.asked_by.clone(), item.text.clone());
        }
        if matches!(state, State::Done | State::Notice) {
            return Next::Nothing;
        }
        if state == State::OnHold {
            return Next::Held;
        }
        let own = self.agent_on(&row.id);
        let own = own.map(|session| {
            let is = state::agent(session, self.inbox.iter());
            (session.seat.clone(), is)
        });
        let tasks = board::tasks(self.beads, &row.id).next().is_some();
        let mission = board::is_mission(self.beads, row);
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
            let mut below = self.beads.iter().filter(|other| {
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
        for _ in 0..self.beads.len() {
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
        let mark = text.metadata.get(agreed::MARK).map(String::as_str);
        Agreed::of(&text.title, &text.description, &text.acceptance, mark)
    }

    /// Whether the Slayer agreed to a mission and to every open task below it, as they read now.
    /// It is said, and a go needs it not.
    pub fn agreed(&self, row: &BeadRow) -> Agreed {
        let below = board::open_below(self.beads, &row.id);
        let below = below.map(|task| self.marked(task));
        self.marked(row).with_below(below)
    }

    /// What a go on this would lack. It warns and forbids nothing.
    pub fn lacks(&self, row: &BeadRow) -> Vec<&'static str> {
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

    /// Whether nothing but the go is missing.
    pub fn is_whole(&self, row: &BeadRow) -> bool {
        self.next(row) == Next::Go && self.lacks(row).is_empty()
    }

    /// What its texts do not say.
    pub fn gaps(&self, row: &BeadRow) -> Vec<&'static str> {
        let mut lacks = Vec::new();
        let Some(text) = self.text_of(&row.id) else {
            return vec![UNREAD];
        };
        if text.acceptance.trim().is_empty() && done_when(text).trim().is_empty() {
            lacks.push("No objective: nothing says when this is done.");
        }
        if !board::is_mission(self.beads, row) {
            return lacks;
        }
        if board::tasks(self.beads, &row.id).next().is_none() {
            lacks.push(if row.kind == BeadKind::Idea {
                "No plan: a go on an idea wakes the pm, who proposes one. Nothing is built yet."
            } else {
                "No plan: the UAC cuts it into tasks by itself."
            });
        } else {
            let plan = plan(text);
            if plan.not_in.is_none() {
                lacks.push("The plan does not say what is not in it.");
            }
            if plan.risk.is_none() {
                lacks.push("The plan does not say what can go wrong.");
            }
        }
        lacks
    }

    /// The one thing that is next, in a few words: what the list says of a mission.
    pub fn says(&self, row: &BeadRow, name: Name) -> Says {
        let state = self.state_of(row).unwrap_or(State::Unclear);
        let (text, mood) = match self.next(row) {
            Next::Answer(seat, text) => {
                let who = seat.map_or_else(|| "maykrd".to_owned(), |seat| name(&seat));
                (format!("{who} asks: {}", one_line(&text)), Mood::Yours)
            }
            Next::Talk(seat) => (format!("{} waits to talk to you", name(&seat)), Mood::Yours),
            Next::Failed(seat) => (format!("{} failed", name(&seat)), Mood::Failed),
            Next::Below(task) => (format!("{}: {task}", state.word()), Mood::As(state)),
            Next::Plan => ("not planned yet".to_owned(), Mood::Quiet),
            Next::Go => self.before_the_go(row),
            Next::Held => (State::OnHold.word().to_owned(), Mood::Quiet),
            Next::Nothing => (state.word().to_owned(), Mood::As(state)),
        };
        Says { text, mood }
    }

    fn before_the_go(&self, row: &BeadRow) -> (String, Mood) {
        let (_, tasks) = board::progress(self.beads, &row.id);
        let agreed = self.agreed(row);
        let (says, mood) = match (agreed, agreed_word(agreed)) {
            (Agreed::Changed, Some(says)) => (says, Mood::Warns),
            (_, Some(says)) => (says, Mood::Quiet),
            // Nothing is said of what is not read.
            (Agreed::Unread, None) => ("", Mood::Quiet),
            (_, None) if self.gaps(row).is_empty() => ("ready for your go", Mood::Ready),
            (_, None) => ("plan has gaps", Mood::Warns),
        };
        let tasks = match tasks {
            0 => String::new(),
            1 => "1 task".to_owned(),
            _ => format!("{tasks} tasks"),
        };
        let both = !tasks.is_empty() && !says.is_empty();
        let between = if both { ", " } else { "" };
        (format!("{tasks}{between}{says}"), mood)
    }

    /// What the line of a task says on the page of its mission.
    pub fn task_says(&self, row: &BeadRow, name: Name) -> TaskSays {
        let state = self.state_of(row).unwrap_or(State::Unclear);
        let mut waits = row.dependencies.iter().filter_map(|on| self.row(on));
        let waits = waits.find(|on| on.state != BeadState::Closed);
        match (state, waits) {
            (State::Waits | State::New, Some(on)) => TaskSays::After(on.title.clone()),
            // The go is for the whole mission, and stands there: only what is not agreed is said.
            _ if self.next(row) == Next::Go && agreed_word(self.agreed(row)).is_none() => {
                TaskSays::Nothing
            }
            _ => TaskSays::Says(self.says(row, name)),
        }
    }

    /// What only the Slayer can bring on, in whole sentences: one, or each question that is open.
    /// None where it goes on without them.
    pub fn call(&self, row: &BeadRow, name: Name) -> Vec<String> {
        let call = match self.next(row) {
            Next::Answer(..) => {
                let asked = self.inbox.iter().filter(|item| asks_about(item, &row.id));
                return asked.map(|item| item.text.trim().to_owned()).collect();
            }
            Next::Talk(seat) => format!("{} waits for you in its session.", name(&seat)),
            Next::Failed(seat) => format!("{} ended with an error.", name(&seat)),
            Next::Below(task) => format!("It is about a task: {task}"),
            Next::Plan => "Nobody plans it yet.".to_owned(),
            Next::Go => {
                let mission = board::is_mission(self.beads, row);
                let whole = self.gaps(row).is_empty();
                let says = match (mission, whole, self.agreed(row)) {
                    (true, false, _) => "The plan has gaps.",
                    (true, true, Agreed::Yes) => "The plan is ready. Go?",
                    (true, true, _) => "The plan is written.",
                    (false, ..) => "Go?",
                };
                says.to_owned()
            }
            Next::Held => "You put it on hold.".to_owned(),
            Next::Nothing => return Vec::new(),
        };
        vec![call]
    }

    /// Where the open question of a mission is settled: with who asked, or with the coordinating
    /// role where that session is gone.
    pub fn settles(&self, bead: &BeadId) -> Option<&'a SessionRow> {
        let asked_by = match self.next(self.row(bead)?) {
            Next::Answer(seat, _) => seat,
            _ => return self.agent_on(bead),
        };
        let running = |fits: &dyn Fn(&SeatAddress) -> bool| {
            let mut sessions = self.sessions.iter().filter(|session| state::runs(session));
            sessions.find(|session| fits(&session.seat))
        };
        // One the daemon started works by itself: nobody talks to it there.
        let asked = running(&|seat| Some(seat) == asked_by.as_ref() && seat.bead.is_none());
        asked.or_else(|| {
            running(&|seat| seat.role.as_str() == "uac" && Some(&seat.project) == self.project)
        })
    }
}
