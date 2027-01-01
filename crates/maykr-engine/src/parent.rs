//! Who stands above a seat: the one to ask about its work and to tell of it.
//!
//! It is worked out from the beads each time it is asked for and stored
//! nowhere: a bead gets another owner, and then the seats below it have
//! another parent at once.

use maykr_core::{Bead, BeadError, BeadId, BeadStore, Forge, Gate, Ledger, Mux, SeatAddress};

use crate::Engine;

impl<S: BeadStore, M: Mux, L: Ledger, G: Gate, F: Forge> Engine<S, M, L, G, F> {
    /// The parent of a seat: the owner of the nearest bead above its own, over
    /// every level nobody owns, and at last the coordinating role. So is that
    /// of a seat without a bead. `Ok(None)`: nobody, for it is the
    /// coordinating role itself.
    ///
    /// `beads` are all beads of the Project, closed ones too. An error is a
    /// bead that is not among them: then nobody can tell.
    pub fn parent(
        &self,
        seat: &SeatAddress,
        beads: &[Bead],
    ) -> Result<Option<SeatAddress>, BeadError> {
        let coordinator = self.coordinator();
        if *seat == coordinator {
            return Ok(None);
        }
        let find = |id: &BeadId| {
            let found = beads.iter().find(|bead| bead.id == *id);
            found.ok_or_else(|| BeadError::NotFound { id: id.clone() })
        };
        let mut above = match &seat.bead {
            Some(bead) => find(bead)?.parent.as_ref(),
            None => None,
        };
        // A parent is set when a bead is created and never changed, so the
        // way up ends. Were a store to say otherwise, it ends here.
        for _ in beads {
            let Some(id) = above else { break };
            let bead = find(id)?;
            match &bead.owner {
                Some(owner) if owner.seat != *seat => return Ok(Some(owner.seat.clone())),
                _ => above = bead.parent.as_ref(),
            }
        }
        Ok(Some(coordinator))
    }
}
