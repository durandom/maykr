//! Terminals the adapter did not make: the ones a person opened on the
//! server of an Arena. The Slayer takes a seat in one of them.
//!
//! A terminal is known by the name rex gives it, which rex also puts into
//! the environment of everything that is started in it, and by the
//! instance of the server: a server that is started again restores its
//! terminals under their names, each with a shell in place of the program
//! that ran there. Nothing here finds a terminal by its label, and nothing
//! closes one.

use std::time::SystemTime;

use maykr_core::{
    ArenaName, MuxError, Program, Seen, Sent, SessionState, SessionView, TerminalError, TerminalId,
    Terminals,
};
use serde::Deserialize;
use serde_json::json;

use crate::{Look, RexMux, SeenBox};

/// What rex calls a terminal: `block:` and an id of hex digits and dashes.
/// A name comes from the environment of whoever asks; anything else is not
/// handed to rex, which would take it for a query.
fn is_name(name: &str) -> bool {
    let id = |c: char| c.is_ascii_hexdigit() || c == '-';
    name.strip_prefix("block:")
        .is_some_and(|rest| rest.len() >= 32 && rest.chars().all(id))
}

fn of_terminals(error: MuxError) -> TerminalError {
    match error {
        MuxError::Unreachable { arena, reason } => TerminalError::Unreachable { arena, reason },
        MuxError::Failed { arena, reason } => TerminalError::Failed { arena, reason },
        // No call of this module answers so.
        MuxError::NotRunning { id } => TerminalError::Gone {
            name: id.to_string(),
        },
    }
}

/// The answer to `find`.
#[derive(Debug, Deserialize)]
struct FindAnswer {
    instance: String,
    /// The program in front, when it is one the caller runs under.
    program: Option<Front>,
}

#[derive(Debug, Deserialize)]
struct Front {
    pid: u32,
    name: String,
}

/// The answer to `look`.
#[derive(Debug, Deserialize)]
struct LookAnswer {
    there: bool,
    /// The program that was found is in front.
    #[serde(default)]
    in_front: bool,
    look: Option<Look>,
}

/// The answer to `type`.
#[derive(Debug, Deserialize)]
struct TypeAnswer {
    there: bool,
    #[serde(default)]
    changed: bool,
}

impl RexMux {
    fn look_at(
        &self,
        arena: &ArenaName,
        terminal: &TerminalId,
        screen: bool,
    ) -> Result<LookAnswer, MuxError> {
        let arguments = json!({
            "op": "look",
            "name": terminal.name,
            "instance": terminal.instance,
            "program": { "pid": terminal.program.pid, "name": terminal.program.name },
            "screen": screen,
        });
        self.ask(arena, &arguments)
    }
}

impl Terminals for RexMux {
    fn find(
        &self,
        arena: &ArenaName,
        name: &str,
        under: &[u32],
    ) -> Result<Option<TerminalId>, TerminalError> {
        if !is_name(name) {
            // Still an answer of the Arena: one that is away says so.
            self.labels(arena).map_err(of_terminals)?;
            return Ok(None);
        }
        let arguments = json!({ "op": "find", "name": name, "under": under });
        let answer: FindAnswer = self.ask(arena, &arguments).map_err(of_terminals)?;
        Ok(answer.program.map(|front| TerminalId {
            name: name.to_owned(),
            instance: answer.instance,
            program: Program {
                pid: front.pid,
                name: front.name,
            },
        }))
    }

    fn state(&self, arena: &ArenaName, terminal: &TerminalId) -> SessionState {
        match self.look_at(arena, terminal, false) {
            Ok(answer) if answer.there => SessionState::Running,
            Ok(_) => SessionState::Absent,
            Err(error) => SessionState::Unknown {
                reason: error.to_string(),
            },
        }
    }

    fn view(&self, arena: &ArenaName, terminal: &TerminalId) -> SessionView {
        let answer = match self.look_at(arena, terminal, true) {
            Ok(answer) => answer,
            Err(error) => {
                return SessionView::unknown(SessionState::Unknown {
                    reason: error.to_string(),
                });
            }
        };
        if !answer.there {
            return SessionView::unknown(SessionState::Absent);
        }
        // Another program is in front: what the screen shows is what the
        // one before left behind, and no box on it is one to type into.
        match answer.look.filter(|_| answer.in_front) {
            Some(look) => look.view(SessionState::Running, SystemTime::now()),
            None => SessionView::unknown(SessionState::Running),
        }
    }

    fn send_if_unchanged(
        &mut self,
        arena: &ArenaName,
        terminal: &TerminalId,
        text: &str,
        seen: &Seen,
    ) -> Result<Sent, TerminalError> {
        let seen: SeenBox =
            serde_json::from_str(seen.mark()).map_err(|_| TerminalError::Failed {
                arena: arena.clone(),
                reason: "what was seen is not a look of this mux".to_owned(),
            })?;
        let arguments = json!({
            "op": "type",
            "name": terminal.name,
            "instance": terminal.instance,
            "program": { "pid": terminal.program.pid, "name": terminal.program.name },
            "text": text,
            "seen": seen,
        });
        let answer: TypeAnswer = self.ask(arena, &arguments).map_err(of_terminals)?;
        match (answer.there, answer.changed) {
            (false, _) => Err(TerminalError::Gone {
                name: terminal.name.clone(),
            }),
            (true, true) => Ok(Sent::Changed),
            (true, false) => Ok(Sent::Typed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::is_name;

    #[test]
    fn only_the_full_name_rex_gives_a_terminal_is_a_name() {
        assert!(is_name("block:01a2aa07-231b-710d-a798-d2c572ee7520"));
        for other in [
            "",
            "by hand",
            "block:",
            "block:01a2",
            "01a2aa07-231b-710d-a798-d2c572ee7520",
            "block:01a2aa07-231b-710d-a798-d2c572ee7520/..",
            "block:01a2aa07-231b-710d-a798-d2c572ee752*",
            "session:01a2aa07-231b-710d-a798-d2c572ee7520",
        ] {
            assert!(!is_name(other), "{other:?}");
        }
    }
}
