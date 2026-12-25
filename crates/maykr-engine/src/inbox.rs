//! The Inbox: what waits for the Slayer. Decisions, replies and notices are
//! a view over beads: a bead that carries the label `inbox` has something
//! for the Slayer, and only an answer or a dismissal takes it off.

use maykr_core::steering::ANSWER;
use maykr_core::{
    Actor, BeadError, BeadFilter, BeadId, BeadKind, BeadState, BeadStore, BeadUpdate, Forge, Gate,
    InboxKind, Ledger, LedgerError, LedgerState, Mux, NewBead, Reaction, ReactionIntent,
    SeatAddress, SessionId, Timestamp,
};

use crate::hold::Stop;
use crate::landing::Next;
use crate::pace::Stage;
use crate::{Engine, EngineError};

pub use maykr_core::protocol::{INBOX, INBOX_ENTRY, REPLY_TO};

/// The metadata entry of a decision that holds its options, one per line.
pub const OPTIONS: &str = "options";

/// The metadata entry of a decision that holds what the asking seat
/// recommends.
pub const RECOMMENDATION: &str = "recommendation";

/// One thing that waits for the Slayer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InboxItem {
    /// A decision a seat asked for. Its answer is steering.
    Decision {
        /// The decision bead.
        bead: BeadId,
        /// The bead it concerns: the one it lies below.
        about: Option<BeadId>,
        question: String,
        options: Vec<String>,
        recommendation: Option<String>,
        /// The seat that asked and is woken by the answer.
        asked_by: Option<SeatAddress>,
    },
    /// A reply to the Slayer or a notice, on the bead it concerns.
    Note {
        bead: BeadId,
        kind: InboxKind,
        text: String,
    },
}

impl InboxItem {
    /// The bead that carries the label.
    pub fn bead(&self) -> &BeadId {
        match self {
            Self::Decision { bead, .. } | Self::Note { bead, .. } => bead,
        }
    }
}

/// The reply or notice a metadata entry holds, if it is one.
fn note(key: &str, value: &str) -> Option<(u32, InboxKind, String)> {
    let number = key.strip_prefix(INBOX_ENTRY)?.parse().ok()?;
    let (kind, text) = value.split_once(": ")?;
    Some((number, kind.parse().ok()?, text.to_owned()))
}

impl<S: BeadStore, M: Mux, L: Ledger, G: Gate, F: Forge> Engine<S, M, L, G, F> {
    /// Asks the Slayer for a decision: a decision bead below the bead it
    /// concerns, with the options, the recommendation and the seat to wake
    /// on the answer, marked for the Inbox. All of it is written as the
    /// asking seat. Gives the decision bead.
    ///
    /// Nobody is woken: a decision is addressed to the Slayer. Asked again
    /// with the same question about the same bead while the first is open,
    /// it is the same decision; so an ask that was cut short is completed,
    /// not made twice.
    pub fn ask(
        &mut self,
        from: &SeatAddress,
        about: &BeadId,
        question: &str,
        options: &[String],
        recommendation: Option<&str>,
        now: Timestamp,
    ) -> Result<BeadId, EngineError> {
        self.ask_in(from, None, about, (question, options, recommendation), now)
    }

    /// As `ask`, and the writes name the session of the asking seat: the
    /// API knows which run of the seat it is talking to. The question is
    /// its text, its options and the recommendation.
    pub fn ask_in(
        &mut self,
        from: &SeatAddress,
        session: Option<&SessionId>,
        about: &BeadId,
        (question, options, recommendation): (&str, &[String], Option<&str>),
        now: Timestamp,
    ) -> Result<BeadId, EngineError> {
        let actor = Actor::Seat {
            seat: from.clone(),
            session: session.cloned(),
        };
        let asked = from.to_string();
        let filter = BeadFilter {
            kind: Some(BeadKind::Decision),
            parent: Some(about.clone()),
            state: Some(BeadState::Open),
            ..BeadFilter::default()
        };
        self.store.show(about)?;
        let open = self.store.list(&filter)?;
        let same = open.into_iter().find(|held| {
            let by = held.metadata.get(REPLY_TO);
            held.title == question && by.is_none_or(|by| *by == asked)
        });
        let decision = match same {
            Some(held) => held.id,
            None => {
                let new = NewBead::new(BeadKind::Decision, question).parent(about.clone());
                self.store.create(&actor, new, now)?
            }
        };
        let mut update = BeadUpdate::new()
            .set_metadata(REPLY_TO, asked)
            .set_metadata(OPTIONS, options.join("\n"));
        if let Some(recommendation) = recommendation {
            update = update.set_metadata(RECOMMENDATION, recommendation);
        }
        self.store.update(&actor, &decision, update, now)?;
        // The label last: the decision shows in the Inbox when it is whole.
        self.store.add_label(&actor, &decision, INBOX, now)?;
        Ok(decision)
    }

    /// Answers a decision: one of its options, a text, or both. The answer
    /// is steering, so the write guard lets only the Slayer make it. The
    /// decision leaves the Inbox and closes.
    ///
    /// Nobody is woken here: the next pump reads the answer and the rule
    /// for it wakes the seat that asked.
    pub fn answer(
        &mut self,
        decision: &BeadId,
        chosen: Option<&str>,
        text: Option<&str>,
        actor: &Actor,
        now: Timestamp,
    ) -> Result<(), EngineError> {
        let held = self.store.show(decision)?;
        let bead = || decision.clone();
        if held.kind != BeadKind::Decision {
            return Err(EngineError::NotADecision { bead: bead() });
        }
        let options = held.metadata.get(OPTIONS);
        let mut options = options.map_or("", String::as_str).lines();
        let answer = match (chosen, text) {
            (None, None) => return Err(EngineError::NoAnswer { bead: bead() }),
            (Some(option), _) if !options.any(|held| held == option) => {
                let option = option.to_owned();
                return Err(EngineError::NoSuchOption {
                    bead: bead(),
                    option,
                });
            }
            (Some(option), Some(text)) => format!("{option}\n{text}"),
            (Some(only), None) | (None, Some(only)) => only.to_owned(),
        };
        if held.state == BeadState::Closed {
            // Answered before: the same answer again changes nothing.
            return match held.metadata.get(ANSWER) {
                Some(given) if *given == answer => Ok(()),
                _ => Err(EngineError::Answered { bead: bead() }),
            };
        }
        let update = BeadUpdate::new().set_metadata(ANSWER, answer);
        self.store.update(actor, decision, update, now)?;
        self.store.remove_label(actor, decision, INBOX, now)?;
        self.store.close(actor, decision, now)?;
        Ok(())
    }

    /// Puts a reply or a notice into the Inbox, on the bead it concerns.
    /// The daemon writes it. A note that is there already, word for word
    /// and not dismissed, is not put there twice.
    pub fn notify(
        &mut self,
        about: &BeadId,
        kind: InboxKind,
        text: &str,
        now: Timestamp,
    ) -> Result<(), EngineError> {
        if kind == InboxKind::Decision {
            return Err(EngineError::NotANote);
        }
        Ok(self.put_note(about, kind, text, now)?)
    }

    fn put_note(
        &mut self,
        about: &BeadId,
        kind: InboxKind,
        text: &str,
        now: Timestamp,
    ) -> Result<(), BeadError> {
        let held = self.store.show(about)?;
        let entry = format!("{kind}: {text}");
        let daemon = Actor::Daemon;
        if !held.metadata.values().any(|value| *value == entry) {
            let taken = |number: &u32| {
                let key = format!("{INBOX_ENTRY}{number}");
                held.metadata.contains_key(&key)
            };
            let free = (1..).find(|number| !taken(number)).unwrap_or(u32::MAX);
            let update = BeadUpdate::new().set_metadata(format!("{INBOX_ENTRY}{free}"), entry);
            self.store.update(&daemon, about, update, now)?;
        }
        self.store.add_label(&daemon, about, INBOX, now)
    }

    /// What waits for the Slayer across the Project: decisions, replies and
    /// notices, in the order their beads were created. A decision that is
    /// closed is decided: a notice that lies on it does not ask it again.
    pub fn inbox_slayer(&self) -> Result<Vec<InboxItem>, EngineError> {
        let filter = BeadFilter {
            label: Some(INBOX.to_owned()),
            ..BeadFilter::default()
        };
        let mut items = Vec::new();
        for held in self.store.list(&filter)? {
            if held.kind == BeadKind::Decision && held.state != BeadState::Closed {
                let entry = |key: &str| held.metadata.get(key);
                let options = entry(OPTIONS).map_or("", String::as_str);
                items.push(InboxItem::Decision {
                    bead: held.id.clone(),
                    about: held.parent.clone(),
                    question: held.title.clone(),
                    options: options.lines().map(str::to_owned).collect(),
                    recommendation: entry(RECOMMENDATION).cloned(),
                    asked_by: entry(REPLY_TO).and_then(|seat| seat.parse().ok()),
                });
            }
            let mut notes: Vec<_> = held.metadata.iter().collect();
            notes.sort_by_key(|(key, value)| note(key, value).map(|(number, ..)| number));
            for (key, value) in notes {
                if let Some((_, kind, text)) = note(key, value) {
                    let bead = held.id.clone();
                    items.push(InboxItem::Note { bead, kind, text });
                }
            }
        }
        Ok(items)
    }

    /// Whether something of a seat waits in the Inbox: a decision it asked
    /// for, or a reply or note of it, which begins with its address.
    pub(crate) fn in_the_inbox(&self, seat: &SeatAddress) -> Result<bool, EngineError> {
        let by = format!("{seat}: ");
        let of_it = |item: &InboxItem| match item {
            InboxItem::Decision { asked_by, .. } => asked_by.as_ref() == Some(seat),
            InboxItem::Note { text, .. } => text.starts_with(&by),
        };
        Ok(self.inbox_slayer()?.iter().any(of_it))
    }

    /// Takes a bead out of the Inbox, with every reply and notice on it.
    /// Only the Slayer dismisses. A decision that is dismissed closes
    /// without an answer: nobody is woken.
    pub fn dismiss(
        &mut self,
        bead: &BeadId,
        actor: &Actor,
        now: Timestamp,
    ) -> Result<(), EngineError> {
        if *actor != Actor::Slayer {
            return Err(EngineError::NotSlayer {
                actor: actor.clone(),
            });
        }
        let held = self.store.show(bead)?;
        let mut update = BeadUpdate::new();
        for (key, value) in &held.metadata {
            if note(key, value).is_some() {
                update = update.remove_metadata(key);
            }
        }
        self.store.update(actor, bead, update, now)?;
        self.store.remove_label(actor, bead, INBOX, now)?;
        if held.kind == BeadKind::Decision {
            self.store.close(actor, bead, now)?;
        }
        Ok(())
    }

    /// Carries out the reactions the ledger holds that the engine can carry
    /// out. A notice is put into the Inbox and taken from the ledger. A
    /// stop is carried out in steps, the last at its deadline. What
    /// the engine cannot carry out yet, the gate and the landing, stays
    /// where it is.
    pub(crate) fn work_off(
        &mut self,
        state: &mut LedgerState,
        now: Timestamp,
    ) -> Result<(), LedgerError> {
        let name = |held: &ReactionIntent| format!("{} {:?}", held.change.0, held.reaction);
        let all: Vec<String> = state.reactions.iter().map(name).collect();
        let count = all.len();
        let mut at = count - self.left(Stage::Reactions, all, Clone::clone).len();
        while let Some(intent) = state.reactions.get(at).cloned() {
            if self.enough(Stage::Reactions, || name(&intent)) {
                break;
            }
            let stop = match &intent.reaction {
                Reaction::NotifySlayer { bead, kind } => {
                    match self.put_note(bead, *kind, &intent.reason, now) {
                        // A bead that is gone takes no notice.
                        Ok(()) | Err(BeadError::NotFound { .. }) => Stop::Done,
                        Err(_) => Stop::Wait,
                    }
                }
                Reaction::StopSession { bead } => self.stop(state, at, bead, now)?,
                Reaction::RunGate { bead, head } => {
                    match self.gate_step(state, at, bead, head, now)? {
                        Next::Again => continue,
                        Next::On => Stop::Wait,
                    }
                }
                Reaction::Land { bead, head } => {
                    match self.land_step(state, at, bead, head, now)? {
                        Next::Again => continue,
                        Next::On => Stop::Wait,
                    }
                }
                Reaction::Summon { .. } => Stop::Wait,
            };
            match stop {
                Stop::Done => {
                    state.reactions.remove(at);
                    self.ledger.save(state)?;
                    continue;
                }
                Stop::Wait => {}
            }
            at += 1;
        }
        Ok(())
    }
}
