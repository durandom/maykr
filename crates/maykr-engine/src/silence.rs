//! The watch: finds a running session that stopped without a report.
//!
//! A session works on its brief until it reports. One that only stops sits
//! in its Arena, takes a place under the cap, and nobody hears of it. So the
//! daemon looks at every session that has fetched a brief, every half of
//! `silent_after`. It is silent when its program has said for `silent_after`
//! that it is not at work, and has said nothing new in that time. A
//! statement is known by the stamp of its teller (`Told::stamp`) and never
//! by its age, which is worked out with the clock of whoever looks.
//!
//! What is done about it, each step once per brief:
//!
//! ```text
//! silent, and it may be typed into (`deliver`)  it is reminded to report
//! silent as long again                          `timer_fired` goes on its bead,
//!                                               and a rule says who hears of it
//! the same, and it owns no bead, or silent      the Slayer is told: nobody
//! sessions take every place                     else could be woken for it
//! silent, and it may not be typed into          the Slayer is told
//! ```
//!
//! The watch rests, and the time begins anew, under a hold, while a person
//! looks at the session, and while a summon for the seat is on its way:
//! `deliver` types into it then and tells when nobody answers. A session
//! that somebody else started is not watched. Whatever is found, no session
//! is stopped for its silence.

use maykr_core::{
    ArenaName, Attached, BeadStore, Fact, FactIntent, Forge, Gate, Intent, Ledger, LedgerError,
    LedgerState, Mux, MuxError, ProgramStatus, Rest, SeatAddress, Sent, SessionState, SessionView,
    SummonId, Timestamp, ToldOfSilence, Watched,
};

use crate::Engine;
use crate::brief::hold;
use crate::deliver::{How, decide, said};
use crate::engine::{later, tell};
use crate::post::{WHAT_TO_DO, post_command};
use crate::tick::Ticked;

/// What a silent session is told.
pub const SILENT_TEXT: &str = "no report yet: go on, or run maykr report done, waiting or gave-up";

/// The summons of a seat that are not finished.
fn of<'a>(state: &'a LedgerState, seat: &'a SeatAddress) -> impl Iterator<Item = &'a Intent> {
    let mine = state
        .intents
        .iter()
        .filter(move |(id, _)| id.seat() == seat);
    mine.map(|(_, intent)| intent)
}

/// When the session of a seat fetched the brief it works on, the last one.
fn last_brief(state: &LedgerState, seat: &SeatAddress) -> Option<Timestamp> {
    let received = of(state, seat).filter_map(|intent| intent.receipt.as_ref());
    received.map(|receipt| receipt.at).max()
}

/// Who was told of a silent session, and what it said last, while that
/// holds. A session that reported, that fetched another brief or that is
/// being woken is silent no longer, also before the next look at it.
pub(crate) fn still_silent<'a>(
    state: &LedgerState,
    seat: &SeatAddress,
    seen: &'a Watched,
) -> Option<(&'a ToldOfSilence, &'a Rest)> {
    let woken = of(state, seat).any(|intent| !intent.is_settled());
    let holds = !woken && last_brief(state, seat) == Some(seen.brief);
    let told = seen.told.as_ref().zip(seen.rest.as_ref());
    told.filter(|_| holds)
}

/// Which statement of the program says that the session is not at work.
/// `None`: it works, nobody can tell, or a person looks at it.
fn at_rest(view: &SessionView) -> Option<String> {
    let status = said(&view.status, ProgramStatus::Unknown);
    let works = matches!(status, ProgramStatus::Working | ProgramStatus::Unknown);
    let watched = said(&view.attached, Attached::Unknown) == Attached::Yes;
    view.status.stamp.clone().filter(|_| !works && !watched)
}

impl<S: BeadStore, M: Mux, L: Ledger, G: Gate, F: Forge> Engine<S, M, L, G, F> {
    /// Looks at the running session of a seat, when it is time to, and does
    /// what its silence asks for.
    pub(crate) fn watch(
        &mut self,
        state: &mut LedgerState,
        seat: &SeatAddress,
        (arena, session): (&ArenaName, &SummonId),
        now: Timestamp,
        ticked: &mut Ticked,
    ) -> Result<(), LedgerError> {
        let Some(mut seen) = self.to_look_at(state, seat, session, now) else {
            return Ok(());
        };
        let Some(rests) = self.watch_rests(state, seat) else {
            return Ok(());
        };
        seen.looked = now;
        let view = self.mux.view(arena, session);
        // What cannot be looked at now is what it was.
        let known = view.state == SessionState::Running;
        if known {
            let stamp = at_rest(&view).filter(|_| !rests);
            seen.rest = stamp.map(|stamp| match seen.rest.take() {
                Some(rest) if rest.stamp == stamp => rest,
                _ => Rest { stamp, since: now },
            });
        }
        let silent = seen.rest.as_ref().is_some_and(|rest| {
            let from = seen.reminded.unwrap_or(rest.since).max(rest.since);
            now >= later(from, self.config.silent_after)
        });
        if known && silent && seen.told.is_none() {
            ticked.silent.push(seat.clone());
            return self.found_silent(state, seat, (arena, session), &view, seen, now);
        }
        state.watched.insert(seat.clone(), seen);
        self.ledger.save(state)
    }

    /// What was seen of a session until now, when it is to be looked at:
    /// the daemon started it, it has fetched a brief, and the last look is
    /// long enough ago.
    fn to_look_at(
        &self,
        state: &LedgerState,
        seat: &SeatAddress,
        session: &SummonId,
        now: Timestamp,
    ) -> Option<Watched> {
        let silent_after = self.config.silent_after;
        if silent_after.is_zero() || state.intents.get(session)?.starts == 0 {
            return None;
        }
        let brief = last_brief(state, seat)?;
        let known = state.watched.get(seat).filter(|seen| seen.brief == brief);
        let Some(known) = known else {
            return Some(Watched {
                brief,
                looked: now,
                rest: None,
                reminded: None,
                told: None,
            });
        };
        (now >= later(known.looked, silent_after / 2)).then(|| known.clone())
    }

    /// Takes the next step about a session that is silent: it is reminded,
    /// or somebody is told. What is told is saved with it, in one save.
    fn found_silent(
        &mut self,
        state: &mut LedgerState,
        seat: &SeatAddress,
        (arena, session): (&ArenaName, &SummonId),
        view: &SessionView,
        mut seen: Watched,
        now: Timestamp,
    ) -> Result<(), LedgerError> {
        let how = decide(view);
        if let (Ok(how), None) = (&how, seen.reminded) {
            return self.remind(state, seat, (arena, session), how, seen, now);
        }
        // A store that cannot say is asked again soon.
        let Ok(home) = self.home(seat) else {
            return Ok(());
        };
        let owned = home
            .as_ref()
            .filter(|home| seat.bead.as_ref() == Some(home));
        // The sessions somebody was told of keep their places meanwhile.
        let given_up = |(other, seen): &(&SeatAddress, &Watched)| {
            *other != seat && still_silent(state, other, seen).is_some()
        };
        let silent = 1 + state.watched.iter().filter(given_up).count();
        let full = silent >= self.config.cap as usize;
        let why = match (&how, owned) {
            (Err(why), _) => why.to_string(),
            (Ok(_), None) => "it was reminded and did not go on".to_owned(),
            (Ok(_), Some(_)) if full => format!(
                "it was reminded and did not go on, and {silent} Sessions are silent, as many as \
                 may run at once"
            ),
            (Ok(_), Some(bead)) => {
                state.facts.push(FactIntent {
                    bead: bead.clone(),
                    fact: Fact::TimerFired,
                    at: now,
                    after: state.cursor,
                });
                seen.told = Some(ToldOfSilence::Coordinator);
                state.watched.insert(seat.clone(), seen);
                return self.ledger.save(state);
            }
        };
        let woken_for = state.intents.get(session).map(|it| it.bead.clone());
        if let Some(bead) = home.or(woken_for) {
            let next = match how {
                Ok(_) => {
                    format!("`{}` wakes it.", post_command(seat, WHAT_TO_DO, &bead))
                }
                Err(_) => "Nothing is typed into it: look at it there.".to_owned(),
            };
            let told =
                format!("The Session of {seat} on {arena} stopped without a report: {why}. {next}");
            tell(state, session.seq(), &bead, told, now);
        }
        seen.told = Some(ToldOfSilence::Slayer { why });
        state.watched.insert(seat.clone(), seen);
        self.ledger.save(state)
    }

    /// Whether the silence of a seat is no news: it is under a hold, or a
    /// summon for it is on its way. `None`: the store cannot say.
    fn watch_rests(&self, state: &LedgerState, seat: &SeatAddress) -> Option<bool> {
        for intent in of(state, seat) {
            if !intent.is_settled() || hold(&self.store, &intent.bead, seat).ok()?.is_some() {
                return Some(true);
            }
        }
        Some(false)
    }

    /// Reminds a silent session to report. It is written down first, as a
    /// pointer is, and taken back only when nothing was typed for certain:
    /// it is reminded once at most.
    fn remind(
        &mut self,
        state: &mut LedgerState,
        seat: &SeatAddress,
        (arena, session): (&ArenaName, &SummonId),
        how: &How,
        seen: Watched,
        now: Timestamp,
    ) -> Result<(), LedgerError> {
        let reminded = Watched {
            reminded: Some(now),
            ..seen.clone()
        };
        state.watched.insert(seat.clone(), reminded);
        self.ledger.save(state)?;
        let sent = match how {
            How::Freely => (self.mux.send(arena, session, SILENT_TEXT)).map(|()| Sent::Typed),
            How::IntoTheBox(box_seen) => {
                (self.mux).send_if_unchanged(arena, session, SILENT_TEXT, box_seen)
            }
        };
        match sent {
            Ok(Sent::Typed) | Err(MuxError::Failed { .. }) => Ok(()),
            Ok(Sent::Changed) | Err(MuxError::NotRunning { .. } | MuxError::Unreachable { .. }) => {
                state.watched.insert(seat.clone(), seen);
                self.ledger.save(state)
            }
        }
    }
}
