//! The Terminals facade: terminals the daemon did not start.
//!
//! The Slayer opens a session by hand and takes a seat with it. The daemon
//! then finds that terminal, looks at it and types a pointer into it, and
//! that is all it can do there. No verb starts, closes or renames a
//! terminal, so the daemon cannot end one of the Slayer's. And none types
//! blindly: a shell runs below the program of such a terminal, so a text
//! goes only into an input box that was seen empty, and only while the
//! program that was found in front of the terminal is still in front.

use thiserror::Error;

use crate::{ArenaName, Seen, Sent, SessionState, SessionView};

/// One terminal, as `Terminals::find` found it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct TerminalId {
    /// What the mux of its Arena calls it.
    pub name: String,
    /// The run of the mux's server it belongs to. A server that was started
    /// again may bring a terminal back under the same name, with another
    /// program in it: that is another terminal.
    pub instance: String,
    /// The program that was in front of the terminal when it was found.
    pub program: Program,
}

/// A program in front of a terminal: the one that reads what is typed.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Program {
    /// Its process id in the Arena.
    pub pid: u32,
    /// What the mux calls it. A process id alone may come back as another
    /// program.
    pub name: String,
}

/// Why nothing was found or typed.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TerminalError {
    /// The Arena could not be reached. Nothing is known about its
    /// terminals and nothing was done there.
    #[error("the arena {arena} cannot be reached: {reason}")]
    Unreachable { arena: ArenaName, reason: String },

    /// The terminal is closed, or another one answers to its name. Nothing
    /// was typed.
    #[error("the terminal {name} is not there any more")]
    Gone { name: String },

    /// The Arena was reached and the call failed, or its answer could not
    /// be read. Whether anything was typed is not known.
    #[error("the mux failed in the arena {arena}: {reason}")]
    Failed { arena: ArenaName, reason: String },
}

/// The Terminals facade: see the head of this file.
pub trait Terminals {
    /// The terminal called `name` in the Arena, when the program in front
    /// of it is one of the processes `under`: the caller names the
    /// processes above itself, and so proves that it runs in that terminal.
    /// A name alone proves nothing, it is inherited by whatever is started
    /// from the terminal. `None`: there is no such terminal, or another
    /// program is in front of it.
    fn find(
        &self,
        arena: &ArenaName,
        name: &str,
        under: &[u32],
    ) -> Result<Option<TerminalId>, TerminalError>;

    /// What became of the terminal. `Running`: it is open. `Absent`: it is
    /// closed, or what answers to its name is another terminal. `Unknown`:
    /// the Arena cannot be asked. Never `Ended`: the daemon did not start
    /// its program and does not say how it went.
    fn state(&self, arena: &ArenaName, terminal: &TerminalId) -> SessionState;

    /// One look at the terminal. While another program than the one that
    /// was found is in front, nothing is said of the input box, of a
    /// dialog or of a status, and nothing was seen: what the screen shows
    /// then is what the program before left behind.
    fn view(&self, arena: &ArenaName, terminal: &TerminalId) -> SessionView;

    /// Types `text` into the terminal and enters it, when its screen still
    /// shows what the view saw and the program that was found is still in
    /// front. Otherwise nothing is typed, and the answer says so.
    fn send_if_unchanged(
        &mut self,
        arena: &ArenaName,
        terminal: &TerminalId,
        text: &str,
        seen: &Seen,
    ) -> Result<Sent, TerminalError>;
}

impl<T: Terminals + ?Sized> Terminals for Box<T> {
    fn find(
        &self,
        arena: &ArenaName,
        name: &str,
        under: &[u32],
    ) -> Result<Option<TerminalId>, TerminalError> {
        (**self).find(arena, name, under)
    }

    fn state(&self, arena: &ArenaName, terminal: &TerminalId) -> SessionState {
        (**self).state(arena, terminal)
    }

    fn view(&self, arena: &ArenaName, terminal: &TerminalId) -> SessionView {
        (**self).view(arena, terminal)
    }

    fn send_if_unchanged(
        &mut self,
        arena: &ArenaName,
        terminal: &TerminalId,
        text: &str,
        seen: &Seen,
    ) -> Result<Sent, TerminalError> {
        (**self).send_if_unchanged(arena, terminal, text, seen)
    }
}
