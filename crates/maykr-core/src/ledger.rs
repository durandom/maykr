//! The Ledger facade: the daemon's own durable state, and what it holds.
//!
//! Work lives in the work store and code on the forge. The ledger holds only
//! what the daemon must not forget between two of its own steps: how far it
//! has read the changes, which summons it intends, and how often it tried.

use std::collections::{BTreeMap, BTreeSet};

use thiserror::Error;

use crate::harness::Choice;
use crate::{
    ArenaName, BeadId, ChangeSeq, CommitId, Fact, Reaction, RuleId, SeatAddress, SessionId,
    SummonId, TerminalId, Timestamp,
};

/// Everything the ledger holds. It is read and saved as a whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerState {
    /// The number of the last change the daemon has dealt with. Every intent
    /// that follows from a change up to this number is in `intents`.
    pub cursor: ChangeSeq,
    /// The summons the daemon intends or has carried out, by their id.
    pub intents: BTreeMap<SummonId, Intent>,
    /// How often each rule has given a reaction, per bead. This is what a
    /// bound is counted against.
    pub attempts: BTreeMap<BeadId, BTreeMap<RuleId, u32>>,
    /// The reactions that are not summons and are not carried out yet, in
    /// the order of their changes. Like the intents they are saved with the
    /// cursor, so a daemon that dies after the save still has them.
    pub reactions: Vec<ReactionIntent>,
    /// The facts the daemon found and has not yet recorded on their bead,
    /// oldest first. A fact is put here in the same save as what it follows
    /// from, so it is neither lost nor found twice.
    pub facts: Vec<FactIntent>,
    /// The leases the daemon has recorded as run out: per bead, the end of
    /// the lease the fact was recorded for. A lease is recorded once.
    pub expired: BTreeMap<BeadId, Timestamp>,
    /// The mail each seat has handled: the numbers of the changes that
    /// added the comments. Mail that is not here waits in the seat's inbox.
    pub handled: BTreeMap<SeatAddress, BTreeSet<ChangeSeq>>,
    /// Per seat, the newest mail it had not handled when the daemon last
    /// woke it for its mail. A seat is woken once for the same mail.
    pub mail_woken: BTreeMap<SeatAddress, ChangeSeq>,
    /// How many addressed comments by agents followed one another on a
    /// bead, with nothing new from the Slayer or from evidence in between.
    pub hops: BTreeMap<BeadId, u32>,
    /// The beads the daemon is to close, on evidence: one that landed, or
    /// one that was reported done and has nothing to land. A bead is put
    /// here in the same save as what it follows from.
    pub closing: Vec<BeadId>,
    /// The head each bead was last reported done with, while it has neither
    /// landed nor been given up. The daemon does not close such a bead on a
    /// report that names no head.
    pub offered: BTreeMap<BeadId, CommitId>,
    /// The beads whose head the gate cannot start on, with what stands in
    /// the way and who was woken for it. A bead leaves when the gate starts.
    pub stuck: BTreeMap<BeadId, Stuck>,
    /// The seats whose session has reported and whose program is still to
    /// be stopped, with the time of the report. It is put here in the same
    /// save as the end of the session, and leaves when no session runs for
    /// the seat any more. Until then the seat gets no other session.
    pub ending: BTreeMap<SeatAddress, Timestamp>,
    /// The seats of beads that may have a worktree in their Arena. A seat is
    /// put here in the same save as the start that makes one, and leaves
    /// when the worktree was removed.
    pub worktrees: BTreeMap<SeatAddress, KeptWorktree>,
    /// The seats the Slayer filled with a session he sits at: one he took
    /// by hand, with the terminal that holds it, or one the daemon opened
    /// for him. Such a seat gets no other session, its summons are typed
    /// into that one, and it leaves when the Slayer gives it back or the
    /// session is gone.
    pub seated: BTreeMap<SeatAddress, Seated>,
    /// The Arenas the last tick could not ask. A view that asks no Arena
    /// itself says by this what it does not know.
    pub unreachable: BTreeSet<ArenaName>,
    /// The Arenas that were asked at the last tick and would not say which
    /// sessions they have, each with the reason it gave. Such an Arena is
    /// not away: something there has to be put right.
    pub refused: BTreeMap<ArenaName, String>,
    /// The sessions the daemon started, or saw running, and has neither
    /// stopped nor seen end. With each, since when its Arena has nothing
    /// under its id; `None` as long as it is there.
    ///
    /// One that is gone so, without a stop of the daemon's, need not be
    /// over: a mux may keep a terminal that a person closed, with its
    /// program at work, and name it to nobody. So its seat gets no other
    /// session until that time is over.
    pub ran: BTreeMap<SummonId, Option<Timestamp>>,
    /// How each session was started that its Arena still has. It is put here
    /// in the same save that comes before the start: once a program runs,
    /// nothing else can say what it was started as, for the configuration
    /// may be another one by then. A session from before the ledger kept
    /// this is not in it.
    pub started: BTreeMap<SummonId, StartedAs>,
    /// What the daemon saw of the running sessions that fetched a brief, by
    /// their seat. By it a session is found that stopped without a report.
    pub watched: BTreeMap<SeatAddress, Watched>,
}

/// How the daemon started a session. What is `None` the daemon did not
/// decide, or does not know: it is never filled in later.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartedAs {
    pub at: Timestamp,
    /// The harness, by the name of its adapter.
    pub harness: Option<String>,
    /// The model, as the harness names it. `None`: the harness chose.
    pub model: Option<String>,
    /// How hard the model thinks, in the word of the harness. `None`: the
    /// configuration of the harness does not say.
    pub effort: Option<String>,
}

/// Why the gate cannot start on the head of a bead, and what the daemon did
/// about it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stuck {
    /// What the gate, or the forge that was asked for the base, said last.
    pub reason: String,
    /// Since when it is a fault nobody at the seat can mend. `None`: the
    /// head is not there.
    pub fault_since: Option<Timestamp>,
    /// The coordinating role was woken for that fault.
    pub told: bool,
    /// How often the owner of the bead was woken since a head of it last
    /// arrived.
    pub prompts: u32,
    /// The report somebody was last woken for, by the number of its change:
    /// nobody is woken twice for one report.
    pub woken_for: Option<ChangeSeq>,
}

/// A seat the Slayer filled, and what fills it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seated {
    /// The id the session is listed under and its token is bound to. No
    /// rule gave it: the daemon made it up when the seat was filled, from
    /// its cursor, the rule name `BY_HAND` or `OPENED`, and the seat.
    pub id: SummonId,
    /// What the daemon calls the session.
    pub session: SessionId,
    /// The Arena the session is in.
    pub arena: ArenaName,
    /// The terminal that holds the seat, when the Slayer opened it himself
    /// and took the seat by hand. `None`: the daemon opened the session,
    /// and the mux lists it as it lists every session the daemon started.
    pub terminal: Option<TerminalId>,
    /// The tracker bead of the Project: the bead the session is listed
    /// with, since it was woken for none.
    pub tracker: BeadId,
    /// When the seat was filled.
    pub since: Timestamp,
    /// What the Slayer chose for a session the daemon opened: once it runs,
    /// nothing else can say what it was asked to run as. `None`: the seat
    /// was taken by hand, or it was filled by a daemon that did not keep it.
    pub choice: Option<Choice>,
}

/// The rule name in the id of a session the Slayer opened by hand. No rule
/// of a rule set gives a summon under it.
pub const BY_HAND: &str = "by-hand";

/// The rule name in the id of a session the daemon opened for the Slayer.
/// No rule of a rule set gives a summon under it.
pub const OPENED: &str = "opened";

/// What the daemon saw of one running session, and what it did about its
/// silence. Each step is taken once per brief.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Watched {
    /// When the session fetched the brief it works on, the last one. With
    /// another brief everything here begins anew.
    pub brief: Timestamp,
    /// When the daemon looked last.
    pub looked: Timestamp,
    /// What it saw then. `None`: the program worked, nobody could tell, or
    /// the watch rested.
    pub rest: Option<Rest>,
    /// When the session was reminded to report. It is saved before the
    /// reminder is typed, so a daemon that died in between types none.
    pub reminded: Option<Timestamp>,
    /// Who was told that it is silent.
    pub told: Option<ToldOfSilence>,
}

/// A program says that it does not work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rest {
    /// Which statement of the program that is (`Told::stamp`).
    pub stamp: String,
    /// When the daemon saw this very statement first.
    pub since: Timestamp,
}

/// Who was told of a silent session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToldOfSilence {
    /// The coordinating role, by the fact `timer_fired` on the bead.
    Coordinator,
    /// The Slayer, by a notice, because of this.
    Slayer { why: String },
}

/// What the daemon knows of a worktree it is to remove one day.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeptWorktree {
    /// Until when it is kept for a person to look at. `None`: its seat may
    /// still work in it.
    pub until: Option<Timestamp>,
    /// The Slayer was told that it cannot be removed.
    pub told: bool,
}

impl Default for LedgerState {
    /// Nothing read, nothing intended, nothing tried.
    fn default() -> Self {
        Self {
            cursor: ChangeSeq(0),
            intents: BTreeMap::new(),
            attempts: BTreeMap::new(),
            reactions: Vec::new(),
            facts: Vec::new(),
            expired: BTreeMap::new(),
            handled: BTreeMap::new(),
            mail_woken: BTreeMap::new(),
            hops: BTreeMap::new(),
            closing: Vec::new(),
            offered: BTreeMap::new(),
            stuck: BTreeMap::new(),
            ending: BTreeMap::new(),
            worktrees: BTreeMap::new(),
            seated: BTreeMap::new(),
            unreachable: BTreeSet::new(),
            refused: BTreeMap::new(),
            ran: BTreeMap::new(),
            started: BTreeMap::new(),
            watched: BTreeMap::new(),
        }
    }
}

impl LedgerState {
    /// The seat a session fills that the Slayer sits at, if it is one: he
    /// took the seat by hand, or the daemon opened the session for him.
    pub fn seat_taken_by(&self, session: &SessionId) -> Option<&SeatAddress> {
        let taken = self.seated.iter();
        let mut theirs = taken.filter(|(_, seated)| seated.session == *session);
        theirs.next().map(|(seat, _)| seat)
    }

    /// Whether a bead was reported done with another head than this one
    /// since: this one is not what is to land.
    pub fn replaced(&self, bead: &BeadId, head: &CommitId) -> bool {
        self.offered.get(bead).is_some_and(|latest| latest != head)
    }
}

/// A fact the daemon found from evidence and intends to record on a bead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactIntent {
    pub bead: BeadId,
    pub fact: Fact,
    /// When it was found: the time the change is stamped with.
    pub at: Timestamp,
    /// The cursor when it was found. The change that records the fact has a
    /// higher number, so whoever goes on after a crash looks for it there
    /// before recording it again.
    pub after: ChangeSeq,
}

/// A reaction that is not a summon, as the daemon intends it: run the gate,
/// land, stop a session, notify the Slayer. It is taken from the ledger when
/// it is carried out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReactionIntent {
    /// The number of the change it follows from.
    pub change: ChangeSeq,
    pub reaction: Reaction,
    /// Why, in plain words: the rule that gave it or what the daemon found.
    /// It is the text of a notice.
    pub reason: String,
    pub intended_at: Timestamp,
    /// Until when the daemon waits before it goes on with the reaction by
    /// force: set when the daemon first looked at a session that is to
    /// stop, and at that time the session is stopped, whether it could be
    /// told or not. Unset as long as nothing was done.
    pub deadline: Option<Timestamp>,
    /// The session was told to stop. It is told once. Of a landing: who is
    /// to land knows that it may, by the last answer or by a summon.
    pub told: bool,
    /// The base the reaction is carried out on, once the daemon has asked
    /// for it: the base a gate run was started on, or the base a head may
    /// land on. It is saved before the run is started or the landing is
    /// allowed, so whoever goes on after a crash asks about the same run
    /// and the same landing.
    pub base: Option<CommitId>,
    /// Of a landing: why the remote could not be asked at the last look.
    pub unseen: Option<String>,
    /// Of a landing: what was said when it was last tried and did not go
    /// through.
    pub failed: Option<String>,
}

impl ReactionIntent {
    /// A reaction nothing has been done about yet.
    pub fn new(
        change: ChangeSeq,
        reaction: Reaction,
        reason: impl Into<String>,
        at: Timestamp,
    ) -> Self {
        Self {
            change,
            reaction,
            reason: reason.into(),
            intended_at: at,
            deadline: None,
            told: false,
            base: None,
            unseen: None,
            failed: None,
        }
    }
}

/// One summon the daemon intends: written before anything is started. The
/// seat it wakes is that of its id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Intent {
    /// The bead of the change that led to it.
    pub bead: BeadId,
    /// Why the seat is woken: the reason of the rule. It goes into the brief.
    pub reason: String,
    pub intended_at: Timestamp,
    /// How often a session was started for it. A start is counted before
    /// it is made, so a daemon that died in between has counted one that
    /// did not happen: the number is never too low.
    pub starts: u32,
    /// When it was last carried out: a session started under its id, or the
    /// running session of its seat pointed to it. `None`: nothing was done
    /// yet, it is pending.
    pub fired_at: Option<Timestamp>,
    /// The receipt: a session fetched the brief.
    pub receipt: Option<Receipt>,
    /// The brief was refused for good and the session told to end.
    pub refused: Option<Refused>,
    /// A notice-worthy state the daemon found and has reported once.
    pub stalled: Option<Stalled>,
    /// A hold stood in its way: when the rule gave it, or when it was to be
    /// carried out. It is kept, not lost. Before it is carried out after
    /// the hold, the daemon asks whether it is still wanted.
    pub held: bool,
    /// As many sessions ran as the cap allows when it was last to be
    /// carried out: it waits for one of them to end.
    pub at_cap: bool,
    /// The pointer to it, when its seat had a running session to type it
    /// into. `None`: there was no such session, or nothing was tried yet.
    pub pointer: Option<Pointer>,
}

impl Intent {
    /// An intent nothing has been done about yet.
    pub fn new(bead: BeadId, reason: impl Into<String>, at: Timestamp) -> Self {
        Self {
            bead,
            reason: reason.into(),
            intended_at: at,
            starts: 0,
            fired_at: None,
            receipt: None,
            refused: None,
            stalled: None,
            held: false,
            at_cap: false,
            pointer: None,
        }
    }

    /// Nothing is left to do about it: the brief was fetched or refused.
    pub fn is_settled(&self) -> bool {
        self.receipt.is_some() || self.refused.is_some()
    }
}

/// What the daemon did to point the running session of a seat to a summon.
///
/// It is written before the pointer is typed, as a start is counted before
/// it is made. A daemon that died in between has counted a typing that did
/// not happen: the pointer then stands as typed and is typed again when it
/// has gone unanswered for its time, so it is never lost, and never typed
/// twice in a row because nobody knew.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pointer {
    /// When the daemon first set out to type it. A pointer that cannot be
    /// typed is notice-worthy when it has waited too long since then.
    pub since: Timestamp,
    /// How often it was typed. Never too low.
    pub typed: u32,
    /// When it was typed last.
    pub last: Option<Timestamp>,
}

/// The receipt of a summon: which session fetched the brief first, and when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Receipt {
    pub session: SessionId,
    pub at: Timestamp,
}

/// Why a brief was refused for good.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// The bead the seat would claim has another owner.
    OwnedByOther { owner: SeatAddress },
    /// The bead the seat would claim is closed.
    Closed,
}

/// A notice-worthy state of an intent, and since when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stalled {
    pub why: Stall,
    pub since: Timestamp,
}

/// What is notice-worthy about an intent that is not settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stall {
    /// A session runs for it and has not fetched the brief in time.
    ReceiptOverdue,
    /// A session was started for it as often as allowed and none fetched the
    /// brief.
    StartsSpent,
    /// The session of its seat runs, and the pointer could not be typed
    /// into it for too long: the session is blocked, shows a dialog, holds
    /// a draft, or nobody can tell.
    NotDelivered,
    /// Nobody can fill its seat as the daemon is configured now: the role is
    /// gone since the summon was put down, or has other seats.
    NoSeat,
}

/// Why the ledger did not do what it was asked.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LedgerError {
    /// The ledger could not be read or written. A save that fails has
    /// changed nothing.
    #[error("the ledger is not available: {reason}")]
    Unavailable { reason: String },
}

/// The Ledger facade: the daemon's durable state.
///
/// Its one essential property: a save is one atomic step. The cursor and the
/// intents that follow from the changes up to it are in one state, so they
/// are saved together or not at all. A daemon that dies between reading a
/// change and starting a session finds either the old cursor (and reads the
/// change again) or the new one with the intent beside it; never a cursor
/// past a change whose intent is lost.
pub trait Ledger {
    /// The state as it was last saved. A ledger nothing was saved to gives
    /// the default: cursor 0, no intents, no attempts.
    fn load(&self) -> Result<LedgerState, LedgerError>;

    /// Puts `state` in place of what the ledger held, all of it or nothing.
    fn save(&mut self, state: &LedgerState) -> Result<(), LedgerError>;
}
