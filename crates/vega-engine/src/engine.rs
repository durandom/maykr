//! The engine and its pump: from a change to a session.

use thiserror::Error;
use vega_core::rule::{Outcome, RuleSet, SeatScope};
use vega_core::steering::Guarded;
use vega_core::{
    ArenaName, BeadError, BeadId, BeadStore, ChangeSeq, Intent, LaunchSpec, Ledger, LedgerError,
    LedgerState, Mux, Reaction, SeatAddress, Session, Stall, Stalled, Started, SummonId, Timestamp,
};

use crate::step::{NoSeat, Pending, Step, Undeliverable};
use crate::{Config, ConfigError, RoleConfig};

/// The daemon's core for one Project. See the crate.
#[derive(Debug)]
pub struct Engine<S, M, L> {
    pub(crate) store: Guarded<S>,
    pub(crate) mux: M,
    pub(crate) ledger: L,
    pub(crate) rules: RuleSet,
    pub(crate) config: Config,
}

/// Why an entry point did nothing at all. The ledger is as it was.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum EngineError {
    #[error(transparent)]
    Store(#[from] BeadError),
    #[error(transparent)]
    Ledger(#[from] LedgerError),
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
    /// change, as the rules gave them. The engine does nothing about them.
    pub reactions: Vec<(ChangeSeq, Reaction)>,
    /// The summons no session can be started for.
    pub undeliverable: Vec<Undeliverable>,
    /// The cursor and the intents were saved, then a later save failed and
    /// the engine stopped there. What it had done by then stands; the next
    /// tick finds it and takes up the intents that are left.
    pub not_saved: Option<LedgerError>,
}

/// The text sent to a running session in place of a second session: a
/// pointer to the summon whose brief it shall fetch.
pub fn pointer(id: &SummonId) -> String {
    format!("A new summon waits for your seat. Fetch its brief: {id}")
}

impl<S: BeadStore, M: Mux, L: Ledger> Engine<S, M, L> {
    /// An engine over a guarded work store, a mux and a ledger. It holds
    /// nothing else: built anew over the same three, it goes on where the
    /// last one stopped.
    pub fn new(
        store: Guarded<S>,
        mux: M,
        ledger: L,
        rules: RuleSet,
        config: Config,
    ) -> Result<Self, ConfigError> {
        config.check()?;
        Ok(Self {
            store,
            mux,
            ledger,
            rules,
            config,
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
    /// as they are now and the attempts from the ledger. Every summon that
    /// comes out becomes an intent under its id. The cursor, the intents and
    /// the attempts are then saved in one step, and only after that is
    /// anything started. When that save fails, nothing was started and the
    /// next pump reads the same changes and computes the same ids.
    pub fn pump(&mut self, now: Timestamp) -> Result<Pumped, EngineError> {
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
            let bead = self.store.show(&change.bead)?;
            let steering = self.store.steering();
            let project = self.config.project.clone();
            let mut context = steering.match_context(&self.store, project, &change.bead)?;
            if let Some(attempts) = state.attempts.get(&change.bead) {
                context.attempts = attempts.clone();
            }
            let explanation = self.rules.explain(change, &bead, &context);

            // A rule that gave something has used one attempt, whether it
            // gave its reaction or what follows its bound.
            for rule in &explanation.rules {
                if let Outcome::Fired(_) | Outcome::AfterBound(_) = rule.outcome {
                    let attempts = state.attempts.entry(change.bead.clone()).or_default();
                    *attempts.entry(rule.rule.clone()).or_insert(0) += 1;
                }
            }

            for reaction in explanation.reactions() {
                let Reaction::Summon { seat, rule, reason } = reaction else {
                    pumped.reactions.push((change.seq, reaction));
                    continue;
                };
                if let Err(why) = self.fits(&seat)? {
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
                state
                    .intents
                    .entry(id.clone())
                    .or_insert_with(|| Intent::new(change.bead.clone(), reason, now));
                new.push(id);
            }
            state.cursor = change.seq;
        }

        // The one atomic step. Nothing is started before it.
        self.ledger.save(&state)?;
        pumped.cursor = state.cursor;

        for id in new {
            if state.intents.get(&id).is_some_and(Intent::is_settled) {
                continue;
            }
            match self.fire(&mut state, &id, now) {
                Ok(step) => pumped.summons.push((id, step)),
                Err(error) => {
                    pumped.not_saved = Some(error);
                    break;
                }
            }
        }
        Ok(pumped)
    }

    /// Whether a session can be started for a seat at all.
    fn fits(&self, seat: &SeatAddress) -> Result<Result<(), NoSeat>, BeadError> {
        if seat.project != self.config.project {
            return Ok(Err(NoSeat::OtherProject));
        }
        let Some(role) = self.config.roles.get(&seat.role) else {
            return Ok(Err(NoSeat::UnknownRole));
        };
        Ok(match (role.scope, &seat.bead) {
            (SeatScope::Project, None) => Ok(()),
            (SeatScope::Project, Some(_)) => Err(NoSeat::BeadGiven),
            (SeatScope::Bead, None) => Err(NoSeat::BeadMissing),
            (SeatScope::Bead, Some(bead)) => match self.store.show(bead) {
                Ok(_) => Ok(()),
                Err(BeadError::NotFound { id }) => Err(NoSeat::NoSuchBead { bead: id }),
                Err(error) => return Err(error),
            },
        })
    }

    /// Carries out one intent and saves what became of it. An error means:
    /// what was done stands, the ledger does not know it yet.
    pub(crate) fn fire(
        &mut self,
        state: &mut LedgerState,
        id: &SummonId,
        now: Timestamp,
    ) -> Result<Step, LedgerError> {
        let Some(intent) = state.intents.get_mut(id) else {
            return Ok(Step::Unknown {
                reason: format!("the ledger holds no intent {id}"),
            });
        };
        let before = intent.clone();
        let step = self.carry_out(id, intent, now);
        if *intent != before {
            self.ledger.save(state)?;
        }
        Ok(step)
    }

    /// Delivers to the running session of the seat or starts one, unless a
    /// hold, the cap or something unknown stands in the way.
    fn carry_out(&mut self, id: &SummonId, intent: &mut Intent, now: Timestamp) -> Step {
        let seat = id.seat();
        // Hold always wins: no start, and no pointer that makes a session
        // go on.
        match self.hold_on(&intent.bead, seat) {
            Ok(None) => {}
            Ok(Some(by)) => return Step::Pending(Pending::Held { by }),
            Err(error) => return unknown(error),
        }
        let (arena, running) = match self.session_of(seat) {
            Ok(found) => found,
            Err(reason) => return Step::Unknown { reason },
        };
        let fired = |intent: &mut Intent| {
            intent.fired_at = Some(now);
            intent.stalled = None;
        };

        if let Some(session) = running {
            if session.id == *id {
                // Started before a crash: the session is the one intended.
                fired(intent);
                return Step::Running;
            }
            return match self.mux.send(&arena, &session.id, &pointer(id)) {
                Ok(()) => {
                    fired(intent);
                    Step::Delivered { to: session.id }
                }
                Err(error) => unknown(error),
            };
        }

        if intent.starts >= self.config.max_starts {
            let spent = Stall::StartsSpent;
            if intent.stalled.as_ref().map(|stalled| stalled.why) != Some(spent) {
                intent.stalled = Some(Stalled {
                    why: spent,
                    since: now,
                });
            }
            return Step::Pending(Pending::StartsSpent {
                starts: intent.starts,
            });
        }
        let cap = self.config.cap;
        match self.running() {
            Ok(running) if running >= cap => {
                return Step::Pending(Pending::AtCap { running, cap });
            }
            Ok(_) => {}
            Err(reason) => return Step::Unknown { reason },
        }
        let spec = LaunchSpec::for_summon(id, &intent.bead);
        match self.mux.start(&arena, id, &spec) {
            Ok(Started::New) => {
                intent.starts += 1;
                fired(intent);
                Step::Started
            }
            Ok(Started::AlreadyExists) => {
                fired(intent);
                Step::Running
            }
            Err(error) => unknown(error),
        }
    }

    /// The bead a hold in effect comes from, for the bead of the change or
    /// for the bead of the seat.
    pub(crate) fn hold_on(
        &self,
        bead: &BeadId,
        seat: &SeatAddress,
    ) -> Result<Option<BeadId>, BeadError> {
        let steering = self.store.steering();
        for bead in std::iter::once(bead).chain(&seat.bead) {
            if let Some(by) = steering.effective(&self.store, bead)?.hold {
                return Ok(Some(by));
            }
        }
        Ok(None)
    }

    pub(crate) fn role(&self, seat: &SeatAddress) -> Option<&RoleConfig> {
        self.config.roles.get(&seat.role)
    }

    /// The Arena of a seat and the session that runs for the seat there, if
    /// one does. An error says why this cannot be known.
    pub(crate) fn session_of(
        &self,
        seat: &SeatAddress,
    ) -> Result<(ArenaName, Option<Session>), String> {
        let Some(role) = self.role(seat) else {
            return Err(format!("no role {} is configured", seat.role));
        };
        let arena = role.arena.clone();
        let sessions = self.mux.list(&arena).map_err(|error| error.to_string())?;
        let mut running = sessions
            .into_iter()
            .filter(|session| session.running && session.spec.seat == *seat);
        Ok((arena, running.next()))
    }

    /// How many sessions of the Project run, over all its Arenas. When one
    /// Arena cannot be asked the number is not known, and an error says so.
    fn running(&self) -> Result<u32, String> {
        let mut arenas: Vec<&ArenaName> = self.config.roles.values().map(|r| &r.arena).collect();
        arenas.sort();
        arenas.dedup();
        let mut running = 0;
        for arena in arenas {
            let sessions = self.mux.list(arena).map_err(|error| {
                format!(
                    "the running sessions of {} cannot be counted: {error}",
                    self.config.project
                )
            })?;
            let ours = |session: &&Session| {
                session.running && session.spec.seat.project == self.config.project
            };
            running += u32::try_from(sessions.iter().filter(ours).count()).unwrap_or(u32::MAX);
        }
        Ok(running)
    }
}

fn unknown(error: impl std::fmt::Display) -> Step {
    Step::Unknown {
        reason: error.to_string(),
    }
}
