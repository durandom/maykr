//! Why a bead would or would not run, the context of the rule matcher, and
//! the beads a hold stops.

use super::preview::below;
use super::{Effective, STEER_HOLD, Steering};
use crate::rule::MatchContext;
use crate::{Bead, BeadError, BeadFilter, BeadId, BeadState, BeadStore, Owner, ProjectKey};

/// Why a bead would or would not run right now, as plain data. The facts
/// stand side by side: intent, readiness and ownership are never one flag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Explanation {
    pub bead: BeadId,
    pub state: BeadState,
    /// Intent: the go and the hold, each with the bead it comes from.
    pub steering: Effective,
    /// Readiness: the beads this one waits for that are not closed. Empty
    /// when it waits for none.
    pub blocked_by: Vec<BeadId>,
    /// Ownership: who works on it, if anyone.
    pub owner: Option<Owner>,
}

impl Explanation {
    /// The bead waits for no other bead.
    pub fn ready(&self) -> bool {
        self.blocked_by.is_empty()
    }

    /// Work on the bead may start or go on: go is in effect, no hold is, it
    /// waits for no other bead and it is not closed. An owner does not stand
    /// in the way: the owner is who runs it.
    pub fn would_run(&self) -> bool {
        self.steering.may_work() && self.ready() && self.state != BeadState::Closed
    }
}

impl Steering {
    /// Why a bead would or would not run right now.
    pub fn explain(&self, store: &dyn BeadStore, bead: &BeadId) -> Result<Explanation, BeadError> {
        let steering = self.effective(store, bead)?;
        let bead = store.show(bead)?;
        let mut blocked_by = Vec::new();
        for on in &bead.dependencies {
            if store.show(on)?.state != BeadState::Closed {
                blocked_by.push(on.clone());
            }
        }
        Ok(Explanation {
            bead: bead.id,
            state: bead.state,
            steering,
            blocked_by,
            owner: bead.owner,
        })
    }

    /// What the rule matcher cannot know by itself about a bead: go, hold
    /// and readiness, read from the store. No attempts are counted here.
    pub fn match_context(
        &self,
        store: &dyn BeadStore,
        project: ProjectKey,
        bead: &BeadId,
    ) -> Result<MatchContext, BeadError> {
        let explanation = self.explain(store, bead)?;
        let mut context = MatchContext::new(project);
        explanation.steering.fill(&mut context);
        context.ready = explanation.ready();
        Ok(context)
    }

    /// The owned beads a hold on `hold_on` stops: the bead and everything
    /// below it that has an owner, in the order of creation. Each has a
    /// session to stop.
    ///
    /// The rule matcher looks at one bead at a time and so sees only the bead
    /// the hold was put on. A bead held from elsewhere as well is listed all
    /// the same: stopping twice does no harm. When the bead carries no hold,
    /// nothing is listed.
    pub fn stopped_by_hold(
        &self,
        store: &dyn BeadStore,
        hold_on: &BeadId,
    ) -> Result<Vec<Bead>, BeadError> {
        if !store.show(hold_on)?.labels.contains(STEER_HOLD) {
            return Ok(Vec::new());
        }
        let all = store.list(&BeadFilter::default())?;
        let owned = below(&all, hold_on)
            .into_iter()
            .filter(|bead| bead.owner.is_some());
        Ok(owned.cloned().collect())
    }
}
