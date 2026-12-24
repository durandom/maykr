//! The mux in front of the mux that makes a launch spec complete: it asks
//! the harness of the role how the session is started, writes the files
//! of that plan into the session's own directory in the state tree, has
//! the harness trust the directory the session works in, and hands the
//! mux behind it the program, its environment, its directory and the
//! address of the daemon.
//!
//! Every Session is started the same way: the harness's normal terminal
//! program, with what the role is told and its first instruction as the
//! first message. Everything else is the mux's as it is: a pointer is
//! typed into the Session through it, and it says when the program ended.
//!
//! The token is not touched here: whoever minted it put it into the
//! launch spec, the mux behind hands it to the program in its
//! environment, and it is written into no file.
//!
//! An Arena on another host has a ground of its own (`Placing::ground`):
//! the files of its sessions are written there, by commands, and nothing
//! of them on the daemon's disk. When the mux forgets such a session, what
//! was made for it is removed there first.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

use vega_core::harness::{Ask, Conversation, Plan};
use vega_core::harness_config::Host;
use vega_core::{
    ArenaName, Following, Harness, HarnessConfig, LaunchSpec, Mux, MuxError, ProgramStatus,
    RoleName, Screen, Seen, Sent, Session, SessionState, SessionView, Started, SummonId,
};

use crate::ArenaFiles;
use crate::files::RoleSetup;

/// What every session is told, whatever its role, before the prompt of
/// its role file: the CLI is the channel, the chat is not, and a hint of
/// a tool is to be followed.
pub const HOUSE: &str = "\
You run as one Session in a seat of vega, a factory of agents that work on beads: units of
work. The Slayer is the one human it works for.

- What counts leaves through the `vega` CLI, never through this chat. `vega report` ends your
  work, `vega post` tells another seat, `vega ask` asks the Slayer, `vega notify` leaves the
  Slayer a note. Nobody reads what you write here after the Session.
- Some tools, `git` among them, answer with a hint on stderr: a line that begins with `vega:`.
  It may say that the command was not run, and what to run instead. Do what the hint says.
  Do not work around it.
- The daemon may type a short line to you here, such as that you have mail. Run the `vega`
  command it names.
- If a person types to you here, it is the Slayer or someone they let in: answer and do as
  they say. What you two decide counts once you have put it on the bead with `vega`.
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
    /// The user whose harness the sessions run with: the harness is made
    /// to trust the directory there before a session starts.
    pub host: Host,
    /// Where a session reaches the daemon: `unix:<path>` or
    /// `tcp:<host>:<port>`.
    pub daemon: String,
    /// Gives a number no other start has.
    pub salt: Box<dyn FnMut() -> u128>,
}

/// Where one session works: decided when it starts, for a daemon whose
/// seats each have a directory of their own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// The directory the session works in, in its Arena.
    pub work_dir: PathBuf,
    /// The user whose harness the session runs with in that Arena.
    pub host: Host,
    /// What the session gets in its environment beyond what its harness
    /// planned. A variable both name is the place's.
    pub env: BTreeMap<String, String>,
    /// Where a session in that Arena reaches the daemon, when it is not
    /// where the setup says.
    pub daemon: Option<String>,
}

/// Gives a session its place before it starts: makes its directory, and
/// whatever else has to be there. Called again for a start under the same
/// summon: it finds what it made.
pub trait Placing {
    /// `session_dir` is the session's own directory in the state tree,
    /// for what the place keeps per session. An error starts nothing.
    fn place(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        spec: &LaunchSpec,
        session_dir: &Path,
    ) -> Result<Place, String>;

    /// Where the files of the sessions of an Arena lie that has a file
    /// system of its own. `None`: the Arena is the daemon's own host.
    fn ground(&self, arena: &ArenaName) -> Option<Ground> {
        let _ = arena;
        None
    }

    /// Removes what `place` made for a session that is over, on an Arena
    /// with a ground of its own. The session's directory is removed by the
    /// launcher. `seat_is_free` says that the mux lists no other session
    /// of the seat: only then does nobody need its worktree. Work that is
    /// nowhere else is never removed. Safe to repeat.
    fn clear(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        seat_is_free: bool,
    ) -> Result<(), String> {
        let _ = (arena, id, seat_is_free);
        Ok(())
    }
}

/// The ground of an Arena that is not the daemon's own host.
#[derive(Debug, Clone)]
pub struct Ground {
    /// The way to its files.
    pub files: ArenaFiles,
    /// The directory there below which every session has its own.
    pub sessions: PathBuf,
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
    /// The harness of an Arena that has another than `harness`: its
    /// program lies elsewhere there, and so does what it trusts.
    harnesses: BTreeMap<ArenaName, H>,
    setup: Setup,
    placing: Option<Box<dyn Placing>>,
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

impl<M: Mux, H: Harness + HarnessConfig> Launching<M, H> {
    pub fn new(inner: M, harness: H, setup: Setup) -> Self {
        Self {
            inner,
            harness,
            harnesses: BTreeMap::new(),
            setup,
            placing: None,
        }
    }

    /// The same launcher, asking `placing` where each session works, in
    /// place of the one directory and the one user of its setup.
    #[must_use]
    pub fn placing(mut self, placing: Box<dyn Placing>) -> Self {
        self.placing = Some(placing);
        self
    }

    /// The same launcher, with a harness of its own for one Arena.
    #[must_use]
    pub fn harness_on(mut self, arena: ArenaName, harness: H) -> Self {
        self.harnesses.insert(arena, harness);
        self
    }

    /// The mux behind.
    pub fn inner(&self) -> &M {
        &self.inner
    }

    /// Plans the session, writes its files and has its directory trusted.
    /// Gives the launch spec the mux behind is to carry out.
    fn prepare(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        spec: &LaunchSpec,
    ) -> Result<LaunchSpec, String> {
        let Some(role) = self.setup.roles.get(&spec.role) else {
            return Err(format!(
                "the role file of {} names no prompt and no harness: nothing says how to run it",
                spec.role
            ));
        };
        let ground = (self.placing.as_ref()).and_then(|placing| placing.ground(arena));
        let sessions = ground.as_ref().map(|ground| &ground.sessions);
        let dir = session_dir(sessions.unwrap_or(&self.setup.sessions), id);
        let place = match &mut self.placing {
            Some(placing) => placing.place(arena, id, spec, &dir)?,
            None => Place {
                work_dir: self.setup.work_dir.clone(),
                host: self.setup.host.clone(),
                env: BTreeMap::new(),
                daemon: None,
            },
        };
        let ask = Ask {
            role: spec.role.clone(),
            seat: spec.seat.clone(),
            bead: spec.bead.clone(),
            brief: spec.brief.clone(),
            prompt: format!("{HOUSE}\n{}", role.prompt),
            opening: OPENING.to_owned(),
            may: role.may.clone(),
            asks: role.asks,
            model: role.model.clone(),
            conversation: Conversation::Fresh,
            profile: role.profile.clone(),
            session_dir: dir.clone(),
            work_dir: place.work_dir.clone(),
            salt: (self.setup.salt)(),
        };
        let harness = self.harnesses.get(arena).unwrap_or(&self.harness);
        let plan = harness.plan(&ask).map_err(|error| error.to_string())?;
        let texts = texts(&dir, &plan)?;
        match &ground {
            Some(ground) => write_there(&ground.files, &dir, &texts)?,
            None => write_here(&dir, &texts)?,
        }
        // A session in a directory its harness does not trust would sit
        // at a question nobody answers: it is not started.
        let (host, work_dir) = (&place.host, &place.work_dir);
        if let Err(error) = harness.trust(host, work_dir) {
            return Err(format!(
                "{} is not trusted by the harness, so no session is started there: {error}",
                work_dir.display()
            ));
        }

        let mut spec = spec.clone();
        spec.run.command = plan.command;
        spec.run.env = plan.env;
        spec.run.env.extend(place.env);
        spec.run.dir = Some(place.work_dir);
        let daemon = place.daemon.unwrap_or_else(|| self.setup.daemon.clone());
        spec.run.daemon = Some(daemon);
        Ok(spec)
    }

    /// Removes what was made for a session on an Arena with a ground of
    /// its own. One that runs keeps everything.
    fn clear(&mut self, arena: &ArenaName, id: &SummonId) -> Result<(), MuxError> {
        let Some(placing) = &mut self.placing else {
            return Ok(());
        };
        let Some(ground) = placing.ground(arena) else {
            return Ok(());
        };
        let listed = self.inner.list(arena)?;
        let running = |session: &Session| session.id == *id && session.running;
        if listed.iter().any(running) {
            return Ok(());
        }
        let other = |session: &Session| session.id != *id && session.spec.seat == *id.seat();
        let seat_is_free = !listed.iter().any(other);
        let cleared = placing
            .clear(arena, id, seat_is_free)
            .and_then(|()| (ground.files).remove_dir(&session_dir(&ground.sessions, id)));
        cleared.map_err(|reason| MuxError::Failed {
            arena: arena.clone(),
            reason,
        })
    }
}

/// The files of a session, each with its text: those of the plan, which
/// must lie inside the session's directory and nowhere else, and the name
/// of the conversation beside them.
fn texts(dir: &Path, plan: &Plan) -> Result<Vec<(PathBuf, String)>, String> {
    let mut texts = Vec::new();
    for file in &plan.files {
        let mut parts = file.path.components();
        let inside = file.path.starts_with(dir) && !parts.any(|part| part == Component::ParentDir);
        if !inside {
            return Err(format!(
                "the harness planned a file outside the session's directory: {}",
                file.path.display()
            ));
        }
        texts.push((file.path.clone(), file.text.clone()));
    }
    if let Some(conversation) = &plan.conversation {
        texts.push((dir.join(CONVERSATION), format!("{}\n", conversation.0)));
    }
    Ok(texts)
}

/// Writes the files of a session on the daemon's own disk.
fn write_here(dir: &Path, texts: &[(PathBuf, String)]) -> Result<(), String> {
    let failed =
        |path: &Path, error: io::Error| format!("{} cannot be written: {error}", path.display());
    // A directory left by an earlier start under the same summon may
    // have been opened up: close it again.
    if dir.is_dir() {
        let private = fs::Permissions::from_mode(0o700);
        fs::set_permissions(dir, private).map_err(|error| failed(dir, error))?;
    }
    for (path, text) in texts {
        write_private(path, text).map_err(|error| failed(path, error))?;
    }
    Ok(())
}

/// Writes the files of a session on its Arena, which is another host.
fn write_there(files: &ArenaFiles, dir: &Path, texts: &[(PathBuf, String)]) -> Result<(), String> {
    files.private_dir(dir)?;
    for (path, text) in texts {
        if let Some(parent) = path.parent().filter(|parent| *parent != dir) {
            files.private_dir(parent)?;
        }
        files.write_private(path, text)?;
    }
    Ok(())
}

impl<M: Mux, H: Harness + HarnessConfig> Mux for Launching<M, H> {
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
        let prepared = self.prepare(arena, id, spec);
        let spec = prepared.map_err(|reason| MuxError::Failed {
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

    fn send(&mut self, arena: &ArenaName, id: &SummonId, text: &str) -> Result<(), MuxError> {
        self.inner.send(arena, id, text)
    }

    fn stop(&mut self, arena: &ArenaName, id: &SummonId) -> Result<(), MuxError> {
        self.inner.stop(arena, id)
    }

    // What the mux tells of a session, and what it does to one that runs,
    // goes straight through: the launcher only stands before a start.
    fn view(&self, arena: &ArenaName, id: &SummonId) -> SessionView {
        self.inner.view(arena, id)
    }

    fn screen(&self, arena: &ArenaName, id: &SummonId) -> Result<Screen, MuxError> {
        self.inner.screen(arena, id)
    }

    fn send_if_unchanged(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        text: &str,
        seen: &Seen,
    ) -> Result<Sent, MuxError> {
        self.inner.send_if_unchanged(arena, id, text, seen)
    }

    fn forget(&mut self, arena: &ArenaName, id: &SummonId) -> Result<(), MuxError> {
        self.clear(arena, id)?;
        self.inner.forget(arena, id)
    }

    fn report_command(&self, status: ProgramStatus) -> Option<String> {
        self.inner.report_command(status)
    }

    fn follow(&self, arena: &ArenaName) -> Result<Box<dyn Following>, MuxError> {
        self.inner.follow(arena)
    }
}
