//! Who waits for whom: one view over the beads and the ledger, worked out
//! each time it is asked for. Nothing is stored for it, nothing is written,
//! and no Arena is asked: the daemon answers between two beats, and an Arena
//! that hangs must hold up neither the answer nor the next beat. What the
//! last tick could not ask is named instead.
//!
//! A wait of a seat that owns no bead is not in it: such a seat, the
//! coordinating role for one, has no bead to say on what it waits for.

use maykr_core::{
    ArenaName, Bead, BeadFilter, BeadId, BeadState, BeadStore, ChangeKind, ChangeSeq, Forge, Gate,
    Intent, Ledger, LedgerState, Mux, Reaction, ReactionIntent, SeatAddress, Stall, SummonId,
    Timestamp, ToldOfSilence, WaitingOn, Watched, field,
};

use crate::brief::hold;
use crate::inbox::InboxItem;
use crate::post::{WHAT_TO_DO, post_command};
use crate::session::{WAITING_ON, WAITING_ON_SLAYER, ended_by, waits_on};
use crate::silence::still_silent;
use crate::{Engine, EngineError};

/// One thing that stands still.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wait {
    /// The bead it is about.
    pub bead: BeadId,
    /// The seat that waits, or that is to be woken. `None`: nobody owns the
    /// bead.
    pub who: Option<SeatAddress>,
    /// For whom or what: `slayer`, a seat, a bead, an Arena, `a place`,
    /// `its Session`, `gate` or `landing`.
    pub on: String,
    pub since: Timestamp,
    pub why: String,
    /// The command that ends the wait, or that shows more of it.
    pub next: String,
}

/// Everything that stands still in a Project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waits {
    /// What waits longest comes first.
    pub waits: Vec<Wait>,
    /// The Arenas that did not say at the last tick which sessions they
    /// have: they could not be asked, or they refused. What is said of the
    /// sessions there is what was known before.
    pub unknown: Vec<ArenaName>,
}

/// What steering says about a bead, and where from.
fn explain(bead: &BeadId) -> String {
    format!("maykr steering explain {bead}")
}

fn show(bead: &BeadId) -> String {
    format!("maykr show {bead}")
}

fn slayer() -> String {
    WAITING_ON_SLAYER.to_owned()
}

impl<S: BeadStore, M: Mux, L: Ledger, G: Gate, F: Forge> Engine<S, M, L, G, F> {
    /// Who waits for whom, since when, why, and what to do about it: the
    /// owners that reported what they wait for, the summons that are not
    /// carried out, the heads that are gated or on their way to land, and
    /// the sessions that stopped without a report.
    ///
    /// A seat that is being woken waits no longer: what its summon waits
    /// for, if anything, is the row.
    pub fn waits(&self) -> Result<Waits, EngineError> {
        let state = self.ledger.load()?;
        let mut waits = self.owners_that_wait(&state)?;
        for (id, intent) in &state.intents {
            let Some(wait) = self.summon_that_waits(&state, id, intent)? else {
                continue;
            };
            // A seat may be woken for several things on one bead.
            let same = |known: &Wait| {
                (&known.bead, &known.who, &known.on) == (&wait.bead, &wait.who, &wait.on)
            };
            if !waits.iter().any(same) {
                waits.push(wait);
            }
        }
        for held in &state.reactions {
            waits.extend(self.head_that_waits(&state, held)?);
        }
        for (seat, seen) in &state.watched {
            waits.extend(self.silence(&state, seat, seen)?);
        }
        waits.sort_by_key(|wait| wait.since);
        let mut unknown = state.unreachable;
        unknown.extend(state.refused.into_keys());
        Ok(Waits {
            waits,
            unknown: unknown.into_iter().collect(),
        })
    }

    /// The owners whose bead says what they wait for.
    fn owners_that_wait(&self, state: &LedgerState) -> Result<Vec<Wait>, EngineError> {
        let all = self.store.list(&BeadFilter::default())?;
        let waiting = all.iter().filter_map(|bead| {
            let who = &bead.owner.as_ref()?.seat;
            let woken = state.intents.keys().any(|id| id.seat() == who);
            (!woken).then_some((bead, who, waits_on(bead)?))
        });
        let waiting: Vec<_> = waiting.collect();
        if waiting.is_empty() {
            return Ok(Vec::new());
        }
        let changes = self.store.changes_since(ChangeSeq(0))?;
        let inbox = self.inbox_slayer()?;
        let mut waits = Vec::new();
        for (bead, who, on) in waiting {
            let said = changes.iter().rev().find(|change| {
                let entry = field::metadata(WAITING_ON);
                let set = |what: &ChangeKind| {
                    matches!(what, ChangeKind::FieldSet { field, after: Some(_), .. }
                        if *field == entry)
                };
                change.bead == bead.id && set(&change.what)
            });
            let (on, why, next) = self.what_it_waits_for(bead, who, &on, &all, &inbox)?;
            waits.push(Wait {
                bead: bead.id.clone(),
                who: Some(who.clone()),
                on,
                // Every write is a numbered change: there is one.
                since: said.map_or(Timestamp::from_unix_millis(0), |change| change.at),
                why,
                next,
            });
        }
        Ok(waits)
    }

    /// For whom an owner waits, why, and what to do about it.
    fn what_it_waits_for(
        &self,
        bead: &Bead,
        who: &SeatAddress,
        on: &WaitingOn,
        all: &[Bead],
        inbox: &[InboxItem],
    ) -> Result<(String, String, String), EngineError> {
        let post = |what: &str| post_command(who, what, &bead.id);
        let find = |id: &BeadId| all.iter().find(|bead| bead.id == *id);
        let named = match on {
            WaitingOn::Bead { bead } => bead.to_string(),
            WaitingOn::Seat { seat } => seat.to_string(),
            WaitingOn::Slayer => slayer(),
        };
        let awaited = ended_by(on).and_then(find);
        if let Some(closed) = awaited.filter(|bead| bead.state == BeadState::Closed) {
            let effective = self.store.steering().effective(&self.store, &bead.id)?;
            let id = &closed.id;
            return Ok(if effective.go_in_effect() {
                let why = format!("{id} is closed, and that woke nobody");
                (named, why, post(WHAT_TO_DO))
            } else {
                let why = format!("{id} is closed, and no go is in effect");
                (slayer(), why, explain(&bead.id))
            });
        }
        // What the Slayer has of it in the Inbox: a question before a note.
        let question = inbox.iter().find_map(|item| match item {
            InboxItem::Decision {
                bead: decision,
                question,
                ..
            } if *on == WaitingOn::Slayer && item.is_of(who) || awaited_is(on, decision) => {
                Some((slayer(), question.clone(), show(decision)))
            }
            _ => None,
        });
        if let Some(question) = question {
            return Ok(question);
        }
        let note = inbox.iter().find_map(|item| match item {
            InboxItem::Note { text, .. } if item.is_of(who) => {
                text.split_once(": ").map(|(_, text)| text.to_owned())
            }
            _ => None,
        });
        Ok(match on {
            WaitingOn::Slayer => match note {
                Some(note) => (named, note, post("answer")),
                None => (named, "it asked nothing".to_owned(), post(WHAT_TO_DO)),
            },
            WaitingOn::Bead { bead } => {
                let title = awaited.map_or_else(String::new, |bead| bead.title.clone());
                (named, title, show(bead))
            }
            WaitingOn::Seat { seat } => {
                let why = match &seat.bead {
                    Some(bead) => format!("until it posts or {bead} closes"),
                    None => "until it posts".to_owned(),
                };
                (named, why, post("answer"))
            }
        })
    }

    /// What a summon waits for that is not carried out. `None`: it is, or it
    /// has its time still: when that is over, it stands still and the Slayer
    /// is told.
    fn summon_that_waits(
        &self,
        state: &LedgerState,
        id: &SummonId,
        intent: &Intent,
    ) -> Result<Option<Wait>, EngineError> {
        if intent.is_settled() {
            return Ok(None);
        }
        let seat = id.seat();
        let bead = &intent.bead;
        let arena = self.role(seat).map(|role| &role.arena);
        let refused = arena.and_then(|arena| state.refused.get(arena).zip(Some(arena)));
        let arena = arena.filter(|arena| state.unreachable.contains(arena));
        let (on, since, why, next) = if let Some(by) = hold(&self.store, bead, seat)? {
            let why = format!("a hold on {by}");
            (slayer(), intent.intended_at, why, explain(bead))
        } else if let Some(stalled) = &intent.stalled {
            let (why, next) = self.stands_still(seat, intent, stalled.why);
            (slayer(), stalled.since, why, next)
        } else if let Some(arena) = arena {
            let why = format!("the Arena {arena} could not be asked");
            (arena.to_string(), intent.intended_at, why, show(bead))
        } else if let Some((reason, arena)) = refused {
            // The reason names what has to be put right there.
            let why = format!("it lists no Sessions: {reason}");
            (arena.to_string(), intent.intended_at, why, show(bead))
        } else if state.ending.contains_key(seat) {
            let why = "its Session has reported and is not gone yet".to_owned();
            (
                "its Session".to_owned(),
                intent.intended_at,
                why,
                show(bead),
            )
        } else if intent.at_cap {
            let why = format!("at most {} Sessions run at once", self.config.cap);
            ("a place".to_owned(), intent.intended_at, why, show(bead))
        } else {
            return Ok(None);
        };
        Ok(Some(Wait {
            bead: bead.clone(),
            who: Some(seat.clone()),
            on,
            since,
            why,
            next,
        }))
    }

    /// Why a summon stands still that the Slayer was told of, and what to do
    /// about it.
    fn stands_still(&self, seat: &SeatAddress, intent: &Intent, why: Stall) -> (String, String) {
        let bead = &intent.bead;
        match why {
            Stall::ReceiptOverdue => (
                "a Session runs for it and did not fetch the brief".to_owned(),
                show(bead),
            ),
            Stall::StartsSpent => (
                format!(
                    "a Session was started {} times and none fetched the brief",
                    intent.starts
                ),
                post_command(seat, WHAT_TO_DO, bead),
            ),
            Stall::NotDelivered => (
                "the Session of the seat cannot be typed into".to_owned(),
                show(bead),
            ),
            Stall::NoSeat => (
                match self.configured(seat) {
                    Err(why) => format!("no Session can be started for the seat: {why}"),
                    Ok(()) => "no Session could be started for the seat".to_owned(),
                },
                show(bead),
            ),
        }
    }

    /// A head that is gated or on its way to land. When the gate cannot start
    /// on it, the row says why.
    fn head_that_waits(
        &self,
        state: &LedgerState,
        held: &ReactionIntent,
    ) -> Result<Option<Wait>, EngineError> {
        let (step, bead, head) = match &held.reaction {
            Reaction::RunGate { bead, head } => ("gate", bead, head),
            Reaction::Land { bead, head } => ("landing", bead, head),
            _ => return Ok(None),
        };
        let effective = self.store.steering().effective(&self.store, bead)?;
        let (on, why, next) = if let Some(by) = &effective.hold {
            let why = format!("the {step} stands still under a hold on {by}");
            (slayer(), why, explain(bead))
        } else if !effective.go_in_effect() {
            let why = format!("the {step} stands still without a go");
            (slayer(), why, explain(bead))
        } else {
            let stuck = state.stuck.get(bead).filter(|_| step == "gate");
            let why = match stuck.map(|stuck| &stuck.reason) {
                Some(reason) if reason.contains(head.as_str()) => reason.clone(),
                Some(reason) => format!("the head {head}: {reason}"),
                None => format!("the head {head}"),
            };
            if step == "landing" {
                let (why, next) = how_it_lands(held, why, bead);
                (step.to_owned(), why, next)
            } else {
                (step.to_owned(), why, show(bead))
            }
        };
        let owner = self.store.show(bead)?.owner;
        Ok(Some(Wait {
            bead: bead.clone(),
            who: owner.map(|owner| owner.seat),
            on,
            since: held.intended_at,
            why,
            next,
        }))
    }

    /// A session that is silent and that somebody was told of. Before that
    /// it has its time, and one that goes on waits for nobody.
    fn silence(
        &self,
        state: &LedgerState,
        seat: &SeatAddress,
        seen: &Watched,
    ) -> Result<Option<Wait>, EngineError> {
        let Some((told, rest)) = still_silent(state, seat, seen) else {
            return Ok(None);
        };
        let mut mine = state.intents.iter().filter(|(id, _)| id.seat() == seat);
        let woken_for = mine.next().map(|(_, intent)| intent.bead.clone());
        let Some(bead) = self.home(seat)?.or(woken_for) else {
            return Ok(None);
        };
        let stopped = "its Session stopped without a report".to_owned();
        let (on, why, next) = match told {
            ToldOfSilence::Coordinator => {
                let on = format!("{}@{}", self.rules.coordinator(), self.config.project);
                (on, stopped, post_command(seat, WHAT_TO_DO, &bead))
            }
            ToldOfSilence::Slayer { why } => (slayer(), format!("{stopped}: {why}"), show(&bead)),
        };
        Ok(Some(Wait {
            bead,
            who: Some(seat.clone()),
            on,
            since: rest.since,
            why,
            next,
        }))
    }
}

/// Why a head that is to land has not, and what to do about it.
fn how_it_lands(held: &ReactionIntent, head: String, bead: &BeadId) -> (String, String) {
    let land = format!("maykr land {bead}");
    if let Some(unseen) = &held.unseen {
        return (format!("{head}: {unseen}"), show(bead));
    }
    match (&held.base, &held.failed) {
        (_, Some(failed)) => (format!("{head} was tried and did not land: {failed}"), land),
        (Some(_), None) => (format!("{head} may land, and nobody landed it yet"), land),
        (None, None) => (head, show(bead)),
    }
}

/// Whether a seat waits for this very bead.
fn awaited_is(on: &WaitingOn, bead: &BeadId) -> bool {
    matches!(on, WaitingOn::Bead { bead: awaited } if awaited == bead)
}
