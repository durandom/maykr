//! The Mux facade (`maykr_core::Mux`) over rex.
//!
//! A session of maykr's is a terminal on the rex server of its Arena. The
//! label of the terminal names the summon it was started for and what it was
//! started with, so the adapter keeps no state of its own: a restarted
//! daemon, or a daemon on another machine, finds every session again by
//! asking the server.
//!
//! Where a person sees it: the sessions of a Project are the tabs of one
//! session of rex, which carries the name of the Project.
//!
//! ```text
//! session of rex   the Project            token-burn
//! window (tab)     the seat, for people   sentinel tb-12
//! terminal         the session of maykr   maykr@d4c8f3a1/1042:r4:sentinel@token-burn/tb-12 tb-12
//! ```
//!
//! Only the label of the terminal is read back (`label`). The other two are
//! for people, who may rename them, move a tab to another session, or split
//! a terminal of their own off beside one of maykr's.
//!
//! ```text
//! start   look for a terminal under the id; none runs: a new window with
//!         the terminal in it, in the session that has the name of the
//!         Project, which is made when there is none
//! list    the terminals whose label lies in the namespace
//! beside  the terminals of others in the session that has the name of a
//!         Project
//! state   running: the program is not over; ended: see below; absent: no
//!         terminal under the id
//! send    paste the text into the terminal, then Enter
//! stop    close the terminal, and nothing else
//! view    state, the status the program reports, who is attached, and what
//!         the screen shows: input box and dialog
//! screen  the lines the terminal shows, with their styling; of a program
//!         that ended by itself, the last it showed
//! forget  as stop, for a session that ended by itself
//! switch  ask apps of the server to go to the window of the terminal
//! ```
//!
//! What a view says, and who says it:
//!
//! ```text
//! status    rex: the program reports it to its terminal (OSC 7501), and the
//!           terminal keeps the report; `report_command` is what a program,
//!           or a hook of it, runs to report. No report: unknown.
//! attached  rex: the clients attached to the session of rex the terminal
//!           is in, and what sort each is. Scripts alone: nobody looks. An
//!           app among them: nobody can tell, an app is attached to every
//!           session of its server whatever it shows.
//! input     a bridge: the screen is read for the input box of the harness
//!           (`bridge::draft`, from vega 1.0). rex says nothing about it.
//! dialog    a bridge: the screen is read for the dialogs of the harness
//!           (`bridge::dialog`, from vega 1.0), while the program says it is
//!           blocked or says nothing.
//! ```
//!
//! rex has no record of how a session ended. The adapter makes the terminal
//! the record: it is told to stay when its program is over, and then holds
//! the exit code and the last screen. The next `start` under the id clears
//! it away. A session that was stopped leaves no record: it is absent. So is
//! one whose terminal, or whose tab, a person closed.
//!
//! **No verb takes a session of rex away, and none closes a window.** The
//! session holds every session of its Project and whatever a person keeps
//! there; a window may hold a terminal a person split off. A stop, a
//! forgetting and the next start close the terminal the adapter made, by
//! what the server calls it, and no other. A session of rex whose last tab
//! went stays, empty, also one the adapter made: the next start uses it.
//!
//! The session of a Project is found by its label, which must be the name of
//! the Project sign for sign. Labels are not unique in rex. Of two sessions
//! with the name, the one that already holds a terminal of this mux is
//! used, else the first the server lists.
//!
//! A rex server that is started again restores its terminals, each with a
//! shell in place of the program it ran. So the label of a terminal carries
//! a mark of the instance of the server that started it (`mark`), and a
//! terminal of an earlier instance is a session whose program is gone: it
//! has ended, and left no code.
//!
//! An earlier maykr kept one session of rex for every session of its own,
//! and marked the terminal with the namespace, a blank and the id of the
//! instance, and nothing else. Nothing here reads that form. A terminal that
//! still carries it stops every look, and the refusal names it by its label,
//! its session and what the server calls the two: unseen, it would work on
//! beside a second session for the same seat. A label that only begins with
//! the namespace and a blank is a person's, and stops nothing.
//!
//! A session is brought before a person by asking an app of rex to go to
//! its window (`switch_to`). Which app is a setting of the mux
//! (`RexMux::with_apps`, module `apps`): rex does not say what an app shows
//! or at which one a key was pressed. A switch owes its answer within two
//! seconds, so it has a time of its own (`SWITCH_WITHIN`), and when that is
//! over the answer is "no": an app that keeps the server waiting is no
//! Arena that is away.
//!
//! Every verb is one run of `rex do` with the script in `mux.lua`, so one
//! process and one connection. A switch is two, with the choice of the apps
//! between them. What the script is told goes in on its standard input: a
//! start carries the token of the session, which must not stand on a
//! command line.
//!
//! The server of an Arena on another host is asked over there
//! (`RexMux::with_arena_over`): whoever runs commands on that Arena runs
//! the rex of that host, with the same script and the same input. So every
//! verb is one command there.
//!
//! No Arena is followed: the daemon asks. The events of rex name a terminal
//! and not its label, so telling whose session changed would take a map
//! this adapter does not keep.

mod apps;
mod bridge;
mod label;
mod provision;
mod terminals;
mod told;
mod tool;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

use maykr_core::{ArenaExec, Beside, ProjectKey, SummonId};
use maykr_core::{ArenaName, Ending, LaunchSpec, Mux, MuxError, Session, SessionState, Started};
use maykr_core::{Attached, BlockedOn, InputBox, ProgramStatus, Screen, Seen};
use maykr_core::{Sent, SessionView, Switched, Told};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::json;
use thiserror::Error;

pub use apps::Apps;
pub use label::mark;
pub use provision::{
    APP, CHANNEL, COMES_UP, INSTALL_SCRIPT, RexRelease, RexTool, SMOKE_CASES, TOOL_NAME,
    read_version, smoke,
};
pub use tool::Server;
use tool::{Call, Fault};

/// `program` as a session runs it, in `dir` when one is given.
///
/// A shell comes first and becomes the program (`exec`), so the program is
/// still the one process of the terminal and its exit code the terminal's.
/// The shell does two things before:
///
/// It takes away the token the server hands every terminal for asking to
/// be brought back after a restart of the server. Without it a program
/// cannot ask, and its hooks cannot either. The daemon starts the sessions
/// of maykr itself, counts every start and hands each a token of its own; a
/// program the server brought back would run where this adapter says the
/// session ended.
///
/// It changes into the directory. The server's own option for a directory
/// falls back to another one without a word when the directory is not
/// there, and a session must not work in a place it was not sent to: so
/// the shell ends when it cannot.
///
/// Directory and program are arguments of the shell, not its text: nothing
/// in them is read as shell.
fn through_a_shell(dir: Option<&str>, program: &[String]) -> Vec<String> {
    let script = match dir {
        Some(_) => IN_DIR,
        None => AS_IT_IS,
    };
    let mut command = vec![
        "/bin/sh".to_owned(),
        "-c".to_owned(),
        script.to_owned(),
        "maykr".to_owned(),
    ];
    command.extend(dir.map(str::to_owned));
    command.extend(program.iter().cloned());
    command
}

/// What the shell runs for a program without a directory.
const AS_IT_IS: &str = r#"unset OSC7577_TOKEN; exec "$@""#;

/// What the shell runs for a program in a directory. 97 says the directory
/// was not there.
const IN_DIR: &str = r#"unset OSC7577_TOKEN; cd -- "$1" || exit 97; shift; exec "$@""#;

/// The script behind every verb.
const SCRIPT: &str = include_str!("mux.lua");

/// The namespace of a mux that is given none.
pub const DEFAULT_NAMESPACE: &str = "maykr";

/// How long a mux that is told nothing else lets rex wait for a server.
/// A call that does not come back is cut off after twice that plus a
/// second, which stays inside the ten seconds the Mux contract gives an
/// Arena that cannot be reached.
pub const DEFAULT_PATIENCE: Duration = Duration::from_secs(4);

/// How long a switch takes at most, with everything it asks: inside the two
/// seconds the Mux contract gives a switch that shows nothing. The rest is
/// for ending a run of the tool that did not come back, which takes longer
/// on a host with much to do.
pub const SWITCH_WITHIN: Duration = Duration::from_millis(1500);

/// What a run of the tool takes around the waiting for apps: its start, its
/// connection and its answer. So much of a switch's time is kept back from
/// the apps.
const SWITCH_RUN: Duration = Duration::from_millis(300);

/// With less time than this left, no app is asked.
const SWITCH_LEAST: Duration = Duration::from_millis(100);

/// Why a mux cannot be set up as asked.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ConfigError {
    #[error("a session needs a program to run: the command is empty")]
    NoCommand,

    #[error("{0}")]
    BadNamespace(String),

    #[error("{0}")]
    BadApp(String),

    #[error("the socket path {} is not absolute", path.display())]
    SocketNotAbsolute { path: PathBuf },

    #[error("the socket path {} is not text", path.display())]
    SocketNotText { path: PathBuf },
}

/// A mux that keeps maykr's sessions in rex.
///
/// It touches only terminals whose label lies in its namespace: what a
/// person or another mux keeps on the same server is neither listed nor
/// stopped.
#[derive(Debug, Clone)]
pub struct RexMux {
    program: PathBuf,
    namespace: String,
    command: Vec<String>,
    patience: Duration,
    /// The label of a terminal that is given up (`giving_up`).
    give_up: Option<String>,
    /// In which apps a session is shown.
    apps: apps::Setting,
    arenas: BTreeMap<ArenaName, At>,
}

/// Where the server of an Arena is, and who asks it.
#[derive(Debug, Clone)]
struct At {
    server: Server,
    /// Nobody: it is asked from the daemon's host, with its rex.
    there: Option<There>,
}

/// The host of an Arena, where its server is asked.
#[derive(Clone)]
struct There {
    exec: Rc<dyn ArenaExec>,
    /// The rex of that host.
    program: PathBuf,
}

impl std::fmt::Debug for There {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "There({})", self.program.display())
    }
}

impl RexMux {
    /// A mux whose sessions run `command` when their launch spec names no
    /// program: a program and its arguments, started as they are, without
    /// a shell. It knows no Arena yet.
    pub fn new<S: AsRef<str>>(command: &[S]) -> Result<Self, ConfigError> {
        if command.is_empty() {
            return Err(ConfigError::NoCommand);
        }
        Ok(Self {
            program: PathBuf::from(tool::default_program()),
            namespace: DEFAULT_NAMESPACE.to_owned(),
            command: command
                .iter()
                .map(|word| word.as_ref().to_owned())
                .collect(),
            patience: DEFAULT_PATIENCE,
            give_up: None,
            apps: apps::Setting::Every,
            arenas: BTreeMap::new(),
        })
    }

    /// The same mux, knowing where the server of the Arena is.
    pub fn with_arena(mut self, arena: ArenaName, server: Server) -> Self {
        let there = None;
        self.arenas.insert(arena, At { server, there });
        self
    }

    /// The same mux, asking the server of the Arena on the host of the
    /// Arena: `exec` runs commands there, and `program` is the rex there.
    /// The words for the server, its own or a socket, are those of that
    /// host.
    pub fn with_arena_over(
        mut self,
        arena: ArenaName,
        server: Server,
        exec: Rc<dyn ArenaExec>,
        program: impl Into<PathBuf>,
    ) -> Self {
        let program = program.into();
        let there = Some(There { exec, program });
        self.arenas.insert(arena, At { server, there });
        self
    }

    /// The same mux with another namespace than `maykr`: two muxes with two
    /// namespaces share a server, and the session of a Project on it,
    /// without seeing each other's sessions.
    pub fn with_namespace(mut self, namespace: &str) -> Result<Self, ConfigError> {
        label::check_namespace(namespace).map_err(ConfigError::BadNamespace)?;
        namespace.clone_into(&mut self.namespace);
        Ok(self)
    }

    /// The same mux, showing a session only in the apps that carry one of
    /// these labels, and in no other. A label is the name a person gave the
    /// app, sign for sign; blanks at its ends do not count, rex keeps none.
    /// A label no app can carry is refused. A mux that is told nothing
    /// shows a session in every app that is connected; one that is told no
    /// label, in none.
    pub fn with_apps<S: AsRef<str>>(mut self, labels: &[S]) -> Result<Self, ConfigError> {
        self.apps = apps::Setting::named(labels).map_err(ConfigError::BadApp)?;
        Ok(self)
    }

    /// What this mux would do with a switch in the Arena now: the setting,
    /// and which apps are connected to the server there. For whoever
    /// checks a setup (`Apps::lines`).
    pub fn apps(&self, arena: &ArenaName) -> Result<Apps, MuxError> {
        // No session is looked for: only who is connected.
        let seen: AppsAnswer = self.ask(arena, &json!({ "op": "apps" }))?;
        let chosen = apps::choose(&self.apps, &seen.clients);
        Ok(Apps::new(&self.apps, chosen))
    }

    /// The same mux, letting rex wait this long for a server.
    pub fn with_patience(mut self, patience: Duration) -> Self {
        self.patience = patience;
        self
    }

    /// The same mux, leaving what a person has begun to use after a restart
    /// of the server: a terminal of an earlier instance in which a program
    /// runs is not closed by a start or a forgetting. It gets this label
    /// and is no session of maykr's any more. A shell that waits at its
    /// prompt is closed all the same: nothing tells it from an unused one.
    pub fn giving_up(mut self, label: &str) -> Self {
        self.give_up = Some(label.to_owned());
        self
    }

    /// The same mux, running this program instead of the `rex` on the
    /// daemon's `PATH`.
    pub fn with_program(mut self, program: impl Into<PathBuf>) -> Self {
        self.program = program.into();
        self
    }

    /// Where the server of the Arena is.
    fn at(&self, arena: &ArenaName) -> Result<&At, MuxError> {
        self.arenas.get(arena).ok_or_else(|| MuxError::Unreachable {
            arena: arena.clone(),
            reason: "this mux was not told where its server is".to_owned(),
        })
    }

    /// The call that asks the server; for the tests of how a call is put
    /// together. `within` is the time of its own of a verb that has one.
    fn call(&self, at: &At, arguments: &serde_json::Value, within: Option<Duration>) -> Call {
        let program = match &at.there {
            Some(there) => &there.program,
            None => &self.program,
        };
        let arguments = arguments.to_string();
        match within {
            None => Call::script(program, &at.server, self.patience, SCRIPT, &arguments),
            Some(time) => Call::script_within(program, &at.server, time, SCRIPT, &arguments),
        }
    }

    /// Runs the script with the arguments against the Arena's server and
    /// reads its answer.
    fn ask<T: DeserializeOwned>(
        &self,
        arena: &ArenaName,
        arguments: &serde_json::Value,
    ) -> Result<T, MuxError> {
        let asked = self.ask_within(arena, arguments, None);
        asked.map_err(|none| match none {
            NoAnswer::Error(error) => error,
            // Not "cannot be reached": the tool may have got through.
            NoAnswer::CutOff(reason) => MuxError::Failed {
                arena: arena.clone(),
                reason,
            },
        })
    }

    /// As `ask`, for a verb that owes its answer by a time of its own: the
    /// call is ended after `within`. That it was cut off is told apart from
    /// every other failure.
    fn ask_within<T: DeserializeOwned>(
        &self,
        arena: &ArenaName,
        arguments: &serde_json::Value,
        within: Option<Duration>,
    ) -> Result<T, NoAnswer> {
        let failed = |reason: String| {
            NoAnswer::Error(MuxError::Failed {
                arena: arena.clone(),
                reason,
            })
        };
        let at = self.at(arena).map_err(NoAnswer::Error)?;
        let call = self.call(at, arguments, within);
        let answer = match &at.there {
            Some(there) => call.run_there(&at.server, &*there.exec, arena),
            None => call.run(),
        };
        let answer = match answer {
            Ok(answer) => answer,
            Err(Fault::Unreachable(reason)) => {
                return Err(NoAnswer::Error(MuxError::Unreachable {
                    arena: arena.clone(),
                    reason,
                }));
            }
            Err(Fault::Failed(reason)) => return Err(failed(reason)),
            Err(Fault::CutOff(reason)) => return Err(NoAnswer::CutOff(reason)),
        };
        serde_json::from_str(&answer)
            .map_err(|error| failed(format!("the answer cannot be read: {error}: {answer:?}")))
    }

    /// Asks the server of the Arena for nothing but an answer: one that is
    /// away says so.
    fn reach(&self, arena: &ArenaName) -> Result<(), MuxError> {
        let _: serde::de::IgnoredAny = self.ask(arena, &json!({ "op": "reach" }))?;
        Ok(())
    }

    /// One look at the session under `id`: what the server has under the
    /// id and, when a session runs, what it says and shows. Of one whose
    /// program ended by itself, what it showed last.
    fn look(&self, arena: &ArenaName, id: &SummonId) -> Result<ViewAnswer, MuxError> {
        self.ask(arena, &self.about("view", id))
    }

    /// The terminals of this mux on the Arena's server: the ones under
    /// `id`, or all in the namespace.
    fn survey(&self, arena: &ArenaName, id: Option<&SummonId>) -> Result<Survey, MuxError> {
        let arguments = match id {
            Some(id) => self.about("survey", id),
            None => json!({ "op": "survey", "namespace": self.namespace }),
        };
        self.ask(arena, &arguments)
    }

    /// What the script is told for a verb about the session under `id`.
    fn about(&self, op: &str, id: &SummonId) -> serde_json::Value {
        let mut about = json!({ "op": op, "namespace": self.namespace, "id": id.to_string() });
        if let Some(label) = &self.give_up {
            about["give_up"] = json!(label);
        }
        about
    }
}

/// Why a call left no answer.
enum NoAnswer {
    /// It was ended when its time was over, or broke off on its way. Nobody
    /// knows how far it got.
    CutOff(String),
    Error(MuxError),
}

impl Mux for RexMux {
    fn start(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        spec: &LaunchSpec,
    ) -> Result<Started, MuxError> {
        let tail = label::tail(&self.namespace, id, spec).map_err(|reason| MuxError::Failed {
            arena: arena.clone(),
            reason,
        })?;
        let run = &spec.run;
        let program = if run.command.is_empty() {
            &self.command
        } else {
            &run.command
        };
        let dir = match &run.dir {
            None => None,
            Some(dir) => {
                let Some(dir) = dir.to_str() else {
                    return Err(MuxError::Failed {
                        arena: arena.clone(),
                        reason: format!("the directory {} is not text", dir.display()),
                    });
                };
                Some(dir)
            }
        };
        let command = through_a_shell(dir, program);
        let mut arguments = self.about("start", id);
        arguments["tail"] = json!(tail);
        // Where a person finds it: among the tabs of its Project, under
        // the name of its seat.
        arguments["project"] = json!(spec.seat.project.to_string());
        arguments["window"] = json!(label::title(&spec.seat));
        arguments["command"] = json!(command);
        // Who the session is, where the daemon listens and the token: they
        // reach the program through its environment alone.
        arguments["env"] = json!(spec.environment());
        let answer: StartAnswer = self.ask(arena, &arguments)?;
        Ok(if answer.started {
            Started::New
        } else {
            Started::AlreadyExists
        })
    }

    fn list(&self, arena: &ArenaName) -> Result<Vec<Session>, MuxError> {
        let survey = self.survey(arena, None)?;
        // A terminal in maykr's namespace that maykr cannot read might be
        // one of its own that someone relabelled. Unknown stops, for every
        // Project on the server: so the refusal names the one terminal, and
        // says what ends it.
        let stray = |label: &str, place: String| MuxError::Failed {
            arena: arena.clone(),
            reason: format!(
                "the terminal labelled {label:?}{place} lies in the namespace {:?} and is not one \
                 this mux wrote: close it or give it another label",
                self.namespace
            ),
        };
        if let Some(first) = survey.strays.first() {
            return Err(stray(&first.label, first.place()));
        }
        let mut sessions: BTreeMap<SummonId, Session> = BTreeMap::new();
        for found in survey.sessions {
            let Some((id, spec)) = label::read(&found.tail) else {
                return Err(stray(&found.label, found.place()));
            };
            let ended = match found.stands() {
                SessionState::Running => None,
                SessionState::Ended(how) => Some(how),
                // A terminal that is found runs or has ended.
                _ => continue,
            };
            let running = ended.is_none();
            // One session under one id: should the server hold two, the one
            // that runs is the session.
            if running || !sessions.contains_key(&id) {
                let session = Session {
                    id: id.clone(),
                    spec,
                    running,
                    ended,
                };
                sessions.insert(id, session);
            }
        }
        Ok(sessions.into_values().collect())
    }

    fn beside(&self, arena: &ArenaName, project: &ProjectKey) -> Result<Vec<Beside>, MuxError> {
        let arguments = json!({
            "op": "beside",
            "namespace": self.namespace,
            "project": project,
        });
        let found: BesideAnswer = self.ask(arena, &arguments)?;
        let told = |other: &Stray| Beside {
            name: format!("the terminal labelled {:?}{}", other.label, other.place()),
            pid: other.pid,
        };
        Ok(found.beside.iter().map(told).collect())
    }

    fn state(&self, arena: &ArenaName, id: &SummonId) -> SessionState {
        let found = match self.survey(arena, Some(id)) {
            Ok(survey) => survey.sessions,
            Err(error) => {
                return SessionState::Unknown {
                    reason: error.to_string(),
                };
            }
        };
        state_of(&found)
    }

    fn send(&mut self, arena: &ArenaName, id: &SummonId, text: &str) -> Result<(), MuxError> {
        let mut arguments = self.about("send", id);
        arguments["text"] = json!(text);
        let answer: SendAnswer = self.ask(arena, &arguments)?;
        if answer.sent {
            Ok(())
        } else {
            Err(MuxError::NotRunning { id: id.clone() })
        }
    }

    fn view(&self, arena: &ArenaName, id: &SummonId) -> SessionView {
        let answer = match self.look(arena, id) {
            Ok(answer) => answer,
            Err(error) => {
                return SessionView::unknown(SessionState::Unknown {
                    reason: error.to_string(),
                });
            }
        };
        let state = state_of(&answer.sessions);
        match answer.look.filter(|_| state == SessionState::Running) {
            Some(look) => look.view(state, SystemTime::now()),
            None => SessionView::unknown(state),
        }
    }

    fn screen(&self, arena: &ArenaName, id: &SummonId) -> Result<Screen, MuxError> {
        let answer = self.look(arena, id)?;
        let Some(look) = answer.look else {
            return Err(MuxError::NotRunning { id: id.clone() });
        };
        match look.lines {
            Some(lines) => Ok(Screen {
                text: lines.join("\n"),
                // Read as escape sequences: dim text is marked as dim.
                styled: true,
            }),
            None => Err(MuxError::Failed {
                arena: arena.clone(),
                reason: format!(
                    "the screen cannot be read: {}",
                    look.lines_error.unwrap_or_default()
                ),
            }),
        }
    }

    fn send_if_unchanged(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        text: &str,
        seen: &Seen,
    ) -> Result<Sent, MuxError> {
        let seen: SeenBox = serde_json::from_str(seen.mark()).map_err(|_| MuxError::Failed {
            arena: arena.clone(),
            reason: "what was seen is not a look of this mux".to_owned(),
        })?;
        let mut arguments = self.about("send", id);
        arguments["text"] = json!(text);
        arguments["seen"] = json!(seen);
        let answer: SendAnswer = self.ask(arena, &arguments)?;
        match (answer.sent, answer.changed) {
            (false, _) => Err(MuxError::NotRunning { id: id.clone() }),
            (true, true) => Ok(Sent::Changed),
            (true, false) => Ok(Sent::Typed),
        }
    }

    /// Asks apps of the Arena's server to go to the window of the session.
    ///
    /// Which apps is the setting's to say (`RexMux::with_apps`): rex has no
    /// word for the app a key was pressed at, so `from` is not looked at.
    ///
    /// Two runs of the tool, with the choice between them: where the
    /// terminal is and who is connected, then the asking. Both together end
    /// within `SWITCH_WITHIN`. A run that is cut off is an answer, "no": an
    /// app that keeps the server waiting is no Arena that is away. A server
    /// that cannot be asked, and a look that fails, are errors as for every
    /// verb.
    fn switch_to(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        from: Option<&str>,
    ) -> Result<Switched, MuxError> {
        let _ = from;
        let ends = Instant::now() + SWITCH_WITHIN;
        let left = || ends.saturating_duration_since(Instant::now());
        let no = |why: String| Ok(Switched::No { why });

        let seen = self.ask_within(arena, &self.about("apps", id), Some(left()));
        let seen: AppsAnswer = match seen {
            Ok(seen) => seen,
            Err(NoAnswer::Error(error)) => return Err(error),
            Err(NoAnswer::CutOff(reason)) => {
                return no(format!(
                    "the mux of {arena} did not say in time where {id} is: {reason}"
                ));
            }
        };
        let Some(terminal) = seen.terminal else {
            return no(format!("the arena {arena} has no session {id}"));
        };
        let Some(window) = terminal.window_id else {
            return no(format!("the terminal of {id} is in no window"));
        };
        let chosen = apps::choose(&self.apps, &seen.clients);
        if chosen.ask.is_empty() {
            return Ok(apps::answer(arena, &self.apps, &chosen, &[]));
        }
        // What is left of the time is shared out among the apps, each the
        // same: the script asks them one after the other.
        let for_apps = left().saturating_sub(SWITCH_RUN);
        if for_apps < SWITCH_LEAST {
            return no(format!(
                "the mux of {arena} took so long to say where {id} is that no time was left to ask an app"
            ));
        }
        let share = for_apps.as_millis() / chosen.ask.len() as u128;
        // No time at all would be the tool's own ten seconds.
        let each_ms = u64::try_from(share).unwrap_or(u64::MAX).max(1);
        let clients: Vec<&str> = chosen.ask.iter().map(|app| app.id.as_str()).collect();
        let arguments = json!({
            "op": "show",
            "session_id": terminal.session_id,
            "window_id": window,
            "clients": clients,
            "each_ms": each_ms,
        });
        let shown: ShowAnswer = match self.ask_within(arena, &arguments, Some(left())) {
            Ok(shown) => shown,
            Err(NoAnswer::Error(error)) => return Err(error),
            // It may have gone all the same, now or later. Nobody said so.
            Err(NoAnswer::CutOff(reason)) => {
                let asked: Vec<&str> = chosen.ask.iter().map(|app| app.name.as_str()).collect();
                return no(format!(
                    "asked {}, and no answer came in time: {reason}",
                    asked.join(", ")
                ));
            }
        };
        Ok(apps::answer(arena, &self.apps, &chosen, &shown.asked))
    }

    fn forget(&mut self, arena: &ArenaName, id: &SummonId) -> Result<(), MuxError> {
        // How many it took away is the script's affair: none is fine too.
        let _: serde::de::IgnoredAny = self.ask(arena, &self.about("forget", id))?;
        Ok(())
    }

    fn report_command(&self, status: ProgramStatus) -> Option<String> {
        Some(report_command(status))
    }

    fn stop(&mut self, arena: &ArenaName, id: &SummonId) -> Result<(), MuxError> {
        // How many it stopped is the script's affair: none is fine too.
        let _: serde::de::IgnoredAny = self.ask(arena, &self.about("stop", id))?;
        Ok(())
    }
}

/// The command a program in a session, or a hook of it, runs to report
/// `status` to the terminal it runs in: one line for `sh -c`. With
/// `ProgramStatus::Unknown` the report is taken back.
///
/// It is a report of the Program Status Protocol (OSC 7501). It goes to the
/// terminal itself, `/dev/tty`: what a hook writes to its standard output
/// is read by its harness and never reaches the terminal. Without a
/// terminal there is nobody to tell, and the command does nothing; it
/// never fails, so it cannot fail the hook that runs it. That is so for a
/// harness that runs its hooks in a session of their own, without a
/// controlling terminal: there this line reports nothing.
///
/// rex keeps the report until the next one. It drops `working` and
/// `blocked` by itself when the program is over.
pub fn report_command(status: ProgramStatus) -> String {
    let report = match status {
        ProgramStatus::Working => "state=working",
        ProgramStatus::Idle => "state=idle",
        ProgramStatus::Done => "state=done",
        ProgramStatus::Error => "state=error",
        ProgramStatus::Blocked(BlockedOn::Permission) => "state=blocked:kind=permission",
        ProgramStatus::Blocked(BlockedOn::Question) => "state=blocked:kind=question",
        ProgramStatus::Blocked(BlockedOn::Login) => "state=blocked:kind=auth",
        ProgramStatus::Blocked(BlockedOn::Unsaid) => "state=blocked",
        ProgramStatus::Unknown => "state=clear",
    };
    format!(r"{{ printf '\033]7501;{report}\033\\' >/dev/tty; }} 2>/dev/null || :")
}

/// How the session under an id stands, from the terminals the server has
/// under it. None: there is no session. One session under one id: should the
/// server hold two, the one that runs is the session.
fn state_of(found: &[Found]) -> SessionState {
    let states = || found.iter().map(Found::stands);
    if states().any(|state| state == SessionState::Running) {
        return SessionState::Running;
    }
    states().next().unwrap_or(SessionState::Absent)
}

/// What a look saw of the input box, for a typing that depends on it: how
/// many lines from the bottom of the screen the box began, and its lines
/// as the terminal gave them, styling included. The script that types
/// reads the screen once more and compares.
#[derive(Debug, Serialize, Deserialize)]
struct SeenBox {
    from_bottom: usize,
    lines: Vec<String>,
}

/// The answer to a look.
#[derive(Debug, Deserialize)]
struct ViewAnswer {
    #[serde(deserialize_with = "list_or_empty_table")]
    sessions: Vec<Found>,
    look: Option<Look>,
}

/// What a session says and shows. A part that could not be asked for is
/// left out, and so is all but the screen when its program is over.
#[derive(Debug, Deserialize)]
struct Look {
    #[serde(default, deserialize_with = "some_list")]
    records: Option<Vec<told::Record>>,
    #[serde(default, deserialize_with = "some_list")]
    clients: Option<Vec<told::Client>>,
    #[serde(default, deserialize_with = "some_list")]
    lines: Option<Vec<String>>,
    lines_error: Option<String>,
}

impl Look {
    /// The view of the program that says and shows this. `now` is the
    /// daemon's clock: the age of a report is measured against it.
    fn view(&self, state: SessionState, now: SystemTime) -> SessionView {
        let status = match &self.records {
            Some(records) => told::status(records, now),
            None => Told::by_nobody(ProgramStatus::Unknown),
        };
        let attached = match &self.clients {
            Some(clients) => told::attached(clients),
            None => Told::by_nobody(Attached::Unknown),
        };
        let Some(lines) = &self.lines else {
            return SessionView {
                status,
                attached,
                ..SessionView::unknown(state)
            };
        };
        let reading = bridge::read(lines, status.what);
        SessionView {
            state,
            status,
            attached,
            input: match reading.input {
                // No input box this adapter knows: nobody says what it holds.
                InputBox::Unknown => Told::by_nobody(InputBox::Unknown),
                input => Told::by_bridge(input),
            },
            dialog: Told::by_bridge(reading.dialog),
            seen: reading.input_box.map(|boxed| {
                let seen = SeenBox {
                    from_bottom: boxed.from_bottom,
                    lines: boxed.lines,
                };
                Seen::new(json!(seen).to_string())
            }),
        }
    }
}

/// The answer to `apps`: where the terminal of a session is, and who is
/// connected to the server.
#[derive(Debug, Deserialize)]
struct AppsAnswer {
    /// None: nothing is under the id, or none was asked for.
    terminal: Option<Place>,
    #[serde(default, deserialize_with = "list_or_empty_table")]
    clients: Vec<apps::Client>,
}

/// Where a terminal is.
#[derive(Debug, Deserialize)]
struct Place {
    session_id: String,
    /// None: it is in no window, and nothing can go to it.
    window_id: Option<String>,
}

/// The answer to `show`: what each client did that was asked.
#[derive(Debug, Deserialize)]
struct ShowAnswer {
    #[serde(default, deserialize_with = "list_or_empty_table")]
    asked: Vec<apps::Outcome>,
}

/// The answer to a survey.
#[derive(Debug, Deserialize)]
struct Survey {
    #[serde(deserialize_with = "list_or_empty_table")]
    sessions: Vec<Found>,
    /// Terminals whose labels begin like one of the namespace and are none.
    /// Only a survey of the whole namespace gives them.
    #[serde(default, deserialize_with = "list_or_empty_table")]
    strays: Vec<Stray>,
}

/// The answer to `beside`: the terminals of others in the session of rex
/// with the name of a Project.
#[derive(Debug, Deserialize)]
struct BesideAnswer {
    #[serde(default, deserialize_with = "list_or_empty_table")]
    beside: Vec<Stray>,
}

/// A terminal that this mux did not write, and where a person finds it.
#[derive(Debug, Deserialize)]
struct Stray {
    label: String,
    block_id: Option<String>,
    /// The label of the session of rex it is in, and what the server calls
    /// that session.
    session: Option<String>,
    session_id: Option<String>,
    /// The process it started. Only `beside` gives it.
    pid: Option<u32>,
}

impl Stray {
    fn place(&self) -> String {
        place(&self.block_id, &self.session, &self.session_id)
    }
}

/// Where a terminal is, for a person who has to find it: what the server
/// calls it, and the session of rex it is in, by its label and by what the
/// server calls that. Labels are not unique, the other two are.
fn place(block: &Option<String>, session: &Option<String>, session_id: &Option<String>) -> String {
    let mut place = String::new();
    if let Some(block) = block {
        place.push_str(&format!(" ({block})"));
    }
    if let Some(session) = session {
        place.push_str(&format!(" in the session {session:?}"));
    }
    if let Some(session_id) = session_id {
        place.push_str(&format!(" ({session_id})"));
    }
    place
}

/// A terminal of this mux that the script found.
#[derive(Debug, Deserialize)]
struct Found {
    label: String,
    /// The label after its head.
    tail: String,
    state: FoundState,
    exit_code: Option<i32>,
    /// What the server calls the session of rex the terminal is in, and its
    /// window there. No verb needs them: the script acts on what it finds
    /// in the same run. They are what the check of a version looks at.
    session_id: Option<String>,
    window_id: Option<String>,
    /// What the server calls the terminal, and the label of its session:
    /// for a refusal that has to name it.
    block_id: Option<String>,
    session: Option<String>,
}

impl Found {
    fn place(&self) -> String {
        place(&self.block_id, &self.session, &self.session_id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum FoundState {
    Running,
    Exited,
    /// It is from an earlier instance of the server.
    Lost,
}

impl Found {
    /// How the session stands: it runs, or it has ended.
    fn stands(&self) -> SessionState {
        let exited = |code| SessionState::Ended(Ending::Exited { code });
        match self.state {
            FoundState::Running => SessionState::Running,
            // rex gives -1 for a program that left no code.
            FoundState::Exited => exited(self.exit_code.filter(|code| *code >= 0)),
            // The program went with the server that ran it, and left no
            // code.
            FoundState::Lost => exited(None),
        }
    }
}

#[derive(Debug, Deserialize)]
struct StartAnswer {
    started: bool,
}

#[derive(Debug, Deserialize)]
struct SendAnswer {
    sent: bool,
    /// The screen no longer showed what was seen: nothing was typed.
    #[serde(default)]
    changed: bool,
}

/// A list that is there, as a Lua script returns it.
fn some_list<'de, D, T>(from: D) -> Result<Option<Vec<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: DeserializeOwned,
{
    list_or_empty_table(from).map(Some)
}

/// A list as a Lua script returns it: an empty table has no kind, and comes
/// as `{}`.
fn list_or_empty_table<'de, D, T>(from: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: DeserializeOwned,
{
    use serde::de::Error;
    match serde_json::Value::deserialize(from)? {
        serde_json::Value::Object(table) if table.is_empty() => Ok(Vec::new()),
        list @ serde_json::Value::Array(_) => {
            serde_json::from_value(list).map_err(D::Error::custom)
        }
        other => Err(D::Error::custom(format!("not a list: {other}"))),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::Path;

    use maykr_core::{BeadId, Call as Asked, ExecError, Ran};

    use super::*;

    fn arena(name: &str) -> ArenaName {
        name.parse().expect("an arena name")
    }

    fn id() -> SummonId {
        "42:r4-assign:sentinel@maykr/maykr-12"
            .parse()
            .expect("an id")
    }

    fn spec(bead: &str) -> LaunchSpec {
        let bead: BeadId = bead.parse().expect("a bead id");
        LaunchSpec::for_summon(&id(), &bead)
    }

    /// A stand-in for the tool, from `tests/fixtures`.
    fn stand_in(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    /// A mux with one Arena, ganymede, whose "server" is the stand-in.
    fn mux_running(program: PathBuf) -> RexMux {
        RexMux::new(&["cat"])
            .unwrap()
            .with_program(program)
            .with_patience(Duration::from_millis(100))
            .with_arena(arena("ganymede"), Server::own())
    }

    fn every_verb_fails(mux: &mut RexMux, arena: &ArenaName, is: fn(&MuxError) -> bool) {
        let (id, spec) = (id(), spec("maykr-12"));
        let start = mux.start(arena, &id, &spec).map(drop);
        let list = mux.list(arena).map(drop);
        let send = mux.send(arena, &id, "Anyone?");
        let stop = mux.stop(arena, &id);
        for (verb, result) in [
            ("start", start),
            ("list", list),
            ("send", send),
            ("stop", stop),
        ] {
            match result {
                Err(error) if is(&error) => {}
                other => panic!("{verb}: {other:?}"),
            }
        }
        match mux.state(arena, &id) {
            SessionState::Unknown { reason } => assert!(!reason.is_empty()),
            other => panic!("state: {other:?}"),
        }
        // What was added for the view of a session fails the same way.
        let seen = Seen::new(r#"{"from_bottom":2,"lines":["x"]}"#);
        let screen = mux.screen(arena, &id).map(drop);
        let typed = mux.send_if_unchanged(arena, &id, "Anyone?", &seen);
        let forget = mux.forget(arena, &id);
        // A switch looks first, and a look that cannot be had is no "no".
        let switch = mux.switch_to(arena, &id, None).map(drop);
        let apps = mux.apps(arena).map(drop);
        let beside = mux.beside(arena, &spec.seat.project).map(drop);
        for (verb, result) in [
            ("screen", screen),
            ("send_if_unchanged", typed.map(drop)),
            ("forget", forget),
            ("switch", switch),
            ("apps", apps),
            ("beside", beside),
        ] {
            match result {
                Err(error) if is(&error) => {}
                other => panic!("{verb}: {other:?}"),
            }
        }
        // A view never fails: it says that nothing can be told.
        let view = mux.view(arena, &id);
        assert!(
            matches!(view.state, SessionState::Unknown { .. }),
            "{view:?}"
        );
        assert_eq!(view, SessionView::unknown(view.state.clone()));
    }

    fn unreachable(error: &MuxError) -> bool {
        matches!(error, MuxError::Unreachable { .. })
    }

    fn failed(error: &MuxError) -> bool {
        matches!(error, MuxError::Failed { .. })
    }

    /// What a run of the tool answers in a test, to what the script was
    /// told.
    type Answer = Result<serde_json::Value, ExecError>;

    /// Whoever runs commands on the host of an Arena, in a test: it notes
    /// what the script is told on its standard input, and answers every run
    /// of the tool as the test says.
    struct Canned {
        told: RefCell<Vec<serde_json::Value>>,
        answer: Box<dyn Fn(&serde_json::Value) -> Answer>,
    }

    impl ArenaExec for Canned {
        fn run(&self, _: &ArenaName, call: &Asked) -> Result<Ran, ExecError> {
            let told = call.stdin.as_deref().expect("the arguments of the script");
            let told: serde_json::Value = serde_json::from_str(told).expect("JSON");
            self.told.borrow_mut().push(told.clone());
            let answer = (self.answer)(&told)?;
            Ok(Ran {
                code: Some(0),
                stdout: answer.to_string(),
                stderr: String::new(),
            })
        }
    }

    /// A mux whose one Arena, ganymede, is asked by `answer`, and what it
    /// was told.
    fn mux_asking(answer: impl Fn(&serde_json::Value) -> Answer + 'static) -> (RexMux, Rc<Canned>) {
        let canned = Rc::new(Canned {
            told: RefCell::new(Vec::new()),
            answer: Box::new(answer),
        });
        let exec: Rc<dyn ArenaExec> = canned.clone();
        let mux = RexMux::new(&["cat"]).unwrap();
        let mux = mux.with_arena_over(arena("ganymede"), Server::own(), exec, "/there/rex");
        (mux, canned)
    }

    /// The host of the daemon has an app of its own; the person works at
    /// the one of their laptop. A script is connected too: the daemon's.
    fn two_apps_and_a_script() -> serde_json::Value {
        json!([
            { "id": "client:aaaa", "kind": "app", "label": "desk", "name": "Rex.app",
              "state": "connected" },
            { "id": "client:cccc", "kind": "cli", "name": "rex", "state": "connected" },
            { "id": "client:bbbb", "kind": "app", "label": "laptop", "name": "Rex.app",
              "state": "connected" },
        ])
    }

    /// What the script says of a server where the session sits in a window,
    /// with these clients.
    fn seen(clients: &serde_json::Value) -> serde_json::Value {
        let terminal = json!({ "session_id": "session:1", "window_id": "window:7" });
        json!({ "terminal": terminal, "clients": clients })
    }

    fn went(client: &str) -> serde_json::Value {
        json!({ "client": client, "went": true })
    }

    fn timed_out(client: &str) -> serde_json::Value {
        let said = r#"stream response "control-2" failed: Rex.app 1.6.0 did not answer within 600ms (status=504 code=timeout)"#;
        json!({ "client": client, "went": false, "error": said })
    }

    fn broke_off(reason: &str) -> ExecError {
        ExecError::BrokeOff {
            arena: arena("ganymede"),
            reason: reason.to_owned(),
        }
    }

    #[test]
    fn a_switch_asks_the_apps_the_setting_names_and_names_those_that_went() {
        let (mux, canned) = mux_asking(|told| match told["op"].as_str() {
            Some("apps") => Ok(seen(&two_apps_and_a_script())),
            Some("show") => Ok(json!({ "asked": [went("client:bbbb")] })),
            other => panic!("{other:?}"),
        });
        let mut mux = mux.with_apps(&["laptop"]).unwrap();
        // Asked from a terminal: which app that is in, the tool does not
        // say, and the setting does.
        let from = Some("block:01a2aa07-231b-710d-a798-d2c572ee7520");

        let answer = mux.switch_to(&arena("ganymede"), &id(), from);

        let apps = vec!["laptop".to_owned()];
        assert_eq!(answer, Ok(Switched::Yes { apps }));
        let told = canned.told.borrow();
        assert_eq!(told.len(), 2, "{told:?}");
        // First where the terminal is and who is connected.
        let wanted = json!({ "op": "apps", "namespace": "maykr", "id": id().to_string() });
        assert_eq!(told[0], wanted);
        // Then the named app is asked to go to the window, and no other.
        let each = told[1]["each_ms"].as_u64().expect("a time");
        let wanted = json!({
            "op": "show", "session_id": "session:1", "window_id": "window:7",
            "clients": ["client:bbbb"], "each_ms": each,
        });
        assert_eq!(told[1], wanted);
        // It has what is left of the switch, less what a run of the tool
        // takes around it.
        let most = (SWITCH_WITHIN - SWITCH_RUN).as_millis();
        assert!(
            u128::from(each) > most / 2 && u128::from(each) <= most,
            "{each}"
        );
    }

    #[test]
    fn without_a_setting_every_app_is_asked_and_they_share_the_time() {
        let outcome = Rc::new(RefCell::new(json!([])));
        let says = Rc::clone(&outcome);
        let (mut mux, canned) = mux_asking(move |told| match told["op"].as_str() {
            Some("apps") => Ok(seen(&two_apps_and_a_script())),
            Some("show") => Ok(json!({ "asked": says.borrow().clone() })),
            other => panic!("{other:?}"),
        });
        let ganymede = arena("ganymede");

        *outcome.borrow_mut() = json!([timed_out("client:aaaa"), went("client:bbbb")]);
        let answer = mux.switch_to(&ganymede, &id(), None);

        // The apps, in the order the server lists them. Not the script.
        let apps = vec!["laptop".to_owned()];
        assert_eq!(answer, Ok(Switched::Yes { apps }));
        let told = canned.told.borrow()[1].clone();
        assert_eq!(told["clients"], json!(["client:aaaa", "client:bbbb"]));
        // Each has the same share, and both together no more than one alone.
        let each = u128::from(told["each_ms"].as_u64().expect("a time"));
        assert!(
            each > 0 && each * 2 <= (SWITCH_WITHIN - SWITCH_RUN).as_millis(),
            "{each}"
        );

        // A request that timed out is no yes, also when it is all there is.
        *outcome.borrow_mut() = json!([timed_out("client:aaaa"), timed_out("client:bbbb")]);
        match mux.switch_to(&ganymede, &id(), None) {
            Ok(Switched::No { why }) => assert_eq!(
                why,
                "the app desk did not answer in time; the app laptop did not answer in time"
            ),
            other => panic!("{other:?}"),
        }
        // Nor is an answer of the script that leaves an app out.
        *outcome.borrow_mut() = json!({});
        match mux.switch_to(&ganymede, &id(), None) {
            Ok(Switched::No { why }) => assert!(why.contains("was not asked"), "{why}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_switch_with_nobody_to_ask_asks_nobody() {
        let script = json!([{ "id": "client:cccc", "kind": "cli", "name": "rex" }]);
        let (mut mux, canned) = mux_asking(move |told| match told["op"].as_str() {
            Some("apps") => Ok(seen(&script)),
            other => panic!("{other:?}"),
        });

        let answer = mux.switch_to(&arena("ganymede"), &id(), None);

        let why = "no app is connected to the mux of ganymede".to_owned();
        assert_eq!(answer, Ok(Switched::No { why }));
        assert_eq!(canned.told.borrow().len(), 1);

        // An app that is named and not there is named in the answer.
        let (mux, canned) = mux_asking(|_| Ok(seen(&two_apps_and_a_script())));
        let mut mux = mux.with_apps(&["tablet"]).unwrap();
        let answer = mux.switch_to(&arena("ganymede"), &id(), None);
        let why = "the app tablet is not connected to the mux of ganymede".to_owned();
        assert_eq!(answer, Ok(Switched::No { why }));
        assert_eq!(canned.told.borrow().len(), 1);
    }

    #[test]
    fn a_session_without_a_terminal_or_a_window_is_not_shown_and_no_app_is_asked() {
        let ganymede = arena("ganymede");
        let nowhere = json!({ "terminal": { "session_id": "session:1" } });
        for (place, wanted) in [
            // An empty table is what a script returns for no clients.
            (
                json!({ "clients": {} }),
                format!("the arena ganymede has no session {}", id()),
            ),
            (
                json!({ "clients": two_apps_and_a_script() }),
                format!("the arena ganymede has no session {}", id()),
            ),
            (nowhere, format!("the terminal of {} is in no window", id())),
        ] {
            let (mut mux, canned) = mux_asking(move |_| Ok(place.clone()));

            let answer = mux.switch_to(&ganymede, &id(), None);

            assert_eq!(answer, Ok(Switched::No { why: wanted }));
            assert_eq!(canned.told.borrow().len(), 1);
        }
    }

    #[test]
    #[ignore = "full check: waits for seconds of real time"]
    fn a_switch_that_is_cut_off_is_a_no_and_no_error() {
        let ganymede = arena("ganymede");
        // The tool does not come back: the mux of an Arena that is there
        // and does not answer in the time a switch has.
        let mut mux = mux_running(stand_in("hangs"));
        let mut quicker = Duration::MAX;
        for _ in 0..2 {
            let asked = Instant::now();
            let answer = mux.switch_to(&ganymede, &id(), None);
            quicker = quicker.min(asked.elapsed());
            match answer {
                Ok(Switched::No { why }) => {
                    assert!(why.contains("did not say in time where"), "{why}");
                    assert!(why.contains("no answer within"), "{why}");
                }
                other => panic!("{other:?}"),
            }
        }
        // The quicker of two, as the Mux contract measures it: a host with
        // much to do is slow now and then.
        assert!(quicker >= SWITCH_WITHIN, "{quicker:?}");
        assert!(quicker < Duration::from_secs(2), "{quicker:?}");

        // On another host the way there says that it gave up. While the
        // apps were asked, they may have gone all the same: nobody said so.
        let (mut mux, _) = mux_asking(|told| match told["op"].as_str() {
            Some("apps") => Ok(seen(&two_apps_and_a_script())),
            _ => Err(broke_off("given up after 1.2s")),
        });
        let why = "asked desk, laptop, and no answer came in time: given up after 1.2s";
        let answer = mux.switch_to(&ganymede, &id(), None);
        assert_eq!(
            answer,
            Ok(Switched::No {
                why: why.to_owned()
            })
        );
        let (mut mux, canned) = mux_asking(|_| Err(broke_off("given up after 1.5s")));
        match mux.switch_to(&ganymede, &id(), None) {
            Ok(Switched::No { why }) => assert!(why.contains("did not say in time"), "{why}"),
            other => panic!("{other:?}"),
        }
        assert_eq!(canned.told.borrow().len(), 1);
        // Every other verb fails when its call breaks off, as before.
        let listed = mux.list(&ganymede);
        assert!(matches!(listed, Err(MuxError::Failed { .. })), "{listed:?}");
    }

    #[test]
    #[ignore = "full check: waits for seconds of real time"]
    fn a_switch_whose_tool_is_late_says_no_in_its_time_whichever_run_is_late() {
        let ganymede = arena("ganymede");
        // One try that went as the stand-in means it, with its answer and
        // how long it took. A host with much to do is slower now and then,
        // and the switch says something else then: asked again.
        let tried = |tool: &str, meant: &str| {
            let mut mux = mux_running(stand_in(tool));
            for _ in 0..5 {
                let asked = Instant::now();
                let answer = mux.switch_to(&ganymede, &id(), None);
                let took = asked.elapsed();
                match answer {
                    Ok(Switched::No { why }) if why.contains(meant) => return (why, took),
                    Ok(Switched::No { .. }) => {}
                    other => panic!("{tool}: {other:?}"),
                }
            }
            panic!("{tool}: no try said {meant:?}");
        };

        // The tool said late where the session is, and hung when it was to
        // ask the app. The app may have gone all the same: nobody said so,
        // and the answer is there when the time of a switch is over.
        let (why, took) = tried("late-then-hangs", "no answer came in time");
        assert!(
            why.starts_with("asked desk, and no answer came in time"),
            "{why}"
        );
        assert!(took >= SWITCH_WITHIN, "{took:?}");
        assert!(took < Duration::from_secs(2), "{took:?}");

        // The tool said it so late that an app would have had no time to
        // answer in. None is asked then, and the answer does not wait: the
        // stand-in would hang, and the switch would last its whole time.
        let (_, took) = tried("too-late", "no time was left to ask an app");
        assert!(took < SWITCH_WITHIN, "{took:?}");

        // A tool that answers what nobody can read, or that fails, is no
        // "no": it is an error, and at once.
        for tool in ["garbles", "fails"] {
            let mut mux = mux_running(stand_in(tool));
            let asked = Instant::now();
            let answer = mux.switch_to(&ganymede, &id(), None);
            assert!(
                matches!(answer, Err(MuxError::Failed { .. })),
                "{tool}: {answer:?}"
            );
            assert!(asked.elapsed() < Duration::from_secs(1), "{tool}");
        }
    }

    #[test]
    fn a_switch_fails_where_no_command_can_be_run_and_where_the_asking_fails() {
        let ganymede = arena("ganymede");
        let away = || ExecError::Unreachable {
            arena: arena("ganymede"),
            reason: "no route".to_owned(),
        };
        let (mut mux, _) = mux_asking(move |_| Err(away()));
        let answer = mux.switch_to(&ganymede, &id(), None);
        assert!(
            matches!(answer, Err(MuxError::Unreachable { .. })),
            "{answer:?}"
        );

        // The server went between the look and the asking.
        let (mut mux, canned) = mux_asking(move |told| match told["op"].as_str() {
            Some("apps") => Ok(seen(&two_apps_and_a_script())),
            _ => Err(away()),
        });
        let answer = mux.switch_to(&ganymede, &id(), None);
        assert!(
            matches!(answer, Err(MuxError::Unreachable { .. })),
            "{answer:?}"
        );
        assert_eq!(canned.told.borrow().len(), 2);
    }

    #[test]
    fn the_apps_of_an_arena_are_asked_for_without_a_look_at_any_session() {
        let (mux, canned) = mux_asking(|_| Ok(json!({ "clients": two_apps_and_a_script() })));
        let mux = mux.with_apps(&["laptop", "tablet"]).unwrap();

        let apps = mux.apps(&arena("ganymede")).expect("an answer");

        assert_eq!(*canned.told.borrow(), [json!({ "op": "apps" })]);
        assert_eq!(
            apps.named,
            Some(vec!["laptop".to_owned(), "tablet".to_owned()])
        );
        assert_eq!(apps.asked, ["laptop"]);
        assert_eq!(apps.missing, ["tablet"]);
        assert_eq!(apps.others, ["desk"]);
    }

    #[test]
    fn a_setting_of_apps_that_holds_no_label_is_refused() {
        let mux = || RexMux::new(&["cat"]).unwrap();
        for label in ["", " ", "a\nb"] {
            let refused = mux().with_apps(&["laptop", label]).map(drop);
            assert!(matches!(refused, Err(ConfigError::BadApp(_))), "{label:?}");
        }
        assert!(mux().with_apps::<&str>(&[]).is_ok());
        assert!(mux().with_apps(&["laptop", "the one upstairs"]).is_ok());
    }

    #[test]
    fn a_mux_needs_a_command_and_a_namespace_that_is_one() {
        assert_eq!(
            RexMux::new::<&str>(&[]).map(drop),
            Err(ConfigError::NoCommand)
        );
        let mux = RexMux::new(&["cat"]).unwrap();
        assert!(matches!(
            mux.with_namespace("Not One").map(drop),
            Err(ConfigError::BadNamespace(_))
        ));
    }

    #[test]
    fn no_arena_is_followed_and_no_tool_is_run_to_say_so() {
        // Were the tool run, the error would be "cannot be reached".
        let mux = mux_running(PathBuf::from("/no/such/program"));

        for name in ["ganymede", "nereid"] {
            match mux.follow(&arena(name)).map(drop) {
                Err(MuxError::Failed { arena: of, reason }) => {
                    assert_eq!(of, arena(name));
                    assert!(reason.contains("followed"), "{reason}");
                }
                other => panic!("{name}: {other:?}"),
            }
        }
    }

    #[test]
    fn the_call_names_the_server_of_the_arena_it_is_about() {
        let triton = Server::socket("/tmp/s.sock").unwrap();
        let mux = RexMux::new(&["cat"])
            .unwrap()
            .with_arena(arena("ganymede"), Server::own())
            .with_arena(arena("triton"), triton);
        let arguments = json!({ "op": "survey", "namespace": "maykr" });

        let call = |name| mux.call(mux.at(&arena(name)).unwrap(), &arguments, None);
        let (own, other) = (call("ganymede"), call("triton"));

        assert_eq!(own.program, Path::new("rex"));
        assert_eq!(own.args[0], "--autostart=false");
        assert_eq!(
            other.args[..3],
            ["-S", "unix:///tmp/s.sock", "--autostart=false"]
        );
        // Past the server, the two calls are the same.
        assert_eq!(own.args[..], other.args[2..]);
        assert_eq!(other.input, r#"{"namespace":"maykr","op":"survey"}"#);
        assert_eq!(other.args.last().map(String::as_str), Some("-"));
        assert_eq!(other.patience, DEFAULT_PATIENCE);
    }

    #[test]
    fn an_arena_the_mux_was_not_told_of_cannot_be_reached() {
        // The program would answer, were it asked.
        let mut mux = mux_running(stand_in("garbles"));

        every_verb_fails(&mut mux, &arena("nereid"), unreachable);
    }

    #[test]
    fn without_the_tool_no_arena_can_be_reached() {
        let mut mux = mux_running(PathBuf::from("/no/such/program"));

        every_verb_fails(&mut mux, &arena("ganymede"), unreachable);
    }

    #[test]
    #[ignore = "full check: waits for seconds of real time"]
    fn a_tool_that_does_not_answer_is_cut_off() {
        let mux = mux_running(stand_in("hangs"));
        let asked = Instant::now();

        let listed = mux.list(&arena("ganymede"));

        // Twice the patience of 100 ms plus a second, and some slack.
        assert!(
            asked.elapsed() < Duration::from_secs(5),
            "{:?}",
            asked.elapsed()
        );
        // Not "cannot be reached": the tool may have got through.
        match listed {
            Err(MuxError::Failed { reason, .. }) => {
                assert!(reason.contains("no answer within"), "{reason}");
            }
            other => panic!("{other:?}"),
        }
        let state = mux.state(&arena("ganymede"), &id());
        assert!(matches!(state, SessionState::Unknown { .. }), "{state:?}");
    }

    #[test]
    fn an_answer_nobody_can_read_is_a_failure_not_an_arena_out_of_reach() {
        let mut mux = mux_running(stand_in("garbles"));

        every_verb_fails(&mut mux, &arena("ganymede"), failed);
    }

    #[test]
    fn a_script_that_fails_is_a_failure_and_says_what_the_tool_said() {
        let mut mux = mux_running(stand_in("fails"));

        every_verb_fails(&mut mux, &arena("ganymede"), failed);
        let error = mux.list(&arena("ganymede")).unwrap_err();
        let said = error.to_string();
        assert!(said.contains("session.create: too many sessions"), "{said}");
        assert!(said.contains("exited with 1"), "{said}");
    }

    #[test]
    fn an_id_that_does_not_fit_a_label_is_refused_before_the_tool_is_run() {
        // Were the tool run, the error would be "cannot be reached".
        let mut mux = mux_running(PathBuf::from("/no/such/program"));
        let long = "x".repeat(200);

        let refused = mux.start(&arena("ganymede"), &id(), &spec(&long));

        match refused {
            Err(MuxError::Failed { reason, .. }) => {
                assert!(reason.contains("characters long"), "{reason}");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_report_of_a_status_is_one_line_that_writes_to_the_terminal_and_never_fails() {
        let line = |status| report_command(status);
        assert_eq!(
            line(ProgramStatus::Working),
            r"{ printf '\033]7501;state=working\033\\' >/dev/tty; } 2>/dev/null || :"
        );
        let wanted = [
            (ProgramStatus::Idle, "state=idle"),
            (ProgramStatus::Done, "state=done"),
            (ProgramStatus::Error, "state=error"),
            (
                ProgramStatus::Blocked(BlockedOn::Permission),
                "state=blocked:kind=permission",
            ),
            (
                ProgramStatus::Blocked(BlockedOn::Question),
                "state=blocked:kind=question",
            ),
            (
                ProgramStatus::Blocked(BlockedOn::Login),
                "state=blocked:kind=auth",
            ),
            (ProgramStatus::Blocked(BlockedOn::Unsaid), "state=blocked"),
            // Taking the report back removes it.
            (ProgramStatus::Unknown, "state=clear"),
        ];
        for (status, report) in wanted {
            let line = line(status);
            assert!(line.contains(&format!(";{report}\\033")), "{line}");
            assert!(line.ends_with(">/dev/tty; } 2>/dev/null || :"), "{line}");
            assert!(!line.contains('\n'));
        }
        // The mux hands out the same line.
        let mux = RexMux::new(&["cat"]).unwrap();
        let handed = Mux::report_command(&mux, ProgramStatus::Idle);
        assert_eq!(handed, Some(line(ProgramStatus::Idle)));
    }

    #[test]
    fn a_look_that_is_not_of_this_mux_types_nothing() {
        // Were the tool run, the error would be "cannot be reached".
        let mut mux = mux_running(PathBuf::from("/no/such/program"));
        let foreign = Seen::new("17");

        let refused = mux.send_if_unchanged(&arena("ganymede"), &id(), "Hello.", &foreign);

        // A number is JSON, and no look: the script would compare nothing.
        assert!(
            matches!(refused, Err(MuxError::Failed { .. })),
            "{refused:?}"
        );
    }

    #[test]
    fn a_look_reads_what_a_script_returns_and_leaves_out_what_it_could_not_ask() {
        let none: ViewAnswer = serde_json::from_str(r#"{"sessions":{}}"#).unwrap();
        assert!(none.look.is_none());

        let all: ViewAnswer = serde_json::from_str(
            r#"{"sessions":[{"label":"maykr@0a1b2c3d/a","tail":"a","state":"running"}],
                "look":{"records":{},"clients":[{"kind":"cli"}],"lines":["a",""]}}"#,
        )
        .unwrap();
        let look = all.look.unwrap();
        assert_eq!(look.records.map(|records| records.len()), Some(0));
        assert_eq!(look.clients.map(|clients| clients.len()), Some(1));
        assert_eq!(look.lines, Some(vec!["a".to_owned(), String::new()]));

        let part: ViewAnswer = serde_json::from_str(
            r#"{"sessions":[{"label":"maykr@0a1b2c3d/a","tail":"a","state":"running"}],
                "look":{"records_error":"no","clients_error":"no","lines_error":"too large"}}"#,
        )
        .unwrap();
        let look = part.look.unwrap();
        assert!(look.records.is_none() && look.clients.is_none() && look.lines.is_none());
        assert_eq!(look.lines_error.as_deref(), Some("too large"));
    }

    /// Without a server, so it also runs where the tool is not installed.
    #[test]
    fn no_terminal_under_an_id_is_no_session_and_of_several_the_one_that_runs_is_the_session() {
        let found = |states: &[(&str, i32)]| -> Vec<Found> {
            let one = |(state, code): &(&str, i32)| {
                let found = json!({
                    "label": "maykr@0a1b2c3d/a", "tail": "a", "state": state, "exit_code": code,
                });
                serde_json::from_value(found).unwrap()
            };
            states.iter().map(one).collect()
        };
        let ended = |code| SessionState::Ended(Ending::Exited { code });
        for (states, wanted) in [
            // Stopped, or closed by a person: nothing is left to ask about.
            (vec![], SessionState::Absent),
            (vec![("exited", 7)], ended(Some(7))),
            // A program that a signal ended.
            (vec![("exited", -1)], ended(None)),
            (vec![("lost", 0)], ended(None)),
            (vec![("exited", 7), ("running", 0)], SessionState::Running),
            (vec![("lost", 0), ("running", 0)], SessionState::Running),
        ] {
            assert_eq!(state_of(&found(&states)), wanted, "{states:?}");
        }
    }

    #[test]
    fn a_survey_reads_a_list_and_the_empty_table_of_a_script() {
        let none: Survey = serde_json::from_str(r#"{"sessions":{},"strays":{}}"#).unwrap();
        assert!(none.sessions.is_empty() && none.strays.is_empty());
        // A stand-in for the tool on another host answers with less.
        let none: Survey = serde_json::from_str(r#"{"sessions":{}}"#).unwrap();
        assert!(none.sessions.is_empty() && none.strays.is_empty());

        let some: Survey = serde_json::from_str(
            r#"{"sessions":[
                {"label":"maykr@0a1b2c3d/a","tail":"a","session_id":"session:1","state":"running","block_id":"block:1","window_id":"window:1"},
                {"label":"maykr@0a1b2c3d/b","tail":"b","session_id":"session:1","state":"exited","exit_code":7},
                {"label":"maykr@99999999/d","tail":"d","session_id":"session:4","state":"lost"}
            ],"strays":[{"label":"maykr@notes","block_id":"block:1","session":"kept",
                "session_id":"session:1"}]}"#,
        )
        .unwrap();
        let states: Vec<_> = some
            .sessions
            .iter()
            .map(|s| (s.tail.as_str(), s.state, s.exit_code))
            .collect();
        assert_eq!(
            states,
            [
                ("a", FoundState::Running, None),
                ("b", FoundState::Exited, Some(7)),
                ("d", FoundState::Lost, None)
            ]
        );
        assert_eq!(some.strays.len(), 1);
        assert_eq!(some.strays[0].label, "maykr@notes");
        assert_eq!(
            some.strays[0].place(),
            r#" (block:1) in the session "kept" (session:1)"#
        );

        assert!(serde_json::from_str::<Survey>(r#"{"sessions":{"a":1}}"#).is_err());
        assert!(serde_json::from_str::<Survey>(r#"{"sessions":"none"}"#).is_err());
        // A state this adapter does not know is no session it can speak of.
        let closed = r#"{"sessions":[{"label":"l","tail":"t","state":"closed"}]}"#;
        assert!(serde_json::from_str::<Survey>(closed).is_err());
    }

    /// Every request `script` makes of the server, by the name it stands
    /// under in its text. A request whose name is worked out as the script
    /// runs could be any: one that does not name its method where it stands
    /// is given as `Err`, with its line.
    fn requests(script: &str) -> Vec<Result<String, String>> {
        let mut found = Vec::new();
        let mut rest = script;
        while let Some(at) = rest.find("rex.call(") {
            rest = &rest[at + "rex.call(".len()..];
            let named = rest.strip_prefix('"').and_then(|text| text.split_once('"'));
            found.push(match named {
                Some((name, _)) => Ok(name.to_owned()),
                None => Err(rest.lines().next().unwrap_or_default().to_owned()),
            });
        }
        found
    }

    /// What the text of `script` says against it: every way in which it
    /// could take away what is not the adapter's, or ask the server for
    /// something this list does not name. Empty for a script that keeps to
    /// the rules.
    fn faults_of(script: &str) -> Vec<String> {
        let mut faults = Vec::new();
        // The session of a Project holds every session of maykr's in it, and
        // whatever a person keeps there. A window may hold a terminal a
        // person split off. So nothing of the two is ever taken away, in
        // whatever words: not in a request, not in a comment that a later
        // hand could turn into one.
        for word in ["destroy", "close_window", "kill", "rex.exec", "os.execute"] {
            if script.contains(word) {
                faults.push(format!("the script says {word:?}"));
            }
        }
        // And it asks the server for nothing but these.
        let allowed = [
            "block.close",
            "block.event",
            "block.method",
            "client.list",
            "client.perform",
            "server.status",
            "session.attach",
            "session.attach_all",
            "session.create",
            "session.list_blocks",
            "session.list_clients",
            "session.new_window",
            "session.set_block_label",
            "target.resolve",
        ];
        let requests = requests(script);
        if requests.len() <= 10 {
            faults.push(format!("only {} requests are found", requests.len()));
        }
        for request in &requests {
            match request {
                Ok(name) if allowed.contains(&name.as_str()) => {}
                Ok(name) => faults.push(format!("the script asks for {name}")),
                Err(line) => faults.push(format!(
                    "a request does not name its method in the text: rex.call({line}"
                )),
            }
        }
        // The one request that closes anything names a terminal, by what the
        // server calls it: a window is a key it never sends.
        let closes: Vec<&str> = script
            .lines()
            .filter(|line| line.contains(r#"rex.call("block.close""#))
            .collect();
        if closes.len() != 1 {
            faults.push(format!("not one request closes: {closes:?}"));
        }
        for close in closes {
            if !close.contains("block_id = t.block_id") || close.contains("window_id") {
                faults.push(format!("a close that names no terminal of a look: {close}"));
            }
        }
        // One request takes a label away, of a terminal a look found.
        let labels = script.split(r#"rex.call("session.set_block_label","#);
        let labels: Vec<&str> = labels.skip(1).collect();
        let gives_up = "{ session_id = t.session_id, block_id = t.block_id, label = a.give_up })";
        if labels.len() != 1 || !labels[0].trim_start().starts_with(gives_up) {
            faults.push("a label is set that gives no terminal of a look up".to_owned());
        }
        // An app is asked for one thing, to go to a session, and for nothing
        // that changes one: the action stands in the text, once.
        let performs = requests
            .iter()
            .filter(|name| name.as_deref() == Ok("client.perform"));
        if performs.count() != 1 {
            faults.push("not one request asks an app".to_owned());
        }
        let actions: Vec<&str> = script
            .lines()
            .map(str::trim)
            .filter(|line| line.starts_with("action ="))
            .collect();
        if actions != [r#"action = "session.select","#] {
            faults.push(format!("an app is asked for {actions:?}"));
        }

        // What follows reads the script without its comments. A comment
        // stands on lines of its own: one behind code, or a long one, could
        // hide from this check what the tool still runs.
        if script.contains("--[") {
            faults.push("a long comment".to_owned());
        }
        let mut code = String::new();
        for line in script.lines().map(str::trim_start) {
            if line.starts_with("--") {
                continue;
            }
            if line.contains("--") {
                faults.push(format!("a comment behind code: {line}"));
            }
            code.push_str(line);
            code.push('\n');
        }
        let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        // Where `name` stands in the code as a word of its own, with what
        // follows it.
        let stands = |name: &'static str| {
            let code = code.as_str();
            code.match_indices(name).filter_map(move |(at, _)| {
                let rest = &code[at + name.len()..];
                let inside = code[..at].chars().next_back().is_some_and(word)
                    || rest.chars().next().is_some_and(word);
                (!inside).then_some((&code[..at], rest))
            })
        };
        let line_of = |rest: &str| rest.lines().next().unwrap_or_default().to_owned();

        // The tool is reached in three ways and no other: for the arguments,
        // for a request that names its method, and for the layout of a new
        // terminal. Any other could be a request this check does not read,
        // and a second name for the tool could be anything.
        let ways = [".args\n", ".call(\"", ".layout.block{"];
        for (_, rest) in stands("rex") {
            if !ways.iter().any(|way| rest.starts_with(way)) {
                faults.push(format!(
                    "the tool is reached another way: rex{}",
                    line_of(rest)
                ));
            }
        }
        // Nothing runs a text as a script, and nothing reaches past the
        // server: no file, no process, no table of every name.
        let never = [
            "load",
            "loadstring",
            "loadfile",
            "dofile",
            "require",
            "setfenv",
            "getfenv",
            "_G",
            "_ENV",
            "debug",
            "io",
            "os",
            "package",
            "rawget",
            "rawset",
            "setmetatable",
            "getmetatable",
            "coroutine",
        ];
        for name in code.split(|c: char| !word(c)) {
            if never.contains(&name) {
                faults.push(format!("the script says {name:?}"));
            }
        }
        // A method of a terminal is named where it is asked for, and is one
        // of these. None of them ends a program or changes where it is.
        let methods = ["size", "format", "blob_read", "program_status", "process"];
        for (before, rest) in stands("terminal") {
            if before.ends_with("local function ") || !rest.starts_with('(') {
                continue;
            }
            let named = rest
                .split_once(", \"")
                .filter(|(whose, _)| whose[1..].chars().all(word))
                .and_then(|(_, rest)| rest.split_once('"'));
            if !named.is_some_and(|(name, _)| methods.contains(&name)) {
                faults.push(format!(
                    "a method of a terminal that is not known: terminal{}",
                    line_of(rest)
                ));
            }
        }
        for (_, rest) in stands("method") {
            let asked = ["\"process\"", "\"write\"", "method,"];
            if let Some(right) = rest.strip_prefix(" = ")
                && !asked.iter().any(|known| right.starts_with(known))
            {
                faults.push(format!(
                    "a method of a terminal that is not known: method{}",
                    line_of(rest)
                ));
            }
        }
        // An event for a terminal is a paste, and nothing else.
        for (_, rest) in stands("type") {
            if rest.starts_with(" = ") && !rest.starts_with(" = \"paste\"") {
                faults.push(format!("an event that is no paste: type{}", line_of(rest)));
            }
        }
        // A terminal is closed in three places: where a start makes room,
        // where a stop ends what runs, and where a record is forgotten. Each
        // closes `t`, one of the terminals a look of the same run found: an
        // id that a caller hands in is never closed.
        let closed: Vec<&str> = stands("close")
            .filter(|(before, rest)| !before.ends_with("local function ") && rest.starts_with('('))
            .map(|(_, rest)| rest)
            .collect();
        if closed.len() != 3 {
            faults.push(format!("{} places close a terminal", closed.len()));
        }
        for rest in closed {
            if !rest.starts_with("(t)") {
                faults.push(format!(
                    "a close of what no look found: close{}",
                    line_of(rest)
                ));
            }
        }
        faults
    }

    #[test]
    fn the_script_never_destroys_a_session() {
        assert_eq!(faults_of(SCRIPT), Vec::<String>::new());
    }

    #[test]
    fn a_look_takes_only_terminals_and_a_start_makes_room_last() {
        // Two rules of the look read a label: the one that stops for a
        // session of an earlier maykr, and the one that takes a terminal
        // for one of this mux. Both begin with what the block is. Without
        // that, a view of files that a person labelled would stop every
        // look, or be closed as a session. One test on a server shows each
        // (`what_is_no_terminal_is_none_of_ours_whatever_its_label`); this
        // is the second thread.
        let reads: Vec<&str> = SCRIPT
            .lines()
            .map(str::trim)
            .filter(|line| line.contains("== old") || line.contains("== head"))
            .collect();
        assert_eq!(reads.len(), 2, "{reads:?}");
        for line in reads {
            assert!(line.starts_with("if b.flavor == SHELL and "), "{line}");
        }

        // A start closes what an earlier session left under the id when
        // the new terminal is there, and not before: one that fails has
        // taken no record away. On a server
        // `a_start_that_fails_leaves_the_record_of_how_the_one_before_ended`
        // shows it.
        let start = SCRIPT.split(r#"if a.op == "start" then"#).nth(1);
        let start = start.and_then(|text| text.split("\nend\n").next());
        let start = start.expect("the verb in the script");
        let at = |what: &str| start.find(what).unwrap_or_else(|| panic!("no {what}"));
        let made = [
            at(r#"rex.call("session.create""#),
            at(r#"rex.call("session.new_window""#),
        ];
        let closes = at("close(t)");
        assert!(made.iter().all(|made| *made < closes), "{start}");
        assert_eq!(start.matches("close(t)").count(), 1, "{start}");
        // Either way of making it fails the verb where it stands.
        assert_eq!(start.matches("if made == nil then fail(").count(), 2);
    }

    #[test]
    fn the_check_of_the_script_sees_a_request_in_any_disguise() {
        // The check reads the text. So whatever reaches the server has to
        // stand in the text as what it is: each of these lines would let a
        // later hand end or move what is not the adapter's, and none says
        // one of the words above.
        let disguises = [
            // Another way to the server than the one request the check reads.
            "rex.session.close_layer{ session_id = a.session_id, layer_id = a.layer }",
            "rex.client.undo_close{}",
            "rex.block.call(a.name, a.method)",
            "rex.invoke(a.what)",
            "rex.server(a.other)",
            // The request under another name, or with a name made as it runs.
            "local ask = rex.call",
            "local all = rex",
            r#"rex["call"]("session." .. a.what, {})"#,
            "rex.call(a.what, {})",
            r#"rex.call("session." .. a.what, {})"#,
            // A method of a terminal, or an event for it, named as it runs.
            "terminal(a, a.method)",
            r#"rex.call("block.method", { session_id = a.s, block_id = a.b, method = a.method })"#,
            r#"rex.call("block.event", { session_id = a.s, block_id = a.b, event = { type = a.type } })"#,
            // A close of what the caller names, not of what a look found.
            "close({ session_id = a.session_id, block_id = a.block_id })",
            "close(a)",
            // Text that is run as a script, and what lies beside the server.
            "loadstring(a.text)()",
            r#"require("rex")"#,
            r#"io.open(a.path, "w")"#,
            "os.remove(a.path)",
            // A comment that hides what follows it from this check.
            "--[[ a long comment ]] rex.session.close_layer{}",
            r#"local s = "" -- a comment behind code"#,
        ];
        for disguise in disguises {
            let script = format!("{SCRIPT}\n{disguise}\n");
            let faults = faults_of(&script);
            assert!(!faults.is_empty(), "nothing is said against: {disguise}");
        }
        // What the check knew before still counts.
        let window =
            r#"rex.call("block.close", { session_id = a.session_id, window_id = a.window_id })"#;
        for known in ["rex.call(\"session.destroy\", {})", window] {
            let script = format!("{SCRIPT}\n{known}\n");
            assert!(!faults_of(&script).is_empty(), "{known}");
        }
    }
}
