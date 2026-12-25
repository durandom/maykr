//! A seat the daemon opened for the Slayer: he asked for a session of the
//! coordinating role, and the daemon started it through the mux. It holds
//! its seat as one taken by hand does: a report ends neither session nor
//! seat, and summons are typed into it. What differs: the daemon started
//! the program, so it stops it when the Slayer leaves the seat, and the
//! mux lists it by itself.

use maykr_core::harness::Choice;
use maykr_core::{
    Actor, BeadId, BeadStore, ChangeKind, LaunchSpec, Models, Mux, Program, Report, Seated, Secret,
    SessionEnd, SessionId, SessionState, SummonId, TerminalId, Tier,
};
use maykr_engine::{HeldBy, ModelChoice, NotTyped, Opened, SeatError, Step, pointer};
use maykr_testkit::Crash;
use maykr_testkit::mux_contract::Shown;

use super::{World, ganymede, parsed, summon, t, triton, uac, world};

/// What the daemon calls the session it opened.
fn session() -> SessionId {
    parsed("o-1")
}

fn token() -> Secret {
    Secret::new("the token of the opened session")
}

/// What the Slayer chose for the session.
fn choice() -> Choice {
    Choice {
        harness: "some-agent".to_owned(),
        yolo: true,
    }
}

/// What the ledger is to hold of a seat opened at the latest change.
fn opening(w: &World, tracker: &BeadId, session: &str) -> Seated {
    Seated {
        id: summon(w.last_change(), "opened", &uac()),
        session: parsed(session),
        arena: ganymede(),
        terminal: None,
        tracker: tracker.clone(),
        since: t(0),
    }
}

/// The Slayer has a session of the coordinating role opened, as `o-1`.
/// Gives the id it runs under and the tracker bead.
fn opened(w: &World) -> (SummonId, BeadId) {
    let tracker = w.tracker();
    w.catch_up();
    let opening = opening(w, &tracker, "o-1");
    let done = w
        .engine()
        .open_seat(&uac(), opening.clone(), choice(), token(), t(0));
    assert_eq!(done, Ok(Opened::New));
    (opening.id, tracker)
}

/// The Slayer posts to the seat of the coordinating role, at second `at`.
fn mail(w: &World, at: u64) -> SummonId {
    let mail = (w.engine())
        .post(&Actor::Slayer, &uac(), None, "Which way?", t(at))
        .expect("post");
    summon(mail, "r4-comment", &uac())
}

fn typed(w: &World, carrier: &SummonId) -> Vec<String> {
    w.mux.sent(&ganymede(), carrier)
}

/// The sessions of the seat that run, as the mux lists them.
fn running(w: &World) -> Vec<SummonId> {
    let sessions = w.mux.list(&ganymede()).expect("the arena answers");
    let of_seat = sessions
        .into_iter()
        .filter(|session| session.running && session.spec.seat == uac());
    of_seat.map(|session| session.id).collect()
}

/// A terminal of the Slayer's own, for a seat taken by hand.
fn by_hand(w: &World, tracker: &BeadId) -> Seated {
    Seated {
        id: summon(w.last_change(), "by-hand", &uac()),
        session: parsed("h-1"),
        arena: ganymede(),
        terminal: Some(TerminalId {
            name: "terminal:1".to_owned(),
            instance: "ganymede-0".to_owned(),
            program: Program {
                pid: 4711,
                name: "harness".to_owned(),
            },
        }),
        tracker: tracker.clone(),
        since: t(0),
    }
}

// Opening.

#[test]
fn an_opened_session_is_listed_once_and_holds_the_seat() {
    let w = world();

    let (id, tracker) = opened(&w);

    // One session runs for the seat, started as one the Slayer opened and
    // with the token it was minted.
    assert_eq!(w.mux.started(), [(ganymede(), id.clone())]);
    assert_eq!(running(&w), std::slice::from_ref(&id));
    let launched = w.mux.launched(&ganymede(), &id).expect("launched");
    assert_eq!(launched.seat, uac());
    assert_eq!(launched.bead, tracker);
    assert_eq!(launched.brief, id);
    // What the Slayer chose reaches whoever plans its program.
    assert_eq!(launched.run.opened, Some(choice()));
    assert_eq!(launched.run.token, Some(token()));
    let held = w.ledger.state().seated[&uac()].clone();
    assert_eq!(held, opening(&w, &tracker, "o-1"));

    // Asked again, as after an answer that was lost: nothing is started,
    // and the answer names the session that is open.
    let again = opening(&w, &tracker, "o-2");
    let done = w.engine().open_seat(&uac(), again, choice(), token(), t(1));
    assert_eq!(done, Ok(Opened::Already(Box::new(held.clone()))));
    assert_eq!(w.mux.started().len(), 1);
    assert_eq!(w.ledger.state().seated[&uac()], held);
}

#[test]
fn a_session_the_daemon_starts_by_itself_is_not_one_the_slayer_opened() {
    let w = world();
    let id = w.coordinating("s-1");

    let launched = w.mux.launched(&ganymede(), &id).expect("launched");

    assert_eq!(launched.run.opened, None);
    assert!(w.ledger.state().seated.is_empty());
}

/// The coordinating role says this about its model, and its harness has a
/// model for every tier.
fn the_uac_runs(says: ModelChoice) -> World {
    let mut w = world();
    let role = w.config.roles.get_mut(&parsed("uac")).unwrap();
    role.model = says;
    role.tiers = Some(Models {
        flagship: "large".to_owned(),
        balanced: "medium".to_owned(),
        budget: "small".to_owned(),
    });
    w
}

/// What the session of a summon was started with, where its role runs.
fn started_with(w: &World, id: &SummonId) -> LaunchSpec {
    let arena = &w.config.roles[&id.seat().role].arena;
    w.mux.launched(arena, id).expect("a session was started")
}

#[test]
fn an_opened_session_runs_on_what_its_role_says_a_tier_a_model_or_neither() {
    for (says, model) in [
        (ModelChoice::Tier(Tier::Flagship), Some("large")),
        (ModelChoice::Named("special".to_owned()), Some("special")),
        (ModelChoice::Harness, None),
    ] {
        let w = the_uac_runs(says.clone());

        let (id, _) = opened(&w);

        let launched = started_with(&w, &id);
        assert_eq!(launched.run.model.as_deref(), model, "{says:?}");
        // As the session the daemon starts for the same seat by itself.
        let w = the_uac_runs(says);
        let own = w.coordinating("s-1");
        let launched = started_with(&w, &own);
        assert_eq!(launched.run.model.as_deref(), model);
    }
}

#[test]
fn a_tier_label_on_the_tracker_bead_does_not_count_for_an_opened_session() {
    let w = the_uac_runs(ModelChoice::Tier(Tier::Flagship));
    // The seat has no bead of its own. Not even a label nobody can read
    // keeps the Slayer from opening it.
    let tracker = w.tracker();
    for label in ["tier:budget", "tier:huge"] {
        w.store()
            .add_label(&Actor::Slayer, &tracker, label, t(0))
            .expect("a label");
    }
    w.catch_up();
    let opening = opening(&w, &tracker, "o-1");

    let done = w
        .engine()
        .open_seat(&uac(), opening.clone(), choice(), token(), t(0));

    assert_eq!(done, Ok(Opened::New));
    let launched = started_with(&w, &opening.id);
    assert_eq!(launched.bead, tracker);
    assert_eq!(launched.run.model.as_deref(), Some("large"));
}

#[test]
fn mail_for_an_opened_session_is_typed_into_it_and_starts_no_second_one() {
    let w = world();
    let (carrier, _) = opened(&w);
    let id = mail(&w, 1);

    let pumped = w.engine().pump(t(2)).expect("pump");

    let delivered = Step::Delivered {
        to: carrier.clone(),
    };
    assert_eq!(pumped.summons, [(id.clone(), delivered)]);
    assert_eq!(typed(&w, &carrier), [pointer(&id)]);
    assert_eq!(w.mux.started().len(), 1);
    // The opened session fetches the brief: that is the receipt.
    let brief = w.engine().brief(&id, &session(), t(3)).expect("a brief");
    assert_eq!(brief.seat, uac());
    assert_eq!(w.intent(&id).receipt.expect("a receipt").session, session());
}

#[test]
fn a_report_from_an_opened_session_ends_neither_session_nor_seat() {
    let w = world();
    let (carrier, _) = opened(&w);
    let id = mail(&w, 1);
    w.engine().pump(t(2)).expect("pump");
    w.engine().brief(&id, &session(), t(3)).expect("a brief");
    w.engine().ack(&uac(), id.seq(), t(3)).expect("handled");

    (w.engine())
        .report(&session(), Report::Done { head: None }, t(4))
        .expect("the report is taken");

    // Long after the time a session the daemon started by itself is given.
    w.engine().tick(t(600)).expect("tick");
    assert_eq!(w.mux.state(&ganymede(), &carrier), SessionState::Running);
    assert_eq!(w.mux.stopped(), []);
    let state = w.ledger.state();
    assert!(state.ending.is_empty());
    assert_eq!(state.seated[&uac()].id, carrier);
    // And it may work between two summons, as the Slayer may.
    assert_eq!(w.engine().may_work(&session(), t(601)), Ok(()));
}

#[test]
fn a_seat_is_not_opened_while_a_session_works_for_it() {
    let w = world();
    let tracker = w.tracker();
    let own = w.coordinating("s-1");
    let opening = opening(&w, &tracker, "o-1");
    let open = |at: u64| (w.engine()).open_seat(&uac(), opening.clone(), choice(), token(), t(at));

    // The session the daemon started by itself is at work: the refusal
    // names it.
    let held = HeldBy::Session { id: own.clone() };
    assert_eq!(open(3), Err(SeatError::InUse(held)));

    // It reported, and its program is not gone yet.
    (w.engine())
        .report(&parsed("s-1"), Report::Done { head: None }, t(4))
        .expect("the report is taken");
    assert_eq!(open(4), Err(SeatError::InUse(HeldBy::Ending)));
    assert!(w.ledger.state().seated.is_empty());
    assert_eq!(w.mux.started(), [(ganymede(), own)]);

    // The daemon ended it: the seat is free.
    w.engine().tick(t(60)).expect("tick");
    assert_eq!(open(61), Ok(Opened::New));
}

#[test]
fn a_seat_whose_session_is_gone_without_a_report_is_not_opened_before_that_is_dealt_with() {
    let w = world();
    let tracker = w.tracker();
    w.coordinating("s-1");
    w.exit(&uac());
    let opening = opening(&w, &tracker, "o-1");

    // No tick has found the crash yet: the summon it had is not finished.
    let refused = w
        .engine()
        .open_seat(&uac(), opening, choice(), token(), t(3));

    assert_eq!(refused, Err(SeatError::InUse(HeldBy::Unfinished)));
    assert_eq!(w.mux.started().len(), 1);
}

#[test]
fn a_seat_the_slayer_took_by_hand_is_not_opened() {
    let w = world();
    let tracker = w.tracker();
    w.catch_up();
    let taken = by_hand(&w, &tracker);
    (w.engine())
        .take_seat(&uac(), taken.clone(), t(0))
        .expect("the seat is free");
    // The mux of the daemon lists the terminal as the session of the seat.
    let spec = maykr_core::LaunchSpec::for_summon(&taken.id, &tracker);
    (w.mux.clone())
        .start(&ganymede(), &taken.id, &spec)
        .expect("listed");
    let opening = opening(&w, &tracker, "o-1");

    let refused = w
        .engine()
        .open_seat(&uac(), opening, choice(), token(), t(1));

    let name = "terminal:1".to_owned();
    assert_eq!(refused, Err(SeatError::InUse(HeldBy::Terminal { name })));
    assert_eq!(w.ledger.state().seated[&uac()], taken);
}

#[test]
fn a_seat_cannot_be_opened_while_its_arena_cannot_be_asked() {
    let w = world();
    let tracker = w.tracker();
    w.mux.make_unreachable(&ganymede());
    let opening = opening(&w, &tracker, "o-1");

    let refused = w
        .engine()
        .open_seat(&uac(), opening, choice(), token(), t(1));

    assert!(matches!(refused, Err(SeatError::Unknown { .. })));
    let state = w.ledger.state();
    assert!(state.seated.is_empty());
    assert!(state.ending.is_empty());
}

#[test]
fn only_the_seat_of_the_coordinating_role_of_the_project_is_opened() {
    let w = world();
    let tracker = w.tracker();
    let opening = opening(&w, &tracker, "o-1");

    for seat in ["sentinel@maykr/maykr-1", "pm@maykr", "uac@elsewhere"] {
        let refused =
            (w.engine()).open_seat(&parsed(seat), opening.clone(), choice(), token(), t(1));
        assert_eq!(refused, Err(SeatError::NoSuchSeat), "{seat}");
    }
    // Nor is its own seat, in another Arena than the role's.
    let elsewhere = Seated {
        arena: triton(),
        ..opening
    };
    let refused = w
        .engine()
        .open_seat(&uac(), elsewhere, choice(), token(), t(1));
    assert_eq!(refused, Err(SeatError::NoSuchSeat));
    assert!(w.ledger.state().seated.is_empty());
    assert_eq!(w.mux.started(), []);
}

// A start that failed.

#[test]
fn a_start_that_failed_frees_the_seat_only_when_nothing_runs() {
    let w = world();
    let tracker = w.tracker();
    w.catch_up();
    let opening = opening(&w, &tracker, "o-1");
    w.mux.starts_nothing(&ganymede(), true);

    let failed = w
        .engine()
        .open_seat(&uac(), opening.clone(), choice(), token(), t(0));

    assert!(
        matches!(failed, Err(SeatError::Unknown { .. })),
        "{failed:?}"
    );
    // The ledger holds no session the Slayer sits at, and the seat is one
    // whose program is still to be seen gone.
    let state = w.ledger.state();
    assert!(state.seated.is_empty());
    assert_eq!(state.ending.get(&uac()), Some(&t(0)));
    // Until then it is not opened again.
    w.mux.starts_nothing(&ganymede(), false);
    let again = |at: u64| (w.engine()).open_seat(&uac(), opening.clone(), choice(), token(), t(at));
    assert_eq!(again(1), Err(SeatError::InUse(HeldBy::Ending)));

    // The start had got through after all, say: a program runs under the id.
    let spec = maykr_core::LaunchSpec::for_summon(&opening.id, &tracker);
    (w.mux.clone())
        .start(&ganymede(), &opening.id, &spec)
        .expect("start");
    w.engine().tick(t(1)).expect("tick");
    assert_eq!(running(&w), std::slice::from_ref(&opening.id));
    assert!(w.ledger.state().ending.contains_key(&uac()));
    // After its time the daemon stops it, and only then is the seat free.
    w.engine().tick(t(6)).expect("tick");
    assert_eq!(w.mux.stopped(), [(ganymede(), opening.id.clone())]);
    assert!(w.ledger.state().ending.is_empty());
    assert_eq!(again(7), Ok(Opened::New));
}

#[test]
fn a_start_that_started_nothing_frees_the_seat_at_the_next_tick() {
    let w = world();
    let tracker = w.tracker();
    w.catch_up();
    let opening = opening(&w, &tracker, "o-1");
    w.mux.starts_nothing(&ganymede(), true);
    let failed = w
        .engine()
        .open_seat(&uac(), opening.clone(), choice(), token(), t(0));
    assert!(
        matches!(failed, Err(SeatError::Unknown { .. })),
        "{failed:?}"
    );
    w.mux.starts_nothing(&ganymede(), false);

    w.engine().tick(t(1)).expect("tick");

    assert!(w.ledger.state().ending.is_empty());
    assert_eq!(w.mux.stopped(), []);
    let done = w
        .engine()
        .open_seat(&uac(), opening, choice(), token(), t(2));
    assert_eq!(done, Ok(Opened::New));
}

#[test]
fn an_opening_the_ledger_did_not_take_starts_nothing() {
    let w = world();
    let tracker = w.tracker();
    w.catch_up();
    let opening = opening(&w, &tracker, "o-1");
    w.ledger.fail_on_save(1);

    let failed = w
        .engine()
        .open_seat(&uac(), opening, choice(), token(), t(0));

    assert!(matches!(failed, Err(SeatError::Ledger(_))), "{failed:?}");
    assert_eq!(w.mux.started(), []);
    assert!(w.ledger.state().seated.is_empty());
}

#[test]
fn an_opening_the_daemon_died_in_leaves_a_free_seat_or_a_session_that_holds_it() {
    // How many side effects an opening has.
    let effects = {
        let w = world();
        let tracker = w.tracker();
        w.catch_up();
        let before = w.crash.effects();
        let opening = opening(&w, &tracker, "o-1");
        (w.engine())
            .open_seat(&uac(), opening, choice(), token(), t(0))
            .expect("opened");
        w.crash.effects() - before
    };
    assert!(effects >= 2, "a save and a start: {effects}");

    for after in 1..=effects {
        let w = world();
        let tracker = w.tracker();
        w.catch_up();
        let opening = opening(&w, &tracker, "o-1");
        w.crash.after(after);
        let died = Crash::catch(|| {
            (w.engine()).open_seat(&uac(), opening.clone(), choice(), token(), t(0))
        });
        w.crash.disarm();

        // The next daemon looks.
        w.engine().tick(t(1)).expect("tick");

        let state = w.ledger.state();
        assert!(state.ending.is_empty(), "after {after}: {died:?}");
        match &running(&w)[..] {
            // Nothing was started: the seat is free again.
            [] => assert!(state.seated.is_empty(), "after {after}"),
            // It was: the session holds its seat, and is not stopped.
            [id] => {
                assert_eq!(state.seated[&uac()], opening, "after {after}");
                assert_eq!(*id, opening.id);
                assert_eq!(w.mux.stopped(), []);
            }
            more => panic!("after {after}: {more:?}"),
        }
    }
}

// Leaving, taking, the end.

#[test]
fn leaving_an_opened_seat_stops_its_session_and_leaving_a_taken_one_stops_nothing() {
    let w = world();
    let (carrier, tracker) = opened(&w);

    let left = w.engine().leave_seat(&uac(), t(10)).expect("it was open");

    assert_eq!(left.session, session());
    assert_eq!(left.terminal, None);
    // The seat is no longer filled, and its program is still to go.
    let state = w.ledger.state();
    assert!(state.seated.is_empty());
    assert_eq!(state.ending.get(&uac()), Some(&t(10)));
    // It is given the time a session has after its report, and then stopped.
    w.engine().tick(t(11)).expect("tick");
    assert_eq!(w.mux.stopped(), []);
    w.engine().tick(t(15)).expect("tick");
    assert_eq!(w.mux.stopped(), [(ganymede(), carrier.clone())]);
    assert!(w.ledger.state().ending.is_empty());
    // Leaving twice says so.
    assert_eq!(
        w.engine().leave_seat(&uac(), t(16)),
        Err(SeatError::NotTaken)
    );

    // A seat taken by hand: the terminal is the Slayer's, nothing stops it.
    let taken = by_hand(&w, &tracker);
    (w.engine())
        .take_seat(&uac(), taken.clone(), t(20))
        .expect("the seat is free");
    let spec = maykr_core::LaunchSpec::for_summon(&taken.id, &tracker);
    (w.mux.clone())
        .start(&ganymede(), &taken.id, &spec)
        .expect("listed");
    let left = w.engine().leave_seat(&uac(), t(21)).expect("it was taken");
    assert_eq!(left, taken);
    assert!(w.ledger.state().ending.is_empty());
    w.engine().tick(t(60)).expect("tick");
    assert_eq!(w.mux.stopped(), [(ganymede(), carrier)]);
}

#[test]
fn what_a_left_session_had_received_wakes_a_session_the_daemon_starts_by_itself() {
    let w = world();
    let (carrier, tracker) = opened(&w);
    let id = mail(&w, 1);
    w.engine().pump(t(2)).expect("pump");
    w.engine().brief(&id, &session(), t(3)).expect("a brief");
    w.engine().ack(&uac(), id.seq(), t(3)).expect("handled");

    w.engine().leave_seat(&uac(), t(4)).expect("it was open");

    let crashed = ChangeKind::SessionEnded {
        seat: uac(),
        end: SessionEnd::Crashed,
    };
    assert_eq!(w.facts(&tracker), [crashed]);
    // While the program of the left session is there, nothing is started.
    let fact = w.last_change_of(&Actor::Daemon);
    let again = summon(fact, "r7-seat", &uac());
    w.engine().pump(t(5)).expect("pump");
    assert_eq!(running(&w), std::slice::from_ref(&carrier));
    assert_eq!(w.mux.started().len(), 1);
    // It is stopped, and the seat gets a session that is not opened.
    w.engine().tick(t(10)).expect("tick");
    assert_eq!(running(&w), std::slice::from_ref(&again));
    let launched = w.mux.launched(&ganymede(), &again).expect("launched");
    assert_eq!(launched.run.opened, None);
}

#[test]
fn a_seat_the_daemon_opened_is_not_taken_by_hand() {
    let w = world();
    let (carrier, tracker) = opened(&w);
    let taken = by_hand(&w, &tracker);

    let refused = w.engine().take_seat(&uac(), taken.clone(), t(1));

    let held = HeldBy::Opened {
        id: carrier.clone(),
    };
    assert_eq!(refused, Err(SeatError::InUse(held)));
    assert_eq!(w.ledger.state().seated[&uac()].id, carrier);
    assert_eq!(w.mux.stopped(), []);

    // He leaves it, the daemon ends its program, and the seat is his.
    w.engine().leave_seat(&uac(), t(2)).expect("it was open");
    assert_eq!(
        w.engine().take_seat(&uac(), taken.clone(), t(3)),
        Err(SeatError::InUse(HeldBy::Ending))
    );
    w.engine().tick(t(10)).expect("tick");
    assert_eq!(w.engine().take_seat(&uac(), taken.clone(), t(11)), Ok(None));
    assert_eq!(w.ledger.state().seated[&uac()], taken);
}

#[test]
fn an_opened_session_that_ended_frees_the_seat_and_what_it_held_is_a_crash() {
    let w = world();
    let (carrier, tracker) = opened(&w);
    let id = mail(&w, 1);
    w.engine().pump(t(2)).expect("pump");
    w.engine().brief(&id, &session(), t(3)).expect("a brief");
    w.engine().ack(&uac(), id.seq(), t(3)).expect("handled");
    // The Slayer quits the program: its terminal stays, and nothing runs.
    w.mux.end(&ganymede(), &carrier);

    let ticked = w.engine().tick(t(4)).expect("tick");

    assert_eq!(ticked.crashed, [uac()]);
    let crashed = ChangeKind::SessionEnded {
        seat: uac(),
        end: SessionEnd::Crashed,
    };
    assert_eq!(w.facts(&tracker), [crashed]);
    let state = w.ledger.state();
    assert!(state.seated.is_empty());
    assert!(state.ending.is_empty());
    assert!(!state.intents.contains_key(&id));
    // The rule for a seat that crashed wakes it: the daemon starts a
    // session by itself, and that one is not opened.
    let fact = w.last_change_of(&Actor::Daemon);
    let again = summon(fact, "r7-seat", &uac());
    let pumped = w.engine().pump(t(5)).expect("pump");
    assert_eq!(pumped.summons, [(again.clone(), Step::Started)]);
    let launched = w.mux.launched(&ganymede(), &again).expect("launched");
    assert_eq!(launched.run.opened, None);
}

#[test]
fn an_opened_session_that_ended_with_nothing_received_frees_the_seat_without_a_crash() {
    let w = world();
    let (carrier, tracker) = opened(&w);
    w.mux.end(&ganymede(), &carrier);

    let ticked = w.engine().tick(t(1)).expect("tick");

    assert_eq!(ticked.crashed, []);
    assert_eq!(w.facts(&tracker), []);
    assert!(w.ledger.state().seated.is_empty());
}

#[test]
fn a_seat_opened_again_after_its_session_was_quit_takes_what_that_one_held_for_a_crash() {
    let w = world();
    let (carrier, tracker) = opened(&w);
    let id = mail(&w, 1);
    w.engine().pump(t(2)).expect("pump");
    w.engine().brief(&id, &session(), t(3)).expect("a brief");
    w.engine().ack(&uac(), id.seq(), t(3)).expect("handled");
    // The Slayer quits the program and has the seat opened again, before a
    // tick has looked.
    w.mux.end(&ganymede(), &carrier);
    let again = opening(&w, &tracker, "o-2");

    let done = w
        .engine()
        .open_seat(&uac(), again.clone(), choice(), token(), t(4));

    assert_eq!(done, Ok(Opened::New));
    // What the session before had received and not reported is a crash, as
    // when a tick finds that it ended.
    let crashed = ChangeKind::SessionEnded {
        seat: uac(),
        end: SessionEnd::Crashed,
    };
    assert_eq!(w.facts(&tracker), [crashed]);
    let state = w.ledger.state();
    assert!(!state.intents.contains_key(&id));
    assert_eq!(state.seated[&uac()], again);
    assert!(state.ending.is_empty());
    assert_eq!(running(&w), std::slice::from_ref(&again.id));
    // The rule for a seat that crashed wakes it, and the wake goes to the
    // session that sits there now: no third one is started.
    let fact = w.last_change_of(&Actor::Daemon);
    let wake = summon(fact, "r7-seat", &uac());
    let pumped = w.engine().pump(t(5)).expect("pump");
    let delivered = Step::Delivered {
        to: again.id.clone(),
    };
    assert_eq!(pumped.summons, [(wake.clone(), delivered)]);
    assert_eq!(typed(&w, &again.id), [pointer(&wake)]);
    assert_eq!(w.mux.started().len(), 2);
}

// Typing.

#[test]
fn a_pointer_is_never_typed_blindly_into_an_opened_session() {
    let w = world();
    let (carrier, _) = opened(&w);
    // Its program shows what it did, and no input box. It says that it is
    // at rest, and the mux that nobody looks: a session the daemon started
    // by itself is typed into then.
    w.mux.show(&ganymede(), &carrier, Shown::Output);
    let id = mail(&w, 1);

    let pumped = w.engine().pump(t(2)).expect("pump");

    // This one may stand at a question the Slayer is to answer, which a
    // pointer would answer in his place: it waits for an empty input box.
    let held = Step::Held {
        to: carrier.clone(),
        why: NotTyped::Watched,
    };
    assert_eq!(pumped.summons, [(id.clone(), held)]);
    assert_eq!(typed(&w, &carrier), Vec::<String>::new());
    w.engine().tick(t(3)).expect("tick");
    assert_eq!(typed(&w, &carrier), Vec::<String>::new());

    w.mux.show(&ganymede(), &carrier, Shown::EmptyInput);
    w.engine().tick(t(4)).expect("tick");
    assert_eq!(typed(&w, &carrier), [pointer(&id)]);
}

#[test]
fn a_session_the_daemon_started_by_itself_is_still_typed_into_without_an_input_box() {
    let w = world();
    w.tracker();
    let carrier = w.coordinating("s-1");
    w.mux.show(&ganymede(), &carrier, Shown::Output);
    let id = mail(&w, 3);

    w.engine().pump(t(4)).expect("pump");

    assert_eq!(typed(&w, &carrier), [pointer(&id)]);
}

// The watch.

/// The watch leaves an opened session alone: the Slayer sits at it. It has
/// fetched a brief and stands at rest without a report, long past the time
/// after which a session the daemon started by itself is reminded. Nothing
/// more is typed into it, nothing of it is watched, and nobody is told.
#[test]
fn the_watch_leaves_an_opened_session_alone() {
    let mut w = world();
    w.config.silent_after = std::time::Duration::from_secs(120);
    let (carrier, _) = opened(&w);
    let id = mail(&w, 1);
    w.engine().pump(t(2)).expect("pump");
    let before = typed(&w, &carrier);
    w.engine().brief(&id, &session(), t(3)).expect("a brief");
    w.mux
        .report(&ganymede(), &carrier, maykr_core::ProgramStatus::Idle);
    for second in (10..=2000).step_by(10) {
        w.engine().pump(t(second)).unwrap();
        let ticked = w.engine().tick(t(second)).unwrap();
        assert_eq!(ticked.silent, [], "second {second}");
    }
    assert_eq!(typed(&w, &carrier), before);
    assert!(w.ledger.state().watched.is_empty());
    assert_eq!(super::notices(&w), []);
}
