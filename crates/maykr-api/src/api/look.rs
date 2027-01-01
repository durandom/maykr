//! A look at the sessions: which there are, what the program of each says
//! and what its terminal shows. And the way to one: it changes what an app
//! shows the Slayer, and nothing of the session.
//!
//! Everything else here asks and changes nothing. A question to a mux may take
//! seconds, and every other request waits for it. So an Arena is listed
//! once, a session that has ended is not looked at, and when the time of a
//! beat is over no further look begins. What was not found out is unknown
//! and says why: it is never idle and never empty.
//!
//! Every session is there, whoever started it. A seat the Slayer took by hand
//! is asked about apart from its Arena (`Seating::taken`): a terminal that is
//! gone, or that nobody can ask about, is a row that says so and hides no
//! other session. What the daemon knows of a session from its beads and its
//! ledger is asked once per Project, after the looks.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use maykr_core::onboarding::is_onboarding;
use maykr_core::{
    ArenaName, BY_HAND, BeadFilter, BeadId, BeadStore, ChangeSeq, Dialog, Ledger, LedgerState, Mux,
    MuxError, ProgramStatus, ProjectKey, Session, SessionState, SessionView, Timestamp,
};
use maykr_engine::{Config, EngineError};

use super::{Api, Caller, count, is_over, open, refuse, seating};
use crate::response::{
    ArenaRow, ProjectProblem, ScreenView, SessionRow, ShownView, SwitchedView, WaitView,
};
use crate::seating::HIS;
use crate::{
    ApiError, ErrorCode, Projects, Reply, Request, Seating, SlayerProof, Tokens, WhichSession,
};

/// Why a look was not begun.
const NO_TIME: &str = "not looked at: the time for one request was over";

/// What is said of a taken seat whose terminal is closed.
const CLOSED: &str = "its terminal is gone, and the daemon gives the seat back";

/// Who stands above the coordinating role.
const NOBODY: &str = "nobody";

/// Whether a session is a seat the Slayer took by hand.
fn is_by_hand(session: &Session) -> bool {
    session.id.rule().as_str() == BY_HAND
}

/// A session of the list of its Arena, and what a look at it gave.
struct Looked {
    arena: ArenaName,
    session: Session,
    view: SessionView,
    /// There was no time for a look. That it runs is known from the list,
    /// and nothing more.
    late: bool,
}

impl Looked {
    fn row(self) -> SessionRow {
        let waits = waits(&self.view);
        let by_hand = is_by_hand(&self.session);
        let mut row = SessionRow::new(self.arena, self.session, &self.view, waits);
        if self.late {
            row.problem = Some(NO_TIME.to_owned());
        } else if by_hand && self.view.state == SessionState::Absent {
            row.problem = Some(CLOSED.to_owned());
        }
        row
    }

    /// Where it stands in the list: first what waits for somebody, and the
    /// longest before the others; last what has ended, the newest first.
    fn place(&self) -> (u8, Reverse<Option<Duration>>, Reverse<ChangeSeq>) {
        let part = match self.view.state {
            SessionState::Ended(_) | SessionState::Absent => 2,
            _ if waits(&self.view) => 0,
            _ => 1,
        };
        let dialog = match self.view.dialog.what {
            Dialog::Open(_) => self.view.dialog.age,
            _ => None,
        };
        let held = self.view.status.age.max(dialog);
        (part, Reverse(held), Reverse(self.session.id.seq()))
    }
}

/// Whether a session waits for somebody: its program says it is blocked or
/// has failed, or a dialog covers its screen.
fn waits(view: &SessionView) -> bool {
    matches!(
        view.status.what,
        ProgramStatus::Blocked(_) | ProgramStatus::Error
    ) || matches!(view.dialog.what, Dialog::Open(_))
}

/// The session that is meant, as the mux lists it in the Arena of its role:
/// the one that runs, or else the newest of those that ended by themselves.
fn meant<M: Mux>(
    mux: &M,
    config: &Config,
    which: &WhichSession,
) -> Result<(ArenaName, Session), ApiError> {
    let seat = which.seat();
    let Some(role) = config.roles.get(&seat.role) else {
        return refuse(ErrorCode::NoSeat, format!("there is no seat {seat}"));
    };
    let arena = &role.arena;
    let sessions = match mux.list(arena) {
        Ok(sessions) => sessions.into_iter(),
        Err(error) => return refuse(ErrorCode::Unavailable, error.to_string()),
    };
    let found = sessions
        .filter(|session| match which {
            WhichSession::Seat(seat) => session.spec.seat == *seat,
            WhichSession::Summon(summon) => session.id == *summon,
        })
        .max_by_key(|session| (session.running, session.id.seq()));
    let Some(session) = found else {
        let message = format!(
            "the arena {arena} has no session of {which}: none runs, and none that ended by \
             itself is kept"
        );
        return refuse(ErrorCode::NoSuchSession, message);
    };
    Ok((arena.clone(), session))
}

/// The taken seat that is meant, if one is, and whether its terminal is not
/// known to be gone.
fn meant_by_hand<M: Mux>(
    mux: &Seating<M>,
    which: &WhichSession,
) -> Option<(ArenaName, Session, bool)> {
    let taken = mux.taken().into_iter();
    let (arena, session) = { taken }.find(|(_, session)| match which {
        WhichSession::Seat(seat) => session.spec.seat == *seat,
        WhichSession::Summon(summon) => session.id == *summon,
    })?;
    let there = mux.state(&arena, &session.id) != SessionState::Absent;
    Some((arena, session, there))
}

/// What the ledger alone knows of a session.
fn from_ledger(row: &mut SessionRow, ledger: &LedgerState) {
    let known = &mut row.known;
    let seated = ledger.seated.get(&row.seat);
    let seated = seated.filter(|seated| seated.id == row.summon);
    if let Some(started) = ledger.started.get(&row.summon) {
        known.since = Some(started.at);
        known.harness = started.harness.clone();
        known.model = started.model.clone();
        known.effort = started.effort.clone();
    } else if let Some(seated) = seated {
        known.since = Some(seated.since);
        known.harness = seated.choice.as_ref().map(|choice| choice.harness.clone());
    }
    // What the watch saw of the seat is about the session that runs there.
    if row.state == "running" && known.worked_at.is_none() {
        let seen = ledger.watched.get(&row.seat);
        let rest = seen.and_then(|seen| seen.rest.as_ref());
        known.worked_at = rest.map(|rest| rest.since);
    }
}

/// When a session last gave a sign of work, by what its program says now.
fn worked_at(row: &SessionRow, now: Timestamp) -> Option<Timestamp> {
    match row.status.what.as_str() {
        "working" => Some(now),
        "unknown" => None,
        _ => {
            let at = now.unix_millis().checked_sub(row.status.age_ms?)?;
            Some(Timestamp::from_unix_millis(at))
        }
    }
}

impl<P: Projects, T: Tokens, V: SlayerProof> Api<P, T, V> {
    /// The sessions of one Project, or, for the Slayer who names none, all
    /// there are on the Arenas of every Project. One that cannot be opened is
    /// named beside them, with the reason.
    pub(super) fn sessions(
        &mut self,
        request: &Request,
        caller: &Caller,
        now: Timestamp,
    ) -> Result<Reply, ApiError> {
        let only = match (caller, &request.project) {
            (Caller::Slayer { .. }, None) => None,
            _ => Some(self.project_of(request, caller)?),
        };
        let projects = match &only {
            Some(project) => vec![project.clone()],
            None => self.projects.list()?,
        };
        // An Arena that two Projects share is asked once.
        let mut arenas: BTreeMap<ArenaName, Rc<Seating<P::Mux>>> = BTreeMap::new();
        let mut by_hand = Vec::new();
        let mut problems = Vec::new();
        for project in &projects {
            let parts = match self.projects.open(project) {
                Ok(parts) => parts,
                Err(error) if only.is_some() => return Err(error.into()),
                // It hides the sessions of no other.
                Err(error) => {
                    let (project, problem) = (project.clone(), error.to_string());
                    problems.push(ProjectProblem { project, problem });
                    continue;
                }
            };
            let ledger = parts.ledger.load();
            if let Err(error) = &ledger {
                let problem = format!("which of its seats are taken by hand is not known: {error}");
                let project = project.clone();
                problems.push(ProjectProblem { project, problem });
            }
            let ledger = ledger.ok();
            let mux = seating(&self.projects, project, parts.mux, ledger.as_ref());
            let mux = Rc::new(mux);
            for (arena, session) in mux.taken() {
                by_hand.push((Rc::clone(&mux), arena, session));
            }
            for role in parts.config.roles.values() {
                let known = arenas.entry(role.arena.clone());
                known.or_insert_with(|| Rc::clone(&mux));
            }
        }

        // An onboarding session belongs to no Project: its Arena is asked
        // though no role may run there.
        if let Some((mux, there)) = self.onboarding_arenas(only.as_ref()) {
            let mux = Rc::new(Seating::new(mux, None, None));
            for arena in there {
                arenas.entry(arena).or_insert_with(|| Rc::clone(&mux));
            }
        }

        // Every list first: when the time is over, each session is named.
        let mut rows = Vec::new();
        let mut found = Vec::new();
        for (arena, mux) in &arenas {
            let mut row = ArenaRow {
                arena: arena.clone(),
                running: None,
                ended: None,
                problem: None,
            };
            let listed = if self.time_is_over() {
                Err(NO_TIME.to_owned())
            } else {
                mux.inner().list(arena).map_err(|error| error.to_string())
            };
            match listed {
                Ok(mut sessions) => {
                    let asked = |session: &Session| {
                        (only.as_ref()).is_none_or(|only| session.spec.seat.project == *only)
                    };
                    sessions.retain(asked);
                    let running = sessions.iter().filter(|session| session.running).count();
                    row.running = Some(count(running));
                    row.ended = Some(count(sessions.len() - running));
                    let sessions = sessions.into_iter();
                    found.extend(sessions.map(|session| (Rc::clone(mux), arena.clone(), session)));
                }
                Err(problem) => row.problem = Some(problem),
            }
            rows.push(row);
        }

        found.extend(by_hand);
        let looks = found.into_iter();
        let mut seen: Vec<Looked> = looks
            .map(|(mux, arena, session)| self.look(&mux, &arena, session))
            .collect();
        // Whether a taken seat runs, no list of its Arena says.
        for looked in seen.iter().filter(|looked| is_by_hand(&looked.session)) {
            let here = rows.iter_mut().find(|row| row.arena == looked.arena);
            if let Some(running) = here.and_then(|row| row.running.as_mut())
                && looked.view.state == SessionState::Running
            {
                *running += 1;
            }
        }
        seen.sort_by_key(Looked::place);
        let mut sessions: Vec<SessionRow> = seen.into_iter().map(Looked::row).collect();
        self.tell_what_is_known(&mut sessions, now);
        Ok(Reply::Sessions {
            arenas: rows,
            sessions,
            problems,
        })
    }

    /// One session: what it says, and its screen.
    pub(super) fn session_show(
        &mut self,
        request: &Request,
        which: &WhichSession,
        caller: &Caller,
        now: Timestamp,
    ) -> Result<Reply, ApiError> {
        // The seat says which Project this is about.
        let about = request.clone().in_project(which.seat().project.clone());
        // An onboarding session is in no Project, and whoever sits in a
        // seat reads in their own only.
        if matches!(caller, Caller::Seat { .. }) {
            self.project_of(&about, caller)?;
        }
        let (mux, arena, session) = match self.onboarding_session(which)? {
            Some((mux, arena, session)) => (Seating::new(mux, None, None), arena, session),
            None => {
                let project = self.project_of(&about, caller)?;
                let parts = self.projects.open(&project)?;
                let ledger = parts.ledger.load();
                let mux = seating(&self.projects, &project, parts.mux, ledger.as_ref().ok());
                let (arena, session) = match meant_by_hand(&mux, which) {
                    Some((arena, session, true)) => (arena, session),
                    // One that runs in its place goes before a terminal
                    // that is gone.
                    gone => match (meant(mux.inner(), &parts.config, which), gone) {
                        (Ok((arena, session)), Some(_)) if session.running => (arena, session),
                        (_, Some((arena, session, _))) => (arena, session),
                        // It may be a seat that was taken by hand.
                        (Err(error), None) if error.code == ErrorCode::NoSuchSession => {
                            ledger.map_err(EngineError::Ledger)?;
                            return Err(error);
                        }
                        (found, _) => found?,
                    },
                };
                (mux, arena, session)
            }
        };
        let seen = self.look(&mux, &arena, session);
        let screen = self.screen(&mux, &seen);
        let mut row = seen.row();
        self.tell_what_is_known(std::slice::from_mut(&mut row), now);
        Ok(Reply::SessionShown {
            session: Box::new(row),
            screen,
        })
    }

    /// Puts into each row what the daemon knows of the session beside what
    /// its Arena says. Each Project is asked once. One that cannot be asked,
    /// or for which there is no time, leaves what it would have said unknown.
    fn tell_what_is_known(&mut self, rows: &mut [SessionRow], now: Timestamp) {
        for row in rows.iter_mut().filter(|row| row.state == "running") {
            row.known.worked_at = worked_at(row, now);
        }
        let mut projects: BTreeMap<ProjectKey, Vec<&mut SessionRow>> = BTreeMap::new();
        let mut kept = None;
        for row in rows {
            if is_onboarding(&row.seat) {
                let records = kept.get_or_insert_with(|| {
                    let parts = self.projects.onboarding().ok();
                    parts.and_then(|parts| parts.kept.list().ok())
                });
                let mut records = records.iter().flatten();
                if let Some(record) = records.find(|record| record.id == row.summon) {
                    row.known.since = Some(record.since);
                    row.known.harness = Some(record.choice.harness.clone());
                    continue;
                }
            }
            let of_project = projects.entry(row.seat.project.clone());
            of_project.or_default().push(row);
        }
        for (project, rows) in projects {
            let late = || is_over(self.pace.as_ref());
            let Ok(shop) = open(&self.projects, &mut self.tokens, &project) else {
                continue;
            };
            let engine = &shop.engine;
            let beads = (!late()).then(|| engine.store().list(&BeadFilter::default()).ok());
            let beads = beads.flatten();
            let waits = (!late()).then(|| engine.waits().ok()).flatten();
            for row in rows {
                if let Some(ledger) = &shop.ledger {
                    from_ledger(row, ledger);
                }
                if row.summon.rule().as_str() != BY_HAND {
                    row.known.branch = self.projects.branch(&project, &row.seat);
                }
                if let Some(beads) = &beads {
                    let find = |id: &BeadId| beads.iter().find(|bead| bead.id == *id);
                    row.known.title = find(&row.bead).map(|bead| bead.title.clone());
                    let parent = engine.parent(&row.seat, beads).ok();
                    row.known.parent = parent.map(|parent| {
                        parent.map_or_else(|| NOBODY.to_owned(), |seat| seat.to_string())
                    });
                    // A head counts for who owns the bead: another seat may
                    // have had it before.
                    let own = row.seat.bead.as_ref().and_then(find);
                    let own = own.filter(|bead| {
                        let owner = bead.owner.as_ref();
                        owner.is_some_and(|owner| owner.seat == row.seat)
                    });
                    let offered = shop.ledger.as_ref().zip(own);
                    row.known.head =
                        offered.and_then(|(ledger, bead)| ledger.offered.get(&bead.id).cloned());
                }
                row.known.waits_for = if matches!(row.state.as_str(), "running" | "unknown") {
                    waits.as_ref().map(|found| {
                        let all = found.waits.iter();
                        let its = all.filter(|wait| wait.who.as_ref() == Some(&row.seat));
                        its.map(|wait| WaitView::of(wait.clone(), now)).collect()
                    })
                } else {
                    // One that is over waits for nothing: its seat may.
                    Some(Vec::new())
                };
            }
        }
    }

    /// Brings a session before the Slayer, in the apps connected to the mux
    /// of its Arena. `from` names the terminal he asks from.
    ///
    /// A seat he took by hand is found, too, and he is not brought there:
    /// where he sits he knows himself.
    pub(super) fn session_switch(
        &self,
        request: &Request,
        which: &WhichSession,
        from: Option<&str>,
        caller: &Caller,
    ) -> Result<Reply, ApiError> {
        // An onboarding session is in no Project, and nobody took it by
        // hand.
        if let Some((mut mux, arena, session)) = self.onboarding_session(which)? {
            let shown = ShownView::of(mux.switch_to(&arena, &session.id, from));
            return Ok(Reply::SessionSwitched(Box::new(SwitchedView {
                seat: session.spec.seat,
                summon: session.id,
                arena,
                shown,
            })));
        }
        // The seat says which Project this is about.
        let about = request.clone().in_project(which.seat().project.clone());
        let project = self.project_of(&about, caller)?;
        let parts = self.projects.open(&project)?;
        let ledger = parts.ledger.load().map_err(EngineError::Ledger)?;
        let mut mux = seating(&self.projects, &project, parts.mux, Some(&ledger));
        let (arena, session) = meant(&mux, &parts.config, which)?;

        let shown = ShownView::of(mux.switch_to(&arena, &session.id, from));
        Ok(Reply::SessionSwitched(Box::new(SwitchedView {
            seat: session.spec.seat,
            summon: session.id,
            arena,
            shown,
        })))
    }

    /// Looks at a session, when it runs and there is time. How one ended
    /// stands in the list.
    fn look(&self, mux: &Seating<P::Mux>, arena: &ArenaName, session: Session) -> Looked {
        let late = session.running && self.time_is_over();
        let view = match session.ended {
            Some(how) => SessionView::unknown(SessionState::Ended(how)),
            // The ledger says that the seat is taken, and nobody has looked
            // whether its terminal is still there.
            None if late && is_by_hand(&session) => SessionView::unknown(SessionState::Unknown {
                reason: NO_TIME.to_owned(),
            }),
            None if late => SessionView::unknown(SessionState::Running),
            None => mux.view(arena, &session.id),
        };
        Looked {
            arena: arena.clone(),
            session,
            view,
            late,
        }
    }

    /// The screen of a session, as it may be printed on any terminal.
    fn screen(&self, mux: &Seating<P::Mux>, seen: &Looked) -> ScreenView {
        match &seen.view.state {
            // It went since the list was read, and its terminal with it:
            // there is nothing to ask for.
            SessionState::Absent => ScreenView::Gone {},
            SessionState::Unknown { reason } => ScreenView::Unknown {
                reason: reason.clone(),
            },
            SessionState::Running if is_by_hand(&seen.session) => ScreenView::Unknown {
                reason: format!("{HIS}, and it is not read out"),
            },
            SessionState::Running | SessionState::Ended(_) => {
                if self.time_is_over() {
                    let reason = NO_TIME.to_owned();
                    return ScreenView::Unknown { reason };
                }
                match mux.screen(&seen.arena, &seen.session.id) {
                    Ok(screen) => ScreenView::Shown {
                        text: screen.plain(),
                    },
                    Err(MuxError::NotRunning { .. }) => ScreenView::Gone {},
                    Err(error) => ScreenView::Unknown {
                        reason: error.to_string(),
                    },
                }
            }
        }
    }
}
