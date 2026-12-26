//! A seat the Slayer took by hand: the session in his terminal fills the
//! seat of the coordinating role. The daemon starts no session beside it
//! and types its pointers into that terminal. A report ends neither the
//! terminal nor the seat. A closed terminal gives the seat back.
//!
//! The mux of these tests lists the terminal as the running session of the
//! seat, under the id the ledger holds for it. In the daemon a wrapper
//! around the mux of the Project does that (`maykr-api`).

use maykr_core::{
    Actor, BeadId, ChangeKind, LaunchSpec, Mux, Program, Report, Seated, SessionEnd, SessionId,
    SessionState, SummonId, TerminalId,
};
use maykr_engine::{EngineError, HeldBy, MAIL_RULE, NoWork, Pending, SeatError, Step, pointer};

use super::{World, ganymede, parsed, summon, t, triton, uac, world};

/// What the daemon calls the session in the Slayer's terminal.
fn by_hand() -> SessionId {
    parsed("h-1")
}

/// What the ledger holds of a seat taken at change `seq` as `session`, in
/// the terminal `name`.
fn seated(w: &World, tracker: &BeadId, name: &str, session: &str) -> Seated {
    Seated {
        id: summon(w.last_change(), "by-hand", &uac()),
        session: parsed(session),
        arena: ganymede(),
        terminal: Some(TerminalId {
            name: name.to_owned(),
            instance: "ganymede-0".to_owned(),
            program: Program {
                pid: 4711,
                name: "harness".to_owned(),
            },
        }),
        tracker: tracker.clone(),
        since: t(0),
        choice: None,
    }
}

/// From here on the mux lists the terminal of a taken seat as the running
/// session of the seat: the ledger holds it.
fn listed(w: &World, taken: &Seated) {
    let spec = LaunchSpec::for_summon(&taken.id, &taken.tracker);
    let mut mux = w.mux.clone();
    mux.start(&ganymede(), &taken.id, &spec).expect("start");
}

/// The Slayer took the seat of the coordinating role by hand, as `h-1`.
/// Gives the id his session is listed under and the tracker bead.
fn taken(w: &World) -> (SummonId, BeadId) {
    let tracker = w.tracker();
    w.catch_up();
    let taken = seated(w, &tracker, "terminal:1", "h-1");
    (w.engine())
        .take_seat(&uac(), taken.clone(), t(0))
        .expect("the seat is free");
    listed(w, &taken);
    (taken.id, tracker)
}

/// The Slayer closes the terminal.
fn close(w: &World, carrier: &SummonId) {
    w.mux.vanish(&ganymede(), carrier);
}

/// The Slayer posts to the seat of the coordinating role, at second `at`.
/// Gives the summon the rule for addressed comments makes of it.
fn mail(w: &World, at: u64) -> SummonId {
    let mail = (w.engine())
        .post(&Actor::Slayer, &uac(), None, "Which way?", t(at))
        .expect("post");
    summon(mail, "r4-comment", &uac())
}

/// How many sessions the daemon started.
fn started(w: &World) -> usize {
    w.mux.started().len()
}

fn typed(w: &World, carrier: &SummonId) -> Vec<String> {
    w.mux.sent(&ganymede(), carrier)
}

// Summons go into the terminal.

#[test]
fn mail_for_a_taken_seat_is_typed_into_its_terminal_and_starts_no_session() {
    let w = world();
    let (carrier, _) = taken(&w);
    let before = started(&w);
    let id = mail(&w, 1);

    let pumped = w.engine().pump(t(2)).expect("pump");

    let delivered = Step::Delivered {
        to: carrier.clone(),
    };
    assert_eq!(pumped.summons, [(id.clone(), delivered)]);
    assert_eq!(typed(&w, &carrier), [pointer(&id)]);
    assert_eq!(started(&w), before);
    // The session in the terminal fetches the brief: that is the receipt.
    let brief = w.engine().brief(&id, &by_hand(), t(3)).expect("a brief");
    assert_eq!(brief.seat, uac());
    assert_eq!(w.intent(&id).receipt.expect("a receipt").session, by_hand());
}

#[test]
fn a_taken_seat_takes_no_place_under_the_cap() {
    let mut w = world();
    w.config.cap = 1;
    taken(&w);
    let first = w.assign(&w.one);
    let second = w.assign(&w.two);

    let pumped = w.engine().pump(t(1)).expect("pump");

    // The cap counts the sessions the daemon started: one Sentinel has
    // its place, whatever sits by hand, and the next one waits.
    let at_cap = Step::Pending(Pending::AtCap { running: 1, cap: 1 });
    assert_eq!(pumped.summons, [(first, Step::Started), (second, at_cap)]);
}

#[test]
fn nor_does_it_when_its_arena_cannot_be_asked_and_the_ledger_is_counted() {
    let mut w = world();
    w.config.cap = 1;
    let (carrier, _) = taken(&w);
    // A pointer was typed for the seat: the ledger knows a summon that was
    // carried out there.
    let id = mail(&w, 1);
    w.engine().pump(t(2)).expect("pump");
    assert_eq!(typed(&w, &carrier), [pointer(&id)]);
    w.mux.make_unreachable(&ganymede());
    let first = w.assign(&w.one);

    let pumped = w.engine().pump(t(3)).expect("pump");

    assert_eq!(pumped.summons, [(first, Step::Started)]);
}

// A report.

#[test]
fn a_report_from_a_taken_seat_ends_neither_terminal_nor_seat() {
    let w = world();
    let (carrier, tracker) = taken(&w);
    let id = mail(&w, 1);
    w.engine().pump(t(2)).expect("pump");
    w.engine().brief(&id, &by_hand(), t(3)).expect("a brief");
    let handled = w.engine().ack(&uac(), id.seq(), t(3));
    handled.expect("the mail is handled");

    let reported = (w.engine())
        .report(&by_hand(), Report::Done { head: None }, t(4))
        .expect("the report is taken");

    assert_eq!(reported.seat, uac());
    // The summon is finished, and the fact is on the tracker bead.
    assert!(!w.ledger.state().intents.contains_key(&id));
    let end = SessionEnd::Reported {
        report: Report::Done { head: None },
    };
    let ended = ChangeKind::SessionEnded { seat: uac(), end };
    assert_eq!(w.facts(&tracker), [ended]);
    // Long after the time a session of the daemon is given, the terminal
    // is there and the seat is taken.
    w.engine().tick(t(600)).expect("tick");
    assert_eq!(w.mux.state(&ganymede(), &carrier), SessionState::Running);
    assert_eq!(w.mux.stopped(), []);
    let state = w.ledger.state();
    assert!(state.ending.is_empty());
    assert_eq!(state.seated[&uac()].id, carrier);
    // And the next summon is typed into it again.
    let next = mail(&w, 601);
    w.engine().pump(t(602)).expect("pump");
    assert_eq!(typed(&w, &carrier), [pointer(&id), pointer(&next)]);
}

#[test]
fn mail_that_report_left_unhandled_is_pointed_to_again() {
    let w = world();
    let (carrier, _) = taken(&w);
    let before = started(&w);
    let id = mail(&w, 1);
    w.engine().pump(t(2)).expect("pump");
    w.engine().brief(&id, &by_hand(), t(3)).expect("a brief");

    // The session reports and has not said that the mail is handled.
    (w.engine())
        .report(&by_hand(), Report::Done { head: None }, t(4))
        .expect("the report is taken");
    w.engine().tick(t(5)).expect("tick");

    let again = summon(id.seq(), MAIL_RULE, &uac());
    assert_eq!(typed(&w, &carrier), [pointer(&id), pointer(&again)]);
    assert_eq!(started(&w), before);
}

#[test]
fn a_report_without_an_open_summon_is_refused_as_for_every_session() {
    let w = world();
    taken(&w);

    let reported = (w.engine()).report(&by_hand(), Report::Done { head: None }, t(1));

    let session = by_hand();
    assert_eq!(reported, Err(EngineError::NoSession { session }));
}

// Work between two summons.

#[test]
fn a_session_that_took_a_seat_may_work_between_its_summons() {
    let w = world();
    taken(&w);

    assert_eq!(w.engine().may_work(&by_hand(), t(1)), Ok(()));

    // Another session that says nothing but its name may not.
    let other: SessionId = parsed("h-2");
    let no_brief = NoWork::NoBrief {
        session: other.clone(),
    };
    assert_eq!(w.engine().may_work(&other, t(1)), Err(no_brief));
}

// The terminal is closed.

#[test]
fn a_closed_terminal_frees_the_seat_and_the_next_mail_starts_a_session() {
    let w = world();
    let (carrier, tracker) = taken(&w);
    // Seen there and gone then: the daemon did not start what ran in it, so
    // nobody waits for its end.
    w.engine().tick(t(1)).expect("tick");
    close(&w, &carrier);

    let ticked = w.engine().tick(t(1)).expect("tick");

    assert!(w.ledger.state().seated.is_empty());
    // It had received nothing: nothing crashed.
    assert_eq!(ticked.crashed, []);
    assert_eq!(w.facts(&tracker), []);
    let id = mail(&w, 2);
    let pumped = w.engine().pump(t(3)).expect("pump");
    assert_eq!(pumped.summons, [(id.clone(), Step::Started)]);
    assert_eq!(w.session_of(&uac()).expect("a session").0, id);
}

#[test]
fn a_summon_that_finds_the_terminal_closed_frees_the_seat_and_starts_a_session() {
    let w = world();
    let (carrier, _) = taken(&w);
    close(&w, &carrier);
    // No tick has looked since.
    let id = mail(&w, 1);

    let pumped = w.engine().pump(t(2)).expect("pump");

    assert_eq!(pumped.summons, [(id.clone(), Step::Started)]);
    assert!(w.ledger.state().seated.is_empty());
    // The session the daemon started reports, and is stopped as its own.
    let (_, session) = w.session_of(&uac()).expect("a session");
    w.engine().brief(&id, &session, t(3)).expect("a brief");
    (w.engine())
        .report(&session, Report::Done { head: None }, t(4))
        .expect("the report is taken");
    assert!(w.ledger.state().ending.contains_key(&uac()));
}

#[test]
fn what_a_closed_terminal_had_received_wakes_the_seat_again() {
    let w = world();
    let (carrier, tracker) = taken(&w);
    let id = mail(&w, 1);
    w.engine().pump(t(2)).expect("pump");
    w.engine().brief(&id, &by_hand(), t(3)).expect("a brief");
    w.engine().ack(&uac(), id.seq(), t(3)).expect("handled");
    close(&w, &carrier);

    let ticked = w.engine().tick(t(4)).expect("tick");

    // It had a summon and did not report: a crash, on the tracker bead.
    assert_eq!(ticked.crashed, [uac()]);
    let end = SessionEnd::Crashed;
    let crashed = ChangeKind::SessionEnded { seat: uac(), end };
    assert_eq!(w.facts(&tracker), [crashed]);
    let state = w.ledger.state();
    assert!(state.seated.is_empty());
    assert!(!state.intents.contains_key(&id));
    // The rule for a seat that crashed wakes it: the daemon starts a
    // session of its own.
    let fact = w.last_change_of(&Actor::Daemon);
    let again = summon(fact, "r7-seat", &uac());
    let pumped = w.engine().pump(t(5)).expect("pump");
    assert_eq!(pumped.summons, [(again, Step::Started)]);
}

#[test]
fn a_terminal_that_cannot_be_asked_about_keeps_its_seat() {
    let w = world();
    let (carrier, _) = taken(&w);
    let before = started(&w);
    let id = mail(&w, 1);
    w.mux.make_unreachable(&ganymede());

    let pumped = w.engine().pump(t(2)).expect("pump");
    w.engine().tick(t(3)).expect("tick");

    // Unknown stops: no second session, and the seat stays taken.
    assert!(matches!(pumped.summons[..], [(_, Step::Unknown { .. })]));
    assert_eq!(started(&w), before);
    assert_eq!(w.ledger.state().seated[&uac()].id, carrier);
    w.mux.make_reachable(&ganymede());
    w.engine().tick(t(4)).expect("tick");
    assert_eq!(typed(&w, &carrier), [pointer(&id)]);
}

// Taking and leaving.

#[test]
fn a_seat_whose_session_runs_or_has_not_ended_yet_is_not_taken() {
    let w = world();
    let tracker = w.tracker();
    let own = w.coordinating("s-1");
    let by_hand = seated(&w, &tracker, "terminal:1", "h-1");

    // The session of the daemon is at work: the refusal names it.
    let refused = w.engine().take_seat(&uac(), by_hand.clone(), t(3));
    assert_eq!(refused, Err(SeatError::InUse(HeldBy::Session { id: own })));

    // It reported, and its program is not gone yet.
    (w.engine())
        .report(&parsed("s-1"), Report::Done { head: None }, t(4))
        .expect("the report is taken");
    let refused = w.engine().take_seat(&uac(), by_hand.clone(), t(4));
    assert_eq!(refused, Err(SeatError::InUse(HeldBy::Ending)));
    assert!(w.ledger.state().seated.is_empty());

    // The daemon ended it: the seat is free.
    w.engine().tick(t(60)).expect("tick");
    assert_eq!(w.session_of(&uac()), None);
    let taken = w.engine().take_seat(&uac(), by_hand.clone(), t(61));
    assert_eq!(taken, Ok(None));
    assert_eq!(w.ledger.state().seated[&uac()], by_hand);
}

#[test]
fn a_seat_whose_session_is_gone_without_a_report_is_not_taken_before_that_is_dealt_with() {
    let w = world();
    let tracker = w.tracker();
    w.coordinating("s-1");
    w.exit(&uac());
    let by_hand = seated(&w, &tracker, "terminal:1", "h-1");

    // No tick has found the crash yet: the summon it had is not finished.
    let refused = w.engine().take_seat(&uac(), by_hand, t(3));

    assert_eq!(refused, Err(SeatError::InUse(HeldBy::Unfinished)));
}

#[test]
fn a_seat_cannot_be_taken_while_its_arena_cannot_be_asked() {
    let w = world();
    let tracker = w.tracker();
    w.mux.make_unreachable(&ganymede());
    let by_hand = seated(&w, &tracker, "terminal:1", "h-1");

    let refused = w.engine().take_seat(&uac(), by_hand, t(1));

    assert!(matches!(refused, Err(SeatError::Unknown { .. })));
    assert!(w.ledger.state().seated.is_empty());
}

#[test]
fn a_seat_another_terminal_holds_is_taken_only_when_that_terminal_is_gone() {
    let w = world();
    let (carrier, tracker) = taken(&w);
    let other = seated(&w, &tracker, "terminal:2", "h-2");

    let refused = w.engine().take_seat(&uac(), other.clone(), t(1));
    let name = "terminal:1".to_owned();
    assert_eq!(refused, Err(SeatError::InUse(HeldBy::Terminal { name })));

    close(&w, &carrier);
    let taken = w.engine().take_seat(&uac(), other.clone(), t(2));
    // The answer names what was there before, so its token can be ended.
    assert_eq!(
        taken.expect("taken").expect("one before").session,
        by_hand()
    );
    assert_eq!(w.ledger.state().seated[&uac()], other);
}

#[test]
fn the_same_terminal_takes_its_seat_again_and_what_it_had_received_wakes_it() {
    let w = world();
    let (carrier, tracker) = taken(&w);
    let id = mail(&w, 1);
    w.engine().pump(t(2)).expect("pump");
    w.engine().brief(&id, &by_hand(), t(3)).expect("a brief");
    w.engine().ack(&uac(), id.seq(), t(3)).expect("handled");
    // The answer to the first take was lost, say: the same terminal asks
    // again and is another session to the daemon.
    let again = Seated {
        id: carrier.clone(),
        ..seated(&w, &tracker, "terminal:1", "h-2")
    };

    let taken = w.engine().take_seat(&uac(), again.clone(), t(4));

    assert_eq!(
        taken.expect("taken").expect("one before").session,
        by_hand()
    );
    assert_eq!(w.ledger.state().seated[&uac()], again);
    // What the session before had received is not lost: it ended without
    // a report, and the seat is woken for that in its terminal.
    w.engine().tick(t(5)).expect("tick");
    let fact = w.last_change_of(&Actor::Daemon);
    let woken = summon(fact, "r7-seat", &uac());
    w.engine().pump(t(6)).expect("pump");
    assert_eq!(typed(&w, &carrier), [pointer(&id), pointer(&woken)]);
}

#[test]
fn leaving_gives_the_seat_back_and_what_was_received_wakes_a_session_of_the_daemon() {
    let w = world();
    let (carrier, tracker) = taken(&w);
    let id = mail(&w, 1);
    w.engine().pump(t(2)).expect("pump");
    w.engine().brief(&id, &by_hand(), t(3)).expect("a brief");
    w.engine().ack(&uac(), id.seq(), t(3)).expect("handled");

    let left = w.engine().leave_seat(&uac(), t(4)).expect("it was taken");

    assert_eq!(left.session, by_hand());
    assert!(w.ledger.state().seated.is_empty());
    // The terminal is the Slayer's: nothing stops it.
    assert_eq!(w.mux.stopped(), []);
    let crashed = ChangeKind::SessionEnded {
        seat: uac(),
        end: SessionEnd::Crashed,
    };
    assert_eq!(w.facts(&tracker), [crashed]);
    // Leaving twice says so.
    assert_eq!(
        w.engine().leave_seat(&uac(), t(5)),
        Err(SeatError::NotTaken)
    );
    // In the daemon the terminal is no session of the seat from here on.
    close(&w, &carrier);
    let fact = w.last_change_of(&Actor::Daemon);
    let again = summon(fact, "r7-seat", &uac());
    let pumped = w.engine().pump(t(6)).expect("pump");
    assert_eq!(pumped.summons, [(again, Step::Started)]);
}

#[test]
fn only_the_seat_of_the_coordinating_role_of_the_project_is_taken() {
    let w = world();
    let tracker = w.tracker();
    let by_hand = seated(&w, &tracker, "terminal:1", "h-1");

    for seat in ["sentinel@maykr/maykr-1", "pm@maykr", "uac@elsewhere"] {
        let refused = (w.engine()).take_seat(&parsed(seat), by_hand.clone(), t(1));
        assert_eq!(refused, Err(SeatError::NoSuchSeat), "{seat}");
    }
    // Nor is its own seat, from a terminal in another Arena than the
    // role's: the daemon looks for the session of a seat there alone.
    let elsewhere = Seated {
        arena: triton(),
        ..by_hand
    };
    let refused = w.engine().take_seat(&uac(), elsewhere, t(1));
    assert_eq!(refused, Err(SeatError::NoSuchSeat));
    assert!(w.ledger.state().seated.is_empty());
}

// The watch.

/// The watch leaves the session of a taken seat alone: the Slayer sits at
/// it. It has fetched a brief and stands at rest without a report, long past
/// the time after which a session the daemon started by itself is reminded.
/// Nothing but the pointer is typed into the terminal, nothing of it is
/// watched, nobody is told, and its summon stays received.
#[test]
fn the_watch_leaves_the_session_of_a_taken_seat_alone() {
    let mut w = world();
    w.config.silent_after = std::time::Duration::from_secs(120);
    let (carrier, _) = taken(&w);
    let id = mail(&w, 1);
    w.engine().pump(t(2)).expect("pump");
    assert_eq!(typed(&w, &carrier), [pointer(&id)]);
    w.engine().brief(&id, &by_hand(), t(3)).expect("a brief");
    // The session in the terminal stands at rest and does not report.
    w.mux
        .report(&ganymede(), &carrier, maykr_core::ProgramStatus::Idle);
    for second in (10..=2000).step_by(10) {
        w.engine().pump(t(second)).unwrap();
        let ticked = w.engine().tick(t(second)).unwrap();
        assert_eq!(ticked.silent, [], "second {second}");
    }
    assert_eq!(typed(&w, &carrier), [pointer(&id)]);
    assert!(w.ledger.state().watched.is_empty());
    assert_eq!(super::notices(&w), []);
    assert!(w.intent(&id).receipt.is_some());
}

/// The control: in the same scene a session the daemon started by itself is
/// reminded. So the scene above would show a watch, and so would the one of
/// an opened session (`opened.rs`).
#[test]
fn control_a_session_of_the_daemon_in_the_same_scene_is_reminded() {
    let mut w = world();
    w.config.silent_after = std::time::Duration::from_secs(120);
    let carrier = w.coordinating("s-1");
    w.mux
        .report(&ganymede(), &carrier, maykr_core::ProgramStatus::Idle);
    for second in (10..=400).step_by(10) {
        w.engine().pump(t(second)).unwrap();
        w.engine().tick(t(second)).unwrap();
    }
    let sent = typed(&w, &carrier);
    assert!(
        sent.iter().any(|text| text == maykr_engine::SILENT_TEXT),
        "{sent:?}"
    );
}
