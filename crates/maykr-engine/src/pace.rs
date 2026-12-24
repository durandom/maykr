//! How much one beat does before it lets the requests in.
//!
//! Requests wait for the beat in hand. So a beat is told how long it may
//! go on, and looks at that between two pieces of work: two changes, two
//! seats, two reactions, two summons. When its time is over it begins
//! nothing more. The pieces are those a crash may come between anyway:
//! what is left stands in the ledger and is taken up by the next beat.
//!
//! What is left must not be the same every time. A beat that was cut says
//! where (`Cut`), and the next one goes on there and comes round to the
//! rest: however much there is to do, everything gets its turn. A beat
//! always does one piece, and what the pump may use leaves time for the
//! tick. A `Cut` that is lost costs nothing: the next beat begins at the
//! beginning.

use std::rc::Rc;
use std::time::Duration;

use maykr_core::{BeadStore, Forge, Gate, Ledger, Mux};

use crate::Engine;

/// How long a beat may go on before it begins nothing more.
#[derive(Clone)]
pub struct Pace {
    /// How long the job in hand has taken until now.
    pub elapsed: Rc<dyn Fn() -> Duration>,
    /// Until when the pump deals with one more change.
    pub changes: Duration,
    /// Until when anything is begun.
    pub beat: Duration,
}

impl std::fmt::Debug for Pace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pace")
            .field("changes", &self.changes)
            .field("beat", &self.beat)
            .finish_non_exhaustive()
    }
}

/// What a tick looks after, in the order of `Stage::ALL`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    Endings,
    Sessions,
    Leases,
    /// The second half of `Leases`: the worktrees nobody needs.
    Trees,
    Reactions,
    Tidy,
    Summons,
}

impl Stage {
    pub(crate) const ALL: [Self; 6] = [
        Self::Endings,
        Self::Sessions,
        Self::Leases,
        Self::Reactions,
        Self::Tidy,
        Self::Summons,
    ];
}

/// Where a tick stopped because its time was over: what it would have done
/// next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cut {
    pub(crate) stage: Stage,
    pub(crate) item: String,
}

/// The pace of one engine.
#[derive(Debug, Default)]
pub(crate) struct Pacing {
    pace: Option<Pace>,
    from: Option<Cut>,
    /// What holds now: the time of the pump or that of the tick.
    until: Duration,
    did: bool,
    cut: Option<Cut>,
}

impl<S: BeadStore, M: Mux, L: Ledger, G: Gate, F: Forge> Engine<S, M, L, G, F> {
    /// The same engine, whose beat ends in time. `from` is where the last
    /// one was cut. Without this a beat does everything there is.
    #[must_use]
    pub fn paced(mut self, pace: Pace, from: Option<Cut>) -> Self {
        self.pacing = Pacing {
            pace: Some(pace),
            from,
            ..Pacing::default()
        };
        self
    }

    /// Where the last tick stopped, when its time was over before it had
    /// looked after everything.
    pub fn cut(&self) -> Option<&Cut> {
        self.pacing.cut.as_ref()
    }

    /// The pump begins.
    pub(crate) fn pace_changes(&mut self) {
        self.pacing.until = self
            .pacing
            .pace
            .as_ref()
            .map_or(Duration::MAX, |p| p.changes);
        self.pacing.did = false;
        self.pacing.cut = None;
    }

    /// The tick begins. Gives the stages in the order of this one: from
    /// where the last was cut, round to the ones before.
    pub(crate) fn pace_tick(&mut self) -> [Stage; 6] {
        self.pacing.until = self.pacing.pace.as_ref().map_or(Duration::MAX, |p| p.beat);
        self.pacing.did = false;
        self.pacing.cut = None;
        let mut stages = Stage::ALL;
        let from = self.pacing.from.as_ref().map(|cut| match cut.stage {
            Stage::Trees => Stage::Leases,
            stage => stage,
        });
        let at = stages.iter().position(|stage| Some(*stage) == from);
        stages.rotate_left(at.unwrap_or(0));
        stages
    }

    /// Whether the last tick was cut among the pieces of this stage.
    pub(crate) fn was_cut_in(&self, stage: Stage) -> bool {
        self.pacing
            .from
            .as_ref()
            .is_some_and(|cut| cut.stage == stage)
    }

    /// Whether the time is over and a piece was done. Then that is noted,
    /// with the piece that comes next.
    pub(crate) fn over(&mut self, stage: Stage, item: impl FnOnce() -> String) -> bool {
        if self.pacing.cut.is_some() {
            return true;
        }
        let elapsed = self.pacing.pace.as_ref().map(|pace| (pace.elapsed)());
        if self.pacing.did && elapsed.is_some_and(|elapsed| elapsed >= self.pacing.until) {
            let item = item();
            self.pacing.cut = Some(Cut { stage, item });
        }
        self.pacing.cut.is_some()
    }

    /// Asked before every piece of work: whether it is to be left. The
    /// first piece is always done.
    pub(crate) fn enough(&mut self, stage: Stage, item: impl FnOnce() -> String) -> bool {
        let over = self.over(stage, item);
        self.pacing.did = true;
        over
    }

    /// The pieces of a stage this tick has before it: from the one the last
    /// tick was cut at. When that one is gone, all of them.
    pub(crate) fn left<T>(&self, stage: Stage, all: Vec<T>, name: impl Fn(&T) -> String) -> Vec<T> {
        let from = self.pacing.from.as_ref().filter(|cut| cut.stage == stage);
        let at = from.and_then(|cut| all.iter().position(|one| name(one) == cut.item));
        all.into_iter().skip(at.unwrap_or(0)).collect()
    }
}
