//! The tick: the engine looks at every summon that is not settled and asks
//! the mux what became of it.

use vega_core::{
    BeadStore, Ledger, LedgerError, LedgerState, Mux, Stall, Stalled, SummonId, Timestamp,
};

use crate::engine::later;
use crate::{Engine, EngineError, Step};

/// What a tick found and did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ticked {
    /// Every intent that is not settled, in the order of the changes, with
    /// what was done about it or why nothing was.
    pub summons: Vec<(SummonId, Step)>,
    /// The notice-worthy states found by this tick and recorded in the
    /// ledger. Each is listed once, by the tick that found it.
    pub stalled: Vec<(SummonId, Stall)>,
    /// A save failed and the tick stopped there. What it had done by then
    /// stands; the next tick finds it and takes up the rest.
    pub not_saved: Option<LedgerError>,
}

impl<S: BeadStore, M: Mux, L: Ledger> Engine<S, M, L> {
    /// Reconciles the ledger with what the mux says, for every intent that
    /// has neither a receipt nor a refusal.
    ///
    /// An intent nothing was done about yet, after a crash or because the
    /// cap, a hold or an unknown stood in the way, is carried out now if it
    /// can be. For an intent that was carried out, the mux is asked about
    /// the seat. A session runs: wait; past the receipt deadline that is
    /// recorded as notice-worthy, and still no second session is started.
    /// No session runs, for certain: one is started again under the same
    /// id, and counted. The Arena cannot be asked: nothing is done, and the
    /// answer says why.
    pub fn tick(&mut self, now: Timestamp) -> Result<Ticked, EngineError> {
        let mut state = self.ledger.load()?;
        let open = state
            .intents
            .iter()
            .filter(|(_, intent)| !intent.is_settled());
        let open: Vec<SummonId> = open.map(|(id, _)| id.clone()).collect();
        let mut ticked = Ticked {
            summons: Vec::new(),
            stalled: Vec::new(),
            not_saved: None,
        };
        let stall = |state: &LedgerState, id: &SummonId| {
            let stalled = state.intents.get(id).and_then(|i| i.stalled.as_ref());
            stalled.map(|stalled| stalled.why)
        };
        for id in open {
            let before = stall(&state, &id);
            let step = match self.reconcile(&mut state, &id, now) {
                Ok(step) => step,
                Err(error) => {
                    ticked.not_saved = Some(error);
                    break;
                }
            };
            if let Some(found) = stall(&state, &id)
                && before != Some(found)
            {
                ticked.stalled.push((id.clone(), found));
            }
            ticked.summons.push((id, step));
        }
        Ok(ticked)
    }

    fn reconcile(
        &mut self,
        state: &mut LedgerState,
        id: &SummonId,
        now: Timestamp,
    ) -> Result<Step, LedgerError> {
        let fired_at = state.intents.get(id).and_then(|intent| intent.fired_at);
        if let Some(fired_at) = fired_at {
            match self.session_of(id.seat()) {
                // Unknown stops: neither a second session nor a notice.
                Err(reason) => return Ok(Step::Unknown { reason }),
                Ok((_, Some(_))) => {
                    if now <= later(fired_at, self.config.receipt_deadline) {
                        return Ok(Step::Running);
                    }
                    if let Some(intent) = state.intents.get_mut(id)
                        && intent.stalled.is_none()
                    {
                        intent.stalled = Some(Stalled {
                            why: Stall::ReceiptOverdue,
                            since: now,
                        });
                        self.ledger.save(state)?;
                    }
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
