//! The ledger of a Project as one file in the daemon's state tree.
//!
//! ```text
//! <state>/projects/<project>/ledger.json     mode 0600
//! ```
//!
//! A save writes the whole state beside the file and moves it into place:
//! one step, so the cursor and the intents that follow from it are on the
//! disk together or not at all, and a daemon that was killed in the middle
//! of a save finds the state before it. A file that cannot be read is not
//! an empty ledger: with a cursor of 0 every change would be read again.
//!
//! The form of the file is this module's own, apart from the types of the
//! core: a field the core adds must be given a place here before the
//! workspace builds, and a ledger written before that still loads.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use maykr_core::harness::Choice;
use maykr_core::{
    ArenaName, BeadId, ChangeKind, ChangeSeq, CommitId, Fact, FactIntent, Intent, KeptWorktree,
    Ledger, LedgerError, LedgerState, Pointer, Program, Reaction, ReactionIntent, Receipt, Refused,
    Rest, RuleId, SeatAddress, Seated, SessionId, Stall, Stalled, StartedAs, Stuck, SummonId,
    TerminalId, Timestamp, ToldOfSilence, Watched,
};
use serde::{Deserialize, Serialize};

use crate::private;

/// The form this code writes. A file with another number is not read.
const FORMAT: u32 = 1;

/// See the head of this file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileLedger {
    path: PathBuf,
    /// Whether a write waits until the disk holds it.
    to_disk: bool,
}

impl FileLedger {
    /// The ledger in this file. Nothing is opened or made before the
    /// first save.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            to_disk: true,
        }
    }

    /// The same ledger, whose writes do not wait for the disk. What it holds
    /// outlives the daemon, killed at any point, and not the machine: for
    /// the tests, which kill the one and never the other.
    #[must_use]
    pub fn not_waiting_for_the_disk(mut self) -> Self {
        self.to_disk = false;
        self
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Where a save writes before it moves the new state into place.
    pub fn beside(path: &Path) -> PathBuf {
        private::beside(path)
    }

    fn unavailable(&self, what: &str, why: impl std::fmt::Display) -> LedgerError {
        LedgerError::Unavailable {
            reason: format!("{} cannot be {what}: {why}", self.path.display()),
        }
    }
}

impl Ledger for FileLedger {
    fn load(&self) -> Result<LedgerState, LedgerError> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(LedgerState::default()),
            Err(error) => return Err(self.unavailable("read", error)),
        };
        let file: File = serde_json::from_str(&text)
            .map_err(|error| self.unavailable("read as a ledger", error))?;
        if file.format != FORMAT {
            let why = format!("its form is {}, this daemon reads {FORMAT}", file.format);
            return Err(self.unavailable("read as a ledger", why));
        }
        file.into_state()
            .map_err(|why| self.unavailable("read as a ledger", why))
    }

    fn save(&mut self, state: &LedgerState) -> Result<(), LedgerError> {
        let text = serde_json::to_vec(&File::of(state))
            .map_err(|error| self.unavailable("written", error))?;
        private::replace(&self.path, &text, self.to_disk)
            .map_err(|error| self.unavailable("written", error))
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct File {
    format: u32,
    cursor: ChangeSeq,
    #[serde(default)]
    intents: BTreeMap<SummonId, IntentForm>,
    #[serde(default)]
    attempts: BTreeMap<BeadId, BTreeMap<RuleId, u32>>,
    #[serde(default)]
    reactions: Vec<ReactionForm>,
    #[serde(default)]
    facts: Vec<FactForm>,
    #[serde(default)]
    expired: BTreeMap<BeadId, Timestamp>,
    #[serde(default)]
    handled: BTreeMap<SeatAddress, BTreeSet<ChangeSeq>>,
    #[serde(default)]
    mail_woken: BTreeMap<SeatAddress, ChangeSeq>,
    #[serde(default)]
    hops: BTreeMap<BeadId, u32>,
    #[serde(default)]
    closing: Vec<BeadId>,
    #[serde(default)]
    offered: BTreeMap<BeadId, CommitId>,
    #[serde(default)]
    stuck: BTreeMap<BeadId, StuckForm>,
    #[serde(default)]
    ending: BTreeMap<SeatAddress, Timestamp>,
    #[serde(default)]
    worktrees: BTreeMap<SeatAddress, WorktreeForm>,
    #[serde(default)]
    seated: BTreeMap<SeatAddress, SeatedForm>,
    #[serde(default)]
    unreachable: BTreeSet<ArenaName>,
    #[serde(default)]
    refused: BTreeMap<ArenaName, String>,
    #[serde(default)]
    ran: BTreeMap<SummonId, Option<Timestamp>>,
    #[serde(default)]
    started: BTreeMap<SummonId, StartedForm>,
    #[serde(default)]
    watched: BTreeMap<SeatAddress, WatchedForm>,
}

/// A seat the Slayer filled. The terminal of a seat taken by hand is
/// written out field by field: its form is the file's own. A seat the
/// daemon opened has none of the four, and a daemon from before it could
/// open one does not read such a file.
#[derive(Debug, Serialize, Deserialize)]
struct SeatedForm {
    id: SummonId,
    session: SessionId,
    arena: ArenaName,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    terminal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    instance: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    program: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    program_name: Option<String>,
    tracker: BeadId,
    since: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    choice: Option<ChoiceForm>,
}

/// What a session the daemon opened was asked to run as.
#[derive(Debug, Serialize, Deserialize)]
struct ChoiceForm {
    harness: String,
    yolo: bool,
    /// The Slayer talked with every session they opened before this was one.
    #[serde(default = "yes")]
    interactive: bool,
}

const fn yes() -> bool {
    true
}

impl SeatedForm {
    fn of(seated: Seated) -> Self {
        let (terminal, instance, program, program_name) = match seated.terminal {
            Some(terminal) => (
                Some(terminal.name),
                Some(terminal.instance),
                Some(terminal.program.pid),
                Some(terminal.program.name),
            ),
            None => (None, None, None, None),
        };
        Self {
            id: seated.id,
            session: seated.session,
            arena: seated.arena,
            terminal,
            instance,
            program,
            program_name,
            tracker: seated.tracker,
            since: seated.since,
            choice: seated.choice.map(|choice| ChoiceForm {
                harness: choice.harness,
                yolo: choice.yolo,
                interactive: choice.interactive,
            }),
        }
    }

    fn into_seated(self) -> Result<Seated, String> {
        let terminal = match (
            self.terminal,
            self.instance,
            self.program,
            self.program_name,
        ) {
            (None, None, None, None) => None,
            (Some(name), Some(instance), Some(pid), Some(program)) => Some(TerminalId {
                name,
                instance,
                program: Program { pid, name: program },
            }),
            // Neither a seat taken by hand nor one the daemon opened.
            _ => return Err(format!("the seat of {} names half a terminal", self.id)),
        };
        Ok(Seated {
            id: self.id,
            session: self.session,
            arena: self.arena,
            terminal,
            tracker: self.tracker,
            since: self.since,
            choice: self.choice.map(|choice| Choice {
                harness: choice.harness,
                yolo: choice.yolo,
                interactive: choice.interactive,
            }),
        })
    }
}

/// How a session was started. What is not known is left out.
#[derive(Debug, Serialize, Deserialize)]
struct StartedForm {
    at: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    harness: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    effort: Option<String>,
}

impl StartedForm {
    fn of(started: StartedAs) -> Self {
        let StartedAs {
            at,
            harness,
            model,
            effort,
        } = started;
        Self {
            at,
            harness,
            model,
            effort,
        }
    }

    fn into_started(self) -> StartedAs {
        StartedAs {
            at: self.at,
            harness: self.harness,
            model: self.model,
            effort: self.effort,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct WatchedForm {
    brief: Timestamp,
    looked: Timestamp,
    #[serde(default)]
    rest: Option<RestForm>,
    #[serde(default)]
    reminded: Option<Timestamp>,
    #[serde(default)]
    told: Option<ToldOfSilenceForm>,
}

#[derive(Debug, Serialize, Deserialize)]
struct RestForm {
    stamp: String,
    since: Timestamp,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "who", rename_all = "snake_case")]
enum ToldOfSilenceForm {
    Coordinator,
    Slayer { why: String },
}

#[derive(Debug, Serialize, Deserialize)]
struct StuckForm {
    reason: String,
    #[serde(default)]
    fault_since: Option<Timestamp>,
    #[serde(default)]
    told: bool,
    #[serde(default)]
    prompts: u32,
    #[serde(default)]
    woken_for: Option<ChangeSeq>,
}

#[derive(Debug, Serialize, Deserialize)]
struct WorktreeForm {
    #[serde(default)]
    until: Option<Timestamp>,
    #[serde(default)]
    told: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct IntentForm {
    bead: BeadId,
    reason: String,
    intended_at: Timestamp,
    #[serde(default)]
    starts: u32,
    #[serde(default)]
    fired_at: Option<Timestamp>,
    #[serde(default)]
    receipt: Option<ReceiptForm>,
    #[serde(default)]
    refused: Option<RefusedForm>,
    #[serde(default)]
    stalled: Option<StalledForm>,
    #[serde(default)]
    held: bool,
    #[serde(default)]
    at_cap: bool,
    #[serde(default)]
    pointer: Option<PointerForm>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ReceiptForm {
    session: SessionId,
    at: Timestamp,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum RefusedForm {
    OwnedByOther { owner: SeatAddress },
    Closed,
}

#[derive(Debug, Serialize, Deserialize)]
struct StalledForm {
    why: StallForm,
    since: Timestamp,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum StallForm {
    ReceiptOverdue,
    StartsSpent,
    NotDelivered,
    NoSeat,
}

#[derive(Debug, Serialize, Deserialize)]
struct PointerForm {
    since: Timestamp,
    typed: u32,
    #[serde(default)]
    last: Option<Timestamp>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ReactionForm {
    change: ChangeSeq,
    reaction: Reaction,
    reason: String,
    intended_at: Timestamp,
    #[serde(default)]
    deadline: Option<Timestamp>,
    #[serde(default)]
    told: bool,
    #[serde(default)]
    base: Option<CommitId>,
    #[serde(default)]
    unseen: Option<String>,
    #[serde(default)]
    failed: Option<String>,
}

/// A fact is written as the change it becomes: the core has one JSON form
/// for both.
#[derive(Debug, Serialize, Deserialize)]
struct FactForm {
    bead: BeadId,
    fact: ChangeKind,
    at: Timestamp,
    after: ChangeSeq,
}

/// The fact a kind of change stands for, when it is one the daemon
/// records from evidence.
fn fact_of(kind: ChangeKind) -> Result<Fact, String> {
    Ok(match kind {
        ChangeKind::SessionEnded { seat, end } => Fact::SessionEnded { seat, end },
        ChangeKind::GateVerdict {
            head,
            base,
            verdict,
            evidence,
        } => Fact::GateVerdict {
            head,
            base,
            verdict,
            evidence,
        },
        ChangeKind::LandingResult { result } => Fact::LandingResult { result },
        ChangeKind::LeaseExpired => Fact::LeaseExpired,
        ChangeKind::TimerFired => Fact::TimerFired,
        ChangeKind::BecameReady => Fact::BecameReady,
        other => return Err(format!("{} is no fact", other.name())),
    })
}

impl File {
    fn of(state: &LedgerState) -> Self {
        // Every field is named: one the core adds does not build here
        // until it has a place in the file.
        let LedgerState {
            cursor,
            intents,
            attempts,
            reactions,
            facts,
            expired,
            handled,
            mail_woken,
            hops,
            closing,
            offered,
            stuck,
            ending,
            worktrees,
            seated,
            unreachable,
            refused,
            ran,
            started,
            watched,
        } = state.clone();
        Self {
            format: FORMAT,
            cursor,
            intents: intents
                .into_iter()
                .map(|(id, intent)| (id, IntentForm::of(intent)))
                .collect(),
            attempts,
            reactions: reactions.into_iter().map(ReactionForm::of).collect(),
            facts: facts
                .into_iter()
                .map(|fact| FactForm {
                    bead: fact.bead,
                    fact: fact.fact.into(),
                    at: fact.at,
                    after: fact.after,
                })
                .collect(),
            expired,
            handled,
            mail_woken,
            hops,
            closing,
            offered,
            stuck: (stuck.into_iter())
                .map(|(bead, stuck)| (bead, StuckForm::of(stuck)))
                .collect(),
            ending,
            worktrees: (worktrees.into_iter())
                .map(|(seat, KeptWorktree { until, told })| (seat, WorktreeForm { until, told }))
                .collect(),
            seated: (seated.into_iter())
                .map(|(seat, seated)| (seat, SeatedForm::of(seated)))
                .collect(),
            unreachable,
            refused,
            ran,
            started: (started.into_iter())
                .map(|(id, started)| (id, StartedForm::of(started)))
                .collect(),
            watched: (watched.into_iter())
                .map(|(seat, watched)| (seat, WatchedForm::of(watched)))
                .collect(),
        }
    }

    fn into_state(self) -> Result<LedgerState, String> {
        let mut facts = Vec::new();
        for fact in self.facts {
            facts.push(FactIntent {
                bead: fact.bead,
                fact: fact_of(fact.fact)?,
                at: fact.at,
                after: fact.after,
            });
        }
        let mut seated = BTreeMap::new();
        for (seat, form) in self.seated {
            seated.insert(seat, form.into_seated()?);
        }
        Ok(LedgerState {
            cursor: self.cursor,
            intents: self
                .intents
                .into_iter()
                .map(|(id, intent)| (id, intent.into_intent()))
                .collect(),
            attempts: self.attempts,
            reactions: self
                .reactions
                .into_iter()
                .map(ReactionForm::into_reaction)
                .collect(),
            facts,
            expired: self.expired,
            handled: self.handled,
            mail_woken: self.mail_woken,
            hops: self.hops,
            closing: self.closing,
            offered: self.offered,
            stuck: (self.stuck.into_iter())
                .map(|(bead, form)| (bead, form.into_stuck()))
                .collect(),
            ending: self.ending,
            worktrees: (self.worktrees.into_iter())
                .map(|(seat, WorktreeForm { until, told })| (seat, KeptWorktree { until, told }))
                .collect(),
            seated,
            unreachable: self.unreachable,
            refused: self.refused,
            ran: self.ran,
            started: (self.started.into_iter())
                .map(|(id, form)| (id, form.into_started()))
                .collect(),
            watched: (self.watched.into_iter())
                .map(|(seat, form)| (seat, form.into_watched()))
                .collect(),
        })
    }
}

impl StuckForm {
    fn of(stuck: Stuck) -> Self {
        let Stuck {
            reason,
            fault_since,
            told,
            prompts,
            woken_for,
        } = stuck;
        Self {
            reason,
            fault_since,
            told,
            prompts,
            woken_for,
        }
    }

    fn into_stuck(self) -> Stuck {
        Stuck {
            reason: self.reason,
            fault_since: self.fault_since,
            told: self.told,
            prompts: self.prompts,
            woken_for: self.woken_for,
        }
    }
}

impl WatchedForm {
    fn of(watched: Watched) -> Self {
        let Watched {
            brief,
            looked,
            rest,
            reminded,
            told,
        } = watched;
        Self {
            brief,
            looked,
            rest: rest.map(|Rest { stamp, since }| RestForm { stamp, since }),
            reminded,
            told: told.map(|told| match told {
                ToldOfSilence::Coordinator => ToldOfSilenceForm::Coordinator,
                ToldOfSilence::Slayer { why } => ToldOfSilenceForm::Slayer { why },
            }),
        }
    }

    fn into_watched(self) -> Watched {
        Watched {
            brief: self.brief,
            looked: self.looked,
            rest: self
                .rest
                .map(|RestForm { stamp, since }| Rest { stamp, since }),
            reminded: self.reminded,
            told: self.told.map(|told| match told {
                ToldOfSilenceForm::Coordinator => ToldOfSilence::Coordinator,
                ToldOfSilenceForm::Slayer { why } => ToldOfSilence::Slayer { why },
            }),
        }
    }
}

impl IntentForm {
    fn of(intent: Intent) -> Self {
        let Intent {
            bead,
            reason,
            intended_at,
            starts,
            fired_at,
            receipt,
            refused,
            stalled,
            held,
            at_cap,
            pointer,
        } = intent;
        Self {
            bead,
            reason,
            intended_at,
            starts,
            fired_at,
            receipt: receipt.map(|Receipt { session, at }| ReceiptForm { session, at }),
            refused: refused.map(|refused| match refused {
                Refused::OwnedByOther { owner } => RefusedForm::OwnedByOther { owner },
                Refused::Closed => RefusedForm::Closed,
            }),
            stalled: stalled.map(|Stalled { why, since }| StalledForm {
                why: match why {
                    Stall::ReceiptOverdue => StallForm::ReceiptOverdue,
                    Stall::StartsSpent => StallForm::StartsSpent,
                    Stall::NotDelivered => StallForm::NotDelivered,
                    Stall::NoSeat => StallForm::NoSeat,
                },
                since,
            }),
            held,
            at_cap,
            pointer: pointer.map(|Pointer { since, typed, last }| PointerForm {
                since,
                typed,
                last,
            }),
        }
    }

    fn into_intent(self) -> Intent {
        Intent {
            bead: self.bead,
            reason: self.reason,
            intended_at: self.intended_at,
            starts: self.starts,
            fired_at: self.fired_at,
            receipt: self.receipt.map(|receipt| Receipt {
                session: receipt.session,
                at: receipt.at,
            }),
            refused: self.refused.map(|refused| match refused {
                RefusedForm::OwnedByOther { owner } => Refused::OwnedByOther { owner },
                RefusedForm::Closed => Refused::Closed,
            }),
            stalled: self.stalled.map(|stalled| Stalled {
                why: match stalled.why {
                    StallForm::ReceiptOverdue => Stall::ReceiptOverdue,
                    StallForm::StartsSpent => Stall::StartsSpent,
                    StallForm::NotDelivered => Stall::NotDelivered,
                    StallForm::NoSeat => Stall::NoSeat,
                },
                since: stalled.since,
            }),
            held: self.held,
            at_cap: self.at_cap,
            pointer: self.pointer.map(|pointer| Pointer {
                since: pointer.since,
                typed: pointer.typed,
                last: pointer.last,
            }),
        }
    }
}

impl ReactionForm {
    fn of(reaction: ReactionIntent) -> Self {
        let ReactionIntent {
            change,
            reaction,
            reason,
            intended_at,
            deadline,
            told,
            base,
            unseen,
            failed,
        } = reaction;
        Self {
            change,
            reaction,
            reason,
            intended_at,
            deadline,
            told,
            base,
            unseen,
            failed,
        }
    }

    fn into_reaction(self) -> ReactionIntent {
        ReactionIntent {
            change: self.change,
            reaction: self.reaction,
            reason: self.reason,
            intended_at: self.intended_at,
            deadline: self.deadline,
            told: self.told,
            base: self.base,
            unseen: self.unseen,
            failed: self.failed,
        }
    }
}
