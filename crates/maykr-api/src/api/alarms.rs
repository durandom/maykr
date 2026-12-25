//! What the daemon does about incidents at the pager. No request asks for
//! it: the pager is the daemon's to look at.

use maykr_core::{Incident, IncidentId, ProjectKey, Timestamp};
use maykr_engine::Alarmed;

use super::{Api, open};
use crate::{ApiError, Projects, SlayerProof, Tokens};

impl<P: Projects, T: Tokens, V: SlayerProof> Api<P, T, V> {
    /// Writes down what the pager says of an incident, on its bead in this
    /// Project (`Engine::alarm`). The next beat wakes whom it is for.
    pub fn alarm(
        &mut self,
        project: &ProjectKey,
        incident: &Incident,
        now: Timestamp,
    ) -> Result<Alarmed, ApiError> {
        let mut shop = open(&self.projects, &mut self.tokens, project)?;
        Ok(shop.engine.alarm(incident, now)?)
    }

    /// The incidents whose beads are open in this Project.
    pub fn open_alarms(&mut self, project: &ProjectKey) -> Result<Vec<IncidentId>, ApiError> {
        let shop = open(&self.projects, &mut self.tokens, project)?;
        Ok(shop.engine.open_alarms()?)
    }
}
