use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use vega_core::SummonId;
use vega_core::{ArenaName, Ending, LaunchSpec, Mux, MuxError, Session, SessionState, Started};

use crate::Crash;
use crate::mux_contract::MuxBench;

/// A mux in memory. It passes the contract in `mux_contract`.
///
/// A clone is a second handle to the same sessions: a test keeps one and
/// gives the other away, and what it holds outlives whoever was given it.
/// Through its handle a test makes happen what a mux only observes: a session
/// ends, an Arena drops off the network.
#[derive(Debug, Clone, Default)]
pub struct FakeMux {
    inner: Rc<RefCell<Inner>>,
    crash: Crash,
}

#[derive(Debug, Default)]
struct Inner {
    sessions: BTreeMap<(ArenaName, SummonId), FakeSession>,
    unreachable: BTreeSet<ArenaName>,
    /// Every start that started a session, in order.
    started: Vec<(ArenaName, SummonId)>,
    /// Every stop that stopped a running session, in order.
    stopped: Vec<(ArenaName, SummonId)>,
}

#[derive(Debug)]
struct FakeSession {
    spec: LaunchSpec,
    /// How it ended; nothing while it runs.
    ended: Option<Ending>,
    sent: Vec<String>,
}

impl FakeSession {
    fn running(&self) -> bool {
        self.ended.is_none()
    }

    /// Ends the session, unless it has ended: how it ended stays.
    fn end(&mut self, how: Ending) {
        self.ended.get_or_insert(how);
    }
}

impl Inner {
    fn reach(&self, arena: &ArenaName) -> Result<(), MuxError> {
        if self.unreachable.contains(arena) {
            return Err(MuxError::Unreachable {
                arena: arena.clone(),
                reason: "the test took it off the network".to_owned(),
            });
        }
        Ok(())
    }
}

fn key(arena: &ArenaName, id: &SummonId) -> (ArenaName, SummonId) {
    (arena.clone(), id.clone())
}

impl FakeMux {
    /// A mux without sessions, in which every Arena can be reached.
    pub fn new() -> Self {
        Self::default()
    }

    /// The same mux, counting its side effects for `crash`: a session
    /// started, a text delivered, a session stopped.
    pub fn crashing(mut self, crash: &Crash) -> Self {
        self.crash = crash.clone();
        self
    }

    /// The session ends by itself, as when its process exits with code 0.
    /// The mux still knows it. Nothing happens when no session runs under
    /// the id.
    pub fn end(&self, arena: &ArenaName, id: &SummonId) {
        if let Some(session) = self.inner.borrow_mut().sessions.get_mut(&key(arena, id)) {
            session.end(Ending::Exited { code: Some(0) });
        }
    }

    /// The Arena loses every trace of the session, as after a reboot: it is
    /// certainly absent from then on.
    pub fn forget(&self, arena: &ArenaName, id: &SummonId) {
        self.inner.borrow_mut().sessions.remove(&key(arena, id));
    }

    /// Takes the Arena off the network. Its sessions stay as they are;
    /// nobody can ask about them or reach them.
    pub fn make_unreachable(&self, arena: &ArenaName) {
        self.inner.borrow_mut().unreachable.insert(arena.clone());
    }

    /// Brings the Arena back.
    pub fn make_reachable(&self, arena: &ArenaName) {
        self.inner.borrow_mut().unreachable.remove(arena);
    }

    /// What the session was started with, in full: how its program is run
    /// too, which `list` does not say. `None` when the mux has no session
    /// of this id.
    pub fn launched(&self, arena: &ArenaName, id: &SummonId) -> Option<LaunchSpec> {
        let inner = self.inner.borrow();
        let session = inner.sessions.get(&key(arena, id));
        session.map(|session| session.spec.clone())
    }

    /// The texts sent to the session since it was last started, in order.
    /// Empty when the mux has no session of this id.
    pub fn sent(&self, arena: &ArenaName, id: &SummonId) -> Vec<String> {
        let inner = self.inner.borrow();
        let session = inner.sessions.get(&key(arena, id));
        session.map_or_else(Vec::new, |session| session.sent.clone())
    }

    /// Every start that started a session, in order. A start that found the
    /// session running is not among them.
    pub fn started(&self) -> Vec<(ArenaName, SummonId)> {
        self.inner.borrow().started.clone()
    }

    /// Every stop that stopped a running session, in order. A session that
    /// ended by itself is not among them.
    pub fn stopped(&self) -> Vec<(ArenaName, SummonId)> {
        self.inner.borrow().stopped.clone()
    }

    /// The sessions that run, in every Arena, reachable or not: what is
    /// true, not what can be known.
    pub fn running(&self) -> Vec<(ArenaName, SummonId)> {
        let inner = self.inner.borrow();
        let running = inner.sessions.iter().filter(|(_, s)| s.running());
        running.map(|(key, _)| key.clone()).collect()
    }
}

impl Mux for FakeMux {
    fn start(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        spec: &LaunchSpec,
    ) -> Result<Started, MuxError> {
        {
            let mut inner = self.inner.borrow_mut();
            inner.reach(arena)?;
            if inner
                .sessions
                .get(&key(arena, id))
                .is_some_and(FakeSession::running)
            {
                return Ok(Started::AlreadyExists);
            }
            let session = FakeSession {
                spec: spec.clone(),
                ended: None,
                sent: Vec::new(),
            };
            inner.sessions.insert(key(arena, id), session);
            inner.started.push(key(arena, id));
        }
        self.crash.effect();
        Ok(Started::New)
    }

    fn list(&self, arena: &ArenaName) -> Result<Vec<Session>, MuxError> {
        let inner = self.inner.borrow();
        inner.reach(arena)?;
        let here = inner.sessions.iter().filter(|((at, _), _)| at == arena);
        Ok(here
            .map(|((_, id), session)| Session {
                id: id.clone(),
                spec: session.spec.who(),
                running: session.running(),
            })
            .collect())
    }

    fn state(&self, arena: &ArenaName, id: &SummonId) -> SessionState {
        let inner = self.inner.borrow();
        if let Err(error) = inner.reach(arena) {
            return SessionState::Unknown {
                reason: error.to_string(),
            };
        }
        match inner.sessions.get(&key(arena, id)) {
            None => SessionState::Absent,
            Some(session) => session
                .ended
                .map_or(SessionState::Running, SessionState::Ended),
        }
    }

    fn send(&mut self, arena: &ArenaName, id: &SummonId, text: &str) -> Result<(), MuxError> {
        {
            let mut inner = self.inner.borrow_mut();
            inner.reach(arena)?;
            match inner.sessions.get_mut(&key(arena, id)) {
                Some(session) if session.running() => session.sent.push(text.to_owned()),
                _ => {
                    return Err(MuxError::NotRunning { id: id.clone() });
                }
            }
        }
        self.crash.effect();
        Ok(())
    }

    fn stop(&mut self, arena: &ArenaName, id: &SummonId) -> Result<(), MuxError> {
        {
            let mut inner = self.inner.borrow_mut();
            inner.reach(arena)?;
            match inner.sessions.get_mut(&key(arena, id)) {
                Some(session) if session.running() => session.end(Ending::Stopped),
                _ => return Ok(()),
            }
            inner.stopped.push(key(arena, id));
        }
        self.crash.effect();
        Ok(())
    }
}

/// The fake on the bench of the Mux contract: three Arenas, one of them off
/// the network.
#[derive(Debug)]
pub struct FakeMuxBench {
    mux: FakeMux,
}

impl FakeMuxBench {
    pub fn new() -> Self {
        let bench = Self {
            mux: FakeMux::new(),
        };
        bench.mux.make_unreachable(&bench.unreachable_arena());
        bench
    }
}

impl Default for FakeMuxBench {
    fn default() -> Self {
        Self::new()
    }
}

fn arena(name: &str) -> ArenaName {
    name.parse().expect("an arena name")
}

impl MuxBench for FakeMuxBench {
    fn mux(&mut self) -> &mut dyn Mux {
        &mut self.mux
    }

    fn arena(&self) -> ArenaName {
        arena("ganymede")
    }

    fn other_arena(&self) -> ArenaName {
        arena("triton")
    }

    fn unreachable_arena(&self) -> ArenaName {
        arena("nereid")
    }

    fn end(&mut self, arena: &ArenaName, id: &SummonId) {
        self.mux.end(arena, id);
    }
}
