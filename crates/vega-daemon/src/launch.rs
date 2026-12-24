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
//! The token goes no further than this: whoever minted it put it into the
//! launch spec, and here it is taken out and written into a file of the
//! session's directory, for its owner alone. The program gets the path of
//! the file in its environment. The mux behind never sees the token, so
//! it cannot keep it, and the file goes when the session is stopped or
//! forgotten.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

use vega_core::harness::{Ask, Conversation, Plan, PlanFile};
use vega_core::harness_config::Host;
use vega_core::{
    ArenaName, Following, Harness, HarnessConfig, LaunchSpec, Mux, MuxError, ProgramStatus,
    RoleName, Screen, Seen, Sent, Session, SessionState, SessionView, Started, SummonId, env,
};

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

/// The name of the file in a session's directory that holds its token.
pub const TOKEN: &str = "token";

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
        let dir = session_dir(&self.setup.sessions, id);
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
        let mut plan = self.harness.plan(&ask).map_err(|error| error.to_string())?;
        let mut spec = spec.clone();
        // Out of the launch spec and into a file: see the head of this file.
        let mut token_file = None;
        if let Some(token) = spec.run.token.take() {
            let path = dir.join(TOKEN);
            let Some(text) = path.to_str().filter(|_| path.is_absolute()) else {
                return Err(format!("{} is no absolute path in text", path.display()));
            };
            token_file = Some(text.to_owned());
            let text = format!("{}\n", token.expose());
            plan.files.push(PlanFile { path, text });
        }
        self.write(&dir, &plan)?;
        // A session in a directory its harness does not trust would sit
        // at a question nobody answers: it is not started.
        let (host, work_dir) = (&place.host, &place.work_dir);
        if let Err(error) = self.harness.trust(host, work_dir) {
            return Err(format!(
                "{} is not trusted by the harness, so no session is started there: {error}",
                work_dir.display()
            ));
        }

        spec.run.command = plan.command;
        spec.run.env = plan.env;
        spec.run.env.extend(place.env);
        if let Some(path) = token_file {
            spec.run.env.insert(env::TOKEN_FILE.to_owned(), path);
        }
        spec.run.dir = Some(place.work_dir);
        let daemon = place.daemon.unwrap_or_else(|| self.setup.daemon.clone());
        spec.run.daemon = Some(daemon);
        Ok(spec)
    }

    /// The file with the token of a session.
    fn token_file(&self, id: &SummonId) -> PathBuf {
        session_dir(&self.setup.sessions, id).join(TOKEN)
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
        let file = self.token_file(id);
        let before = fs::read_to_string(&file).ok();
        let prepared = self.prepare(arena, id, spec);
        let started = prepared
            .map_err(|reason| MuxError::Failed {
                arena: arena.clone(),
                reason,
            })
            .and_then(|spec| self.inner.start(arena, id, &spec));
        if started != Ok(Started::New) {
            // The new token is nobody's, and whoever minted it kills it. A
            // session that runs after all, though the mux could not say so
            // before, reads the one it was started with.
            let _ = match before {
                Some(token) => write_private(&file, &token),
                None => fs::remove_file(&file),
            };
        }
        started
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
        self.inner.stop(arena, id)?;
        // Nobody calls with it any more. A file that cannot be removed now
        // is removed when the session is forgotten.
        let _ = fs::remove_file(self.token_file(id));
        Ok(())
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
        self.inner.forget(arena, id)?;
        // A session that runs is not forgotten, and needs its token.
        if self.inner.state(arena, id) != SessionState::Absent {
            return Ok(());
        }
        match fs::remove_file(self.token_file(id)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(MuxError::Failed {
                arena: arena.clone(),
                reason: format!("the token of {id} cannot be removed: {error}"),
            }),
            _ => Ok(()),
        }
    }

    fn report_command(&self, status: ProgramStatus) -> Option<String> {
        self.inner.report_command(status)
    }

    fn follow(&self, arena: &ArenaName) -> Result<Box<dyn Following>, MuxError> {
        self.inner.follow(arena)
    }
}
