//! A mux that also lists the terminals the Slayer sits in.

use maykr_core::{
    ArenaName, Attached, BeadId, Following, LaunchSpec, LedgerState, Mux, MuxError, ProgramStatus,
    Screen, Seen, Sent, Session, SessionState, SessionView, Started, SummonId, Switched,
    TerminalError, TerminalId, Terminals, Told,
};

/// A mux in front of another that lists every seat the Slayer took by hand
/// as a running session of that seat, under the id the ledger holds for
/// it. So the engine finds a session where the Slayer sits, starts no
/// second one, and types its pointers there.
///
/// Which seats are taken is read from the ledger once, when the Project is
/// opened for a request or a beat. The terminal itself is asked at every
/// call, through the Terminals facade:
///
/// ```text
/// it is there        listed, and running
/// it is closed       not listed: the engine gives the seat back
/// it cannot be asked the Arena does not say what runs: unknown stops, and
///                    nothing is started for any seat there
/// ```
///
/// The daemon did not start what runs in such a terminal, and the Slayer
/// may look at it at any time. So a text is typed only into an input box
/// that was seen empty and still stands so, never blindly, and nothing is
/// started, stopped or forgotten there. Nor is he taken there: where he
/// sits he knows himself. Everything else goes straight through.
///
/// So does a session the daemon opened for the Slayer. The ledger holds
/// its seat as filled too, and it is no terminal of his: the mux below
/// started it, lists it, and is the one to type into it and to stop it.
pub struct Seating<M> {
    inner: M,
    /// The terminals of the Arenas. Without them a taken seat cannot be
    /// asked about.
    terminals: Option<Box<dyn Terminals>>,
    taken: Vec<Taken>,
}

/// A seat the Slayer took by hand, as the ledger holds it.
#[derive(Debug)]
struct Taken {
    id: SummonId,
    arena: ArenaName,
    terminal: TerminalId,
    tracker: BeadId,
}

impl Taken {
    /// The session it is listed as while its terminal is there.
    fn session(&self) -> Session {
        Session {
            id: self.id.clone(),
            spec: LaunchSpec::for_summon(&self.id, &self.tracker),
            running: true,
            ended: None,
        }
    }
}

impl<M: std::fmt::Debug> std::fmt::Debug for Seating<M> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut shown = f.debug_struct("Seating");
        shown.field("inner", &self.inner);
        shown.field("taken", &self.taken).finish_non_exhaustive()
    }
}

impl<M> Seating<M> {
    /// `ledger` is the ledger of the Project as it stands. One that cannot
    /// be read names no taken seat; the engine cannot read it either then,
    /// and does nothing.
    pub fn new(
        inner: M,
        terminals: Option<Box<dyn Terminals>>,
        ledger: Option<&LedgerState>,
    ) -> Self {
        let seated = ledger.into_iter().flat_map(|ledger| ledger.seated.values());
        // A seat without a terminal is filled by a session of the mux below.
        let taken = seated.filter_map(|seated| {
            Some(Taken {
                id: seated.id.clone(),
                arena: seated.arena.clone(),
                terminal: seated.terminal.clone()?,
                tracker: seated.tracker.clone(),
            })
        });
        Self {
            inner,
            terminals,
            taken: taken.collect(),
        }
    }

    /// The mux below, which knows no taken seat.
    pub const fn inner(&self) -> &M {
        &self.inner
    }

    /// Every seat that is taken by hand, as a session in its Arena. No
    /// terminal is asked: whether one is still there, `view` says.
    pub fn taken(&self) -> Vec<(ArenaName, Session)> {
        let taken = self.taken.iter();
        taken
            .map(|taken| (taken.arena.clone(), taken.session()))
            .collect()
    }

    /// The taken seat whose session is listed under an id in an Arena.
    fn seat(&self, arena: &ArenaName, id: &SummonId) -> Option<&Taken> {
        let mut taken = self.taken.iter();
        taken.find(|taken| taken.arena == *arena && taken.id == *id)
    }

    fn state_of(&self, taken: &Taken) -> SessionState {
        match &self.terminals {
            Some(terminals) => terminals.state(&taken.arena, &taken.terminal),
            None => SessionState::Unknown {
                reason: "this daemon has no hand on the terminals of the arena".to_owned(),
            },
        }
    }
}

/// Why nothing of such a terminal is done or read out.
pub(crate) const HIS: &str = "the Slayer sits in that terminal";

/// The Slayer's terminal is his: the daemon does none of this there.
fn not_there(arena: &ArenaName, what: &str) -> MuxError {
    MuxError::Failed {
        arena: arena.clone(),
        reason: format!("{HIS}: {what}"),
    }
}

impl<M: Mux> Mux for Seating<M> {
    fn start(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        spec: &LaunchSpec,
    ) -> Result<Started, MuxError> {
        if self.seat(arena, id).is_some() {
            return Err(not_there(arena, "nothing is started in it"));
        }
        self.inner.start(arena, id, spec)
    }

    fn list(&self, arena: &ArenaName) -> Result<Vec<Session>, MuxError> {
        let mut sessions = self.inner.list(arena)?;
        for taken in self.taken.iter().filter(|taken| taken.arena == *arena) {
            match self.state_of(taken) {
                SessionState::Running => sessions.push(taken.session()),
                // Closed: it is no session of the seat any more, and
                // nothing of it is kept to forget.
                SessionState::Absent | SessionState::Ended(_) => {}
                SessionState::Unknown { reason } => {
                    return Err(MuxError::Unreachable {
                        arena: arena.clone(),
                        reason,
                    });
                }
            }
        }
        Ok(sessions)
    }

    fn state(&self, arena: &ArenaName, id: &SummonId) -> SessionState {
        match self.seat(arena, id) {
            Some(taken) => self.state_of(taken),
            None => self.inner.state(arena, id),
        }
    }

    fn send(&mut self, arena: &ArenaName, id: &SummonId, text: &str) -> Result<(), MuxError> {
        if self.seat(arena, id).is_some() {
            return Err(not_there(arena, "nothing is typed into it unseen"));
        }
        self.inner.send(arena, id, text)
    }

    fn stop(&mut self, arena: &ArenaName, id: &SummonId) -> Result<(), MuxError> {
        if self.seat(arena, id).is_some() {
            return Err(not_there(arena, "the daemon stops none it did not start"));
        }
        self.inner.stop(arena, id)
    }

    fn view(&self, arena: &ArenaName, id: &SummonId) -> SessionView {
        let Some(taken) = self.seat(arena, id) else {
            return self.inner.view(arena, id);
        };
        let Some(terminals) = &self.terminals else {
            return SessionView::unknown(self.state_of(taken));
        };
        SessionView {
            // Nobody says that the Slayer is not looking at his own
            // terminal: he may be.
            attached: Told::by_nobody(Attached::Unknown),
            ..terminals.view(&taken.arena, &taken.terminal)
        }
    }

    fn screen(&self, arena: &ArenaName, id: &SummonId) -> Result<Screen, MuxError> {
        if self.seat(arena, id).is_some() {
            return Err(not_there(arena, "its screen is not read out"));
        }
        self.inner.screen(arena, id)
    }

    fn send_if_unchanged(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        text: &str,
        seen: &Seen,
    ) -> Result<Sent, MuxError> {
        // Found in its own field: the terminals are borrowed beside it.
        let mut taken = self.taken.iter();
        let found = taken.find(|taken| taken.arena == *arena && taken.id == *id);
        let Some(taken) = found else {
            return self.inner.send_if_unchanged(arena, id, text, seen);
        };
        let Some(terminals) = &mut self.terminals else {
            return Err(MuxError::Unreachable {
                arena: arena.clone(),
                reason: "this daemon has no hand on the terminals of the arena".to_owned(),
            });
        };
        let sent = terminals.send_if_unchanged(&taken.arena, &taken.terminal, text, seen);
        sent.map_err(|error| match error {
            TerminalError::Unreachable { arena, reason } => MuxError::Unreachable { arena, reason },
            TerminalError::Gone { .. } => MuxError::NotRunning { id: id.clone() },
            TerminalError::Failed { arena, reason } => MuxError::Failed { arena, reason },
        })
    }

    fn switch_to(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        from: Option<&str>,
    ) -> Result<Switched, MuxError> {
        if self.seat(arena, id).is_some() {
            let why = HIS.to_owned();
            return Ok(Switched::No { why });
        }
        self.inner.switch_to(arena, id, from)
    }

    fn forget(&mut self, arena: &ArenaName, id: &SummonId) -> Result<(), MuxError> {
        // Nothing of a terminal is kept here.
        if self.seat(arena, id).is_some() {
            return Ok(());
        }
        self.inner.forget(arena, id)
    }

    fn follow(&self, arena: &ArenaName) -> Result<Box<dyn Following>, MuxError> {
        self.inner.follow(arena)
    }

    fn report_command(&self, status: ProgramStatus) -> Option<String> {
        self.inner.report_command(status)
    }
}
