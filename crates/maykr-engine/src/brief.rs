//! The brief: what a session fetches with its first call. Fetching it is the
//! receipt of the summon.

use maykr_core::{
    Actor, BeadError, BeadId, BeadStore, BeadUpdate, ChangeKind, ChangeSeq, ClaimNumber, Forge,
    Gate, Ledger, LedgerError, Mux, Receipt, Refused, SeatAddress, SessionEnd, SessionId, SummonId,
    Timestamp, Verdict,
};
use thiserror::Error;

use crate::engine::later;
use crate::{Engine, Mail, WAITING_ON};

/// The most bytes of the evidence of a red verdict a brief carries.
pub const EVIDENCE_IN_BRIEF: usize = 4096;

/// What a session needs to begin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Brief {
    pub summon: SummonId,
    /// The seat the session fills.
    pub seat: SeatAddress,
    /// The bead of the change it was woken for.
    pub bead: BeadId,
    /// Why it was woken: the reason of the rule. When that was a red
    /// verdict, the end of its evidence stands below: the file lies with the
    /// daemon, and the session may be on another host.
    pub reason: String,
    /// The number of the claim on the bead of its seat, when its role
    /// claims. The session needs it to renew and to release.
    pub claim: Option<ClaimNumber>,
    /// The mail of the seat that is not handled, oldest first.
    pub mail: Vec<Mail>,
}

/// Why there is no brief.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BriefError {
    /// The daemon never intended this summon.
    #[error("there is no summon {id}")]
    UnknownSummon { id: SummonId },

    /// The bead the seat would claim has another owner. An owner whose
    /// lease ran out is still the owner.
    #[error("bead {bead} is owned by {owner}")]
    OwnedByOther { bead: BeadId, owner: SeatAddress },

    /// The bead the seat would claim is closed.
    #[error("bead {bead} is closed")]
    Closed { bead: BeadId },

    /// A hold is in effect, from this bead. Hold always wins: no start.
    #[error("a hold is in effect, from bead {by}")]
    Held { by: BeadId },

    /// The work store could not be asked. Try again.
    #[error(transparent)]
    Store(#[from] BeadError),

    /// The ledger could not be read, or the receipt not saved. Try again.
    #[error(transparent)]
    Ledger(#[from] LedgerError),
}

impl BriefError {
    /// Whether the session must end without doing any work. When not, it
    /// shall fetch the brief again: nothing is known yet.
    pub fn must_end(&self) -> bool {
        !matches!(self, Self::Store(_) | Self::Ledger(_))
    }
}

impl<S: BeadStore, M: Mux, L: Ledger, G: Gate, F: Forge> Engine<S, M, L, G, F> {
    /// Hands a session its brief and records the receipt of the summon.
    ///
    /// When the role claims its bead, the claim is made here, for the seat:
    /// a seat that owns the bead already keeps its claim and gets its lease
    /// moved on. A bead with another owner refuses the brief for good.
    /// Under a hold there is no brief and no claim; the summon is kept and
    /// has its brief once the hold is cleared. Fetching twice is harmless:
    /// the same brief, the same claim, the same receipt.
    ///
    /// The seat has a session again, so an owner that waited no longer
    /// does. And when the ledger still holds the receipt of another session
    /// for the seat, that session is gone without a report: a crash, put
    /// down in the same save as the receipt.
    pub fn brief(
        &mut self,
        id: &SummonId,
        session: &SessionId,
        now: Timestamp,
    ) -> Result<Brief, BriefError> {
        let mut state = self.ledger.load()?;
        let Some(intent) = state.intents.get(id) else {
            return Err(BriefError::UnknownSummon { id: id.clone() });
        };
        let seat = id.seat();
        let claimed = seat.bead.as_ref().filter(|_| {
            let role = self.config.roles.get(&seat.role);
            role.is_some_and(|role| role.claims)
        });
        let refusal = |refused: &Refused, bead: &BeadId| match refused {
            Refused::OwnedByOther { owner } => BriefError::OwnedByOther {
                bead: bead.clone(),
                owner: owner.clone(),
            },
            Refused::Closed => BriefError::Closed { bead: bead.clone() },
        };
        if let Some(refused) = &intent.refused {
            return Err(refusal(refused, claimed.unwrap_or(&intent.bead)));
        }
        if let Some(by) = hold(&self.store, &intent.bead, seat)? {
            return Err(BriefError::Held { by });
        }
        let mut brief = Brief {
            summon: id.clone(),
            seat: seat.clone(),
            bead: intent.bead.clone(),
            reason: self.with_evidence(id.seq(), &intent.reason)?,
            claim: None,
            mail: self.unhandled(&state, seat)?,
        };
        let mine = |receipt: &Receipt| receipt.session == *session;
        let received = intent.receipt.as_ref().is_some_and(mine);

        if let Some(bead) = claimed {
            let lease_until = later(now, self.config.lease);
            match claim(&mut self.store, seat, bead, session, lease_until, now)? {
                Ok(number) => brief.claim = Some(number),
                Err(refused) => {
                    let error = refusal(&refused, bead);
                    if let Some(intent) = state.intents.get_mut(id) {
                        intent.refused = Some(refused);
                    }
                    self.ledger.save(&state)?;
                    return Err(error);
                }
            }
        }

        // Another session filled the seat and never reported: with a new
        // session in the seat it is certainly gone. That was a crash. A
        // summon it had received and this session fetches now goes on with
        // this one.
        let stale = state.intents.iter().any(|(held, intent)| {
            held.seat() == seat && intent.receipt.as_ref().is_some_and(|r| !mine(r))
        });
        if !received && let Some(intent) = state.intents.get_mut(id) {
            intent.receipt = Some(Receipt {
                session: session.clone(),
                at: now,
            });
        }
        if stale {
            let home = self.home(seat)?;
            self.end_session(
                &mut state,
                seat,
                Some(session),
                SessionEnd::Crashed,
                home,
                now,
            );
        }
        if stale || !received {
            self.ledger.save(&state)?;
            let _ = self.settle(&mut state);
        }
        Ok(brief)
    }

    /// The reason of a summon, with the end of the evidence below it when
    /// the change that woke the seat is a red verdict. Evidence that cannot
    /// be read is left out: the brief is given all the same.
    fn with_evidence(&self, seq: ChangeSeq, reason: &str) -> Result<String, BeadError> {
        let before = ChangeSeq(seq.0.saturating_sub(1));
        let changes = self.store.changes_since(before)?;
        let pointer = changes.iter().find_map(|change| match &change.what {
            ChangeKind::GateVerdict {
                verdict: Verdict::Red,
                evidence,
                ..
            } if change.seq == seq && change.actor == Actor::Daemon => evidence.as_deref(),
            _ => None,
        });
        let end = pointer.and_then(|pointer| self.gate.read_evidence(pointer, EVIDENCE_IN_BRIEF));
        Ok(match end {
            Some(end) => format!("{reason}\n\nThe end of the evidence:\n{}", end.trim_end()),
            None => reason.to_owned(),
        })
    }
}

/// The bead a hold in effect comes from, for the bead of the change or for
/// the bead of the seat.
pub(crate) fn hold<S: BeadStore>(
    store: &maykr_core::steering::Guarded<S>,
    bead: &BeadId,
    seat: &SeatAddress,
) -> Result<Option<BeadId>, BeadError> {
    for bead in std::iter::once(bead).chain(&seat.bead) {
        if let Some(by) = store.steering().effective(store, bead)?.hold {
            return Ok(Some(by));
        }
    }
    Ok(None)
}

/// Makes the seat the owner of the bead, or finds that it is. `Err` inside
/// is a refusal for good; `Err` outside means the store could not say.
fn claim(
    store: &mut dyn BeadStore,
    seat: &SeatAddress,
    bead: &BeadId,
    session: &SessionId,
    lease_until: Timestamp,
    now: Timestamp,
) -> Result<Result<ClaimNumber, Refused>, BeadError> {
    let actor = Actor::Seat {
        seat: seat.clone(),
        session: Some(session.clone()),
    };
    let refused = |owner: SeatAddress| Ok(Err(Refused::OwnedByOther { owner }));
    let held = store.show(bead)?;
    match held.owner {
        // The assignment hangs on the bead: a new session of the owning
        // seat inherits the claim. It has a session again, so it no longer
        // waits.
        Some(owner) if owner.seat == *seat => {
            if owner.lease_until < lease_until {
                store.renew(&actor, bead, owner.claim, lease_until, now)?;
            }
            if held.metadata.contains_key(WAITING_ON) {
                let update = BeadUpdate::new().remove_metadata(WAITING_ON);
                store.update(&actor, bead, update, now)?;
            }
            Ok(Ok(owner.claim))
        }
        // Whether the lease still holds or not: unknown stops.
        Some(owner) => refused(owner.seat),
        None => match store.claim(&actor, bead, seat, lease_until, now) {
            Ok(number) => Ok(Ok(number)),
            Err(BeadError::Closed { .. }) => Ok(Err(Refused::Closed)),
            Err(BeadError::AlreadyOwned { owner, .. }) => refused(owner.seat),
            Err(error) => Err(error),
        },
    }
}
