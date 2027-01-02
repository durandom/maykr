//! What the page of one mission or task says beside its state and what is next.

use maykr_api::{BeadRow, BeadView, CommentView, InboxView};
use maykr_core::protocol::{INBOX_ENTRY, REPLY_TO};
use maykr_core::steering::ANSWER;
use maykr_core::{
    Actor, BeadId, BeadKind, BeadState, InboxKind, ProjectKey, SeatAddress, Timestamp,
};

use crate::Look;
use crate::board::{self, Section};

/// How a bead hangs together with one that waits for it.
pub const WAITED_FOR_BY: &str = "waited for by";

/// A metadata entry that says something.
pub fn entry<'a>(bead: &'a BeadView, key: &str) -> Option<&'a str> {
    let text = bead.metadata.get(key).map(String::as_str);
    text.filter(|text| !text.trim().is_empty())
}

/// What is to be reached, where somebody settled it: in an entry of its own, else the
/// description.
pub fn objective(bead: &BeadView) -> Option<&str> {
    bead.metadata.get("objective").map(String::as_str)
}

/// When it is done: in an entry of its own, else the acceptance.
pub fn done_when(bead: &BeadView) -> &str {
    let own = bead.metadata.get("done-when");
    own.map_or(&bead.acceptance, String::as_str)
}

/// What the pm proposes: what, what not, and what can go wrong. `None`: not said yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan<'a> {
    pub what: Option<&'a str>,
    pub not_in: Option<&'a str>,
    pub risk: Option<&'a str>,
}

pub fn plan(bead: &BeadView) -> Plan<'_> {
    Plan {
        what: entry(bead, "plan.what"),
        not_in: entry(bead, "plan.not-in"),
        risk: entry(bead, "plan.risk"),
    }
}

/// How a mission stands: what is counted here, and what the coordinating role wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sitrep<'a> {
    pub done: usize,
    pub of: usize,
    /// When the coordinating role wrote it.
    pub written: Option<Timestamp>,
    /// How many tasks were done since.
    pub since: usize,
    pub was_done: Option<&'a str>,
    pub stuck: Option<&'a str>,
    pub now: Option<&'a str>,
    pub next: Option<&'a str>,
}

/// The post of the Slayer that was written last, where its seat has said nothing since.
pub fn owes(comments: &[CommentView]) -> Option<&CommentView> {
    let at = comments
        .iter()
        .rposition(|c| c.author == Actor::Slayer && c.to.is_some())?;
    let asked = &comments[at];
    let answered = comments[at + 1..]
        .iter()
        .any(|c| matches!(&c.author, Actor::Seat { seat, .. } if Some(seat) == asked.to.as_ref()));
    (!answered).then_some(asked)
}

/// What is known of a bead, fact by fact: go, hold, what it waits for, who owns it.
pub fn facts(bead: &BeadView) -> Vec<(&'static str, String)> {
    let none = || "none".to_owned();
    let says = &bead.steering;
    let hold = says.hold.as_ref();
    let waits: Vec<&str> = says.blocked_by.iter().map(BeadId::as_str).collect();
    let waits = if waits.is_empty() {
        "nothing".to_owned()
    } else {
        waits.join(", ")
    };
    let owner = bead.owner.as_ref();
    let mut facts = vec![
        ("go", says.go.clone()),
        ("hold", hold.map_or_else(none, |on| format!("from {on}"))),
        ("waits for", waits),
        ("owner", owner.map_or_else(none, |by| by.seat.to_string())),
    ];
    if let Some(seat) = &bead.assigned {
        facts.push(("assigned to", seat.to_string()));
    }
    if bead.children > 0 {
        let below = format!("{} beads, {} not closed", bead.children, bead.children_open);
        facts.push(("below", below));
    }
    if !bead.labels.is_empty() {
        facts.push(("labels", bead.labels.join(", ")));
    }
    facts
}

/// Whether a question is settled.
pub fn is_settled(question: &BeadView) -> bool {
    question.state == BeadState::Closed
}

impl<'a> Look<'a> {
    /// `None`: nothing is counted and nothing is written.
    pub fn sitrep<'b>(&self, bead: &'b BeadView) -> Option<Sitrep<'b>> {
        let (done, of) = board::progress(self.beads, &bead.id);
        let says = |key: &str| entry(bead, &format!("sitrep.{key}"));
        if of == 0 && says("now").is_none() {
            return None;
        }
        let written = says("at").and_then(|at| at.parse().ok());
        let then = says("count").and_then(|count| count.split('/').next()?.parse().ok());
        let since = written.map_or(0, |_| done.saturating_sub(then.unwrap_or(done)));
        Some(Sitrep {
            done,
            of,
            written: written.map(Timestamp::from_unix_millis),
            since,
            was_done: says("done"),
            stuck: says("stuck"),
            now: says("now"),
            next: says("next"),
        })
    }

    /// Whether the page has the plan, where it has the sitrep once the mission runs.
    pub fn is_planned(&self, bead: &BeadView) -> bool {
        let planning = self
            .row(&bead.id)
            .is_some_and(|row| self.section_of(row) == Section::Planning);
        let proposed = bead.metadata.keys().any(|key| key.starts_with("plan."));
        planning && (proposed || board::tasks(self.beads, &bead.id).next().is_some())
    }

    /// The beads above one, the nearest first: this is its parent.
    pub fn above(&self, parent: Option<&BeadId>) -> Vec<&'a BeadRow> {
        let mut above: Vec<&BeadRow> = Vec::new();
        let mut at = parent;
        while let Some(row) = at.and_then(|at| self.row(at)) {
            // No store should say that a bead lies below itself.
            if above.len() > self.beads.len() {
                break;
            }
            above.push(row);
            at = row.parent.as_ref();
        }
        above
    }

    /// The beads one hangs together with, and how.
    pub fn related(&self, bead: &BeadId) -> Vec<(&'static str, BeadId)> {
        let mut related = Vec::new();
        if let Some(row) = self.row(bead) {
            related.extend(row.parent.iter().map(|above| ("above", above.clone())));
            let waits = row.dependencies.iter();
            related.extend(waits.map(|on| ("waits for", on.clone())));
        }
        let waiting = self.beads.iter();
        let waiting = waiting.filter(|row| row.dependencies.contains(bead));
        related.extend(waiting.map(|row| (WAITED_FOR_BY, row.id.clone())));
        let below = self.beads.iter();
        let below = below.filter(|row| row.parent.as_ref() == Some(bead));
        related.extend(below.map(|row| ("below", row.id.clone())));
        related
    }

    /// The beads whose texts say whether a go is agreed to: what has no go yet, with everything
    /// below it. The missions come first.
    pub fn unagreed(&self) -> Vec<BeadId> {
        self.worth_reading(|_| false)
    }

    /// The same, and every mission: its page is opened from the list.
    pub fn to_read(&self) -> Vec<BeadId> {
        self.worth_reading(|row| board::is_mission(self.beads, row))
    }

    fn worth_reading(&self, also: impl Fn(&BeadRow) -> bool) -> Vec<BeadId> {
        let no_go = |row: &BeadRow| !row.steering.as_ref().is_some_and(|says| says.go_in_effect);
        let spoken_of = |row: &&BeadRow| {
            let top = || self.row(board::root(self.beads, &row.id));
            row.state != BeadState::Closed
                && !matches!(row.kind, BeadKind::Tracker | BeadKind::Decision)
                && (also(row) || no_go(row) || top().is_some_and(no_go))
        };
        let mut rows: Vec<&BeadRow> = self.beads.iter().filter(spoken_of).collect();
        rows.sort_by_key(|row| !board::is_mission(self.beads, row));
        rows.into_iter().map(|row| row.id.clone()).collect()
    }
}

/// Replies and notices for the Slayer: they are no comments, and stand on the bead itself until
/// they are put away, without a time. Who says it, and what. `None`: the daemon.
pub fn notices(bead: &BeadView) -> Vec<(Option<SeatAddress>, &str)> {
    let mut told: Vec<(u64, &String)> = bead
        .metadata
        .iter()
        .filter_map(|(key, text)| {
            let number = key.strip_prefix(INBOX_ENTRY)?;
            Some((number.parse().ok()?, text))
        })
        .collect();
    told.sort_unstable();
    let split = |(_, entry): (u64, &'_ String)| -> (Option<SeatAddress>, usize) {
        // The kind comes first, then who says it where that is a seat.
        let kind = entry.find(": ").map_or(0, |at| at + 2);
        let who = entry[kind..].split_once(": ");
        let who = who.and_then(|(who, _)| Some((who.parse::<SeatAddress>().ok()?, who.len())));
        who.map_or((None, kind), |(seat, long)| (Some(seat), kind + long + 2))
    };
    let notices = told.into_iter().map(|(number, entry)| {
        let (who, from) = split((number, entry));
        (who, &entry[from..])
    });
    notices.collect()
}

/// What of a bead waits for the Slayer, as their Inbox has it, without the options of a question.
/// For a caller that may read beads and is not given the Inbox.
pub fn for_the_slayer(project: &ProjectKey, bead: &BeadView) -> Vec<InboxView> {
    let item = |kind: InboxKind, text: &str| InboxView {
        project: project.clone(),
        bead: bead.id.clone(),
        kind,
        text: text.to_owned(),
        about: None,
        options: Vec::new(),
        recommendation: None,
        asked_by: None,
    };
    let mut items = Vec::new();
    if bead.kind == BeadKind::Decision && bead.state != BeadState::Closed {
        let seat = bead.metadata.get(REPLY_TO);
        items.push(InboxView {
            about: bead.parent.clone(),
            asked_by: seat.and_then(|seat| seat.parse().ok()),
            ..item(InboxKind::Decision, &bead.title)
        });
    }
    // Which of the two kinds a note is makes no difference here: neither asks.
    let notes = notices(bead).into_iter();
    items.extend(notes.map(|(_, text)| item(InboxKind::Notice, text)));
    items
}

/// The same of a bead whose texts were not read: that something is there, and not who says it.
pub fn unheard(project: &ProjectKey, row: &BeadRow) -> InboxView {
    let asks = row.kind == BeadKind::Decision;
    InboxView {
        project: project.clone(),
        bead: row.id.clone(),
        kind: if asks {
            InboxKind::Decision
        } else {
            InboxKind::Notice
        },
        text: if asks {
            row.title.clone()
        } else {
            String::new()
        },
        about: row.parent.clone().filter(|_| asks),
        options: Vec::new(),
        recommendation: None,
        asked_by: None,
    }
}

/// A question that was answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decided<'a> {
    pub question: &'a str,
    pub answer: &'a str,
    /// Why, where whoever wrote it down said so.
    pub why: Option<&'a str>,
}

/// What was decided about a bead, the latest first.
pub fn decided(questions: &[BeadView]) -> Vec<Decided<'_>> {
    let decided = questions.iter().rev().filter_map(|question| {
        Some(Decided {
            question: &question.title,
            answer: question.metadata.get(ANSWER)?,
            why: question.metadata.get("why").map(String::as_str),
        })
    });
    decided.collect()
}
