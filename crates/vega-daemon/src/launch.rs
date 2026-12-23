//! The mux in front of the mux that makes a launch spec complete: it asks
//! the harness of the role how the session is started, writes the files
//! of that plan into the session's own directory in the state tree, and
//! hands the mux behind it the program, its environment, its directory
//! and the address of the daemon.
//!
//! The token is not touched here: whoever minted it put it into the
//! launch spec, the mux behind hands it to the program in its
//! environment, and it is written into no file.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

use vega_core::harness::{Ask, Conversation, Delivery, Plan};
use vega_core::{
    ArenaName, Harness, LaunchSpec, Mux, MuxError, RoleName, Session, SessionState, Started,
    SummonId,
};

use crate::files::RoleSetup;

/// What every session is told, whatever its role, before the prompt of
/// its role file: the CLI is the channel, the chat is not.
pub const HOUSE: &str = "\
You run as one session in a seat of vega, a factory of agents that work on beads.

- What counts leaves through the `vega` CLI, never through this chat. `vega report` ends your
  work, `vega post` tells another seat, `vega ask` asks the Slayer, `vega notify` leaves the
  Slayer a note. Nobody reads what you write here after the session.
- If a person types to you here, it is the Slayer or someone they let in: answer and do as
  they say. What you two decide counts once you have put it on the bead with `vega`.
- vega may refuse a tool call and say why. Do what the refusal says. Do not work around it.
- `vega --help` lists every command; every answer of `vega` ends with what to do next.
";

/// The first thing every session is told to do.
pub const OPENING: &str = "Run `vega brief` now, alone on its line, and do what it says.";

/// The name of the file in a session's directory that holds the name of
/// its conversation, for a later session that resumes it.
pub const CONVERSATION: &str = "conversation";

/// What the launches of one Project are made with.
pub struct Setup {
    /// What a session of each role is run with: the role files.
    pub roles: BTreeMap<RoleName, RoleSetup>,
    /// The directory below which every session has its own: in the state
    /// tree of the daemon's home.
    pub sessions: PathBuf,
    /// The directory a session works in, in its Arena.
    pub work_dir: PathBuf,
    /// Where a session reaches the daemon: `unix:<path>` or
    /// `tcp:<host>:<port>`.
    pub daemon: String,
    /// Gives a number no other start has.
    pub salt: Box<dyn FnMut() -> u128>,
}

/// A number from the system's source of random bytes. A system without
/// one gives no number: nothing is started with a guessable one.
pub fn random() -> io::Result<u128> {
    use std::io::Read;
    let mut bytes = [0u8; 16];
    fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(u128::from_be_bytes(bytes))
}

/// See the head of this file.
pub struct Launching<M, H> {
    inner: M,
    harness: H,
    setup: Setup,
}

/// The directory of the session of a summon: its id, with every sign a
/// path could trip over replaced.
pub fn session_dir(sessions: &Path, id: &SummonId) -> PathBuf {
    let name: String = id
        .to_string()
        .chars()
        .map(|sign| match sign {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '-' | '.' => sign,
            _ => '_',
        })
        .collect();
    sessions.join(name)
}

/// Writes `text` to a file only its owner reads, in a directory only its
/// owner enters. A file that is there is replaced.
fn write_private(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
    }
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(text.as_bytes())
}

impl<M: Mux, H: Harness> Launching<M, H> {
    pub fn new(inner: M, harness: H, setup: Setup) -> Self {
        Self {
            inner,
            harness,
            setup,
        }
    }

    /// The mux behind.
    pub fn inner(&self) -> &M {
        &self.inner
    }

    /// Plans the session and writes its files. Gives the launch spec the
    /// mux behind is to carry out.
    fn prepare(&mut self, id: &SummonId, spec: &LaunchSpec) -> Result<LaunchSpec, String> {
        let Some(role) = self.setup.roles.get(&spec.role) else {
            return Err(format!(
                "the role file of {} names no prompt and no harness: nothing says how to run it",
                spec.role
            ));
        };
        let dir = session_dir(&self.setup.sessions, id);
        let ask = Ask {
            role: spec.role.clone(),
            seat: spec.seat.clone(),
            bead: spec.bead.clone(),
            brief: spec.brief.clone(),
            prompt: format!("{HOUSE}\n{}", role.prompt),
            opening: OPENING.to_owned(),
            may: role.may.clone(),
            mode: role.mode,
            model: role.model.clone(),
            conversation: Conversation::Fresh,
            session_dir: dir.clone(),
            work_dir: self.setup.work_dir.clone(),
            salt: (self.setup.salt)(),
        };
        let plan = self.harness.plan(&ask).map_err(|error| error.to_string())?;
        self.write(&dir, &plan)?;

        let mut spec = spec.clone();
        spec.run.command = plan.command;
        spec.run.env = plan.env;
        spec.run.dir = Some(self.setup.work_dir.clone());
        spec.run.daemon = Some(self.setup.daemon.clone());
        Ok(spec)
    }

    /// Writes the files of a plan, each inside the session's directory and
    /// nowhere else, and the name of the conversation beside them.
    fn write(&self, dir: &Path, plan: &Plan) -> Result<(), String> {
        for file in &plan.files {
            let inside = file.path.starts_with(dir)
                && !file
                    .path
                    .components()
                    .any(|part| part == Component::ParentDir);
            if !inside {
                return Err(format!(
                    "the harness planned a file outside the session's directory: {}",
                    file.path.display()
                ));
            }
        }
        let failed = |path: &Path, error: io::Error| {
            format!("{} cannot be written: {error}", path.display())
        };
        // A directory left by an earlier start under the same summon may
        // have been opened up: close it again.
        if dir.is_dir() {
            let private = fs::Permissions::from_mode(0o700);
            fs::set_permissions(dir, private).map_err(|error| failed(dir, error))?;
        }
        for file in &plan.files {
            write_private(&file.path, &file.text).map_err(|error| failed(&file.path, error))?;
        }
        if let Some(conversation) = &plan.conversation {
            let path = dir.join(CONVERSATION);
            let text = format!("{}\n", conversation.0);
            write_private(&path, &text).map_err(|error| failed(&path, error))?;
        }
        Ok(())
    }
}

impl<M: Mux, H: Harness> Mux for Launching<M, H> {
    fn start(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        spec: &LaunchSpec,
    ) -> Result<Started, MuxError> {
        // A session that runs is left as it is, its files too.
        if self.inner.state(arena, id) == SessionState::Running {
            return Ok(Started::AlreadyExists);
        }
        let spec = self.prepare(id, spec).map_err(|reason| MuxError::Failed {
            arena: arena.clone(),
            reason,
        })?;
        self.inner.start(arena, id, &spec)
    }

    fn list(&self, arena: &ArenaName) -> Result<Vec<Session>, MuxError> {
        self.inner.list(arena)
    }

    fn state(&self, arena: &ArenaName, id: &SummonId) -> SessionState {
        self.inner.state(arena, id)
    }

    /// A session whose harness asks the daemon at each turn boundary is
    /// sent nothing: it fetches what waits for its seat by itself. The
    /// answer is still that of the mux: a session that does not run is
    /// not one a text has reached.
    fn send(&mut self, arena: &ArenaName, id: &SummonId, text: &str) -> Result<(), MuxError> {
        let mode = self.setup.roles.get(&id.seat().role).map(|role| role.mode);
        let asked = mode.is_some_and(|mode| self.harness.delivery(mode) == Delivery::Asked);
        if !asked {
            return self.inner.send(arena, id, text);
        }
        match self.inner.state(arena, id) {
            SessionState::Running => Ok(()),
            SessionState::Unknown { reason } => Err(MuxError::Unreachable {
                arena: arena.clone(),
                reason,
            }),
            SessionState::Ended(_) | SessionState::Absent => {
                Err(MuxError::NotRunning { id: id.clone() })
            }
        }
    }

    fn stop(&mut self, arena: &ArenaName, id: &SummonId) -> Result<(), MuxError> {
        self.inner.stop(arena, id)
    }
}
