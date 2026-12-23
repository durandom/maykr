//! The Mux facade (`vega_core::Mux`) over rex.
//!
//! A session of vega's is a rex session on the server of its Arena. Its label
//! names the summon it was started for and what it was started with, so the
//! adapter keeps no state of its own: a restarted daemon, or a daemon on
//! another machine, finds every session again by asking the server.
//!
//! ```text
//! start   look for the label; nothing runs under it: create the session
//! list    the sessions whose label lies in the namespace
//! state   running: the program is not over; ended: see below; absent: no label
//! send    paste the text into the terminal, then Enter
//! stop    close the terminal; the session stays, empty
//! ```
//!
//! rex has no record of how a session ended. The adapter makes the session
//! itself the record. The terminal is told to stay when its program is over,
//! and then holds the exit code: the session exited. `stop` closes only the
//! terminal and leaves the session: a session without its terminal was
//! stopped. The next `start` under the id clears either away.
//!
//! A rex server that is started again restores its sessions, each terminal
//! with a shell in place of the program it ran. So the terminal's label
//! names the instance of the server that started it, and a terminal of an
//! earlier instance is a session whose program is gone: it has ended, and
//! left no code.
//!
//! Every verb is one run of `rex do` with the script in `mux.lua`, so one
//! process and one connection, also to a server on another host. What the
//! script is told goes in on its standard input: a start carries the token
//! of the session, which must not stand on a command line.

mod label;
mod provision;
mod tool;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::json;
use thiserror::Error;
use vega_core::SummonId;
use vega_core::{ArenaName, Ending, LaunchSpec, Mux, MuxError, Session, SessionState, Started};

pub use provision::{
    APP, CHANNEL, COMES_UP, INSTALL_SCRIPT, RexRelease, RexTool, SMOKE_CASES, TOOL_NAME,
    read_version, smoke,
};
pub use tool::Server;
use tool::{Call, Fault};

/// `program` started in `dir`, in the Arena. The server's own option for
/// a directory falls back to another one without a word when the directory
/// is not there, and a session must not work in a place it was not sent
/// to: so a shell changes into it and ends when it cannot. Directory and
/// program are its arguments, not its text: nothing in them is read as
/// shell.
fn in_dir(dir: &str, program: &[String]) -> Vec<String> {
    let mut command = vec![
        "/bin/sh".to_owned(),
        "-c".to_owned(),
        IN_DIR.to_owned(),
        "vega".to_owned(),
        dir.to_owned(),
    ];
    command.extend(program.iter().cloned());
    command
}

/// What the shell of `in_dir` runs. 97 says the directory was not there.
const IN_DIR: &str = r#"cd -- "$1" || exit 97; shift; exec "$@""#;

/// The script behind every verb.
const SCRIPT: &str = include_str!("mux.lua");

/// The namespace of a mux that is given none.
pub const DEFAULT_NAMESPACE: &str = "vega";

/// How long a mux that is told nothing else lets rex wait for a server.
/// A call that does not come back is cut off after twice that plus a
/// second, which stays inside the ten seconds the Mux contract gives an
/// Arena that cannot be reached.
pub const DEFAULT_PATIENCE: Duration = Duration::from_secs(4);

/// Why a mux cannot be set up as asked.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ConfigError {
    #[error("a session needs a program to run: the command is empty")]
    NoCommand,

    #[error("{0}")]
    BadNamespace(String),

    #[error("the socket path {} is not absolute", path.display())]
    SocketNotAbsolute { path: PathBuf },

    #[error("the socket path {} is not text", path.display())]
    SocketNotText { path: PathBuf },

    #[error(
        "{word:?} is not an ssh {what}: letters, digits, dots, dashes and underscores, starting with a letter or a digit"
    )]
    BadSshWord { what: &'static str, word: String },
}

/// A mux that keeps vega's sessions in rex.
///
/// It touches only sessions whose label lies in its namespace: what a person
/// or another mux keeps on the same server is neither listed nor stopped.
#[derive(Debug, Clone)]
pub struct RexMux {
    program: PathBuf,
    namespace: String,
    command: Vec<String>,
    patience: Duration,
    arenas: BTreeMap<ArenaName, Server>,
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
            arenas: BTreeMap::new(),
        })
    }

    /// The same mux, knowing where the server of the Arena is.
    pub fn with_arena(mut self, arena: ArenaName, server: Server) -> Self {
        self.arenas.insert(arena, server);
        self
    }

    /// The same mux with another namespace than `vega`: two muxes with two
    /// namespaces share a server without seeing each other's sessions.
    pub fn with_namespace(mut self, namespace: &str) -> Result<Self, ConfigError> {
        label::check_namespace(namespace).map_err(ConfigError::BadNamespace)?;
        namespace.clone_into(&mut self.namespace);
        Ok(self)
    }

    /// The same mux, letting rex wait this long for a server.
    pub fn with_patience(mut self, patience: Duration) -> Self {
        self.patience = patience;
        self
    }

    /// The same mux, running this program instead of the `rex` on the
    /// daemon's `PATH`.
    pub fn with_program(mut self, program: impl Into<PathBuf>) -> Self {
        self.program = program.into();
        self
    }

    /// The call that asks the Arena's server; for the tests of how a call
    /// is put together.
    fn call(&self, arena: &ArenaName, arguments: &serde_json::Value) -> Result<Call, MuxError> {
        let server = self
            .arenas
            .get(arena)
            .ok_or_else(|| MuxError::Unreachable {
                arena: arena.clone(),
                reason: "this mux was not told where its server is".to_owned(),
            })?;
        let arguments = arguments.to_string();
        Ok(Call::script(
            &self.program,
            server,
            self.patience,
            SCRIPT,
            &arguments,
        ))
    }

    /// Runs the script with the arguments against the Arena's server and
    /// reads its answer.
    fn ask<T: DeserializeOwned>(
        &self,
        arena: &ArenaName,
        arguments: &serde_json::Value,
    ) -> Result<T, MuxError> {
        let failed = |reason: String| MuxError::Failed {
            arena: arena.clone(),
            reason,
        };
        let answer = match self.call(arena, arguments)?.run() {
            Ok(answer) => answer,
            Err(Fault::Unreachable(reason)) => {
                return Err(MuxError::Unreachable {
                    arena: arena.clone(),
                    reason,
                });
            }
            Err(Fault::Failed(reason)) => return Err(failed(reason)),
        };
        serde_json::from_str(&answer)
            .map_err(|error| failed(format!("the answer cannot be read: {error}: {answer:?}")))
    }

    /// The sessions on the Arena's server whose label starts with `prefix`.
    fn survey(&self, arena: &ArenaName, prefix: &str) -> Result<Vec<Found>, MuxError> {
        let arguments = json!({ "op": "survey", "namespace": self.namespace, "prefix": prefix });
        let survey: Survey = self.ask(arena, &arguments)?;
        Ok(survey.sessions)
    }
}

impl Mux for RexMux {
    fn start(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        spec: &LaunchSpec,
    ) -> Result<Started, MuxError> {
        let label = label::label(&self.namespace, id, spec).map_err(|reason| MuxError::Failed {
            arena: arena.clone(),
            reason,
        })?;
        let window: String = spec
            .seat
            .to_string()
            .chars()
            .take(label::LABEL_MAX)
            .collect();
        let run = &spec.run;
        let program = if run.command.is_empty() {
            &self.command
        } else {
            &run.command
        };
        let command = match &run.dir {
            None => program.clone(),
            Some(dir) => {
                let Some(dir) = dir.to_str() else {
                    return Err(MuxError::Failed {
                        arena: arena.clone(),
                        reason: format!("the directory {} is not text", dir.display()),
                    });
                };
                in_dir(dir, program)
            }
        };
        let arguments = json!({
            "op": "start",
            "namespace": self.namespace,
            "prefix": label::id_prefix(&self.namespace, id),
            "label": label,
            "window": window,
            "command": command,
            // Who the session is, where the daemon listens and the token:
            // they reach the program through its environment alone.
            "env": spec.environment(),
        });
        let answer: StartAnswer = self.ask(arena, &arguments)?;
        Ok(if answer.started {
            Started::New
        } else {
            Started::AlreadyExists
        })
    }

    fn list(&self, arena: &ArenaName) -> Result<Vec<Session>, MuxError> {
        let found = self.survey(arena, &label::namespace_prefix(&self.namespace))?;
        let mut sessions: BTreeMap<SummonId, Session> = BTreeMap::new();
        for found in found {
            let Some((id, spec)) = label::read(&self.namespace, &found.label) else {
                // A session in vega's namespace that vega cannot read might
                // be one of its own that someone relabelled. Unknown stops.
                return Err(MuxError::Failed {
                    arena: arena.clone(),
                    reason: format!(
                        "the session labelled {:?} lies in the namespace {:?} and is not one this mux wrote",
                        found.label, self.namespace
                    ),
                });
            };
            let running = found.state == FoundState::Running;
            // One session under one id: should the server hold two, the one
            // that runs is the session.
            if running || !sessions.contains_key(&id) {
                let session = Session {
                    id: id.clone(),
                    spec,
                    running,
                };
                sessions.insert(id, session);
            }
        }
        Ok(sessions.into_values().collect())
    }

    fn state(&self, arena: &ArenaName, id: &SummonId) -> SessionState {
        let found = match self.survey(arena, &label::id_prefix(&self.namespace, id)) {
            Ok(found) => found,
            Err(error) => {
                return SessionState::Unknown {
                    reason: error.to_string(),
                };
            }
        };
        let running = found
            .iter()
            .find(|found| found.state == FoundState::Running);
        match running.or(found.first()) {
            None => SessionState::Absent,
            Some(found) => match found.state {
                FoundState::Running => SessionState::Running,
                FoundState::Exited => SessionState::Ended(Ending::Exited {
                    // rex gives -1 for a program that left no code.
                    code: found.exit_code.filter(|code| *code >= 0),
                }),
                // The program went with the server that ran it, and left
                // no code.
                FoundState::Lost => SessionState::Ended(Ending::Exited { code: None }),
                FoundState::Stopped => SessionState::Ended(Ending::Stopped),
            },
        }
    }

    fn send(&mut self, arena: &ArenaName, id: &SummonId, text: &str) -> Result<(), MuxError> {
        let arguments = json!({
            "op": "send",
            "namespace": self.namespace,
            "prefix": label::id_prefix(&self.namespace, id),
            "text": text,
        });
        let answer: SendAnswer = self.ask(arena, &arguments)?;
        if answer.sent {
            Ok(())
        } else {
            Err(MuxError::NotRunning { id: id.clone() })
        }
    }

    fn stop(&mut self, arena: &ArenaName, id: &SummonId) -> Result<(), MuxError> {
        let arguments = json!({
            "op": "stop",
            "namespace": self.namespace,
            "prefix": label::id_prefix(&self.namespace, id),
        });
        // How many it stopped is the script's affair: none is fine too.
        let _: serde::de::IgnoredAny = self.ask(arena, &arguments)?;
        Ok(())
    }
}

/// The answer to a survey.
#[derive(Debug, Deserialize)]
struct Survey {
    #[serde(deserialize_with = "list_or_empty_table")]
    sessions: Vec<Found>,
}

/// A session the script found.
#[derive(Debug, Deserialize)]
struct Found {
    label: String,
    state: FoundState,
    exit_code: Option<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum FoundState {
    Running,
    Exited,
    /// Its terminal is from an earlier instance of the server.
    Lost,
    Stopped,
}

#[derive(Debug, Deserialize)]
struct StartAnswer {
    started: bool,
}

#[derive(Debug, Deserialize)]
struct SendAnswer {
    sent: bool,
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
    use std::path::Path;
    use std::time::Instant;

    use vega_core::BeadId;

    use super::*;

    fn arena(name: &str) -> ArenaName {
        name.parse().expect("an arena name")
    }

    fn id() -> SummonId {
        "42:r4-assign:sentinel@vega/vega-12".parse().expect("an id")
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
        let (id, spec) = (id(), spec("vega-12"));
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
    }

    fn unreachable(error: &MuxError) -> bool {
        matches!(error, MuxError::Unreachable { .. })
    }

    fn failed(error: &MuxError) -> bool {
        matches!(error, MuxError::Failed { .. })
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
    fn the_call_names_the_server_of_the_arena_it_is_about() {
        let triton = Server::ssh(Some("builder"), "triton").unwrap();
        let mux = RexMux::new(&["cat"])
            .unwrap()
            .with_arena(arena("ganymede"), Server::own())
            .with_arena(arena("triton"), triton);
        let arguments = json!({ "op": "survey", "prefix": "vega/" });

        let here = mux.call(&arena("ganymede"), &arguments).unwrap();
        let there = mux.call(&arena("triton"), &arguments).unwrap();

        assert_eq!(here.program, Path::new("rex"));
        assert_eq!(here.args[0], "--autostart=false");
        assert_eq!(
            there.args[..3],
            ["-S", "ssh://builder@triton", "--autostart=false"]
        );
        // Past the server, the two calls are the same.
        assert_eq!(here.args[..], there.args[2..]);
        assert_eq!(there.input, r#"{"op":"survey","prefix":"vega/"}"#);
        assert_eq!(there.args.last().map(String::as_str), Some("-"));
        assert_eq!(there.patience, DEFAULT_PATIENCE);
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
    fn a_survey_reads_a_list_and_the_empty_table_of_a_script() {
        let none: Survey = serde_json::from_str(r#"{"sessions":{}}"#).unwrap();
        assert!(none.sessions.is_empty());

        let some: Survey = serde_json::from_str(
            r#"{"sessions":[
                {"label":"vega/a","session_id":"session:1","state":"running","block_id":"block:1"},
                {"label":"vega/b","session_id":"session:2","state":"exited","exit_code":7},
                {"label":"vega/c","session_id":"session:3","state":"stopped"},
                {"label":"vega/d","session_id":"session:4","state":"lost"}
            ]}"#,
        )
        .unwrap();
        let states: Vec<_> = some
            .sessions
            .iter()
            .map(|s| (s.state, s.exit_code))
            .collect();
        assert_eq!(
            states,
            [
                (FoundState::Running, None),
                (FoundState::Exited, Some(7)),
                (FoundState::Stopped, None),
                (FoundState::Lost, None)
            ]
        );

        assert!(serde_json::from_str::<Survey>(r#"{"sessions":{"a":1}}"#).is_err());
        assert!(serde_json::from_str::<Survey>(r#"{"sessions":"none"}"#).is_err());
    }
}
