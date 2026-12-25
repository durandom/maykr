//! Following what changes on the server of an Arena, in place of asking
//! again and again: one long run of `rex events --all --json`, which prints
//! one event per line for as long as it is connected.
//!
//! An event is turned into a hint, "look at this session again", and no
//! more: what it says of the new state is not passed on, so there is one
//! place that reads a session, `view`.
//!
//! Every call of this adapter is itself a client that joins the server,
//! attaches to a session and leaves. rex tells of each; they are told from
//! a person's app by the sort the client gave when it joined, and dropped.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use maykr_core::{ArenaName, Changed, Following, MuxError, SessionChange, SummonId};
use serde::Deserialize;

use crate::tool::{self, Server};
use crate::{RexMux, label};

/// What one line of the stream says, as far as this adapter listens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Heard {
    /// A session was created under this label.
    Created {
        session: String,
        label: String,
    },
    Destroyed {
        session: String,
    },
    /// The session has this label from now on.
    Relabelled {
        session: String,
        label: String,
    },
    /// The program in a terminal of the session reported a status, or a
    /// report was removed.
    Status {
        session: String,
    },
    /// A terminal of the session lost its program, or was closed.
    Ended {
        session: String,
    },
    /// A client attached to the session, detached, or lost its connection.
    Client {
        session: String,
        client: String,
    },
    /// A client joined the server and said what sort of program it is.
    Joined {
        client: String,
        sort: String,
    },
    Left {
        client: String,
    },
    /// Anything else: rex adds events, and most are not about a session's
    /// program.
    Other,
}

#[derive(Deserialize)]
struct Event {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    payload: serde_json::Value,
}

/// Reads one line of `rex events --json`.
pub(crate) fn hear(line: &str) -> Heard {
    let Ok(event) = serde_json::from_str::<Event>(line) else {
        return Heard::Other;
    };
    let text = |value: &serde_json::Value| value.as_str().map(str::to_owned);
    let payload = &event.payload;
    let heard = match event.kind.as_str() {
        "session_created" => {
            let session = &payload["session"];
            text(&session["session_id"])
                .zip(text(&session["label"]))
                .map(|(session, label)| Heard::Created { session, label })
        }
        "session_destroyed" => {
            text(&payload["session_id"]).map(|session| Heard::Destroyed { session })
        }
        "client_joined" => {
            let client = &payload["client"];
            text(&client["client_id"]).map(|id| Heard::Joined {
                client: id,
                sort: text(&client["info"]["kind"]).unwrap_or_default(),
            })
        }
        "client_left" => text(&payload["client_id"]).map(|client| Heard::Left { client }),
        "session_event" => text(&payload["session_id"]).and_then(|session| {
            let inner = &payload["event"];
            let about = &inner["payload"];
            match inner["type"].as_str()? {
                "client_connected" | "client_disconnected" | "client_connection_changed" => {
                    text(&about["client_id"]).map(|client| Heard::Client { session, client })
                }
                "block_closed" => Some(Heard::Ended { session }),
                "session_label_changed" => {
                    text(&about["label"]).map(|label| Heard::Relabelled { session, label })
                }
                "block_event" => match about["name"].as_str()? {
                    "program_status_changed" | "program_status_removed" => {
                        Some(Heard::Status { session })
                    }
                    "child_exited" => Some(Heard::Ended { session }),
                    _ => None,
                },
                _ => None,
            }
        }),
        _ => None,
    };
    heard.unwrap_or(Heard::Other)
}

/// What the stream has told so far: which session of rex is which session
/// of maykr's, and which clients are scripts.
#[derive(Debug, Default)]
pub(crate) struct Known {
    namespace: String,
    sessions: BTreeMap<String, SummonId>,
    scripts: BTreeSet<String>,
}

impl Known {
    pub(crate) fn new(namespace: &str) -> Self {
        Self {
            namespace: namespace.to_owned(),
            ..Self::default()
        }
    }

    /// Takes in the sessions the server has, by their labels.
    pub(crate) fn learn(&mut self, session: &str, label: &str) -> Option<SummonId> {
        let (id, _) = label::read(&self.namespace, label)?;
        self.sessions.insert(session.to_owned(), id.clone());
        Some(id)
    }

    /// The hint an event gives, if it is about a session of this mux.
    pub(crate) fn hint(&mut self, heard: Heard) -> Option<SessionChange> {
        let (session, what) = match heard {
            Heard::Created { session, label } => {
                let id = self.learn(&session, &label)?;
                let what = Changed::Started;
                return Some(SessionChange { id, what });
            }
            Heard::Destroyed { session } => {
                let id = self.sessions.remove(&session)?;
                let what = Changed::Forgotten;
                return Some(SessionChange { id, what });
            }
            // The label is what makes it a session of this mux: a stop
            // takes it from one in which a person has a terminal.
            Heard::Relabelled { session, label } => {
                let before = self.sessions.remove(&session);
                let now = self.learn(&session, &label);
                if now == before {
                    return None;
                }
                let (id, what) = match now {
                    Some(id) => (id, Changed::Started),
                    None => (before?, Changed::Forgotten),
                };
                return Some(SessionChange { id, what });
            }
            Heard::Joined { client, sort } => {
                if matches!(sort.as_str(), "cli" | "agent") {
                    self.scripts.insert(client);
                }
                return None;
            }
            Heard::Left { client } => {
                self.scripts.remove(&client);
                return None;
            }
            Heard::Other => return None,
            Heard::Status { session } => (session, Changed::Status),
            Heard::Ended { session } => (session, Changed::Ended),
            // A client that never said what it is, or joined before the
            // following began, may be a person's: look again.
            Heard::Client { session, client } => {
                if self.scripts.contains(&client) {
                    return None;
                }
                (session, Changed::Clients)
            }
        };
        let id = self.sessions.get(&session)?.clone();
        Some(SessionChange { id, what })
    }
}

/// A running `rex events`, read line by line.
pub(crate) struct RexFollowing {
    arena: ArenaName,
    stream: Child,
    lines: Receiver<String>,
    known: Known,
    /// Hints that were heard before anyone asked.
    waiting: VecDeque<SessionChange>,
}

impl std::fmt::Debug for RexFollowing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RexFollowing")
            .field("arena", &self.arena)
            .finish_non_exhaustive()
    }
}

/// The arguments of the run that follows `server`.
pub(crate) fn arguments(server: &Server, patience: Duration) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(address) = server.address() {
        args.extend(["-S".to_owned(), address]);
    }
    args.extend(
        [
            "--autostart=false",
            "--timeout",
            &format!("{}ms", patience.as_millis().max(1)),
            "--color",
            "never",
            "events",
            "--all",
            "--json",
        ]
        .map(str::to_owned),
    );
    args
}

impl RexFollowing {
    /// Begins to follow the server of `arena`. Comes back when the stream
    /// is proven to carry events: what happens from then on is told.
    pub(crate) fn begin(
        mux: &RexMux,
        arena: &ArenaName,
        server: &Server,
    ) -> Result<Self, MuxError> {
        // An Arena that cannot be reached says so here, at once.
        mux.labels(arena)?;
        let failed = |reason: String| MuxError::Failed {
            arena: arena.clone(),
            reason,
        };
        let (stream, lines) = listen(&mux.program, &arguments(server, mux.patience))
            .map_err(|error| failed(format!("the events cannot be followed: {error}")))?;
        let mut following = Self {
            arena: arena.clone(),
            stream,
            lines,
            known: Known::new(&mux.namespace),
            waiting: VecDeque::new(),
        };
        // rex does not say when the stream begins to carry events. A call
        // of this adapter is an event itself (a client joins): the first
        // line that arrives after one proves the stream, and the sessions
        // that call listed are all there were when it began.
        let limit = mux.patience * 2 + Duration::from_secs(1);
        let begun = Instant::now();
        loop {
            let there = mux.labels(arena)?;
            match following.lines.recv_timeout(Duration::from_millis(300)) {
                Ok(line) => {
                    for session in &there.sessions {
                        following.known.learn(&session.session_id, &session.label);
                    }
                    // Who was connected before the stream began: a script
                    // among them that leaves now is nobody who looked.
                    for client in there.clients {
                        let sort = client.kind.unwrap_or_default();
                        let client = client.client_id;
                        following.known.hint(Heard::Joined { client, sort });
                    }
                    following.take(&line);
                    return Ok(following);
                }
                Err(RecvTimeoutError::Timeout) if begun.elapsed() < limit => {}
                Err(RecvTimeoutError::Timeout) => {
                    return Err(failed(format!("no event came within {limit:?}")));
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(following.over());
                }
            }
        }
    }

    fn take(&mut self, line: &str) {
        if let Some(change) = self.known.hint(hear(line)) {
            self.waiting.push_back(change);
        }
    }

    /// The stream ended: the server went away, or the connection to it.
    fn over(&self) -> MuxError {
        MuxError::Unreachable {
            arena: self.arena.clone(),
            reason: "the stream of events ended".to_owned(),
        }
    }
}

impl Following for RexFollowing {
    fn next(&mut self, wait: Duration) -> Result<Option<SessionChange>, MuxError> {
        let asked = Instant::now();
        loop {
            if let Some(change) = self.waiting.pop_front() {
                return Ok(Some(change));
            }
            let left = wait.saturating_sub(asked.elapsed());
            match self.lines.recv_timeout(left) {
                Ok(line) => self.take(&line),
                Err(RecvTimeoutError::Timeout) => return Ok(None),
                Err(RecvTimeoutError::Disconnected) => return Err(self.over()),
            }
        }
    }
}

impl Drop for RexFollowing {
    fn drop(&mut self) {
        let _ = self.stream.kill();
        let _ = self.stream.wait();
    }
}

/// Starts the run and a thread that hands on its lines. The thread ends
/// with the run, or when nobody listens any more.
fn listen(program: &Path, args: &[String]) -> std::io::Result<(Child, Receiver<String>)> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for name in tool::inherited_selectors(std::env::vars_os().map(|(name, _)| name)) {
        command.env_remove(name);
    }
    command.env("REX_AUTOSTART", "0");
    let mut child = command.spawn()?;
    let (hand_on, lines) = mpsc::channel();
    if let Some(stdout) = child.stdout.take() {
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if hand_on.send(line).is_err() {
                    break;
                }
            }
        });
    }
    Ok((child, lines))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SESSION: &str = "session:01a2";

    fn id() -> SummonId {
        "42:r4-assign:sentinel@maykr/maykr-12"
            .parse()
            .expect("an id")
    }

    /// A terminal's event, wrapped twice, as `rex events --json` prints it.
    fn terminal(name: &str, payload: &str) -> String {
        format!(
            r#"{{"type":"session_event","payload":{{"session_id":"{SESSION}","event":{{"type":"block_event","payload":{{"block_id":"block:1","creator_name":"com.superlogical.terminal","name":"{name}","payload":{payload}}}}}}}}}"#
        )
    }

    fn of_session(kind: &str, payload: &str) -> String {
        format!(
            r#"{{"type":"session_event","payload":{{"session_id":"{SESSION}","event":{{"type":"{kind}","payload":{payload}}}}}}}"#
        )
    }

    fn session() -> String {
        SESSION.to_owned()
    }

    #[test]
    fn the_lines_of_the_stream_are_read_as_rex_writes_them() {
        // Lines seen on rex 1.0.1, shortened.
        let created = r#"{"type":"session_created","payload":{"session":{"session_id":"session:01a2","label":"maykr/42:r4-assign:sentinel@maykr/maykr-12 maykr-12"}}}"#;
        let label = "maykr/42:r4-assign:sentinel@maykr/maykr-12 maykr-12".to_owned();
        assert_eq!(
            hear(created),
            Heard::Created {
                session: session(),
                label
            }
        );
        let joined = r#"{"type":"client_joined","payload":{"client":{"client_id":"client:7","info":{"kind":"cli","platform":"macos","name":"rex","version":"1.0.1"},"principal":{"kind":"peer"},"connection_state":"connected"}}}"#;
        let (client, sort) = ("client:7".to_owned(), "cli".to_owned());
        assert_eq!(hear(joined), Heard::Joined { client, sort });
        let left = r#"{"type":"client_left","payload":{"client_id":"client:7"}}"#;
        let client = "client:7".to_owned();
        assert_eq!(hear(left), Heard::Left { client });
        let destroyed = r#"{"type":"session_destroyed","payload":{"session_id":"session:01a2"}}"#;
        assert_eq!(hear(destroyed), Heard::Destroyed { session: session() });

        let status = Heard::Status { session: session() };
        let reported =
            r#"{"id":"","record":{"state":"blocked","kind":"permission"},"reason":"report"}"#;
        assert_eq!(hear(&terminal("program_status_changed", reported)), status);
        let cleared = r#"{"ids":[""],"reason":"clear"}"#;
        assert_eq!(hear(&terminal("program_status_removed", cleared)), status);
        let ended = Heard::Ended { session: session() };
        let exited = r#"{"exit_code":3,"error":"exit status 3"}"#;
        assert_eq!(hear(&terminal("child_exited", exited)), ended);
        let closed = r#"{"block_id":"block:1","reason":"request"}"#;
        assert_eq!(hear(&of_session("block_closed", closed)), ended);
        for kind in [
            "client_connected",
            "client_disconnected",
            "client_connection_changed",
        ] {
            let client = "client:7".to_owned();
            let heard = hear(&of_session(kind, r#"{"client_id":"client:7"}"#));
            let session = session();
            assert_eq!(heard, Heard::Client { session, client }, "{kind}");
        }
    }

    #[test]
    fn what_is_not_about_a_sessions_program_is_passed_over() {
        for line in [
            "",
            "not json",
            "[]",
            r#"{"type":"keymap_changed","payload":{"generation":2}}"#,
            r#"{"type":"session_created","payload":{}}"#,
            r#"{"type":"an_event_of_a_newer_server"}"#,
            &terminal("bell", "{}"),
            &terminal("process_changed", r#"{"generation":1,"foreground":null}"#),
            &of_session("session_view_changed", r#"{"revision":4}"#),
            &of_session("window_created", r#"{"window_id":"w"}"#),
        ] {
            assert_eq!(hear(line), Heard::Other, "{line}");
        }
    }

    fn known() -> Known {
        let mut known = Known::new("maykr");
        known.learn(
            SESSION,
            "maykr/42:r4-assign:sentinel@maykr/maykr-12 maykr-12",
        );
        known
    }

    fn change(what: Changed) -> Option<SessionChange> {
        Some(SessionChange { id: id(), what })
    }

    #[test]
    fn an_event_is_a_hint_for_the_session_of_maykrs_it_is_about() {
        let mut known = known();
        let status = Heard::Status { session: session() };
        assert_eq!(known.hint(status), change(Changed::Status));
        let ended = Heard::Ended { session: session() };
        assert_eq!(known.hint(ended), change(Changed::Ended));
        let destroyed = Heard::Destroyed { session: session() };
        assert_eq!(known.hint(destroyed), change(Changed::Forgotten));
        // It is gone: nothing more is told of it.
        let status = Heard::Status { session: session() };
        assert_eq!(known.hint(status), None);

        let label = "maykr/42:r4-assign:sentinel@maykr/maykr-12 maykr-12".to_owned();
        let session = "session:new".to_owned();
        let created = Heard::Created { session, label };
        assert_eq!(known.hint(created), change(Changed::Started));
        let session = "session:new".to_owned();
        assert_eq!(known.hint(Heard::Ended { session }), change(Changed::Ended));
    }

    #[test]
    fn a_session_that_loses_its_label_is_forgotten_and_gives_no_hint_from_then_on() {
        let mut known = known();
        let relabelled = |label: &str| {
            let label = format!(r#"{{"label":"{label}"}}"#);
            hear(&of_session("session_label_changed", &label))
        };
        // The label it has already is no news.
        let same = relabelled("maykr/42:r4-assign:sentinel@maykr/maykr-12 maykr-12");
        assert_eq!(known.hint(same), None);

        let theirs = relabelled("quiet-meadow");
        assert_eq!(known.hint(theirs), change(Changed::Forgotten));

        // What was opened in it by a person ends: that is not the session.
        let ended = Heard::Ended { session: session() };
        assert_eq!(known.hint(ended), None);
        assert_eq!(known.hint(relabelled("notes")), None);
        // One that gets such a label is a session of this mux.
        let named = relabelled("maykr/42:r4-assign:sentinel@maykr/maykr-12 maykr-12");
        assert_eq!(known.hint(named), change(Changed::Started));
    }

    #[test]
    fn a_session_of_another_namespace_or_of_a_person_gives_no_hint() {
        let mut known = known();
        for label in [
            "by hand",
            "other/42:r4-assign:sentinel@maykr/maykr-12 maykr-12",
            "maykr/notes",
        ] {
            let session = "session:theirs".to_owned();
            let label = label.to_owned();
            assert_eq!(known.hint(Heard::Created { session, label }), None);
        }
        let session = "session:theirs".to_owned();
        assert_eq!(known.hint(Heard::Status { session }), None);
        let session = "session:theirs".to_owned();
        assert_eq!(known.hint(Heard::Destroyed { session }), None);
    }

    #[test]
    fn a_script_that_attaches_is_nobody_looking_and_any_other_client_may_be() {
        let mut known = known();
        let attaches = |client: &str| Heard::Client {
            session: session(),
            client: client.to_owned(),
        };
        let joins = |client: &str, sort: &str| Heard::Joined {
            client: client.to_owned(),
            sort: sort.to_owned(),
        };
        for (client, sort) in [("client:1", "cli"), ("client:2", "agent")] {
            assert_eq!(known.hint(joins(client, sort)), None);
            assert_eq!(known.hint(attaches(client)), None, "{sort}");
        }
        for (client, sort) in [("client:3", "app"), ("client:4", "other"), ("client:5", "")] {
            assert_eq!(known.hint(joins(client, sort)), None);
            assert_eq!(
                known.hint(attaches(client)),
                change(Changed::Clients),
                "{sort}"
            );
        }
        // One that joined before the following began.
        assert_eq!(known.hint(attaches("client:0")), change(Changed::Clients));
        // An id is not remembered past its client.
        let client = "client:1".to_owned();
        assert_eq!(known.hint(Heard::Left { client }), None);
        assert_eq!(known.hint(attaches("client:1")), change(Changed::Clients));
    }

    #[test]
    fn the_run_that_follows_names_its_server_and_starts_none() {
        let triton = Server::socket("/tmp/s.sock").unwrap();
        let args = arguments(&triton, Duration::from_secs(4));
        assert_eq!(
            args,
            [
                "-S",
                "unix:///tmp/s.sock",
                "--autostart=false",
                "--timeout",
                "4000ms",
                "--color",
                "never",
                "events",
                "--all",
                "--json"
            ]
        );
        assert_eq!(
            arguments(&Server::own(), Duration::ZERO)[..3],
            ["--autostart=false", "--timeout", "1ms"]
        );
    }
}
