//! The tick: the engine looks at every summon that is not settled and asks
//! the mux what became of it.

use std::collections::{BTreeMap, BTreeSet};

use maykr_core::{
    ArenaName, BeadId, BeadStore, Forge, Gate, Ledger, LedgerError, LedgerState, Mux, MuxError,
    SeatAddress, Stall, SummonId, Timestamp,
};

use crate::engine::later;
use crate::pace::Stage;
use crate::{Engine, EngineError, Pending, Step};

/// What a tick found and did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ticked {
    /// Every intent that is not settled, in the order of the changes, with
    /// what was done about it or why nothing was.
    pub summons: Vec<(SummonId, Step)>,
    /// The notice-worthy states found by this tick and recorded in the
    /// ledger. Each is listed once, by the tick that found it.
    pub stalled: Vec<(SummonId, Stall)>,
    /// The seats whose session ended without a report, as this tick found:
    /// a crash. The fact is recorded on the bead.
    pub crashed: Vec<SeatAddress>,
    /// The seats whose running session this tick found silent. A session is
    /// in here at every look, until somebody was told of it.
    pub silent: Vec<SeatAddress>,
    /// The beads whose lease this tick found run out.
    pub expired: Vec<BeadId>,
    /// The Arenas of the Project that could not be asked at this tick.
    /// Nothing is started or stopped there and no session there is taken
    /// for crashed; what does not need them goes on.
    pub unreachable: Vec<ArenaName>,
    /// The Arenas of the Project that were asked at this tick and would not
    /// say which sessions they have, with the reason. Nothing is started or
    /// stopped there either. But they are not away: the reason says what has
    /// to be put right, and nobody but a person can do it.
    pub refused: BTreeMap<ArenaName, String>,
    /// A save failed and the tick stopped there. What it had done by then
    /// stands; the next tick finds it and takes up the rest.
    pub not_saved: Option<LedgerError>,
}

impl<S: BeadStore, M: Mux, L: Ledger, G: Gate, F: Forge> Engine<S, M, L, G, F> {
    /// Looks after what the daemon has in hand, then reconciles the ledger
    /// with what the mux says, for every intent that has neither a receipt
    /// nor a refusal.
    ///
    /// First every Arena is asked which sessions it has. Then the facts that
    /// are put down are recorded, and the programs of sessions that reported
    /// a while ago are stopped, and once more those that are gone without a
    /// stop of the daemon's (`hidden`). Then every seat with
    /// a session in work is asked about: a session that is gone without a
    /// report has crashed, and the fact goes on its bead; one that stopped
    /// without a report is reminded (`silence`). Then the leases: renewed
    /// while the session of the owner runs, recorded as run out when they
    /// are.
    ///
    /// An intent nothing was done about yet, after a crash or because the
    /// cap, a hold or an unknown stood in the way, is carried out now if it
    /// can be. For an intent that was carried out, the mux is asked about
    /// the seat. Its own session runs: wait; past the receipt deadline the
    /// Slayer is told, and still no second session is started.
    /// Another session runs for the seat: it was pointed to the summon, and
    /// is pointed to it again when the pointer went unanswered (`deliver`).
    /// No session runs, for certain: one is started again under the same
    /// id, and counted. The Arena cannot be asked: nothing is done, and the
    /// answer says why.
    ///
    /// When its time is over (`paced`), it stops between two pieces of this
    /// and says where (`cut`): the next tick goes on there.
    pub fn tick(&mut self, now: Timestamp) -> Result<Ticked, EngineError> {
        let mut state = self.ledger.load()?;
        let new = self.look(&mut state, now);
        let mut ticked = Ticked {
            summons: Vec::new(),
            stalled: Vec::new(),
            crashed: Vec::new(),
            silent: Vec::new(),
            expired: Vec::new(),
            unreachable: state.unreachable.iter().cloned().collect(),
            refused: state.refused.clone(),
            not_saved: None,
        };
        if new && let Err(error) = self.ledger.save(&state) {
            ticked.not_saved = Some(error);
            return Ok(ticked);
        }
        for stage in self.pace_tick() {
            if self.over(stage, String::new) {
                break;
            }
            let done = match stage {
                Stage::Endings => self
                    .settle(&mut state)
                    .and_then(|()| self.stop_what_is_gone(&mut state, now))
                    .and_then(|()| self.endings(&mut state, now)),
                Stage::Sessions => self.sessions(&mut state, now, &mut ticked),
                // `leases` goes on with the worktrees.
                Stage::Leases | Stage::Trees => self.leases(&mut state, now, &mut ticked),
                Stage::Reactions => self.carry_on(&mut state, now),
                // Before anything is started: a session that ended takes a
                // place.
                Stage::Tidy => {
                    self.tidy();
                    Ok(())
                }
                Stage::Summons => self.summons(&mut state, now, &mut ticked),
            };
            if let Err(error) = done {
                ticked.not_saved = Some(error);
                break;
            }
        }
        Ok(ticked)
    }

    /// Reconciles every open summon.
    fn summons(
        &mut self,
        state: &mut LedgerState,
        now: Timestamp,
        ticked: &mut Ticked,
    ) -> Result<(), LedgerError> {
        let open = state
            .intents
            .iter()
            .filter(|(_, intent)| !intent.is_settled());
        let open: Vec<SummonId> = open.map(|(id, _)| id.clone()).collect();
        let stall = |state: &LedgerState, id: &SummonId| {
            let stalled = state.intents.get(id).and_then(|i| i.stalled.as_ref());
            stalled.map(|stalled| stalled.why)
        };
        for id in self.left(Stage::Summons, open, ToString::to_string) {
            if self.enough(Stage::Summons, || id.to_string()) {
                break;
            }
            let before = stall(state, &id);
            let step = self.reconcile(state, &id, now)?;
            if let Some(found) = stall(state, &id)
                && before != Some(found)
            {
                ticked.stalled.push((id.clone(), found));
            }
            ticked.summons.push((id, step));
        }
        Ok(())
    }

    /// Asks every Arena of the Project which sessions it has, and notes in
    /// the state what each says, or that it does not. Gives whether that
    /// changed anything.
    ///
    /// An Arena that is away and one that refuses to answer are two things.
    /// The first comes back by itself. The second was reached, and says what
    /// is in the way there.
    fn look(&self, state: &mut LedgerState, now: Timestamp) -> bool {
        let known = |state: &LedgerState| {
            let LedgerState {
                unreachable,
                refused,
                ran,
                started,
                ..
            } = state;
            (
                unreachable.clone(),
                refused.clone(),
                ran.clone(),
                started.clone(),
            )
        };
        let before = known(state);
        state.unreachable.clear();
        state.refused.clear();
        // Of a role that is gone nobody can ask for a session. And one of
        // another Project, in a ledger that was copied or damaged, is not
        // this one's to stop.
        let ours = |seat: &SeatAddress| seat.project == self.config.project;
        let looked_after = |id: &SummonId| ours(id.seat()) && self.role(id.seat()).is_some();
        state.ran.retain(|id, _| looked_after(id));
        state.started.retain(|id, _| looked_after(id));
        self.keep_the_time(state, now);
        let arenas: BTreeSet<&ArenaName> = self.config.roles.values().map(|r| &r.arena).collect();
        for arena in arenas {
            match self.mux.list(arena) {
                Ok(sessions) => self.note_sessions(state, arena, &sessions, now),
                Err(MuxError::Failed { reason, .. }) => {
                    state.refused.insert(arena.clone(), reason);
                }
                Err(MuxError::Unreachable { .. } | MuxError::NotRunning { .. }) => {
                    state.unreachable.insert(arena.clone());
                }
            }
        }
        known(state) != before
    }

    fn reconcile(
        &mut self,
        state: &mut LedgerState,
        id: &SummonId,
        now: Timestamp,
    ) -> Result<Step, LedgerError> {
        let seat = id.seat();
        // It could be started when it was put down, and the configuration is
        // another one since.
        if let Err(why) = self.configured(seat) {
            let told = format!(
                "The summon {id} waits: no session can be started for {seat}, for {why}. It is \
                 carried out when that has changed."
            );
            self.stall(state, id, Stall::NoSeat, told, now)?;
            return Ok(Step::Pending(Pending::NoSeat { why }));
        }
        let fired_at = state.intents.get(id).and_then(|intent| intent.fired_at);
        if let Some(fired_at) = fired_at {
            match self.session_of(state, seat) {
                // Unknown stops: neither a second session nor a notice.
                Err(reason) => return Ok(Step::Unknown { reason }),
                // The session of the seat was pointed to it: the pointer
                // has a rhythm of its own, under the same rules as before.
                Ok((_, Some(session))) if session.id != *id => {}
                Ok((arena, Some(_))) => {
                    if now <= later(fired_at, self.config.receipt_deadline) {
                        return Ok(Step::Running);
                    }
                    let told = format!(
                        "The session of {seat} was started for the summon {id} and did not fetch \
                         its brief in {} seconds. No second one is started beside it. Look at it \
                         on {arena}: once it has ended, another one is started, up to {} in all.",
                        self.config.receipt_deadline.as_secs(),
                        self.config.max_starts
                    );
                    self.stall(state, id, Stall::ReceiptOverdue, told, now)?;
                    return Ok(Step::Overdue);
                }
                // The Arena was asked and no session runs for the seat: the
                // wake did not arrive.
                Ok((_, None)) => {}
            }
        }
        self.fire(state, id, now)
    }
}
