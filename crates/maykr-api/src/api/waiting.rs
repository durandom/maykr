//! What waits for the Slayer in one Project, for the daemon itself: its
//! bell rings for it.

use maykr_core::ProjectKey;

use super::{Api, open};
use crate::{ApiError, InboxView, Projects, SlayerProof, Tokens};

impl<P: Projects, T: Tokens, V: SlayerProof> Api<P, T, V> {
    /// The Slayer's Inbox in one Project, as they would find it. One that
    /// cannot be read is no empty one: it says why.
    pub fn waiting(&mut self, project: &ProjectKey) -> Result<Vec<InboxView>, ApiError> {
        let shop = open(&self.projects, &mut self.tokens, project)?;
        let items = shop.engine.inbox_slayer()?.into_iter();
        Ok(items.map(|item| InboxView::new(project, item)).collect())
    }
}
