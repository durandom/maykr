//! Gate and landing: the daemon runs the gate for a head that was reported,
//! records the verdict, says what may land, sees at the remote that it
//! landed, and closes what is done.
//!
//! It puts nothing on the main line itself. That is done in the session of
//! the coordinating role, with the login of the Slayer (`maykr land`). The
//! daemon learns of it by a look at the remote and by nobody's word, so a
//! session that is cut off after its push loses nothing.
//!
//! Every step is saved before it is made and asked about again after a
//! crash: a gate run is known by its head and base, a landing by its bead
//! and head, so neither is recorded twice.

use std::collections::BTreeMap;

use maykr_core::steering::{STEER_GO, below, key};
use maykr_core::{
    Actor, Bead, BeadError, BeadFilter, BeadId, BeadKind, BeadState, BeadStore, Change, ChangeKind,
    ChangeSeq, CommitId, Fact, FactIntent, Forge, ForgeError, Gate, GateError, GateRun, GateStatus,
    Landing, LandingResult, Ledger, LedgerError, LedgerState, MayLand, Mux, NotLanded, Reaction,
    ReactionIntent, SeatAddress, SessionId, Standing, SummonId, Timestamp, Verdict, WaitingOn,
    field,
};

use crate::arrival::{no_longer_stuck, wake};
use crate::pace::Stage;
use crate::session::{ended_by, waits_on};
use crate::{Engine, EngineError};

/// Why the gate runs again for a head that had its verdict.
const BASE_MOVED: &str =
    "The base moved since the verdict: the gate runs again before the landing.";

/// What who wants to land is told then.
const MOVED: &str = "the main line moved since the verdict: the gate runs again on the new base, \
                     and the coordinating role is woken when it is green";

/// The rule id in the id of a summon that no rule gave: a head whose landing
/// was asked for, and that had to wait, may land now.
pub const MAY_LAND_RULE: &str = "may-land";

/// Why a landing is in the ledger that no rule gave.
const ASKED: &str = "The landing was asked for.";

/// How the daemon goes on after it looked at one reaction.
pub(crate) enum Next {
    /// The list changed at this place: look at the same place again.
    Again,
    /// Nothing more can be done about it now: on to the next.
    On,
}

/// What a look at a landing in the ledger came to.
enum Looked {
    /// Nothing is left to land: it is taken from the ledger.
    Dropped,
    /// This came of it. The fact is put down, and it is taken from the
    /// ledger.
    Came(LandingResult),
    May(MayLand),
    Waits(String),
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
    /// The number of the latest change there is, on whatever bead.
    last: ChangeSeq,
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

/// Whether the Slayer moved a bead by this change: what is below it may have
/// come under a go.
fn is_move(change: &Change) -> bool {
    let moved =
        matches!(&change.what, ChangeKind::FieldSet { field, .. } if field == field::PARENT);
    moved && change.actor == Actor::Slayer
}

/// Takes back the summon for a head that may land, as long as nothing was
/// done about it: whoever it is for knows, or there is nothing to land. Says
/// whether there was one; the caller saves.
fn forget_may_land(state: &mut LedgerState, bead: &BeadId) -> bool {
    let before = state.intents.len();
    state.intents.retain(|id, intent| {
        let about_it = id.rule().as_str() == MAY_LAND_RULE && intent.bead == *bead;
        !(about_it && intent.fired_at.is_none())
    });
    state.intents.len() != before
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
    /// answer says what may be put on the main line, when everything holds
    /// at that moment: go in effect, no hold, the bead open, and the verdict
    /// green for exactly this head on the base as it is then. Who asked puts
    /// it there and asks again: then the answer is that it landed. When it
    /// did not go through, `failed` says why, and that stays where
    /// everybody can see it.
    ///
    /// Until it landed the intent waits in the ledger. Asked twice, it is
    /// there once. Asked for a bead whose head landed, closed or not yet,
    /// the answer is that landing.
    pub fn request_landing(
        &mut self,
        actor: &Actor,
        bead: &BeadId,
        failed: Option<&NotLanded>,
        now: Timestamp,
    ) -> Result<Landing, EngineError> {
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
        let closed = self.store.show(bead)?.state == BeadState::Closed;
        let green = self.judged(bead)?;
        let mut state = self.ledger.load()?;
        // It landed already. An open bead may still wait for beads below it
        // to close. With a head on offer it waits for that one.
        if let Some(judged) = &green
            && (closed || !state.offered.contains_key(bead))
            && let Some(commit) = self.landed_as(&state, bead)?
        {
            let head = judged.head.clone();
            return Ok(Landing::Landed { head, commit });
        }
        if closed {
            return Err(BeadError::Closed { id: bead.clone() }.into());
        }
        let Some(green) = green.filter(|judged| judged.verdict == Verdict::Green) else {
            return Err(EngineError::NoGreenVerdict { bead: bead.clone() });
        };
        let head = green.head;
        let land = Reaction::Land {
            bead: bead.clone(),
            head: head.clone(),
        };
        if state.replaced(bead, &head) {
            return Err(EngineError::NoGreenVerdict { bead: bead.clone() });
        }
        let held = (state.reactions.iter()).position(|held| held.reaction == land);
        let at = held.unwrap_or(state.reactions.len());
        if held.is_none() {
            let intent = ReactionIntent::new(green.seq, land, ASKED, now);
            state.reactions.push(intent);
        }
        let looked = self.consider(&mut state, at, true, now)?;
        // What may land is saved already, with the base. Saved before, a tick
        // after a crash would wake the role that is asking just now.
        if held.is_none() && matches!(looked, Looked::Waits(_)) {
            self.ledger.save(&state)?;
        }
        if let (Looked::May(_), Some(failed)) = (&looked, failed.filter(|it| it.head == head)) {
            state.reactions[at].failed = Some(failed.reason.clone());
            if failed.refused {
                state.facts.push(FactIntent {
                    bead: bead.clone(),
                    fact: Fact::LandingResult {
                        result: LandingResult::Refused,
                    },
                    at: now,
                    after: state.cursor,
                });
            }
            self.ledger.save(&state)?;
        }
        // What is put down by now is in the ledger, and the next tick takes
        // up what is not carried out here.
        let _ = self.carry_on(&mut state, now);
        let waits = |why: &str| Landing::Waits {
            head: head.clone(),
            why: why.to_owned(),
        };
        Ok(match looked {
            Looked::May(may) => Landing::May(may),
            Looked::Came(LandingResult::Landed { commit }) => Landing::Landed { head, commit },
            Looked::Came(_) => waits("it does not go onto the main line as it is: a conflict"),
            Looked::Waits(why) => waits(&why),
            Looked::Dropped => waits("another head or another verdict came in between"),
        })
    }

    /// The commit the latest landing on a bead gave, as the daemon recorded
    /// it or is to record it, when nothing was judged there since.
    fn landed_as(&self, state: &LedgerState, bead: &BeadId) -> Result<Option<CommitId>, BeadError> {
        let coming = state.facts.iter().find_map(|held| match &held.fact {
            Fact::LandingResult {
                result: LandingResult::Landed { commit },
            } if held.bead == *bead => Some(commit.clone()),
            _ => None,
        });
        if coming.is_some() {
            return Ok(coming);
        }
        let changes = self.store.changes_since(ChangeSeq(0))?;
        let last = changes.into_iter().rev().find(|change| {
            let evidence = matches!(
                change.what,
                ChangeKind::GateVerdict { .. } | ChangeKind::LandingResult { .. }
            );
            change.bead == *bead && change.actor == Actor::Daemon && evidence
        });
        Ok(match last.map(|change| change.what) {
            Some(ChangeKind::LandingResult {
                result: LandingResult::Landed { commit },
            }) => Some(commit),
            _ => None,
        })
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
        let last = changes.last().map_or(ChangeSeq(0), |change| change.seq);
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
                last,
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
    /// same head. That is the gate run again on a base that moved. A landing
    /// the remote refused is no end as long as it is still asked for, or
    /// when something came of it since.
    pub(crate) fn green_again(
        &self,
        state: &LedgerState,
        change: &Change,
    ) -> Result<bool, BeadError> {
        let ChangeKind::GateVerdict {
            head,
            verdict: Verdict::Green,
            ..
        } = &change.what
        else {
            return Ok(false);
        };
        let changes = self.store.changes_since(ChangeSeq(0))?;
        let asked = Reaction::Land {
            bead: change.bead.clone(),
            head: head.clone(),
        };
        let asked = state.reactions.iter().any(|held| held.reaction == asked);
        let ended = changes.iter().any(|later| {
            let result = matches!(later.what, ChangeKind::LandingResult { .. });
            result && later.seq > change.seq && later.bead == change.bead
        });
        let goes_on = asked || ended;
        let before = changes.iter().rev().find(|earlier| {
            let evidence = match &earlier.what {
                ChangeKind::GateVerdict { .. } => true,
                ChangeKind::LandingResult {
                    result: LandingResult::Refused,
                } => !goes_on,
                ChangeKind::LandingResult { .. } => true,
                _ => false,
            };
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

    /// Looks after a landing nobody asks about at this moment.
    pub(crate) fn land_step(
        &mut self,
        state: &mut LedgerState,
        at: usize,
        now: Timestamp,
    ) -> Result<Next, LedgerError> {
        Ok(match self.consider(state, at, false, now)? {
            Looked::Dropped | Looked::Came(_) => Next::Again,
            Looked::May(_) | Looked::Waits(_) => Next::On,
        })
    }

    /// Looks how it stands with a landing in the ledger, and puts down what
    /// came of it.
    ///
    /// The head may land only when all of this holds at this moment: go is
    /// in effect, no hold is, the bead is open, and the latest verdict on
    /// the bead is green for exactly this head on the base as the forge has
    /// it now. That base is saved before anybody is told. When the base
    /// moved since the verdict, the gate runs again first and the landing
    /// waits for it. Whether it landed is asked of the forge, whoever put it
    /// there.
    ///
    /// `asked` says that somebody waits for the answer. Without that the
    /// coordinating role is woken when a head may land that could not
    /// before, once.
    ///
    /// What came of it is put down as a fact in the same save that takes
    /// the reaction from the ledger; a bead whose latest head landed is put
    /// down to be closed with it.
    fn consider(
        &mut self,
        state: &mut LedgerState,
        at: usize,
        asked: bool,
        now: Timestamp,
    ) -> Result<Looked, LedgerError> {
        let mine = state.reactions[at].reaction.clone();
        let Reaction::Land { bead, head } = &mine else {
            return Ok(Looked::Waits(String::new()));
        };
        let twice = state.reactions[..at]
            .iter()
            .any(|held| held.reaction == mine);
        let gate_of = |held: &ReactionIntent| match &held.reaction {
            Reaction::RunGate { bead: other, head } if other == bead => Some(head.clone()),
            _ => None,
        };
        let gated: Vec<CommitId> = state.reactions.iter().filter_map(gate_of).collect();
        if twice {
            self.drop_reaction(state, at)?;
            return Ok(Looked::Dropped);
        }
        // Another head was reported for the bead since: this one does not
        // land any more. It may have landed before.
        let newer = state.replaced(bead, head) || gated.iter().any(|other| other != head);
        let free = match self.way(bead) {
            Way::Free => true,
            Way::Wait => false,
            Way::Gone => return self.no_landing(state, at),
        };

        // It may have landed by now, also when it may no more: under a hold
        // too, for to write that down lands nothing.
        let mut onto = state.reactions[at].base.clone();
        if onto.is_none() && asked && !free {
            let judged = self.judged(bead).ok().flatten();
            let judged = judged.filter(|judged| judged.head == *head);
            onto = judged.map(|judged| judged.base);
        }
        let mut standing = None;
        if let Some(onto) = onto {
            let told = state.reactions[at].told || !free;
            if !asked && told && !newer && gated.is_empty() {
                match self.forge.base() {
                    // Nothing happened there since the last look.
                    Ok(tip) if tip == onto => {
                        self.note_unseen(state, at, None)?;
                        return Ok(Looked::Waits(String::new()));
                    }
                    Ok(_) => {}
                    Err(error) => return self.not_seen(state, at, asked, &error),
                }
            }
            match self.forge.standing(bead, head, &onto) {
                Ok(Standing::Landed { commit }) => return self.landed(state, at, commit, now),
                Err(error @ ForgeError::Unavailable { .. }) if free || newer => {
                    return self.not_seen(state, at, asked, &error);
                }
                other => standing = Some((onto, other)),
            }
        }
        if newer {
            return self.no_landing(state, at);
        }
        if !free {
            let held = &mut state.reactions[at];
            // Who asked got a no, and is woken when it may land.
            let mut changed = asked && std::mem::take(&mut held.told);
            if let Some((_, Err(ForgeError::BaseMoved { .. }))) = standing {
                changed |= held.base.take().is_some();
                held.told = false;
            }
            if changed {
                self.ledger.save(state)?;
            }
            return Ok(Looked::Waits(self.why_wait(bead)));
        }
        // The gate runs for it, or its verdict is not on the bead yet.
        let coming = state.facts.iter().any(|fact| fact.bead == *bead);
        if !gated.is_empty() || coming {
            if !gated.is_empty() && state.reactions[at].base.take().is_some() {
                state.reactions[at].told = false;
                self.ledger.save(state)?;
            }
            return Ok(Looked::Waits("the gate runs for it".to_owned()));
        }
        let green = match self.judged(bead) {
            Ok(Some(judged)) if judged.head == *head && judged.verdict == Verdict::Green => judged,
            // The latest verdict is red or for another head: no landing.
            Ok(_) => return self.no_landing(state, at),
            Err(error) => return Ok(Looked::Waits(error.to_string())),
        };
        let standing = match standing {
            Some((onto, standing)) if onto == green.base => standing,
            _ => self.forge.standing(bead, head, &green.base),
        };
        match standing {
            Ok(Standing::Landed { commit }) => self.landed(state, at, commit, now),
            Ok(Standing::Conflict) => self.came(state, at, LandingResult::Conflict, now),
            Ok(Standing::Ready(may)) => {
                let held = &mut state.reactions[at];
                let new = !held.told || held.base.as_ref() != Some(&green.base);
                if new {
                    held.base = Some(green.base);
                    held.told = true;
                    held.failed = None;
                }
                let seen = held.unseen.take().is_some();
                let knows = asked && forget_may_land(state, bead);
                if new && !asked {
                    self.tell_it_may_land(state, bead, green.last, now);
                }
                if new || seen || knows {
                    self.ledger.save(state)?;
                }
                Ok(Looked::May(may))
            }
            Err(ForgeError::BaseMoved { .. }) => {
                // A verdict for another base is no verdict for this one.
                let again = Reaction::RunGate {
                    bead: bead.clone(),
                    head: head.clone(),
                };
                let held = &mut state.reactions[at];
                (held.base, held.unseen, held.failed) = (None, None, None);
                held.told = false;
                let intent = ReactionIntent::new(held.change, again, BASE_MOVED, now);
                state.reactions.push(intent);
                forget_may_land(state, bead);
                self.ledger.save(state)?;
                Ok(Looked::Waits(MOVED.to_owned()))
            }
            Err(error @ ForgeError::Unavailable { .. }) => self.not_seen(state, at, asked, &error),
        }
    }

    /// Nothing is left to land.
    fn no_landing(&mut self, state: &mut LedgerState, at: usize) -> Result<Looked, LedgerError> {
        if let Reaction::Land { bead, .. } = state.reactions[at].reaction.clone() {
            forget_may_land(state, &bead);
        }
        self.drop_reaction(state, at)?;
        Ok(Looked::Dropped)
    }

    /// Why nothing may be done for a bead now, in words.
    fn why_wait(&self, bead: &BeadId) -> String {
        match self.store.steering().effective(&self.store, bead) {
            Ok(effective) => match effective.hold {
                Some(by) => format!("a hold on {by} is in effect"),
                None => "no go is in effect".to_owned(),
            },
            Err(error) => error.to_string(),
        }
    }

    /// The forge could not say how it stands: keeps why. Who asked got a
    /// no, and is woken when it may land.
    fn not_seen(
        &mut self,
        state: &mut LedgerState,
        at: usize,
        asked: bool,
        error: &ForgeError,
    ) -> Result<Looked, LedgerError> {
        let why = error.to_string();
        if asked && std::mem::take(&mut state.reactions[at].told) {
            self.ledger.save(state)?;
        }
        self.note_unseen(state, at, Some(why.clone()))?;
        Ok(Looked::Waits(why))
    }

    fn note_unseen(
        &mut self,
        state: &mut LedgerState,
        at: usize,
        why: Option<String>,
    ) -> Result<(), LedgerError> {
        if state.reactions[at].unseen == why {
            return Ok(());
        }
        state.reactions[at].unseen = why;
        self.ledger.save(state)
    }

    /// Wakes the coordinating role for a head that may land now, unless a
    /// summon about it is on its way.
    ///
    /// Each time it has to wait anew gives a summon of its own, so its
    /// number is that of the latest change there is (`last`). Heads that may
    /// land at the same moment would have the same: the next one takes the
    /// number before.
    fn tell_it_may_land(
        &self,
        state: &mut LedgerState,
        bead: &BeadId,
        last: ChangeSeq,
        now: Timestamp,
    ) {
        let about_it = |id: &SummonId| id.rule().as_str() == MAY_LAND_RULE;
        let on_its_way = state.intents.iter().any(|(id, intent)| {
            let unread = intent.receipt.is_none() && intent.stalled.is_none();
            about_it(id) && intent.bead == *bead && unread
        });
        if on_its_way {
            return;
        }
        let taken = |seq: u64| {
            let ids = state.intents.keys().chain(state.ran.keys());
            ids.filter(|id| about_it(id)).any(|id| id.seq().0 == seq)
        };
        let after = (1..=last.0).rev().find(|seq| !taken(*seq));
        let after = after.map_or(last, ChangeSeq);
        let reason = format!(
            "The head of this bead may land now: run `maykr land {bead}`. Nothing lands by itself."
        );
        let seat = self.coordinator();
        wake(state, (MAY_LAND_RULE, &seat), (bead, after), reason, now);
    }

    fn landed(
        &mut self,
        state: &mut LedgerState,
        at: usize,
        commit: CommitId,
        now: Timestamp,
    ) -> Result<Looked, LedgerError> {
        self.came(state, at, LandingResult::Landed { commit }, now)
    }

    /// Saves what came of a landing.
    fn came(
        &mut self,
        state: &mut LedgerState,
        at: usize,
        result: LandingResult,
        now: Timestamp,
    ) -> Result<Looked, LedgerError> {
        let Reaction::Land { bead, head } = state.reactions.remove(at).reaction else {
            return Ok(Looked::Dropped);
        };
        forget_may_land(state, &bead);
        // A newer head may have been reported while this landing was under
        // way: then the bead waits for that one.
        if matches!(result, LandingResult::Landed { .. }) && !state.replaced(&bead, &head) {
            state.offered.remove(&bead);
            if !state.closing.contains(&bead) {
                state.closing.push(bead.clone());
            }
        }
        state.facts.push(FactIntent {
            bead,
            fact: Fact::LandingResult {
                result: result.clone(),
            },
            at: now,
            after: state.cursor,
        });
        self.ledger.save(state)?;
        Ok(Looked::Came(result))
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
    /// such a go: it covers what it did not before. So is a move by the
    /// Slayer, for what comes under a go by it.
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
        if !is_go(go) && !widened && !is_move(go) {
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
