//! The Mux facade: what vega needs from whatever starts, observes and stops a
//! session in an Arena.

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;

use thiserror::Error;

use crate::{ArenaName, BeadId, RoleName, SeatAddress, SummonId, env};

/// What a session is started with: who it is, and how its program is run.
///
/// A mux keeps who a session is and lists it. How the program is run it
/// carries out once and keeps none of it: a token is not a thing to store
/// where a session can be looked at.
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
    /// How its program is run.
    pub run: Run,
}

/// How the program of a session is run. Everything here is handed to the
/// program at its start and is not read back from a mux.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Run {
    /// The program and its arguments, started as they are, without a
    /// shell. Empty means the program the mux runs when it is told none.
    pub command: Vec<String>,
    /// The directory the program starts in, in the Arena. `None` leaves it
    /// to the mux.
    pub dir: Option<PathBuf>,
    /// Variables for the program, beside the ones every session gets (see
    /// `LaunchSpec::environment`).
    pub env: BTreeMap<String, String>,
    /// The token the session calls the daemon with. It reaches the program
    /// through its environment and by no other way: not on a command line
    /// and not in a label.
    pub token: Option<Secret>,
    /// Where the daemon listens, as the session's CLI reads it.
    pub daemon: Option<String>,
}

/// A text that must not be shown: a session token. Its debug form hides
/// it, so it does not get into a log or a failed assertion by accident.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    /// The text itself, for the one place that hands it on.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(..)")
    }
}

impl LaunchSpec {
    /// The launch spec of a summon: seat and role are those of its id, and
    /// the id is the pointer to the brief. How the program is run is left
    /// open.
    pub fn for_summon(id: &SummonId, bead: &BeadId) -> Self {
        Self {
            role: id.seat().role.clone(),
            seat: id.seat().clone(),
            bead: bead.clone(),
            brief: id.clone(),
            run: Run::default(),
        }
    }

    /// Who the session is, without how its program is run: what a mux
    /// keeps and lists.
    pub fn who(&self) -> Self {
        Self {
            run: Run::default(),
            ..self.clone()
        }
    }

    /// The whole environment the program is handed beside what the Arena
    /// gives it anyway: the variables of `run`, then who the session is,
    /// where the daemon listens and the token. The names of vega's own
    /// variables win over a variable of `run` with the same name.
    pub fn environment(&self) -> BTreeMap<String, String> {
        let mut all = self.run.env.clone();
        let mut set = |name: &str, value: String| all.insert(name.to_owned(), value);
        set(env::ROLE, self.role.to_string());
        set(env::SEAT, self.seat.to_string());
        set(env::BEAD, self.bead.to_string());
        set(env::BRIEF, self.brief.to_string());
        if let Some(daemon) = &self.run.daemon {
            set(env::DAEMON, daemon.clone());
        }
        if let Some(token) = &self.run.token {
            set(env::TOKEN, token.expose().to_owned());
        }
        all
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
    /// Who it is, as it was started. How its program was run is not
    /// kept: `spec.run` is empty.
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
    /// Starts a session under `id` in the Arena: the program of `spec.run`
    /// in its directory, with `spec.environment()`. When one already runs
    /// under that id, nothing happens and the answer says so: the first
    /// launch spec stays. When the session under that id has ended, a new
    /// one is started in its place.
    fn start(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        spec: &LaunchSpec,
    ) -> Result<Started, MuxError>;

    /// The sessions of the Arena, running and ended, in no promised order,
    /// each with who it is (`LaunchSpec::who`).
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
