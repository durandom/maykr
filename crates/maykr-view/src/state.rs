//! One small set of states, the same words for an agent and for a mission. Each is told from
//! facts of the daemon; where they do not say, it is `Unclear` and never a guess. Symbols and
//! colours are the HUD's own.

use std::collections::BTreeSet;

use maykr_api::{BeadRow, InboxView, SessionRow};
use maykr_core::{BeadId, BeadKind, BeadState, InboxKind, SeatAddress};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    /// Only the Slayer can bring it on: a question, a permission, a login, or it is their turn to
    /// talk.
    WaitsForYou,
    /// It ended with an error, and nothing goes on by itself.
    Failed,
    Works,
    /// It has a go, and another mission has to be done first.
    Waits,
    /// It could begin at once.
    Ready,
    /// Written down, and without a go.
    New,
    /// The Slayer stopped it.
    OnHold,
    Unclear,
    /// The card of the Project, with something that was said to the Slayer on it. Nothing waits.
    Notice,
    Done,
}

impl State {
    pub const fn word(self) -> &'static str {
        match self {
            Self::WaitsForYou => "waits for you",
            Self::Failed => "failed",
            Self::OnHold => "on hold",
            Self::Works => "works",
            Self::Waits => "waits",
            Self::Ready => "ready",
            Self::New => "new",
            Self::Done => "done",
            Self::Unclear => "unclear",
            Self::Notice => "notice",
        }
    }
}

/// Whether it is the Slayer's to bring on: a question is, a reply and a notice are not.
pub fn asks(item: &InboxView) -> bool {
    item.kind == InboxKind::Decision
}

/// What of the Inbox still waits, without what was said on a bead that is closed: that is done.
/// A question stays: it was asked, and nobody answered it.
pub fn waiting(mut items: Vec<InboxView>, beads: &[BeadRow]) -> Vec<InboxView> {
    let closed = beads.iter().filter(|row| row.state == BeadState::Closed);
    let closed: BTreeSet<&BeadId> = closed.map(|row| &row.id).collect();
    items.retain(|item| asks(item) || !closed.contains(&item.bead));
    items
}

/// The state of one bead by itself. `None`: the card of the Project, which is no work.
pub fn mission(row: &BeadRow, inbox: &[InboxView], sessions: &[SessionRow]) -> Option<State> {
    if row.state == BeadState::Closed {
        return Some(State::Done);
    }
    let on_it = |item: &&InboxView| item.bead == row.id || item.about.as_ref() == Some(&row.id);
    let mut on_it = inbox.iter().filter(on_it).peekable();
    let noted = on_it.peek().is_some();
    if on_it.any(asks) {
        return Some(State::WaitsForYou);
    }
    if row.kind == BeadKind::Tracker {
        return noted.then_some(State::Notice);
    }
    let Some(steering) = &row.steering else {
        return Some(State::Unclear);
    };
    Some(if steering.hold.is_some() {
        State::OnHold
    } else if let Some(state) = at_it(row, inbox, sessions) {
        state
    } else if row.owner.is_some() {
        State::Works
    } else if steering.would_run {
        State::Ready
    } else if steering.go_in_effect {
        State::Waits
    } else {
        State::New
    })
}

/// The seat that has a bead: who owns it, else whom it was handed to.
pub fn has_it(row: &BeadRow) -> Option<&SeatAddress> {
    row.owner.as_ref().or(row.assigned.as_ref())
}

pub fn runs(session: &SessionRow) -> bool {
    session.state == "running"
}

/// The session that runs for a seat, if one does.
pub fn running<'a>(sessions: &'a [SessionRow], seat: &SeatAddress) -> Option<&'a SessionRow> {
    let mut running = sessions.iter().filter(|session| runs(session));
    running.find(|session| session.seat == *seat)
}

/// What the agent does that has the mission. `None`: nobody has it, or nobody of them runs.
fn at_it(row: &BeadRow, inbox: &[InboxView], sessions: &[SessionRow]) -> Option<State> {
    let session = running(sessions, has_it(row)?)?;
    let state = agent(session, inbox.iter());
    (state != State::Ready).then_some(state)
}

/// What the agent of a session does. The Inbox says whether it asked something: one that did and
/// is at rest waits for the answer.
pub fn agent<'a>(row: &SessionRow, mut inbox: impl Iterator<Item = &'a InboxView>) -> State {
    match row.state.as_str() {
        "running" => {}
        "exited" if row.exit_code.is_some_and(|code| code != 0) => return State::Failed,
        "exited" => return State::Done,
        _ => return State::Unclear,
    }
    if row.waits && row.status.what != "error" {
        return State::WaitsForYou;
    }
    match row.status.what.as_str() {
        "working" => State::Works,
        "error" => State::Failed,
        "idle" | "done" => {
            // One the Slayer opened to talk to is at rest until they say something.
            let opened = row.summon.to_string().contains(":opened:");
            if opened || inbox.any(|item| asks(item) && item.asked_by.as_ref() == Some(&row.seat)) {
                State::WaitsForYou
            } else {
                State::Ready
            }
        }
        what if what.starts_with("blocked") => State::WaitsForYou,
        _ => State::Unclear,
    }
}
