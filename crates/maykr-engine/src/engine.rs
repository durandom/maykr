//! The engine and its pump: from a change to a session.

use std::collections::BTreeSet;
use std::time::Duration;

use maykr_core::rule::{Outcome, Precondition, RuleOutcome, RuleSet, SeatScope, WhyNot};
use maykr_core::steering::{Guarded, STEER_HOLD};
use maykr_core::{
    Actor, ArenaName, Bead, BeadError, BeadId, BeadState, BeadStore, Change, ChangeKind,
    ChangeName, ChangeSeq, EndName, Forge, Gate, InboxKind, Intent, KeptWorktree, LaunchSpec,
    Ledger, LedgerError, LedgerState, Mux, MuxError, Pointer, Reaction, ReactionIntent,
    SeatAddress, Sent, Session, SessionEnd, SessionId, SessionState, Stall, Stalled, Started,
    StartedAs, SummonId, Timestamp, tier,
};
use thiserror::Error;

use crate::brief::hold;
use crate::deliver::{Due, How, NotTyped, decide, due, pointer_in, waited_out, works};
use crate::hidden::may_run_on;
use crate::hold::HOLD_REASON;
use crate::pace::{Pacing, Stage};
use crate::post::{WHAT_TO_DO, post_command};
use crate::step::{NoSeat, Pending, Step, Undeliverable, Withdrawn};
use crate::{Config, ConfigError, RoleConfig};

/// The daemon's core for one Project. See the crate.
#[derive(Debug)]
pub struct Engine<S, M, L, G, F> {
    pub(crate) store: Guarded<S>,
    pub(crate) mux: M,
    pub(crate) ledger: L,
    pub(crate) gate: G,
    pub(crate) forge: F,
    pub(crate) rules: RuleSet,
    pub(crate) config: Config,
    pub(crate) pacing: Pacing,
    /// By how much the clock ran ahead since the last tick (`hidden`).
    pub(crate) ahead: Duration,
}

/// Why an entry point did nothing at all. The ledger is as it was.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum EngineError {
    #[error(transparent)]
    Store(#[from] BeadError),
    #[error(transparent)]
    Ledger(#[from] LedgerError),
    /// The ledger knows no receipt of this session: it fetched no brief, or
    /// its work has ended already.
    #[error("no session {session} is in work")]
    NoSession { session: SessionId },
    /// No session can be started for the seat a post is addressed to, so
    /// nobody would ever read it; or for the seat a session waits for, so
    /// nobody would ever end the wait.
    #[error("there is no seat {seat}")]
    NoSuchSeat { seat: SeatAddress, why: NoSeat },
    /// A session reported that it waits for its own seat or its own bead.
    /// That wait would never end.
    #[error("{seat} cannot wait for itself: name the bead or the seat it needs")]
    WaitsForItself { seat: SeatAddress },
    /// A post without a subject goes on the tracker bead of the Project,
    /// and the work store holds none.
    #[error("the Project has no tracker bead to put a post without a subject on")]
    NoTracker,
    /// No comment of that number is addressed to the seat, or there is no
    /// comment of that number at all.
    #[error("there is no mail {mail}")]
    NoSuchMail { mail: ChangeSeq },
    /// The comment was written by the daemon: there is nobody to reply to.
    #[error("the comment {mail} has no author to reply to")]
    NoAuthor { mail: ChangeSeq },
    /// Only a decision is answered.
    #[error("bead {bead} is not a decision")]
    NotADecision { bead: BeadId },
    /// An answer is an option, a text or both.
    #[error("the answer to {bead} names no option and has no text")]
    NoAnswer { bead: BeadId },
    #[error("the decision {bead} has no option {option:?}")]
    NoSuchOption { bead: BeadId, option: String },
    /// The decision is closed, with another answer or with none.
    #[error("the decision {bead} is closed")]
    Answered { bead: BeadId },
    /// What the Slayer decided is written down by the seat they said it to:
    /// the one that asked, or that of the coordinating role.
    #[error(
        "{seat} did not ask {bead}: who asked and the coordinating role write down what was decided"
    )]
    NotAsked { bead: BeadId, seat: SeatAddress },
    /// A decision is asked for, with its options; it is not a note.
    #[error("a decision is asked for, not notified")]
    NotANote,
    #[error("only the Slayer dismisses; {actor} may not")]
    NotSlayer { actor: Actor },
    /// A landing is asked for by the seat of the coordinating role or by
    /// the Slayer, and by nobody else.
    #[error("only the coordinating role and the Slayer ask for a landing; {actor} may not")]
    NotCoordinator { actor: Actor },
    /// The latest verdict of the gate on the bead is not green, or there
    /// is none: nothing can land.
    #[error("bead {bead} has no green verdict to land on")]
    NoGreenVerdict { bead: BeadId },
}

/// What a pump did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pumped {
    /// How far the changes are dealt with now.
    pub cursor: ChangeSeq,
    /// The summons the changes led to, in the order of the changes, each
    /// with what was done about it. Every one of them is in the ledger.
    pub summons: Vec<(SummonId, Step)>,
    /// The reactions that are not summons, each with the number of its
    /// change, as the rules gave them. Every one of them is in the ledger
    /// too, saved with the cursor.
    pub reactions: Vec<(ChangeSeq, Reaction)>,
    /// The summons no session can be started for.
    pub undeliverable: Vec<Undeliverable>,
    /// The cursor and the intents were saved, then a later save failed and
    /// the engine stopped there. What it had done by then stands; the next
    /// tick finds it and takes up the intents that are left.
    pub not_saved: Option<LedgerError>,
}

/// A time `by` after `at`.
pub(crate) fn later(at: Timestamp, by: Duration) -> Timestamp {
    let by = u64::try_from(by.as_millis()).unwrap_or(u64::MAX);
    Timestamp::from_unix_millis(at.unix_millis().saturating_add(by))
}

/// Puts a notice for the Slayer about a bead into the state, and gives the
/// reaction it is. Read twice, a change gives it twice, and the Inbox has it
/// once: `put_note` knows a note by its words.
pub(crate) fn tell(
    state: &mut LedgerState,
    change: ChangeSeq,
    bead: &BeadId,
    told: String,
    now: Timestamp,
) -> Reaction {
    let notice = Reaction::NotifySlayer {
        bead: bead.clone(),
        kind: InboxKind::Notice,
    };
    let intent = ReactionIntent::new(change, notice.clone(), told, now);
    state.reactions.push(intent);
    notice
}

impl<S: BeadStore, M: Mux, L: Ledger, G: Gate, F: Forge> Engine<S, M, L, G, F> {
    /// An engine over a guarded work store, a mux, a ledger, a gate and a
    /// forge. It holds nothing else: built anew over the same five, it goes
    /// on where the last one stopped.
    pub fn new(
        store: Guarded<S>,
        mux: M,
        ledger: L,
        (gate, forge): (G, F),
        rules: RuleSet,
        config: Config,
    ) -> Result<Self, ConfigError> {
        config.check()?;
        Ok(Self {
            store,
            mux,
            ledger,
            gate,
            forge,
            rules,
            config,
            pacing: Pacing::default(),
            ahead: Duration::ZERO,
        })
    }

    /// The work store, behind its guard, for reading.
    pub fn store(&self) -> &Guarded<S> {
        &self.store
    }

    /// The work store, behind its guard, for the writes of others: the
    /// guard says what each actor may write.
    pub fn store_mut(&mut self) -> &mut Guarded<S> {
        &mut self.store
    }

    /// Deals with the changes after the cursor.
    ///
    /// Each change is matched against the rules, with go, hold and readiness
    /// as they are now and the attempts from the ledger. One thing is
    /// written to the work store before that: the claim of an owner whose
    /// bead was handed to another seat is released. Every summon that
    /// comes out becomes an intent under its id, every other reaction a
    /// reaction intent. The cursor, the intents, the reactions and the
    /// attempts are then saved in one step, and only after that is
    /// anything started. When that save fails, nothing was started and the
    /// next pump reads the same changes and computes the same ids. After
    /// the summons the other reactions are carried out: a notice goes into
    /// the Inbox, a session on a held bead is told to checkpoint and stop.
    /// What is left over, the tick takes up.
    ///
    /// When its time is over (`paced`), the changes that are left stay
    /// behind the cursor for the next pump, and what is not started yet for
    /// the tick.
    pub fn pump(&mut self, now: Timestamp) -> Result<Pumped, EngineError> {
        self.pace_changes();
        let mut state = self.ledger.load()?;
        let changes = self.store.changes_since(state.cursor)?;
        let mut pumped = Pumped {
            cursor: state.cursor,
            summons: Vec::new(),
            reactions: Vec::new(),
            undeliverable: Vec::new(),
            not_saved: None,
        };
        if changes.is_empty() {
            return Ok(pumped);
        }

        let mut new = Vec::new();
        for change in &changes {
            if self.enough(Stage::Endings, String::new) {
                break;
            }
            let mut bead = self.store.show(&change.bead)?;
            // The Slayer or the coordinating role hands an owned bead to
            // another seat: the ownership ends here, before the rules are
            // asked, so the new seat can be woken and claim. Read again
            // after a crash, the bead has no owner and nothing is released.
            if let ChangeKind::Assigned { seat } = &change.what
                && bead.assigned.as_ref() == Some(seat)
                && let Some(owner) = &bead.owner
                && owner.seat != *seat
                && self.may_reassign(&change.actor)
            {
                let daemon = Actor::Daemon;
                (self.store).release(&daemon, &bead.id, owner.claim, now)?;
                bead = self.store.show(&change.bead)?;
            }
            // What the Slayer does to a bead is fresh intent: the rules
            // get their attempts on it anew.
            if change.actor == Actor::Slayer {
                state.attempts.remove(&change.bead);
            }
            // A session that ended with a report breaks a chain of crashes:
            // the rules for a crash get their attempts on the bead anew.
            if let ChangeKind::SessionEnded {
                end: SessionEnd::Reported { .. },
                ..
            } = &change.what
                && change.actor == Actor::Daemon
                && let Some(attempts) = state.attempts.get_mut(&change.bead)
            {
                for rule in self.rules.rules() {
                    let on = &rule.on;
                    if on.change == ChangeName::SessionEnded && on.end == Some(EndName::Crashed) {
                        attempts.remove(&rule.id);
                    }
                }
            }
            // The seat of a bead that closed has nothing left to be woken
            // for: its summons are finished, started or not.
            if change.what == ChangeKind::Closed && bead.state == BeadState::Closed {
                self.tell_of_unread(&mut state, change, now)?;
                let of_bead = |id: &SummonId| id.seat().bead.as_ref() == Some(&bead.id);
                state.intents.retain(|id, _| !of_bead(id));
                // And what waited for it may wait no longer.
                self.readied(&mut state, change, &changes, now)?;
            }
            // The gate ran again for a head that was green already,
            // because the base had moved before its landing: the landing
            // is asked for, and who is to land is woken when it may.
            if change.actor == Actor::Daemon && self.green_again(&state, change)? {
                state.cursor = change.seq;
                continue;
            }
            if !self.hop(&mut state, change, now, &mut pumped) {
                self.react(&mut state, change, &bead, now, &mut pumped, &mut new)?;
                self.spread(&mut state, change, now, &mut pumped, &mut new)?;
                self.readied_by_go(&mut state, change, &changes, now)?;
            }
            state.cursor = change.seq;
        }

        // The one atomic step. Nothing is started before it.
        self.ledger.save(&state)?;
        pumped.cursor = state.cursor;

        for id in new {
            // Settled before, or finished by a later change of this pump.
            if state.intents.get(&id).is_none_or(Intent::is_settled) {
                continue;
            }
            if self.enough(Stage::Summons, String::new) {
                break;
            }
            match self.fire(&mut state, &id, now) {
                Ok(step) => pumped.summons.push((id, step)),
                Err(error) => {
                    pumped.not_saved = Some(error);
                    return Ok(pumped);
                }
            }
        }
        // And the other reactions, as far as the engine carries them out.
        pumped.not_saved = self.carry_on(&mut state, now).err();
        Ok(pumped)
    }

    /// Matches one change against the rules, for one bead, and puts what
    /// comes out into the state: a summon as an intent under its id, every
    /// other reaction as a reaction intent. Nothing is carried out here.
    pub(crate) fn react(
        &mut self,
        state: &mut LedgerState,
        change: &Change,
        bead: &Bead,
        now: Timestamp,
        pumped: &mut Pumped,
        new: &mut Vec<SummonId>,
    ) -> Result<(), BeadError> {
        let steering = self.store.steering();
        let project = self.config.project.clone();
        let mut context = steering.match_context(&self.store, project, &bead.id)?;
        if let Some(attempts) = state.attempts.get(&bead.id) {
            context.attempts = attempts.clone();
        }
        let explanation = self.rules.explain(change, bead, &context);
        // Hold always wins, and what it stops is kept, not lost: what the
        // rules would give without the hold is saved all the same, and the
        // hold is asked again when it is to be carried out. A rule that
        // asks for "no hold" itself wants nothing under one.
        // The clearing of a hold is not kept under another hold: when that
        // one is cleared, the owners below are woken for it anyway.
        let clearing = change.actor == Actor::Slayer
            && matches!(&change.what, ChangeKind::LabelRemoved { label } if label == STEER_HOLD);
        let free = (context.hold && !clearing).then(|| {
            let mut free = context.clone();
            free.hold = false;
            self.rules.explain(change, bead, &free)
        });
        let mut outcomes: Vec<(RuleOutcome, bool)> = Vec::new();
        for (at, held) in explanation.rules.iter().enumerate() {
            let rule = self.rules.rules().get(at);
            let asks = rule.is_some_and(|rule| rule.require.contains(&Precondition::NoHold));
            let stopped = held.outcome == Outcome::NotFired(WhyNot::Hold) && !asks;
            let kept = free.as_ref().and_then(|free| free.rules.get(at));
            match kept {
                Some(kept) if stopped && !matches!(kept.outcome, Outcome::NotFired(_)) => {
                    outcomes.push((kept.clone(), true));
                }
                _ => outcomes.push((held.clone(), false)),
            }
        }

        // A rule that gave something has used one attempt, whether it
        // gave its reaction or what follows its bound.
        for (rule, _) in &outcomes {
            if let Outcome::Fired(_) | Outcome::AfterBound(_) = rule.outcome {
                let attempts = state.attempts.entry(bead.id.clone()).or_default();
                *attempts.entry(rule.rule.clone()).or_insert(0) += 1;
            }
        }

        for (reaction, why, kept) in self.given(&explanation.core, &outcomes, change) {
            let Reaction::Summon { seat, rule, reason } = reaction else {
                // The same change read twice gives the same reaction: the
                // one that is there already stays as it is.
                let known = |held: &ReactionIntent| {
                    held.change == change.seq && held.reaction == reaction && held.reason == why
                };
                if !state.reactions.iter().any(known) {
                    let intent = ReactionIntent::new(change.seq, reaction.clone(), why, now);
                    state.reactions.push(intent);
                }
                pumped.reactions.push((change.seq, reaction));
                continue;
            };
            if let Err(why) = self.fits(&seat)? {
                let told = format!(
                    "Rule {rule} wakes {seat} for this bead, and no session can be started \
                     for it: {why}."
                );
                tell(state, change.seq, &bead.id, told, now);
                pumped.undeliverable.push(Undeliverable {
                    change: change.seq,
                    rule,
                    seat,
                    why,
                });
                continue;
            }
            let id = SummonId::new(change.seq, &rule, &seat);
            // The same change read twice gives the same id: the intent
            // that is there already stays as it is.
            state.intents.entry(id.clone()).or_insert_with(|| Intent {
                held: kept,
                ..Intent::new(bead.id.clone(), reason, now)
            });
            new.push(id);
        }
        Ok(())
    }

    /// The reactions a change led to, each with why it was given and
    /// whether a hold stops it for now: the core's first, then those of the
    /// rules in the order of the file. A reaction equal to an earlier one
    /// is left out.
    fn given(
        &self,
        core: &[Reaction],
        outcomes: &[(RuleOutcome, bool)],
        change: &Change,
    ) -> Vec<(Reaction, String, bool)> {
        let mut given: Vec<(Reaction, String, bool)> = Vec::new();
        let mut give = |reaction: &Reaction, why: String, kept: bool| {
            if !given.iter().any(|(held, ..)| held == reaction) {
                given.push((reaction.clone(), why, kept));
            }
        };
        for reaction in core {
            give(reaction, HOLD_REASON.to_owned(), false);
        }
        for (outcome, kept) in outcomes {
            let id = &outcome.rule;
            let rule = self.rules.rules().iter().find(|rule| rule.id == *id);
            match &outcome.outcome {
                Outcome::NotFired(_) => {}
                Outcome::Fired(reaction) => {
                    let reason = rule.and_then(|rule| rule.reason.clone());
                    let what = change.what.name();
                    let bead = &change.bead;
                    give(
                        reaction,
                        reason.unwrap_or_else(|| format!("Rule {id} reacted to {what} on {bead}.")),
                        *kept,
                    );
                }
                Outcome::AfterBound(reaction) => {
                    let bound = rule.and_then(|rule| rule.bound.as_ref());
                    let max = bound.map_or(0, maykr_core::rule::Bound::max);
                    let bead = &change.bead;
                    give(
                        reaction,
                        format!("Rule {id} reached its bound of {max} attempts on {bead}."),
                        *kept,
                    );
                }
            }
        }
        given
    }

    /// The reactions that are not summons and are not carried out yet, in
    /// the order of their changes.
    pub fn reactions(&self) -> Result<Vec<ReactionIntent>, EngineError> {
        Ok(self.ledger.load()?.reactions)
    }

    /// Counts the hops of a mail thread and says whether this change is cut
    /// off: an addressed comment by an agent that follows more than
    /// `max_hops` others on its bead wakes nobody. The first one cut off
    /// gives the Slayer a notice.
    ///
    /// The count of a bead starts anew with any change by the Slayer and
    /// with a fact the daemon found from evidence. A session that ended is
    /// not such a fact here: every agent that posts ends its session right
    /// after, so that would start every count anew.
    fn hop(
        &self,
        state: &mut LedgerState,
        change: &Change,
        now: Timestamp,
        pumped: &mut Pumped,
    ) -> bool {
        let news = match (&change.actor, &change.what) {
            (Actor::Slayer, _) => true,
            (Actor::Daemon, what) => matches!(
                what,
                ChangeKind::GateVerdict { .. }
                    | ChangeKind::LandingResult { .. }
                    | ChangeKind::LeaseExpired
                    | ChangeKind::TimerFired
                    | ChangeKind::BecameReady
            ),
            (Actor::Seat { .. }, _) => false,
        };
        if news {
            state.hops.remove(&change.bead);
            return false;
        }
        let (Actor::Seat { seat: from, .. }, ChangeKind::CommentAdded { to: Some(to) }) =
            (&change.actor, &change.what)
        else {
            return false;
        };
        let max = self.config.max_hops;
        let hops = state.hops.entry(change.bead.clone()).or_insert(0);
        *hops = hops.saturating_add(1);
        if *hops <= max {
            return false;
        }
        if *hops == max.saturating_add(1) {
            let bead = &change.bead;
            let why = format!(
                "The mail thread on {bead} was cut after {max} hops: \
                 the post of {from} to {to} is stored and wakes nobody."
            );
            let notice = tell(state, change.seq, bead, why, now);
            pumped.reactions.push((change.seq, notice));
        }
        true
    }

    /// Whether an assignment by this actor takes a bead from its owner: the
    /// Slayer's does, and that of the seat of the coordinating role.
    fn may_reassign(&self, actor: &Actor) -> bool {
        match actor {
            Actor::Slayer => true,
            Actor::Daemon => false,
            Actor::Seat { seat, .. } => {
                seat.role == *self.rules.coordinator()
                    && seat.project == self.config.project
                    && seat.bead.is_none()
            }
        }
    }

    /// Whether a session can be started for a seat at all.
    pub(crate) fn fits(&self, seat: &SeatAddress) -> Result<Result<(), NoSeat>, BeadError> {
        if let Err(why) = self.configured(seat) {
            return Ok(Err(why));
        }
        let Some(bead) = &seat.bead else {
            return Ok(Ok(()));
        };
        match self.store.show(bead) {
            Ok(_) => Ok(Ok(())),
            Err(BeadError::NotFound { id }) => Ok(Err(NoSeat::NoSuchBead { bead: id })),
            Err(error) => Err(error),
        }
    }

    /// Whether the configuration has a seat of this form. Nobody is asked.
    pub(crate) fn configured(&self, seat: &SeatAddress) -> Result<(), NoSeat> {
        if seat.project != self.config.project {
            return Err(NoSeat::OtherProject);
        }
        let role = self.role(seat).ok_or(NoSeat::UnknownRole)?;
        match (role.scope, &seat.bead) {
            (SeatScope::Project, None) | (SeatScope::Bead, Some(_)) => Ok(()),
            (SeatScope::Project, Some(_)) => Err(NoSeat::BeadGiven),
            (SeatScope::Bead, None) => Err(NoSeat::BeadMissing),
        }
    }

    /// Carries out one intent and saves what became of it: delivers to the
    /// running session of the seat or starts one, unless a hold, the cap or
    /// something unknown stands in the way.
    ///
    /// A start is counted and saved before it is made. A daemon that dies in
    /// between has counted a start that did not happen, so the bound on
    /// starts may give one start fewer, never one more. An error means the
    /// ledger could not be written: nothing was started then, and a pointer
    /// that was sent stands without the ledger knowing it.
    pub(crate) fn fire(
        &mut self,
        state: &mut LedgerState,
        id: &SummonId,
        now: Timestamp,
    ) -> Result<Step, LedgerError> {
        let Some(intent) = state.intents.get(id).cloned() else {
            return Ok(Step::Unknown {
                reason: format!("the ledger holds no intent {id}"),
            });
        };
        let seat = id.seat();
        // Hold always wins: no start, and no pointer that makes a session
        // go on.
        match hold(&self.store, &intent.bead, seat) {
            Ok(None) => {}
            Ok(Some(by)) => {
                self.mark(state, id, |intent| intent.held = true)?;
                return Ok(Step::Pending(Pending::Held { by }));
            }
            Err(error) => return Ok(unknown(error)),
        }
        // A hold had stopped it and is gone now. Is it still wanted?
        if intent.held {
            match self.wanted(id, &intent.bead) {
                Ok(None) => {}
                Ok(Some(why)) => {
                    state.intents.remove(id);
                    self.ledger.save(state)?;
                    return Ok(Step::Withdrawn(why));
                }
                Err(error) => return Ok(unknown(error)),
            }
        }
        let (arena, running) = match self.session_of(state, seat) {
            Ok(found) => found,
            Err(reason) => return Ok(Step::Unknown { reason }),
        };
        // The terminal of a seat taken by hand is closed, for certain: the
        // seat is given back before a session is started for it.
        if running.is_none() && state.seated.contains_key(seat) {
            match self.vacate(state, seat, now) {
                Ok(_) => self.ledger.save(state)?,
                Err(error) => return Ok(unknown(error)),
            }
        }
        // A session that reported takes nothing more, and the seat gets no
        // second one beside it.
        let ended = state.ending.contains_key(seat);
        if !self.make_way(state, seat, now)? {
            return Ok(Step::Pending(Pending::Ending));
        }
        let running = running.filter(|_| !ended);

        if let Some(session) = running {
            // It needs no place any more: its seat has one.
            self.mark(state, id, |intent| intent.at_cap = false)?;
            if session.id != *id {
                // The session of the seat is pointed to it.
                return self.point(state, id, &arena, &session.id, now);
            }
            // Its own session runs, started before a crash.
            self.mark(state, id, |intent| {
                intent.fired_at = Some(now);
                intent.stalled = None;
            })?;
            return Ok(Step::Running);
        }

        let starts = intent.starts;
        if starts >= self.config.max_starts {
            let told = format!(
                "A session of {seat} was started {starts} times for the summon {id} and none \
                 fetched the brief. None is started for it again. When what was in the way is \
                 gone, `{}` starts one.",
                post_command(seat, WHAT_TO_DO, &intent.bead)
            );
            self.stall(state, id, Stall::StartsSpent, told, now)?;
            return Ok(Step::Pending(Pending::StartsSpent { starts }));
        }
        let cap = self.config.cap;
        let running = self.running(state);
        if running >= cap {
            self.mark(state, id, |intent| intent.at_cap = true)?;
            return Ok(Step::Pending(Pending::AtCap { running, cap }));
        }
        let mut spec = LaunchSpec::for_summon(id, &intent.bead);
        spec.run.model = match self.model(seat, None) {
            Ok(model) => model,
            Err(reason) => {
                // A place is free: that is not what it waits for any more.
                self.mark(state, id, |intent| intent.at_cap = false)?;
                return Ok(Step::Unknown { reason });
            }
        };
        // The start makes the worktree of the seat: from this save on it is
        // looked after.
        if seat.bead.is_some() {
            state
                .worktrees
                .insert(seat.clone(), KeptWorktree::default());
        }
        let started_as = self.started_as(seat, None, spec.run.model.clone(), now);
        let before = state.started.insert(id.clone(), started_as);
        self.mark(state, id, |intent| {
            intent.starts += 1;
            intent.fired_at = Some(now);
            intent.stalled = None;
            intent.at_cap = false;
        })?;
        let started = self.mux.start(&arena, id, &spec);
        // Nothing was started, for certain: what was kept of the session
        // before, if there was one, still holds.
        if matches!(
            started,
            Ok(Started::AlreadyExists) | Err(MuxError::Unreachable { .. })
        ) {
            match before {
                Some(before) => state.started.insert(id.clone(), before),
                None => state.started.remove(id),
            };
        }
        if started.is_ok() {
            // Should this not get into the ledger, the next tick sees the
            // session running and writes it down.
            state.ran.insert(id.clone(), None);
            let _ = self.ledger.save(state);
        }
        Ok(match started {
            Ok(Started::New) => Step::Started,
            Ok(Started::AlreadyExists) => Step::Running,
            // Nothing was done there, for certain: that was no start. An
            // Arena that is away uses none up, however long it is away.
            Err(error @ MuxError::Unreachable { .. }) => {
                self.mark(state, id, |held| {
                    held.starts = starts;
                    held.fired_at = intent.fired_at;
                })?;
                unknown(error)
            }
            Err(error) => unknown(error),
        })
    }

    /// Points the session that runs for the seat, under the id `carrier`,
    /// to the summon: types the pointer when the rules of `deliver` allow
    /// it and it is due, and writes down what it does before it does it.
    ///
    /// Into a session the Slayer sits at (`seated`) a pointer goes only
    /// through an input box that was seen empty. Such a session may stand
    /// at a question that is his to answer, and a pointer typed blindly
    /// would answer it: no daemon answers a permission question.
    ///
    /// The typing is counted and saved first. When the mux then says for
    /// certain that nothing was typed, the count is taken back. When the
    /// daemon dies in between, or the mux cannot say how far it got, the
    /// pointer stands as typed: it is typed again when its time is over,
    /// and not at once.
    fn point(
        &mut self,
        state: &mut LedgerState,
        id: &SummonId,
        arena: &ArenaName,
        carrier: &SummonId,
        now: Timestamp,
    ) -> Result<Step, LedgerError> {
        let Some(intent) = state.intents.get(id).cloned() else {
            return Ok(Step::Running);
        };
        let (deadline, tries) = (self.config.receipt_deadline, self.config.max_starts);
        let before = intent.pointer.clone().unwrap_or(Pointer {
            since: now,
            typed: 0,
            last: None,
        });
        let due = due(&before, now, deadline, tries);
        if due == Due::Stands {
            return Ok(Step::Running);
        }
        let view = self.mux.view(arena, carrier);
        if let SessionState::Unknown { reason } = view.state {
            return Ok(Step::Unknown { reason });
        }
        // A pointer that was typed stands while the session works: it is in
        // the queue of the harness, or read when the turn is over.
        if before.typed > 0 && works(&view) {
            return Ok(Step::Running);
        }
        let (to, seat) = (carrier.clone(), id.seat());
        if due == Due::Spent {
            let why = format!(
                "The session of {seat} was pointed to the summon {id} {} times and did not \
                 fetch its brief. Nothing more is typed into it. \
                 `maykr session show {seat}` shows its screen.",
                before.typed
            );
            self.stall(state, id, Stall::ReceiptOverdue, why, now)?;
            return Ok(Step::Overdue);
        }
        let slayers = state.seated.values().any(|seated| seated.id == *carrier);
        let decided = match decide(&view) {
            Ok(How::Freely) if slayers => Err(NotTyped::Watched),
            decided => decided,
        };
        let how = match decided {
            Ok(how) => how,
            Err(why) => {
                self.mark(state, id, |intent| intent.pointer = Some(before.clone()))?;
                if waited_out(&before, now, deadline, tries) {
                    let waited = now.unix_millis().saturating_sub(before.since.unix_millis());
                    let told = format!(
                        "The session of {seat} could not be pointed to the summon {id} for {} \
                         seconds: {why}. The pointer is typed when it can be. \
                         `maykr session show {seat}` shows its screen.",
                        waited / 1000
                    );
                    self.stall(state, id, Stall::NotDelivered, told, now)?;
                }
                return Ok(Step::Held { to, why });
            }
        };
        let typed = Pointer {
            typed: before.typed.saturating_add(1),
            last: Some(now),
            ..before.clone()
        };
        self.mark(state, id, |intent| {
            intent.pointer = Some(typed);
            intent.fired_at = Some(now);
        })?;
        let text = pointer_in(&self.config.new_summon, id);
        let sent = match how {
            How::Freely => self.mux.send(arena, carrier, &text).map(|()| Sent::Typed),
            How::IntoTheBox(seen) => self.mux.send_if_unchanged(arena, carrier, &text, &seen),
        };
        // Nothing was typed, for certain: the count is taken back, and
        // what the intent was before stands again.
        let take_back = |engine: &mut Self, state: &mut LedgerState| {
            engine.mark(state, id, |held| {
                *held = Intent {
                    pointer: Some(before.clone()),
                    ..intent.clone()
                };
            })
        };
        Ok(match sent {
            Ok(Sent::Typed) => Step::Delivered { to },
            Ok(Sent::Changed) => {
                take_back(self, state)?;
                let why = NotTyped::Changed;
                Step::Held { to, why }
            }
            Err(error @ (MuxError::NotRunning { .. } | MuxError::Unreachable { .. })) => {
                take_back(self, state)?;
                unknown(error)
            }
            // The Arena was reached and nobody knows how far the call got.
            Err(error @ MuxError::Failed { .. }) => unknown(error),
        })
    }

    /// Records a notice-worthy state of an intent and tells the Slayer of
    /// it, in one save, unless that state is recorded already: it is told
    /// once.
    pub(crate) fn stall(
        &mut self,
        state: &mut LedgerState,
        id: &SummonId,
        why: Stall,
        told: String,
        now: Timestamp,
    ) -> Result<(), LedgerError> {
        let Some(intent) = state.intents.get_mut(id) else {
            return Ok(());
        };
        if intent.stalled.as_ref().map(|stalled| stalled.why) == Some(why) {
            return Ok(());
        }
        intent.stalled = Some(Stalled { why, since: now });
        let bead = intent.bead.clone();
        tell(state, id.seq(), &bead, told, now);
        self.ledger.save(state)
    }

    /// Whether a summon that a hold had stopped is still wanted now that
    /// the hold is gone; when not, why not.
    ///
    /// A summon of a rule that requires go is about work on the bead of its
    /// change: it is withdrawn when that bead is closed or go is no longer
    /// in effect for it. Any other summon is news (mail, an answer to a
    /// decision, a landing) and is delivered whatever became of the bead.
    fn wanted(&self, id: &SummonId, bead: &BeadId) -> Result<Option<Withdrawn>, BeadError> {
        let rule = self.rules.rules().iter().find(|rule| rule.id == *id.rule());
        if !rule.is_some_and(|rule| rule.require.contains(&Precondition::Go)) {
            return Ok(None);
        }
        let bead = bead.clone();
        let held = match self.store.show(&bead) {
            Ok(held) => held,
            Err(BeadError::NotFound { .. }) => return Ok(Some(Withdrawn::Closed { bead })),
            Err(error) => return Err(error),
        };
        if held.state == BeadState::Closed {
            return Ok(Some(Withdrawn::Closed { bead }));
        }
        let steering = self.store.steering();
        if !steering.effective(&self.store, &bead)?.go_in_effect() {
            return Ok(Some(Withdrawn::NoGo { bead }));
        }
        Ok(None)
    }

    /// Changes one intent and saves the ledger if that changed anything.
    fn mark(
        &mut self,
        state: &mut LedgerState,
        id: &SummonId,
        change: impl FnOnce(&mut Intent),
    ) -> Result<(), LedgerError> {
        let Some(intent) = state.intents.get_mut(id) else {
            return Ok(());
        };
        let before = intent.clone();
        change(intent);
        if *intent != before {
            self.ledger.save(state)?;
        }
        Ok(())
    }

    pub(crate) fn role(&self, seat: &SeatAddress) -> Option<&RoleConfig> {
        self.config.roles.get(&seat.role)
    }

    /// The model the next session of a seat is started with: that of the
    /// tier a label on the bead of the seat asks for, else what its role
    /// says. The bead the seat is woken for does not count when it is
    /// another. `chosen` is the harness the Slayer chose for a session he
    /// opens; without it the session runs on the one the role names.
    /// `Ok(None)` leaves the model to the harness. An error says why nobody
    /// can tell.
    pub(crate) fn model(
        &self,
        seat: &SeatAddress,
        chosen: Option<&str>,
    ) -> Result<Option<String>, String> {
        let Some(role) = self.role(seat) else {
            return Err(format!("no role {} is configured", seat.role));
        };
        let mut label = None;
        if let Some(id) = &seat.bead {
            let bead = self.store.show(id).map_err(|error| error.to_string())?;
            label = tier::labelled(&bead).map_err(|error| format!("bead {id}: {error}"))?;
        }
        role.model_for(label, chosen).map_err(|tier| {
            format!(
                "{seat} is to run on {}, and the configuration of its harness has no [tiers] \
                 that say which model that is",
                tier.label()
            )
        })
    }

    /// What is kept of a start that is about to be made: the harness that
    /// runs it, as `model` takes it, and what its configuration says now.
    pub(crate) fn started_as(
        &self,
        seat: &SeatAddress,
        chosen: Option<&str>,
        model: Option<String>,
        at: Timestamp,
    ) -> StartedAs {
        let tiers = self.role(seat).and_then(|role| role.tiers.as_ref());
        let harness = chosen.or(tiers.map(|tiers| tiers.harness.as_str()));
        let effort = tiers.zip(harness);
        StartedAs {
            at,
            harness: harness.map(str::to_owned),
            model,
            effort: effort.and_then(|(tiers, harness)| tiers.efforts.get(harness).cloned()),
        }
    }

    /// The Arena of a seat and the session that runs for the seat there, if
    /// one does. An error says why this cannot be known: the Arena did not
    /// say, or a session of the seat is gone that may run on (`hidden`).
    pub(crate) fn session_of(
        &self,
        state: &LedgerState,
        seat: &SeatAddress,
    ) -> Result<(ArenaName, Option<Session>), String> {
        let Some(role) = self.role(seat) else {
            return Err(format!("no role {} is configured", seat.role));
        };
        let arena = role.arena.clone();
        let sessions = self.mux.list(&arena).map_err(|error| error.to_string())?;
        let runs = |session: &&Session| session.running && session.spec.seat == *seat;
        if let Some(session) = sessions.iter().find(runs) {
            return Ok((arena, Some(session.clone())));
        }
        match may_run_on(state, seat, &arena, &sessions) {
            Some(why) => Err(why),
            None => Ok((arena, None)),
        }
    }

    /// How many sessions of the Project the daemon has running, over all
    /// its Arenas. A session the Slayer opened by hand is not one of them.
    /// One that is gone and may run on is.
    ///
    /// An Arena that can be asked is asked. One that cannot is counted from
    /// the ledger: every seat there that a summon was carried out for and
    /// that has not finished counts as a running session. So the number may
    /// be too high for that Arena, never too low, and one Arena off the
    /// network does not stop the starts in the others.
    fn running(&self, state: &LedgerState) -> u32 {
        let mut arenas: Vec<&ArenaName> = self.config.roles.values().map(|r| &r.arena).collect();
        arenas.sort();
        arenas.dedup();
        let mut running = 0;
        for arena in arenas {
            let here = match self.mux.list(arena) {
                Ok(sessions) => {
                    let by_hand = |session: &Session| {
                        let mut taken = state.seated.values();
                        taken.any(|taken| taken.id == session.id)
                    };
                    let ours = |session: &&Session| {
                        session.running
                            && session.spec.seat.project == self.config.project
                            && !by_hand(session)
                    };
                    sessions.iter().filter(ours).count() + self.hidden(state, arena, &sessions)
                }
                Err(_) => {
                    let there = |seat: &SeatAddress| {
                        self.role(seat).is_some_and(|role| role.arena == *arena)
                            && !state.seated.contains_key(seat)
                    };
                    let carried_out = state.intents.iter().filter(|(id, intent)| {
                        intent.fired_at.is_some() && intent.refused.is_none() && there(id.seat())
                    });
                    let seats: BTreeSet<&SeatAddress> =
                        carried_out.map(|(id, _)| id.seat()).collect();
                    seats.len()
                }
            };
            running += u32::try_from(here).unwrap_or(u32::MAX);
        }
        running
    }
}

fn unknown(error: impl std::fmt::Display) -> Step {
    Step::Unknown {
        reason: error.to_string(),
    }
}
