//! Gate and landing: the daemon runs the gate for a head that was reported,
//! records the verdict, lands a head that may land, and closes what is done.
//!
//! Every step is saved before it is made and asked about again after a
//! crash: a gate run is known by its head and base, a landing by its bead
//! and head, so neither is made twice.

use std::collections::BTreeMap;

use maykr_core::steering::{STEER_GO, below, key};
use maykr_core::{
    Actor, Bead, BeadError, BeadFilter, BeadId, BeadKind, BeadState, BeadStore, Change, ChangeKind,
    ChangeSeq, CommitId, Fact, FactIntent, Forge, ForgeError, Gate, GateError, GateRun, GateStatus,
    LandingResult, Ledger, LedgerError, LedgerState, Mux, Reaction, ReactionIntent, SeatAddress,
    SessionId, Timestamp, Verdict, WaitingOn, field,
};

use crate::arrival::no_longer_stuck;
use crate::pace::Stage;
use crate::session::{ended_by, waits_on};
use crate::{Engine, EngineError};

/// Why the gate runs again for a head that had its verdict.
const BASE_MOVED: &str =
    "The base moved since the verdict: the gate runs again before the landing.";

/// Why a landing is in the ledger that no rule gave.
const ASKED: &str = "The landing was asked for.";

/// How the daemon goes on after it looked at one reaction.
pub(crate) enum Next {
    /// The list changed at this place: look at the same place again.
    Again,
    /// Nothing more can be done about it now: on to the next.
    On,
}

/// Whether the daemon may gate or land for a bead now.
enum Way {
    /// Go is in effect, no hold is, and the bead is open.
    Free,
    /// A hold is in effect, go is not, or the work store cannot say.
    Wait,
    /// The bead is closed or gone: nothing is left to gate or land.
    Gone,
}

/// The latest verdict of the gate on a bead: the number of its change, its
/// head, its base and what it says.
struct Judged {
    seq: ChangeSeq,
    head: CommitId,
    base: CommitId,
    verdict: Verdict,
}

/// Whether the Slayer said go by this change. A go given anew, for a bead
/// that was changed since, writes down what it approves over what it had
/// approved: the label is there already. A go taken back removes both.
fn is_go(change: &Change) -> bool {
    let go = match &change.what {
        ChangeKind::LabelAdded { label } => label == STEER_GO,
        ChangeKind::FieldSet {
            field,
            before: Some(_),
            after: Some(_),
        } => field.starts_with(&field::metadata(&format!("{STEER_GO}."))),
        _ => false,
    };
    go && change.actor == Actor::Slayer
}

/// Whether the Slayer took away by this change the list of what a narrow go
/// covers. A go that is given for everything below does that and nothing
/// else: its label stays. A go that is taken back does it too, and takes its
/// label first.
fn uncovers(change: &Change) -> bool {
    let covers = field::metadata(key::GO_COVERS);
    let gone = matches!(
        &change.what,
        ChangeKind::FieldSet { field, before: Some(_), after: None } if *field == covers
    );
    gone && change.actor == Actor::Slayer
}

/// Puts down the fact that a bead became ready, unless it is there already:
/// put down and not recorded yet, or recorded behind the change that made
/// the bead ready and yet to be read. A pump that has no time for all its
/// changes reads a go, or two beads that closed together, in parts, and the
/// fact of the first part is recorded by then (`changes` are those of this
/// pump).
fn became_ready(
    state: &mut LedgerState,
    bead: &Bead,
    after: ChangeSeq,
    changes: &[Change],
    now: Timestamp,
) {
    let there = |fact: &FactIntent| fact.bead == bead.id && fact.fact == Fact::BecameReady;
    let recorded = |later: &Change| {
        let fact = later.what == ChangeKind::BecameReady && later.actor == Actor::Daemon;
        fact && later.bead == bead.id && later.seq > after
    };
    if !state.facts.iter().any(there) && !changes.iter().any(recorded) {
        state.facts.push(FactIntent {
            bead: bead.id.clone(),
            fact: Fact::BecameReady,
            at: now,
            after,
        });
    }
}

impl<S: BeadStore, M: Mux, L: Ledger, G: Gate, F: Forge> Engine<S, M, L, G, F> {
    /// Asks for the landing of a bead: the head of its latest verdict, which
    /// must be green. This is what the coordinating role does when it is
    /// woken for a green verdict, and it gives the same intent as a rule
    /// that lands on the verdict alone.
    ///
    /// Only the seat of the coordinating role and the Slayer may ask. The
    /// landing itself is made when everything holds at that moment: go in
    /// effect, no hold, the bead open, and the verdict green for exactly
    /// this head on the base as it is then. Until then the intent waits in
    /// the ledger. Asked twice, it is there once.
    pub fn request_landing(
        &mut self,
        actor: &Actor,
        bead: &BeadId,
        now: Timestamp,
    ) -> Result<Reaction, EngineError> {
        let may = match actor {
            Actor::Slayer => true,
            Actor::Daemon => false,
            Actor::Seat { seat, .. } => self.coordinates(seat),
        };
        if !may {
            return Err(EngineError::NotCoordinator {
                actor: actor.clone(),
            });
        }
        if self.store.show(bead)?.state == BeadState::Closed {
            return Err(BeadError::Closed { id: bead.clone() }.into());
        }
        let green = self.judged(bead)?;
        let Some(green) = green.filter(|judged| judged.verdict == Verdict::Green) else {
            return Err(EngineError::NoGreenVerdict { bead: bead.clone() });
        };
        let land = Reaction::Land {
            bead: bead.clone(),
            head: green.head.clone(),
        };
        let mut state = self.ledger.load()?;
        if state.replaced(bead, &green.head) {
            return Err(EngineError::NoGreenVerdict { bead: bead.clone() });
        }
        if !state.reactions.iter().any(|held| held.reaction == land) {
            let intent = ReactionIntent::new(green.seq, land.clone(), ASKED, now);
            state.reactions.push(intent);
            self.ledger.save(&state)?;
        }
        // The landing is asked for. Should it not be made now, the intent
        // is in the ledger and the next tick takes it up.
        let _ = self.carry_on(&mut state, now);
        Ok(land)
    }

    /// Whether a seat is the seat of the role that coordinates the Project.
    pub(crate) fn coordinates(&self, seat: &SeatAddress) -> bool {
        seat.role == *self.rules.coordinator()
            && seat.project == self.config.project
            && seat.bead.is_none()
    }

    /// Carries out what the daemon has in hand besides the summons: the
    /// facts it has put down, the reactions that are not summons, and the
    /// beads it is to close.
    pub(crate) fn carry_on(
        &mut self,
        state: &mut LedgerState,
        now: Timestamp,
    ) -> Result<(), LedgerError> {
        self.settle(state)?;
        self.work_off(state, now)?;
        self.settle(state)?;
        self.close_out(state, now)
    }

    fn way(&self, bead: &BeadId) -> Way {
        match self.store.show(bead) {
            Ok(held) if held.state == BeadState::Closed => return Way::Gone,
            Ok(_) => {}
            Err(BeadError::NotFound { .. }) => return Way::Gone,
            Err(_) => return Way::Wait,
        }
        match self.store.steering().effective(&self.store, bead) {
            Ok(effective) if effective.may_work() => Way::Free,
            Ok(_) | Err(_) => Way::Wait,
        }
    }

    /// The latest verdict the daemon recorded on a bead, if it has one.
    fn judged(&self, bead: &BeadId) -> Result<Option<Judged>, BeadError> {
        let changes = self.store.changes_since(ChangeSeq(0))?;
        let on_bead = |change: &&Change| change.bead == *bead && change.actor == Actor::Daemon;
        let mut verdicts = changes.iter().filter(on_bead).filter_map(|change| {
            let ChangeKind::GateVerdict {
                head,
                base,
                verdict,
                ..
            } = &change.what
            else {
                return None;
            };
            Some(Judged {
                seq: change.seq,
                head: head.clone(),
                base: base.clone(),
                verdict: *verdict,
            })
        });
        Ok(verdicts.next_back())
    }

    /// Whether a change is a green verdict that only repeats the one before
    /// it: of all the verdicts and landing results the daemon recorded on
    /// the bead, the last one before this change is a green verdict for the
    /// same head. That is the gate run again on a base that moved.
    pub(crate) fn green_again(&self, change: &Change) -> Result<bool, BeadError> {
        let ChangeKind::GateVerdict {
            head,
            verdict: Verdict::Green,
            ..
        } = &change.what
        else {
            return Ok(false);
        };
        let changes = self.store.changes_since(ChangeSeq(0))?;
        let before = changes.iter().rev().find(|earlier| {
            let evidence = matches!(
                earlier.what,
                ChangeKind::GateVerdict { .. } | ChangeKind::LandingResult { .. }
            );
            earlier.seq < change.seq
                && earlier.bead == change.bead
                && earlier.actor == Actor::Daemon
                && evidence
        });
        Ok(before.is_some_and(|earlier| {
            matches!(
                &earlier.what,
                ChangeKind::GateVerdict { head: same, verdict: Verdict::Green, .. } if same == head
            )
        }))
    }

    /// Takes a reaction from the ledger: nothing is left to do about it.
    fn drop_reaction(&mut self, state: &mut LedgerState, at: usize) -> Result<Next, LedgerError> {
        state.reactions.remove(at);
        self.ledger.save(state)?;
        Ok(Next::Again)
    }

    /// Runs the gate for a head, as far as that can be done now.
    ///
    /// The base is asked of the forge once and saved, then the run for the
    /// head on that base is started and asked about at every pass. A run
    /// the gate knows already is not started again. The verdict is put
    /// down as a fact in the same save that takes the reaction from the
    /// ledger, so it is neither lost nor recorded twice. A run that cannot
    /// be started is tried again, and who can do something about it is told
    /// (`arrival`).
    ///
    /// Under a hold and without go nothing is started and no verdict is
    /// taken. A head that a later report replaced is not gated.
    pub(crate) fn gate_step(
        &mut self,
        state: &mut LedgerState,
        at: usize,
        bead: &BeadId,
        head: &CommitId,
        now: Timestamp,
    ) -> Result<Next, LedgerError> {
        let same_bead = |held: &ReactionIntent| matches!(&held.reaction, Reaction::RunGate { bead: other, .. } if other == bead);
        let mine = state.reactions[at].reaction.clone();
        let change = state.reactions[at].change;
        let (before, from_here) = state.reactions.split_at_mut(at);
        if let Some(first) = before.iter_mut().find(|held| held.reaction == mine) {
            // The same head was reported again: the run in hand is for that
            // report from now on.
            first.change = first.change.max(change);
            return self.drop_reaction(state, at);
        }
        let replaced = from_here[1..]
            .iter()
            .any(|held| same_bead(held) && held.reaction != mine);
        if replaced {
            return self.drop_reaction(state, at);
        }
        match self.way(bead) {
            Way::Free => {}
            Way::Wait => return Ok(Next::On),
            Way::Gone => {
                no_longer_stuck(state, bead);
                return self.drop_reaction(state, at);
            }
        }
        let base = match state.reactions[at].base.clone() {
            Some(base) => base,
            None => {
                let base = match self.forge.base() {
                    Ok(base) => base,
                    Err(error) => {
                        let reason = error.to_string();
                        let why = GateError::Unavailable { reason };
                        self.cannot_start(state, (bead, change), &why, now)?;
                        return Ok(Next::On);
                    }
                };
                state.reactions[at].base = Some(base.clone());
                self.ledger.save(state)?;
                base
            }
        };
        let run = GateRun {
            bead: bead.clone(),
            head: head.clone(),
            base: base.clone(),
        };
        let mut status = self.gate.status(&run);
        if let GateStatus::Unknown { .. } | GateStatus::NotRun { .. } = status {
            // No such run, or the gate cannot be asked: starting tells. A
            // check that could not run is tried again, when the gate thinks
            // it is time.
            if let Err(why) = self.gate.start(&run) {
                self.cannot_start(state, (bead, change), &why, now)?;
                return Ok(Next::On);
            }
            status = self.gate.status(&run);
        }
        if let GateStatus::NotRun { reason } = status {
            // No verdict on the work: a fault nobody at the seat can mend.
            let why = GateError::Unavailable { reason };
            self.cannot_start(state, (bead, change), &why, now)?;
            return Ok(Next::On);
        }
        // The gate has the head.
        if no_longer_stuck(state, bead) {
            self.ledger.save(state)?;
        }
        let (verdict, evidence) = match status {
            GateStatus::Green => (Verdict::Green, None),
            GateStatus::Red { evidence } => (Verdict::Red, Some(evidence)),
            GateStatus::Running | GateStatus::NotRun { .. } | GateStatus::Unknown { .. } => {
                return Ok(Next::On);
            }
        };
        state.reactions.remove(at);
        state.facts.push(FactIntent {
            bead: bead.clone(),
            fact: Fact::GateVerdict {
                head: head.clone(),
                base,
                verdict,
                evidence,
            },
            at: now,
            after: state.cursor,
        });
        self.ledger.save(state)?;
        Ok(Next::Again)
    }

    /// Lands a head, as far as that can be done now.
    ///
    /// It lands only when all of this holds at this moment: go is in
    /// effect, no hold is, the bead is open, and the latest verdict on the
    /// bead is green for exactly this head on the base as the forge has it
    /// now. When the base moved since the verdict, the gate runs again
    /// first and the landing waits for it. One landing is under way at a
    /// time: the base it is made on is saved before the forge is asked,
    /// and while one is saved no other begins.
    ///
    /// What came of it is put down as a fact in the same save that takes
    /// the reaction from the ledger; a bead whose latest head landed is put
    /// down to be closed with it.
    pub(crate) fn land_step(
        &mut self,
        state: &mut LedgerState,
        at: usize,
        bead: &BeadId,
        head: &CommitId,
        now: Timestamp,
    ) -> Result<Next, LedgerError> {
        let mine = state.reactions[at].reaction.clone();
        let twice = state.reactions[..at]
            .iter()
            .any(|held| held.reaction == mine);
        let gate_of = |held: &ReactionIntent| match &held.reaction {
            Reaction::RunGate { bead: other, head } if other == bead => Some(head.clone()),
            _ => None,
        };
        let gated: Vec<CommitId> = state.reactions.iter().filter_map(gate_of).collect();
        // Another head was reported for the bead: this one does not land.
        let replaced = gated.iter().any(|other| other != head);
        if twice || replaced {
            return self.drop_reaction(state, at);
        }
        match self.way(bead) {
            Way::Free => {}
            Way::Wait => return Ok(Next::On),
            Way::Gone => return self.drop_reaction(state, at),
        }
        let under_way = |(place, held): (usize, &ReactionIntent)| {
            place != at && matches!(held.reaction, Reaction::Land { .. }) && held.base.is_some()
        };
        if state.reactions.iter().enumerate().any(under_way) {
            return Ok(Next::On);
        }
        if let Some(onto) = state.reactions[at].base.clone() {
            // It was under way when the daemon died: the forge tells what
            // came of it, and lands nothing a second time.
            return self.land(state, at, (bead, head), &onto, now);
        }
        // A newer head was reported, and the daemon has not come to it yet.
        if state.replaced(bead, head) {
            return self.drop_reaction(state, at);
        }
        // The gate runs for it, or its verdict is not on the bead yet.
        let coming = state.facts.iter().any(|fact| fact.bead == *bead);
        if !gated.is_empty() || coming {
            return Ok(Next::On);
        }
        let green = match self.judged(bead) {
            Ok(Some(judged)) if judged.head == *head && judged.verdict == Verdict::Green => judged,
            // The latest verdict is red or for another head: no landing.
            Ok(_) => return self.drop_reaction(state, at),
            Err(_) => return Ok(Next::On),
        };
        let Ok(base) = self.forge.base() else {
            return Ok(Next::On);
        };
        if base != green.base {
            // A verdict for another base is no verdict for this one.
            let again = Reaction::RunGate {
                bead: bead.clone(),
                head: head.clone(),
            };
            let change = state.reactions[at].change;
            let intent = ReactionIntent::new(change, again, BASE_MOVED, now);
            state.reactions.push(intent);
            self.ledger.save(state)?;
            return Ok(Next::On);
        }
        state.reactions[at].base = Some(base.clone());
        self.ledger.save(state)?;
        self.land(state, at, (bead, head), &base, now)
    }

    /// Asks the forge to land, and saves what came of it.
    fn land(
        &mut self,
        state: &mut LedgerState,
        at: usize,
        (bead, head): (&BeadId, &CommitId),
        onto: &CommitId,
        now: Timestamp,
    ) -> Result<Next, LedgerError> {
        let result = match self.forge.land(bead, head, onto) {
            Ok(result) => result,
            Err(ForgeError::BaseMoved { .. }) => {
                // Nothing landed. The landing is not under way any more,
                // and the next look finds the verdict out of date.
                state.reactions[at].base = None;
                self.ledger.save(state)?;
                return Ok(Next::Again);
            }
            Err(ForgeError::Unavailable { .. }) => return Ok(Next::On),
        };
        state.reactions.remove(at);
        // A newer head may have been reported while this landing was under
        // way: then the bead waits for that one.
        if matches!(result, LandingResult::Landed { .. }) && !state.replaced(bead, head) {
            state.offered.remove(bead);
            if !state.closing.contains(bead) {
                state.closing.push(bead.clone());
            }
        }
        state.facts.push(FactIntent {
            bead: bead.clone(),
            fact: Fact::LandingResult { result },
            at: now,
            after: state.cursor,
        });
        self.ledger.save(state)?;
        Ok(Next::Again)
    }

    /// Closes the beads the daemon is to close, each after the facts about
    /// it are on the bead. Closing ends the ownership. A bead with open
    /// beads below it, or one the work store cannot be asked about, is
    /// tried again at the next pass.
    pub(crate) fn close_out(
        &mut self,
        state: &mut LedgerState,
        now: Timestamp,
    ) -> Result<(), LedgerError> {
        let mut at = 0;
        while let Some(bead) = state.closing.get(at).cloned() {
            if self.enough(Stage::Reactions, String::new) {
                break;
            }
            if state.facts.iter().any(|fact| fact.bead == bead) {
                at += 1;
                continue;
            }
            match self.store.close(&Actor::Daemon, &bead, now) {
                Ok(()) | Err(BeadError::NotFound { .. }) => {
                    state.closing.remove(at);
                    self.ledger.save(state)?;
                }
                Err(_) => at += 1,
            }
        }
        Ok(())
    }

    /// Forgets the heads of beads that are closed or gone, whoever closed
    /// them: nothing waits for their landing any more. Only a bead that is
    /// not among the `owned` ones is asked about: a bead with an owner is
    /// open.
    pub(crate) fn forget_offers(
        &mut self,
        state: &mut LedgerState,
        owned: &BTreeMap<BeadId, Timestamp>,
    ) -> Result<(), LedgerError> {
        let before = state.offered.len();
        state
            .offered
            .retain(|bead, _| owned.contains_key(bead) || !matches!(self.way(bead), Way::Gone));
        if state.offered.len() == before {
            return Ok(());
        }
        self.ledger.save(state)
    }

    /// A bead closed: every bead that waited for it and now waits for nothing
    /// any more gets the fact that it became ready, once.
    ///
    /// A bead without an owner waits for the beads it depends on. A bead with
    /// one is in work: it waits when its owner reported so, for what the
    /// owner named, and else not. A decision ends no such wait: its answer
    /// wakes the seat that asked (R5), and dismissed it wakes nobody.
    pub(crate) fn readied(
        &self,
        state: &mut LedgerState,
        closed: &Change,
        changes: &[Change],
        now: Timestamp,
    ) -> Result<(), BeadError> {
        let all = self.store.list(&BeadFilter::default())?;
        let is_closed = |id: &BeadId| {
            let found = all.iter().find(|bead| bead.id == *id);
            found.is_none_or(|bead| bead.state == BeadState::Closed)
        };
        let decided = |bead: &Bead| bead.id == closed.bead && bead.kind == BeadKind::Decision;
        let decided = all.iter().any(decided);
        let waited = |bead: &&Bead| {
            let over = if bead.owner.is_none() {
                let depends = bead.dependencies.contains(&closed.bead);
                depends && bead.dependencies.iter().all(is_closed)
            } else {
                let on = waits_on(bead);
                !decided && on.as_ref().and_then(ended_by) == Some(&closed.bead)
            };
            bead.state != BeadState::Closed && over
        };
        for bead in all.iter().filter(waited) {
            became_ready(state, bead, closed.seq, changes, now);
        }
        Ok(())
    }

    /// The Slayer said go: work it covers that could not start or go on for
    /// want of a go gets the fact that it became ready, and the rules wake
    /// its seat. That is work a seat was assigned to before, with no owner
    /// yet, and work whose owner waited for something that closed while
    /// there was no go. A narrow go that is given for everything below is
    /// such a go: it covers what it did not before.
    ///
    /// Nothing is recorded where the seat is woken anyway: by a summon that
    /// is on its way, or by an assignment that came after the go and is yet
    /// to be read (`changes` are those of this pump).
    pub(crate) fn readied_by_go(
        &self,
        state: &mut LedgerState,
        go: &Change,
        changes: &[Change],
        now: Timestamp,
    ) -> Result<(), BeadError> {
        let widened = uncovers(go);
        if !is_go(go) && !widened {
            return Ok(());
        }
        let all = self.store.list(&BeadFilter::default())?;
        // A go that was taken back has no label any more.
        let stands = |bead: &Bead| bead.id == go.bead && bead.labels.contains(STEER_GO);
        if widened && !all.iter().any(stands) {
            return Ok(());
        }
        let is_over = |on: &WaitingOn| {
            let on = ended_by(on).and_then(|id| all.iter().find(|bead| bead.id == *id));
            on.is_some_and(|on| on.state == BeadState::Closed && on.kind != BeadKind::Decision)
        };
        for bead in below(&all, &go.bead) {
            let assigned_later = changes.iter().any(|later| {
                let assigned = matches!(later.what, ChangeKind::Assigned { .. });
                assigned && later.bead == bead.id && later.seq > go.seq
            });
            let seat = match (&bead.owner, &bead.assigned) {
                (Some(owner), _) if waits_on(bead).as_ref().is_some_and(is_over) => &owner.seat,
                (None, Some(seat)) if bead.kind.is_work() && !assigned_later => seat,
                _ => continue,
            };
            let on_its_way = state.intents.keys().any(|id| id.seat() == seat);
            if on_its_way || bead.state == BeadState::Closed {
                continue;
            }
            let explained = self.store.steering().explain(&self.store, &bead.id)?;
            let free = bead.owner.is_some() || explained.ready();
            if free && explained.steering.go_in_effect() {
                became_ready(state, bead, go.seq, changes, now);
            }
        }
        Ok(())
    }

    /// The beads a "done" report without a head finishes: they have
    /// nothing to land, so the daemon closes them on the report.
    ///
    /// The owner reports: its bead. The coordinating role reports: the
    /// beads of the summons its session received and the beads above them,
    /// where they are work with beads below and have no owner. In both
    /// cases every bead below must be closed, go must be in effect and no
    /// hold: otherwise the bead stays open. So does a bead that was
    /// reported done with a head that has neither landed nor been given up.
    pub(crate) fn finished(
        &self,
        state: &LedgerState,
        seat: &SeatAddress,
        session: &SessionId,
    ) -> Result<Vec<BeadId>, BeadError> {
        let all = self.store.list(&BeadFilter::default())?;
        let find = |id: &BeadId| all.iter().find(|bead| bead.id == *id);
        let below = |id: &BeadId| -> Vec<&Bead> {
            let under = |bead: &&Bead| bead.parent.as_ref() == Some(id);
            all.iter().filter(under).collect()
        };
        let done_below = |id: &BeadId| {
            let closed = |bead: &&Bead| bead.state == BeadState::Closed;
            below(id).iter().all(closed)
        };
        let mut candidates: Vec<&Bead> = Vec::new();
        let owned = seat.bead.as_ref().and_then(find).filter(|bead| {
            let owner = bead.owner.as_ref();
            owner.is_some_and(|owner| owner.seat == *seat)
        });
        if let Some(bead) = owned {
            candidates.push(bead);
        } else if self.coordinates(seat) {
            let received = state.intents.iter().filter(|(id, intent)| {
                let receipt = intent.receipt.as_ref();
                id.seat() == seat && receipt.is_some_and(|receipt| receipt.session == *session)
            });
            for (_, intent) in received {
                let mut at = find(&intent.bead);
                // A bead has fewer beads above it than there are beads.
                for _ in 0..all.len() {
                    let Some(bead) = at else { break };
                    let mission =
                        bead.kind.is_work() && bead.owner.is_none() && !below(&bead.id).is_empty();
                    if mission && !candidates.iter().any(|held| held.id == bead.id) {
                        candidates.push(bead);
                    }
                    at = bead.parent.as_ref().and_then(find);
                }
            }
        }
        let mut finished = Vec::new();
        for bead in candidates {
            let waits = state.offered.contains_key(&bead.id);
            if bead.state == BeadState::Closed || waits || !done_below(&bead.id) {
                continue;
            }
            let steering = self.store.steering();
            if steering.effective(&self.store, &bead.id)?.may_work() {
                finished.push(bead.id.clone());
            }
        }
        Ok(finished)
    }
}
