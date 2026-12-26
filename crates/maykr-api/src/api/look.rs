//! A look at the sessions: which there are, what the program of each says
//! and what its terminal shows. And the way to one: it changes what an app
//! shows the Slayer, and nothing of the session.
//!
//! Everything else here asks and changes nothing. A question to a mux may take
//! seconds, and every other request waits for it. So an Arena is listed
//! once, a session that has ended is not looked at, and when the time of a
//! beat is over no further look begins. What was not found out is unknown
//! and says why: it is never idle and never empty.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use maykr_core::{
    ArenaName, ChangeSeq, Dialog, Ledger, Mux, MuxError, ProgramStatus, Session, SessionState,
    SessionView,
};
use maykr_engine::{Config, EngineError};

use super::{Api, Caller, count, refuse, seating};
use crate::response::{ArenaRow, ProjectProblem, ScreenView, SessionRow, ShownView, SwitchedView};
use crate::{ApiError, ErrorCode, Projects, Reply, Request, SlayerProof, Tokens, WhichSession};

/// Why a look was not begun.
const NO_TIME: &str = "not looked at: the time for one request was over";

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
        let mut row = SessionRow::new(self.arena, self.session, &self.view, waits);
        if self.late {
            row.problem = Some(NO_TIME.to_owned());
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

impl<P: Projects, T: Tokens, V: SlayerProof> Api<P, T, V> {
    /// The sessions of one Project, or, for the Slayer who names none, all
    /// there are on the Arenas of every Project. One that cannot be opened is
    /// named beside them, with the reason.
    pub(super) fn sessions(&self, request: &Request, caller: &Caller) -> Result<Reply, ApiError> {
        let only = match (caller, &request.project) {
            (Caller::Slayer { .. }, None) => None,
            _ => Some(self.project_of(request, caller)?),
        };
        let projects = match &only {
            Some(project) => vec![project.clone()],
            None => self.projects.list()?,
        };
        // An Arena that two Projects share is asked once.
        let mut arenas: BTreeMap<ArenaName, Rc<P::Mux>> = BTreeMap::new();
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
            let mux = Rc::new(parts.mux);
            for role in parts.config.roles.values() {
                let known = arenas.entry(role.arena.clone());
                known.or_insert_with(|| Rc::clone(&mux));
            }
        }

        // An onboarding session belongs to no Project: its Arena is asked
        // though no role may run there.
        if let Some((mux, there)) = self.onboarding_arenas(only.as_ref()) {
            let mux = Rc::new(mux);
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
                mux.list(arena).map_err(|error| error.to_string())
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
                    found.extend(sessions.into_iter().map(|session| (mux, arena, session)));
                }
                Err(problem) => row.problem = Some(problem),
            }
            rows.push(row);
        }

        let looks = found.into_iter();
        let mut seen: Vec<Looked> = looks
            .map(|(mux, arena, session)| self.look(&**mux, arena, session))
            .collect();
        seen.sort_by_key(Looked::place);
        Ok(Reply::Sessions {
            arenas: rows,
            sessions: seen.into_iter().map(Looked::row).collect(),
            problems,
        })
    }

    /// One session: what it says, and its screen.
    pub(super) fn session_show(
        &self,
        request: &Request,
        which: &WhichSession,
        caller: &Caller,
    ) -> Result<Reply, ApiError> {
        // The seat says which Project this is about.
        let about = request.clone().in_project(which.seat().project.clone());
        // An onboarding session is in no Project, and whoever sits in a
        // seat reads in their own only.
        if matches!(caller, Caller::Seat { .. }) {
            self.project_of(&about, caller)?;
        }
        if let Some((mux, arena, session)) = self.onboarding_session(which)? {
            let seen = self.look(&mux, &arena, session);
            let screen = self.screen(&mux, &seen);
            return Ok(Reply::SessionShown {
                session: Box::new(seen.row()),
                screen,
            });
        }
        let parts = self.projects.open(&self.project_of(&about, caller)?)?;
        let (arena, session) = meant(&parts.mux, &parts.config, which)?;

        let seen = self.look(&parts.mux, &arena, session);
        let screen = self.screen(&parts.mux, &seen);
        Ok(Reply::SessionShown {
            session: Box::new(seen.row()),
            screen,
        })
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
    fn look(&self, mux: &P::Mux, arena: &ArenaName, session: Session) -> Looked {
        let late = session.running && self.time_is_over();
        let view = match session.ended {
            Some(how) => SessionView::unknown(SessionState::Ended(how)),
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
    fn screen(&self, mux: &P::Mux, seen: &Looked) -> ScreenView {
        match &seen.view.state {
            // It went since the list was read, and its terminal with it:
            // there is nothing to ask for.
            SessionState::Absent => ScreenView::Gone {},
            SessionState::Unknown { reason } => ScreenView::Unknown {
                reason: reason.clone(),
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
