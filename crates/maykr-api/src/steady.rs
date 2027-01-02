//! Whether the clock of the wall jumped ahead between two ticks.
//!
//! It is set by hand and by the network, and it goes on while the host
//! sleeps. Beside it stands a clock that does none of that. What is gone on
//! the first and not on the second has not passed for the programs of the
//! host. What lies before the first tick of a process nobody can tell.

use std::collections::BTreeMap;
use std::fmt;
use std::time::Duration;

use maykr_core::{ProjectKey, Timestamp};

/// The two are read one after the other: a little between them is no jump.
const JUMP: Duration = Duration::from_secs(1);

/// See the head of this file.
pub(crate) struct Steady {
    clock: Box<dyn Fn() -> Duration>,
    /// What both clocks said at the last tick of a Project.
    ticked: BTreeMap<ProjectKey, (Timestamp, Duration)>,
}

impl fmt::Debug for Steady {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = f.debug_struct("Steady");
        shown.field("ticked", &self.ticked).finish_non_exhaustive()
    }
}

impl Steady {
    pub(crate) fn new(clock: impl Fn() -> Duration + 'static) -> Self {
        Self {
            clock: Box::new(clock),
            ticked: BTreeMap::new(),
        }
    }

    pub(crate) fn time(&self) -> Duration {
        (self.clock)()
    }

    /// By how much the time jumped ahead since the last tick of a Project.
    pub(crate) fn ahead(&self, project: &ProjectKey, now: Timestamp) -> Duration {
        let Some((at, stood)) = self.ticked.get(project) else {
            return Duration::ZERO;
        };
        let gone = now.unix_millis().saturating_sub(at.unix_millis());
        let passed = (self.clock)().saturating_sub(*stood);
        let ahead = Duration::from_millis(gone).saturating_sub(passed);
        if ahead < JUMP { Duration::ZERO } else { ahead }
    }

    /// A tick at this time went through.
    pub(crate) fn ticked(&mut self, project: &ProjectKey, now: Timestamp) {
        let both = (now, (self.clock)());
        self.ticked.insert(project.clone(), both);
    }
}
