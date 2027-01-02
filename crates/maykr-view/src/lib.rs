//! What is so in a Project, worked out once. Whatever the HUD shows, a `maykr` command says too,
//! and both have it from here (`MANIFEST.md`): the state of a mission and of an agent, its
//! section, its progress, what is next, what a plan lacks, whether it was agreed to.
//!
//! Plain data in, plain data out. It asks no daemon, reads no clock and draws nothing. What it is
//! given was read by whoever asks, and what was not read makes no claim. Colours, symbols, keys
//! and what fits on a line are the HUD's own.
//!
//! - `state`: the state of a mission and of an agent, and their words.
//! - `board`: the missions of a Project as one list.
//! - `next`: the one thing that is next for a mission, and what a go on it would lack.
//! - `page`: what the page of one mission says beside that.
//! - `tree`, `work`: the beads as a tree, and by what stands in their way.
//! - `sessions`: what a session does, in words.

pub mod board;
pub mod next;
pub mod page;
pub mod sessions;
pub mod state;
pub mod tree;
pub mod work;

use std::collections::BTreeMap;

use maykr_api::{BeadRow, BeadView, InboxView, SessionRow};
use maykr_core::{BeadId, ProjectKey};

/// What was read of one Project.
#[derive(Debug, Clone, Copy)]
pub struct Look<'a> {
    pub project: Option<&'a ProjectKey>,
    /// Every bead the list is made of (`board::listed`), with what steering makes of it.
    pub beads: &'a [BeadRow],
    /// What waits for the Slayer (`state::waiting`).
    pub inbox: &'a [InboxView],
    /// Empty where they could not be asked for.
    pub sessions: &'a [SessionRow],
    /// The beads whose texts were read.
    pub texts: &'a BTreeMap<BeadId, BeadView>,
    /// One more that was read for itself.
    pub page: Option<&'a BeadView>,
    /// The beads that changed since their texts were read.
    pub behind: &'a [BeadId],
}

impl<'a> Look<'a> {
    pub fn row(&self, bead: &BeadId) -> Option<&'a BeadRow> {
        self.beads.iter().find(|row| row.id == *bead)
    }

    /// The texts of a bead as they were read last.
    pub fn text_of(&self, bead: &BeadId) -> Option<&'a BeadView> {
        // What was read for a page is among the texts too, and may be older than what came since.
        let page = self.page.filter(|page| page.id == *bead);
        self.texts.get(bead).or(page)
    }

    /// The same, unless it changed and was not read again yet.
    pub fn fresh_text_of(&self, bead: &BeadId) -> Option<&'a BeadView> {
        let text = self.text_of(bead)?;
        (!self.behind.contains(bead)).then_some(text)
    }

    /// The session of the seat that has the bead, when one runs: who owns it, else whom it was
    /// handed to.
    pub fn agent_on(&self, bead: &BeadId) -> Option<&'a SessionRow> {
        state::running(self.sessions, self.row(bead).and_then(state::has_it)?)
    }

    /// Whether something was said on this bead itself that asks for nothing and is not put away.
    pub fn has_note(&self, bead: &BeadId) -> bool {
        let mut notes = self.inbox.iter().filter(|item| !state::asks(item));
        notes.any(|item| item.bead == *bead)
    }
}
