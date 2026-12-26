//! The Arenas that do not list their sessions (`Ticked::refused`), until the
//! Slayer has heard why.
//!
//! Such an Arena is there, and it does not come back by itself: a terminal
//! stands in the way of its mux, say, and only a person can close it. So he
//! hears the reason, once for all the Projects that have seats there. It
//! has to stand for a while first (`AWAY`): that a mux was slow for a moment
//! is no news.
//!
//! This is held in memory only. A daemon that begins anew hears it at its
//! next beats, and the Inbox does not take a text that still lies there.

use std::collections::{BTreeMap, BTreeSet};

use maykr_api::AWAY;
use maykr_core::{ArenaName, ProjectKey, Timestamp};

/// An Arena that does not list its sessions, and why.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Refusal {
    pub(crate) arena: ArenaName,
    reason: String,
}

impl Refusal {
    /// What the Slayer hears. It says no time: the same text is not put into
    /// the Inbox twice.
    pub(crate) fn notice(&self) -> String {
        let Self { arena, reason } = self;
        format!(
            "The arena {arena} does not list its sessions: {reason}. The work there waits and \
             nothing is started on it; the work elsewhere goes on. The work there goes on as soon \
             as it lists them."
        )
    }
}

/// See the head of this file.
#[derive(Debug, Default)]
pub(crate) struct Refusals {
    /// What a Project heard at its last beat, and since when it hears just
    /// that.
    heard: BTreeMap<(ProjectKey, Refusal), Timestamp>,
    /// What the Slayer was told of an Arena since it last listed its
    /// sessions.
    told: BTreeSet<Refusal>,
}

impl Refusals {
    /// Takes down which Arenas of a Project refused at its beat. Every other
    /// one listed its sessions, or nobody knows.
    pub(crate) fn hear(
        &mut self,
        project: &ProjectKey,
        refused: &BTreeMap<ArenaName, String>,
        now: Timestamp,
    ) {
        self.heard.retain(|(of, refusal), _| {
            of != project || refused.get(&refusal.arena) == Some(&refusal.reason)
        });
        for (arena, reason) in refused {
            let refusal = Refusal {
                arena: arena.clone(),
                reason: reason.clone(),
            };
            self.heard.entry((project.clone(), refusal)).or_insert(now);
        }
        let refuses = |told: &Refusal| self.heard.keys().any(|(_, h)| h.arena == told.arena);
        self.told.retain(refuses);
    }

    /// What the Slayer has to hear now.
    pub(crate) fn untold(&self, now: Timestamp) -> BTreeSet<Refusal> {
        let stands = |since: &Timestamp| {
            let stood = now.unix_millis().checked_sub(since.unix_millis());
            // A clock that was set back holds nothing up.
            stood.is_none_or(|stood| u128::from(stood) >= AWAY.as_millis())
        };
        let heard = self.heard.iter().filter(|(_, since)| stands(since));
        let untold = heard.filter(|((_, refusal), _)| !self.told.contains(refusal));
        untold.map(|((_, refusal), _)| refusal.clone()).collect()
    }

    /// The Slayer has heard this one.
    pub(crate) fn told(&mut self, refusal: Refusal) {
        self.told.insert(refusal);
    }
}
