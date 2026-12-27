//! The standing HUD: the one the daemon keeps on its own host, always in
//! the same place of the mux, so that nobody has to start it.
//!
//! It is no Session of a role. It has no seat, no token, no bead and no
//! harness, and no ledger knows of it. The mux it is kept with has a
//! namespace of its own, so the mux of the Projects neither lists it nor
//! stops it, and no limit counts it.
//!
//! What runs in its terminal is a loop of the shell (`standing.sh`) around
//! the installed program: after `q` the program that is installed then
//! starts in the same place, without the daemon. The daemon only sees to
//! it that the loop is there:
//!
//! ```text
//! it runs         nothing to do
//! it has ended    or a restart of the mux's server left a shell in its
//!                 place: it is started again
//! it is gone      a person may have closed its tab, and the mux keeps a
//!                 closed one for a while with its program at work: the
//!                 daemon waits as it does for every session (`HIDDEN_FOR`)
//! somebody else   keeps a terminal in the place: nothing is started, and
//!                 nothing of theirs is touched
//! nobody can tell the mux does not answer: the daemon waits. It never
//!                 starts the mux's server
//! ```

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use maykr_core::{
    ArenaName, ChangeSeq, LaunchSpec, Mux, ProjectKey, SessionState, Started, SummonId, Timestamp,
};
use maykr_engine::HIDDEN_FOR;

use crate::{Chore, Home};

/// The name of the place in the mux: of the session and of its tab. The
/// namespace of its mux ends with it, too.
pub const HUD: &str = "hud";

/// The program that is kept, where it lies beside the daemon's own.
pub const PROGRAM: &str = "maykr-hud";

/// How often the daemon looks.
pub const LOOK: Duration = Duration::from_secs(10);

/// How long it waits after a look the mux did not answer. Such a look may
/// take seconds, and every beat waits for it.
pub const LOOK_AGAIN: Duration = Duration::from_secs(30);

/// The file in the state tree that says that a standing HUD was started
/// here: one that is not in the mux may have been closed a moment ago.
const NOTE: &str = "standing-hud";

/// What the terminal runs.
const LOOP: &str = include_str!("standing.sh");

/// The place, in the words of the mux: as if it were a Project.
pub fn place() -> ProjectKey {
    HUD.parse().expect("the name is a slug")
}

/// The id it runs under. There is one, so a second start finds the first.
pub fn id() -> SummonId {
    let rule = HUD.parse().expect("the name is a slug");
    let seat = format!("{HUD}@{HUD}");
    let seat = seat.parse().expect("the address of a seat");
    SummonId::new(ChangeSeq(0), &rule, &seat)
}

/// What the mux is to start: the loop around `program`, whose HUD asks the
/// daemon at `daemon`.
pub fn spec(program: &Path, daemon: &str) -> LaunchSpec {
    let bead = HUD.parse().expect("the name can stand for a bead");
    let mut spec = LaunchSpec::for_summon(&id(), &bead);
    let program = program.display().to_string();
    let words = ["/bin/sh", "-c", LOOP, HUD, &program, daemon];
    spec.run.command = words.map(str::to_owned).to_vec();
    spec
}

/// How the standing HUD stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stands {
    Runs,
    /// Its terminal is there, and the loop in it is over.
    Ended,
    /// Nothing is there. It may have been closed a moment ago.
    Gone,
    /// It is not there, and these terminals of somebody else are.
    InTheWay(Vec<String>),
    /// The mux did not say.
    Unknown(String),
}

/// Asks the mux how it stands. Changes nothing.
pub fn stands(mux: &impl Mux, arena: &ArenaName) -> Stands {
    match mux.state(arena, &id()) {
        SessionState::Running => Stands::Runs,
        SessionState::Ended(_) => Stands::Ended,
        SessionState::Unknown { reason } => Stands::Unknown(reason),
        SessionState::Absent => match mux.beside(arena, &place()) {
            Ok(others) if others.is_empty() => Stands::Gone,
            Ok(others) => Stands::InTheWay(others),
            Err(error) => Stands::Unknown(error.to_string()),
        },
    }
}

/// See the head of this file.
#[derive(Debug)]
pub struct Standing<M> {
    mux: M,
    arena: ArenaName,
    program: PathBuf,
    daemon: String,
    note: PathBuf,
    /// Whether it is to be there. Else what an earlier daemon started goes.
    on: bool,
    next: Option<Timestamp>,
    /// How long it was seen to be gone, and when the last look saw that.
    gone_for: Duration,
    gone_at: Option<Timestamp>,
    /// Somebody else had the place: what they close is kept for a while.
    was_taken: bool,
    said: Option<String>,
}

impl<M: Mux> Standing<M> {
    /// A HUD that is kept in `arena` with a mux of its own namespace.
    pub fn new(home: &Home, mux: M, arena: ArenaName, program: PathBuf, on: bool) -> Self {
        Self {
            mux,
            arena,
            program,
            daemon: format!("unix:{}", home.socket().display()),
            note: home.state().join(NOTE),
            on,
            next: None,
            gone_for: Duration::ZERO,
            gone_at: None,
            was_taken: false,
            said: None,
        }
    }

    /// One look, and what follows from it: a line for the log, and how long
    /// to wait for the next.
    fn look(&mut self, now: Timestamp) -> (Option<String>, Duration) {
        if !self.on {
            return self.take_away();
        }
        if !self.program.is_file() {
            let program = self.program.display();
            let line = format!("the standing HUD is not started: {program} is not there");
            return (Some(line), LOOK);
        }
        let stands = stands(&self.mux, &self.arena);
        if !matches!(stands, Stands::Gone) {
            self.gone_at = None;
        }
        match stands {
            Stands::Runs => {
                self.gone_for = Duration::ZERO;
                self.was_taken = false;
                (self.noted().err(), LOOK)
            }
            Stands::Ended => self.start(),
            Stands::Gone if self.may_be_hidden(now) => {
                let line = format!(
                    "the standing HUD is gone from the arena {}: when its tab was closed, that \
                     can be undone for a while. A new one is started after {} seconds",
                    self.arena,
                    HIDDEN_FOR.as_secs()
                );
                (Some(line), LOOK)
            }
            Stands::Gone => self.start(),
            Stands::InTheWay(others) => {
                self.gone_for = Duration::ZERO;
                self.was_taken = true;
                let line = format!(
                    "the standing HUD is not started: its place on the arena {} is taken by {}. \
                     Close it",
                    self.arena,
                    others.join(" and ")
                );
                (Some(line), LOOK)
            }
            Stands::Unknown(reason) => {
                let line = format!("the standing HUD is not looked after: {reason}");
                (Some(line), LOOK_AGAIN)
            }
        }
    }

    /// Whether one that is gone may still run where no request finds it.
    /// The time is counted from look to look: a clock that jumps ahead, or a
    /// host that slept, does not end it.
    fn may_be_hidden(&mut self, now: Timestamp) -> bool {
        if !self.was_taken && !self.note.exists() {
            return false;
        }
        if let Some(last) = self.gone_at {
            let since = now.unix_millis().saturating_sub(last.unix_millis());
            self.gone_for += Duration::from_millis(since).min(LOOK);
        }
        self.gone_at = Some(now);
        self.gone_for < HIDDEN_FOR
    }

    /// Writes down that one was started here. What cannot be written down is
    /// not started: a later daemon could start a second one.
    fn noted(&self) -> Result<(), String> {
        if self.note.exists() {
            return Ok(());
        }
        fs::write(&self.note, "").map_err(|error| {
            let note = self.note.display();
            format!("the standing HUD: {note} cannot be written: {error}")
        })
    }

    fn start(&mut self) -> (Option<String>, Duration) {
        if let Err(error) = self.noted() {
            return (Some(error), LOOK);
        }
        let spec = spec(&self.program, &self.daemon);
        match self.mux.start(&self.arena, &id(), &spec) {
            Ok(started) => {
                self.gone_for = Duration::ZERO;
                self.gone_at = None;
                self.was_taken = false;
                // The next time is news again.
                self.said = None;
                let line = format!(
                    "the standing HUD is started, as the tab `{HUD}` in the session `{HUD}` of \
                     the mux on {}",
                    self.arena
                );
                ((started == Started::New).then_some(line), LOOK)
            }
            Err(error) => {
                let line = format!("the standing HUD is not started: {error}");
                (Some(line), LOOK_AGAIN)
            }
        }
    }

    /// It is switched off: what was started here goes, and nothing else.
    fn take_away(&mut self) -> (Option<String>, Duration) {
        if !self.note.exists() {
            return (None, LOOK);
        }
        let gone = match self.mux.state(&self.arena, &id()) {
            SessionState::Unknown { reason } => Err(reason),
            SessionState::Absent => Ok(()),
            SessionState::Running => self.mux.stop(&self.arena, &id()).map_err(|e| e.to_string()),
            SessionState::Ended(_) => {
                let forgotten = self.mux.forget(&self.arena, &id());
                forgotten.map_err(|error| error.to_string())
            }
        };
        let gone = gone.and_then(|()| match fs::remove_file(&self.note) {
            Err(error) if error.kind() != ErrorKind::NotFound => Err(error.to_string()),
            _ => Ok(()),
        });
        match gone {
            Ok(()) => (
                Some("the standing HUD is switched off and gone".to_owned()),
                LOOK,
            ),
            Err(why) => (
                Some(format!("the standing HUD is switched off and stays: {why}")),
                LOOK_AGAIN,
            ),
        }
    }
}

impl<M: Mux + std::fmt::Debug> Chore for Standing<M> {
    fn turn(&mut self, now: Timestamp) -> Option<String> {
        let early = self.next.is_some_and(|next| {
            // A clock that was set back makes nobody wait for it.
            let wait = next.unix_millis().saturating_sub(now.unix_millis());
            wait > 0 && u128::from(wait) <= LOOK_AGAIN.as_millis()
        });
        if early {
            return None;
        }
        let (line, wait) = self.look(now);
        let next = now.unix_millis().saturating_add(wait.as_millis() as u64);
        self.next = Some(Timestamp::from_unix_millis(next));
        // Said once, and again when something else was said in between.
        if line == self.said {
            return None;
        }
        self.said.clone_from(&line);
        line
    }
}
