//! Which Arenas on other hosts answer, and that one that does not costs
//! one timeout and not one per command.
//!
//! - Everything the daemon does on such an Arena goes through here, the
//!   commands (`Contacts::watch`) and the mux (`Watched`).
//! - An Arena that was not heard from lately is asked first whether it is
//!   there: a command that does nothing, with a short limit (`ASK`).
//! - One that does not say so is away: for `AWAY` nothing is asked there,
//!   and whoever needs it is told at once that it cannot be reached. So
//!   nothing was done there, for certain, and no start is counted.
//! - After that time it is asked again, by itself (`turn`), a job of its
//!   own. When it answers, the work there goes on with the next beat. The
//!   Slayer is told once per absence, when it did not answer twice.
//! - A command that broke off or never began says nothing about the Arena
//!   yet: the next one asks first.
//!
//! An Arena that is heard from for the first time, or again, or on which a
//! command broke off or never began, is tidied: what a start leaves that
//! was cut off in the middle, the token of an earlier session beside the
//! new one, goes. No start is ever under way then: there is one core, and
//! it does one job.
//!
//! All of it is held in memory. A daemon that starts anew knows of no
//! absence and tidies every Arena.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use maykr_api::{ASK, AWAY};
use maykr_bounded::Job;
use maykr_core::{
    ArenaExec, ArenaName, Call, ExecError, Following, LaunchSpec, Mux, MuxError, ProgramStatus,
    Ran, Screen, Seen, Sent, Session, SessionState, SessionView, Started, SummonId, Switched,
};

/// An Arena that was heard from so short a time ago is not asked again
/// whether it is there.
const FRESH: Duration = Duration::from_secs(10);

/// A mux that fails after so long did not refuse: it did not answer.
const SLOW: Duration = Duration::from_secs(3);

/// `$1` is the work directory of the daemon on the Arena. Removes the
/// tokens that a start left beside the one in use, or half written.
const TIDY: &str = r#"for file in "$1"/*/sessions/*/token.before "$1"/*/sessions/*/token.new.*; do
    if [ -f "$file" ]; then rm -f "$file" && echo gone; fi
done"#;

/// The two ways to an Arena. They can fail apart: a host may be there and
/// its mux server hang.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    Command,
    Mux,
}

#[derive(Debug)]
struct Absence {
    /// Nothing is asked there before.
    until: Duration,
    /// So often it did not answer.
    asked: u32,
    told: bool,
    /// The way that failed: only that one can say that it is back.
    by: By,
}

struct Contact {
    exec: Rc<dyn ArenaExec>,
    /// Where the daemon keeps what it has there.
    work: Option<PathBuf>,
    /// When it last answered; nothing after a command that broke off.
    heard: Option<Duration>,
    away: Option<Absence>,
    /// When it is to be tidied.
    tidy: Vec<Duration>,
}

type Clock = Rc<dyn Fn() -> Duration>;

/// See the head of this file. A clone is another handle to the same.
#[derive(Clone)]
pub struct Contacts {
    clock: Clock,
    known: Rc<RefCell<BTreeMap<ArenaName, Contact>>>,
    /// Lines for the daemon's log.
    said: Rc<RefCell<Vec<String>>>,
}

impl std::fmt::Debug for Contacts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.known.borrow().keys()).finish()
    }
}

impl Default for Contacts {
    fn default() -> Self {
        let began = Instant::now();
        Self::by_clock(Rc::new(move || began.elapsed()))
    }
}

/// What the Slayer hears of an Arena that is away. It says no time and no
/// reason: the same text is not put into the Inbox twice.
fn notice(arena: &ArenaName) -> String {
    format!(
        "The arena {arena} does not answer. The work there waits and nothing is started on it; \
         the work elsewhere goes on. It is asked again about once a minute, and the work there \
         goes on when it answers."
    )
}

impl Contacts {
    /// Contacts by this clock: a time that only moves forward.
    pub fn by_clock(clock: Clock) -> Self {
        Self {
            clock,
            known: Rc::default(),
            said: Rc::default(),
        }
    }

    /// From now on this Arena is watched: gives the way to it that every
    /// command is to take. `work` is where the daemon keeps what it has
    /// there.
    pub fn watch(
        &self,
        arena: &ArenaName,
        exec: Rc<dyn ArenaExec>,
        work: Option<PathBuf>,
    ) -> Rc<dyn ArenaExec> {
        let now = (self.clock)();
        let contact = Contact {
            exec,
            work,
            heard: None,
            away: None,
            tidy: vec![now, now + AWAY],
        };
        self.known.borrow_mut().insert(arena.clone(), contact);
        Rc::new(WatchedExec(self.clone()))
    }

    /// Changes what is known of a watched Arena.
    fn with<T>(
        &self,
        arena: &ArenaName,
        act: impl FnOnce(&mut Contact, Duration) -> T,
    ) -> Option<T> {
        let now = (self.clock)();
        self.known
            .borrow_mut()
            .get_mut(arena)
            .map(|contact| act(contact, now))
    }

    fn say(&self, line: String) {
        self.said.borrow_mut().push(line);
    }

    fn answered(&self, arena: &ArenaName, by: By) {
        let back = self.with(arena, |contact, now| {
            contact.heard = Some(now);
            let back = contact.away.as_ref().is_some_and(|away| away.by == by);
            if back {
                contact.away = None;
                contact.tidy = vec![now, now + AWAY];
            }
            back
        });
        if back == Some(true) {
            self.say(format!("arena {arena}: it answers again"));
        }
    }

    fn lost(&self, arena: &ArenaName, by: By, why: &str) {
        let first = self.with(arena, |contact, now| {
            contact.heard = None;
            let until = now + AWAY;
            match &mut contact.away {
                Some(away) => {
                    away.until = until;
                    away.asked += 1;
                    false
                }
                none => {
                    *none = Some(Absence {
                        until,
                        asked: 1,
                        told: false,
                        by,
                    });
                    true
                }
            }
        });
        if first == Some(true) {
            self.say(format!(
                "arena {arena}: it does not answer and is left alone for {} s: {why}",
                AWAY.as_secs()
            ));
        }
    }

    /// A command broke off, or never began: whether the Arena is there is
    /// asked next, and what it left, or the commands of the same start
    /// before it, is tidied.
    fn broke_off(&self, arena: &ArenaName) {
        self.with(arena, |contact, now| {
            contact.heard = None;
            contact.tidy = vec![now, now + AWAY];
        });
    }

    /// Whether anything may be asked of an Arena now, asking it first when
    /// it was not heard from lately. One that is not watched always may.
    /// An error: nothing was done there.
    pub fn reach(&self, arena: &ArenaName) -> Result<(), String> {
        let known = self.with(arena, |contact, now| {
            if let Some(away) = contact.away.as_ref().filter(|away| now < away.until) {
                let again = (away.until - now).as_secs().max(1);
                return Err(format!(
                    "it did not answer lately, and is asked again in {again} s"
                ));
            }
            let fresh = contact.heard.is_some_and(|heard| now - heard < FRESH);
            Ok((!fresh).then(|| Rc::clone(&contact.exec)))
        });
        let Some(exec) = known.transpose()?.flatten() else {
            return Ok(());
        };
        // Too late in this job to ask: whatever is tried has no time either
        // and says so. That is no word about the Arena.
        if Job::left().is_some_and(|left| left < ASK) {
            return Ok(());
        }
        let asked = {
            let _short = Job::begin(ASK);
            exec.run(arena, &Call::new("/bin/sh", &["-c", ":"]))
        };
        match asked {
            Ok(_) => {
                self.answered(arena, By::Command);
                Ok(())
            }
            Err(error) => {
                let why = error.to_string();
                self.lost(arena, By::Command, &why);
                Err(why)
            }
        }
    }

    fn run(&self, arena: &ArenaName, call: &Call) -> Result<Ran, ExecError> {
        let unreachable = |reason: String| ExecError::Unreachable {
            arena: arena.clone(),
            reason,
        };
        let exec = self.with(arena, |contact, _| Rc::clone(&contact.exec));
        let exec = exec.ok_or_else(|| unreachable("nobody knows the way there".to_owned()))?;
        self.reach(arena).map_err(unreachable)?;
        // A command that is cut off right away is one nobody knows the
        // outcome of: better none.
        if Job::left().is_some_and(|left| left < ASK) {
            return Err(unreachable(
                "the time of this job is over, and the command was not begun".to_owned(),
            ));
        }
        let ran = exec.run(arena, call);
        match &ran {
            Ok(_) => self.answered(arena, By::Command),
            Err(_) => self.broke_off(arena),
        }
        ran
    }

    /// One job at most: tidies an Arena that is to be tidied, or asks one
    /// that is away whether it is back. Gives the lines for the log.
    pub fn turn(&self) -> Option<String> {
        let now = (self.clock)();
        let due = self.known.borrow().iter().find_map(|(arena, contact)| {
            let away = contact.away.as_ref();
            if away.is_some_and(|away| now < away.until) {
                return None;
            }
            let back = away.is_some_and(|away| away.by == By::Command);
            let tidy = contact.tidy.iter().any(|at| *at <= now);
            (back || tidy).then(|| (arena.clone(), contact.work.clone()))
        });
        if let Some((arena, work)) = due
            && self.reach(&arena).is_ok()
        {
            self.tidy(&arena, work);
        }
        let said: Vec<String> = self.said.borrow_mut().drain(..).collect();
        (!said.is_empty()).then(|| said.join("; "))
    }

    fn tidy(&self, arena: &ArenaName, work: Option<PathBuf>) {
        let now = (self.clock)();
        let done = |contact: &mut Contact, _| contact.tidy.retain(|at| *at > now);
        self.with(arena, done);
        let Some(work) = work.as_ref().and_then(|work| work.to_str()) else {
            return;
        };
        // One that breaks off makes itself due again.
        if let Ok(ran) = self.run(arena, &Call::sh(TIDY, &[work])) {
            let gone = ran.stdout.lines().count();
            if gone > 0 {
                self.say(format!(
                    "arena {arena}: {gone} tokens that a start had left were removed"
                ));
            }
        }
    }

    /// What the Slayer has to hear: of every Arena that is away, once.
    pub fn untold(&self) -> Vec<(ArenaName, String)> {
        let known = self.known.borrow();
        let away = known.iter().filter(|(_, contact)| {
            let away = contact.away.as_ref();
            away.is_some_and(|away| away.asked > 1 && !away.told)
        });
        away.map(|(arena, _)| (arena.clone(), notice(arena)))
            .collect()
    }

    pub fn told(&self, arena: &ArenaName) {
        self.with(arena, |contact, _| {
            if let Some(away) = &mut contact.away {
                away.told = true;
            }
        });
    }
}

struct WatchedExec(Contacts);

impl ArenaExec for WatchedExec {
    fn run(&self, arena: &ArenaName, call: &Call) -> Result<Ran, ExecError> {
        self.0.run(arena, call)
    }
}

/// A mux whose watched Arenas are asked as `Contacts` say. What it says of
/// every other Arena goes through.
#[derive(Debug, Clone)]
pub struct Watched<M> {
    inner: M,
    contacts: Contacts,
}

impl<M> Watched<M> {
    pub const fn new(inner: M, contacts: Contacts) -> Self {
        Self { inner, contacts }
    }

    fn reach(&self, arena: &ArenaName) -> Result<(), MuxError> {
        let reached = self.contacts.reach(arena);
        reached.map_err(|reason| MuxError::Unreachable {
            arena: arena.clone(),
            reason,
        })
    }

    /// Notes what a call says of the Arena: an answer, a mux that did not
    /// give one, or, when it refused at once, nothing.
    fn noted(&self, arena: &ArenaName, began: Duration, failed: Option<String>) {
        match failed {
            None => self.contacts.answered(arena, By::Mux),
            Some(why) if (self.contacts.clock)() - began >= SLOW => {
                self.contacts.lost(arena, By::Mux, &why);
            }
            Some(_) => {}
        }
    }

    fn ask<T>(
        &self,
        arena: &ArenaName,
        call: impl FnOnce(&M) -> Result<T, MuxError>,
    ) -> Result<T, MuxError> {
        self.reach(arena)?;
        let began = (self.contacts.clock)();
        let answer = call(&self.inner);
        self.noted(arena, began, why(&answer));
        answer
    }

    fn act<T>(
        &mut self,
        arena: &ArenaName,
        call: impl FnOnce(&mut M) -> Result<T, MuxError>,
    ) -> Result<T, MuxError> {
        self.reach(arena)?;
        let began = (self.contacts.clock)();
        let answer = call(&mut self.inner);
        self.noted(arena, began, why(&answer));
        answer
    }
}

fn why<T>(answer: &Result<T, MuxError>) -> Option<String> {
    match answer {
        // It was asked, and it knows.
        Ok(_) | Err(MuxError::NotRunning { .. }) => None,
        Err(error) => Some(error.to_string()),
    }
}

/// Why the mux could not say what a session does, when it could not.
fn unknown(state: &SessionState) -> Option<String> {
    match state {
        SessionState::Unknown { reason } => Some(reason.clone()),
        _ => None,
    }
}

impl<M: Mux> Mux for Watched<M> {
    fn start(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        spec: &LaunchSpec,
    ) -> Result<Started, MuxError> {
        self.act(arena, |mux| mux.start(arena, id, spec))
    }

    fn list(&self, arena: &ArenaName) -> Result<Vec<Session>, MuxError> {
        self.ask(arena, |mux| mux.list(arena))
    }

    fn state(&self, arena: &ArenaName, id: &SummonId) -> SessionState {
        if let Err(reason) = self.contacts.reach(arena) {
            return SessionState::Unknown { reason };
        }
        let began = (self.contacts.clock)();
        let state = self.inner.state(arena, id);
        self.noted(arena, began, unknown(&state));
        state
    }

    fn send(&mut self, arena: &ArenaName, id: &SummonId, text: &str) -> Result<(), MuxError> {
        self.act(arena, |mux| mux.send(arena, id, text))
    }

    fn stop(&mut self, arena: &ArenaName, id: &SummonId) -> Result<(), MuxError> {
        self.act(arena, |mux| mux.stop(arena, id))
    }

    fn view(&self, arena: &ArenaName, id: &SummonId) -> SessionView {
        if let Err(reason) = self.contacts.reach(arena) {
            return SessionView::unknown(SessionState::Unknown { reason });
        }
        let began = (self.contacts.clock)();
        let view = self.inner.view(arena, id);
        self.noted(arena, began, unknown(&view.state));
        view
    }

    fn screen(&self, arena: &ArenaName, id: &SummonId) -> Result<Screen, MuxError> {
        self.ask(arena, |mux| mux.screen(arena, id))
    }

    fn send_if_unchanged(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        text: &str,
        seen: &Seen,
    ) -> Result<Sent, MuxError> {
        self.act(arena, |mux| mux.send_if_unchanged(arena, id, text, seen))
    }

    // That no app showed it is an answer of the mux, and not its absence.
    fn switch_to(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        from: Option<&str>,
    ) -> Result<Switched, MuxError> {
        self.act(arena, |mux| mux.switch_to(arena, id, from))
    }

    fn forget(&mut self, arena: &ArenaName, id: &SummonId) -> Result<(), MuxError> {
        self.act(arena, |mux| mux.forget(arena, id))
    }

    fn report_command(&self, status: ProgramStatus) -> Option<String> {
        self.inner.report_command(status)
    }

    fn follow(&self, arena: &ArenaName) -> Result<Box<dyn Following>, MuxError> {
        self.ask(arena, |mux| mux.follow(arena))
    }
}
