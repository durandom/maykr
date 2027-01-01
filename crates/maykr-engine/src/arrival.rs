//! A head that was reported done and on which the gate cannot start.
//!
//! The gate is tried again at every beat, and that must not go on in
//! silence. Who is told depends on whose fault it is:
//!
//! ```text
//! the gate looked and the head is not there   the seat that reported it is woken, once
//!                                             per report, `NOT_ARRIVED_PROMPTS` times;
//!                                             after that the coordinating role is
//! the gate or the forge cannot be asked,      the coordinating role is woken, once,
//! or the check could not run                  when it has lasted for `FAULT_AFTER`
//! ```
//!
//! How a head gets to the gate is not known here: it is the contract of the
//! Project with its seats, and stands in the role files. The seat is told
//! what did not arrive, in the words of the gate, and to check that against
//! its contract. What it is told is a file (`Config::not_arrived`).
//!
//! What was found stays in the ledger (`LedgerState::stuck`) until the gate
//! starts, so `waits` can say it without asking anybody.

use std::time::Duration;

use maykr_core::{
    BeadId, BeadStore, ChangeSeq, Forge, Gate, GateError, Intent, Ledger, LedgerError, LedgerState,
    Mux, RuleId, SeatAddress, Stuck, SummonId, Timestamp,
};

use crate::Engine;
use crate::engine::later;

/// What a seat is told whose head did not arrive, unless the configuration
/// has another text.
pub const DEFAULT_NOT_ARRIVED: &str = include_str!("../prompts/not-arrived.md");

/// Where such a text says what did not arrive, in the words of the gate.
pub const WHAT: &str = "{what}";

/// The rule id in the id of a summon that no rule gave: a head that was
/// reported did not arrive.
pub const NOT_ARRIVED_RULE: &str = "not-arrived";

/// The rule id in the id of a summon that no rule gave: the gate cannot
/// start, and the seat that reported can do nothing about it.
pub const GATE_FAULT_RULE: &str = "gate-fault";

/// How often in a row the seat of a bead is woken for a head that did not
/// arrive. After that the coordinating role is.
pub const NOT_ARRIVED_PROMPTS: u32 = 3;

/// How long a fault that is not the seat's may last before the coordinating
/// role is woken. Most pass by themselves.
pub const FAULT_AFTER: Duration = Duration::from_secs(300);

/// A reason without the point at its end: the text around it has its own.
fn bare(reason: &str) -> &str {
    reason.trim().trim_end_matches('.')
}

/// Puts a summon that no rule gave into the state.
pub(crate) fn wake(
    state: &mut LedgerState,
    (rule, seat): (&str, &SeatAddress),
    (bead, change): (&BeadId, ChangeSeq),
    reason: String,
    now: Timestamp,
) {
    if let Ok(rule) = rule.parse::<RuleId>() {
        let id = SummonId::new(change, &rule, seat);
        let intent = Intent::new(bead.clone(), reason, now);
        state.intents.entry(id).or_insert(intent);
    }
}

/// The gate has started on the head of a bead, or there is nothing left to
/// gate: what stood in the way is forgotten, and a summon about it that
/// nothing was done about yet is taken back. Says whether that changed
/// anything; the caller saves.
pub(crate) fn no_longer_stuck(state: &mut LedgerState, bead: &BeadId) -> bool {
    if state.stuck.remove(bead).is_none() {
        return false;
    }
    state.intents.retain(|id, intent| {
        let about_it = [NOT_ARRIVED_RULE, GATE_FAULT_RULE].contains(&id.rule().as_str());
        !(about_it && intent.bead == *bead && intent.fired_at.is_none())
    });
    true
}

impl<S: BeadStore, M: Mux, L: Ledger, G: Gate, F: Forge> Engine<S, M, L, G, F> {
    /// The gate cannot start on the head of a bead that was reported by the
    /// change `about` names: notes why, and wakes who can do something about
    /// it. What it puts down is saved in one step, and nothing is saved when
    /// nothing is new.
    pub(crate) fn cannot_start(
        &mut self,
        state: &mut LedgerState,
        about: (&BeadId, ChangeSeq),
        why: &GateError,
        now: Timestamp,
    ) -> Result<(), LedgerError> {
        let (bead, change) = about;
        let before = state.stuck.get(bead).cloned();
        let mut stuck = before.clone().unwrap_or_default();
        match why {
            GateError::HeadMissing { reason } => {
                stuck.reason.clone_from(reason);
                // The gate could look: a fault there was is over.
                stuck.fault_since = None;
                stuck.told = false;
                if stuck.woken_for != Some(change) {
                    self.tell_of_missing(state, about, &mut stuck, now);
                }
            }
            GateError::Unavailable { .. } => {
                stuck.reason = why.to_string();
                self.tell_of_fault(state, about, &mut stuck, now);
            }
        }
        if before.as_ref() == Some(&stuck) {
            return Ok(());
        }
        state.stuck.insert(bead.clone(), stuck);
        self.ledger.save(state)
    }

    /// Wakes the owner of the bead, or the coordinating role when the owner
    /// was woken often enough or there is none. An owner that is at work or
    /// being woken is left alone until that is over: it may report anew.
    fn tell_of_missing(
        &self,
        state: &mut LedgerState,
        about: (&BeadId, ChangeSeq),
        stuck: &mut Stuck,
        now: Timestamp,
    ) {
        // A store that cannot say is asked again at the next beat.
        let Ok(held) = self.store.show(about.0) else {
            return;
        };
        let what = bare(&stuck.reason);
        let (seat, reason) = match held.owner.map(|owner| owner.seat) {
            Some(seat) if stuck.prompts < NOT_ARRIVED_PROMPTS => {
                if state.intents.keys().any(|id| *id.seat() == seat) {
                    return;
                }
                let reason = self.config.not_arrived.replace(WHAT, what);
                stuck.prompts += 1;
                (seat, reason)
            }
            owner => {
                let told = match owner {
                    Some(seat) => format!("{seat} was woken for it {} times", stuck.prompts),
                    None => "Nobody owns the bead".to_owned(),
                };
                let reason = format!(
                    "What was reported done on this bead did not arrive at the gate: {what}. \
                     {told}. See `maykr waits`."
                );
                (self.coordinator(), reason)
            }
        };
        stuck.woken_for = Some(about.1);
        wake(state, (NOT_ARRIVED_RULE, &seat), about, reason, now);
    }

    /// Wakes the coordinating role when a fault that is not the seat's has
    /// lasted, once for as long as it does.
    fn tell_of_fault(
        &self,
        state: &mut LedgerState,
        about: (&BeadId, ChangeSeq),
        stuck: &mut Stuck,
        now: Timestamp,
    ) {
        let since = *stuck.fault_since.get_or_insert(now);
        if stuck.told || now < later(since, FAULT_AFTER) {
            return;
        }
        stuck.told = true;
        let reason = format!(
            "The gate cannot start for the head reported on this bead: {}. It is tried again by \
             itself. The seat that reported can do nothing about it. See `maykr waits`.",
            bare(&stuck.reason)
        );
        let seat = self.coordinator();
        wake(state, (GATE_FAULT_RULE, &seat), about, reason, now);
    }

    /// The seat of the role that coordinates the Project.
    pub(crate) fn coordinator(&self) -> SeatAddress {
        SeatAddress {
            role: self.rules.coordinator().clone(),
            project: self.config.project.clone(),
            bead: None,
        }
    }
}
