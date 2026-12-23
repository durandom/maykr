//! The Mux facade: what vega needs from whatever starts, observes and stops a
//! session in an Arena.

use thiserror::Error;

use crate::{ArenaName, BeadId, RoleName, SeatAddress, SummonId};

/// What a session is started with. The mux hands it to the session and does
/// not read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchSpec {
    /// The role the session plays.
    pub role: RoleName,
    /// The seat it fills.
    pub seat: SeatAddress,
    /// The bead it was woken for.
    pub bead: BeadId,
    /// What it fetches its brief with: its first call.
    pub brief: SummonId,
}

impl LaunchSpec {
    /// The launch spec of a summon: seat and role are those of its id, and
    /// the id is the pointer to the brief.
    pub fn for_summon(id: &SummonId, bead: &BeadId) -> Self {
        Self {
            role: id.seat().role.clone(),
            seat: id.seat().clone(),
            bead: bead.clone(),
            brief: id.clone(),
        }
    }
}

/// What `start` found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Started {
    /// A session was started under the id.
    New,
    /// A session already runs under the id. Nothing was done.
    AlreadyExists,
}

/// A session the mux knows of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub id: SummonId,
    /// What it was started with.
    pub spec: LaunchSpec,
    /// Whether it runs. A session that ended is still listed.
    pub running: bool,
}

/// How a session ended, as far as a mux sees it. Whether the session
/// reported before it ended is not the mux's to know.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// Its program ended by itself. `code` is the exit code it left; a
    /// program that a signal ended leaves none.
    Exited { code: Option<i32> },
    /// It was stopped from outside: by `stop`, or by someone who closed it
    /// in the Arena.
    Stopped,
}

/// What a mux can say about one session. Unknown is an answer of its own:
/// a session nobody can ask about is neither running nor gone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionState {
    Running,
    /// It ran under this id and is over.
    Ended(Ending),
    /// The Arena was asked and has no session of this id. This is certain.
    Absent,
    /// The Arena could not be asked. Unknown stops.
    Unknown {
        reason: String,
    },
}

/// Why the mux did not do what it was asked.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MuxError {
    /// The Arena could not be reached. Nothing is known about its sessions
    /// and nothing was done there.
    #[error("the arena {arena} cannot be reached: {reason}")]
    Unreachable { arena: ArenaName, reason: String },

    /// The Arena that was asked has no running session of this id to send
    /// to.
    #[error("no session runs under {id}")]
    NotRunning { id: SummonId },

    /// The Arena was reached and the mux could not do what it was asked, or
    /// could not read the answer. Whether anything was done there is not
    /// known. Asking again is safe: `start` and `stop` are safe to repeat.
    #[error("the mux failed in the arena {arena}: {reason}")]
    Failed { arena: ArenaName, reason: String },
}

/// The Mux facade: sessions in Arenas, as vega sees them.
///
/// A session is known by the id of the Summon it was started for and lives in
/// the Arena it was started in. At most one session runs under an id: this is
/// what lets the daemon repeat a start after a restart without a second
/// worker. The mux holds no policy and reads no clock.
pub trait Mux {
    /// Starts a session under `id` in the Arena. When one already runs under
    /// that id, nothing happens and the answer says so: the first launch
    /// spec stays. When the session under that id has ended, a new one is
    /// started in its place.
    fn start(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        spec: &LaunchSpec,
    ) -> Result<Started, MuxError>;

    /// The sessions of the Arena, running and ended, in no promised order.
    fn list(&self, arena: &ArenaName) -> Result<Vec<Session>, MuxError>;

    /// What is known about one session.
    fn state(&self, arena: &ArenaName, id: &SummonId) -> SessionState;

    /// Hands a text to a running session.
    fn send(&mut self, arena: &ArenaName, id: &SummonId, text: &str) -> Result<(), MuxError>;

    /// Stops the session. Safe to repeat: stopping a session that has ended,
    /// or one the Arena does not have, does nothing, and how a session ended
    /// stays as it was.
    fn stop(&mut self, arena: &ArenaName, id: &SummonId) -> Result<(), MuxError>;
}
