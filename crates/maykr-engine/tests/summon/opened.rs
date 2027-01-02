//! A seat the daemon opened for the Slayer: he asked for a session of a
//! role that has one seat for the Project, and the daemon started it
//! through the mux. It holds its seat as one taken by hand does: a report
//! ends neither session nor seat, and summons are typed into it. What
//! differs: the daemon started the program, so it stops it when the Slayer
//! leaves the seat, and the mux lists it by itself.

use maykr_core::harness::Choice;
use maykr_core::steering::Action;
use maykr_core::{
    Actor, ArenaName, BeadId, BeadKind, BeadStore, ChangeKind, Ending, LaunchSpec, Mux, Program,
    Report, SeatAddress, Seated, Secret, SessionEnd, SessionId, SessionState, SummonId, TerminalId,
    Tier,
};
use maykr_engine::{HIDDEN_FOR, HeldBy, ModelChoice, NotTyped, Opened, SeatError, Step, pointer};
use maykr_testkit::Crash;
use maykr_testkit::mux_contract::Shown;

use super::{World, beat, ganymede, parsed, summon, t, tiers, triton, uac, world};

/// `HIDDEN_FOR` in seconds.
const HIDDEN: u64 = HIDDEN_FOR.as_secs();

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
        interactive: true,
        harness: "some-agent".to_owned(),
        yolo: true,
    }
}

/// What the ledger is to hold of the seat of the coordinating role, opened
/// at the latest change. What was chosen, the engine writes beside it.
fn opening(w: &World, tracker: &BeadId, session: &str) -> Seated {
    opening_of(w, &uac(), tracker, session)
}

/// What the ledger is to hold of a seat opened at the latest change.
fn opening_of(w: &World, seat: &SeatAddress, tracker: &BeadId, session: &str) -> Seated {
    Seated {
        id: summon(w.last_change(), "opened", seat),
        session: parsed(session),
        arena: ganymede(),
        terminal: None,
        tracker: tracker.clone(),
        since: t(0),
        choice: None,
    }
}

/// What the ledger holds of a seat that was opened so.
fn kept(opening: &Seated) -> Seated {
    Seated {
        choice: Some(choice()),
        ..opening.clone()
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
        choice: None,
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
    // What the Slayer chose reaches whoever plans its program, and is kept
    // beside the seat: later nobody else could say how the session runs.
    assert_eq!(launched.run.opened, Some(choice()));
    assert_eq!(launched.run.token, Some(token()));
    let held = w.ledger.state().seated[&uac()].clone();
    assert_eq!(held, kept(&opening(&w, &tracker, "o-1")));

    // Asked again, as after an answer that was lost, or with another choice:
    // nothing is started, and the answer names the session that is open, and
    // what was chosen for that one.
    let again = opening(&w, &tracker, "o-2");
    let other = Choice {
        interactive: true,
        harness: "other-agent".to_owned(),
        yolo: false,
    };
    let done = w.engine().open_seat(&uac(), again, other, token(), t(1));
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
    role.tiers = Some(tiers());
    w
}

/// The model a session is started with that the Slayer has opened on this
/// harness.
fn opened_on(w: &World, harness: &str) -> Option<String> {
    let tracker = w.tracker();
    w.catch_up();
    let opening = opening(w, &tracker, "o-1");
    let choice = Choice {
        interactive: true,
        harness: harness.to_owned(),
        yolo: false,
    };
    let done = w
        .engine()
        .open_seat(&uac(), opening.clone(), choice, token(), t(0));
    assert_eq!(done, Ok(Opened::New), "{harness}");
    started_with(w, &opening.id).run.model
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
fn an_opened_session_takes_its_tier_from_the_table_of_the_harness_that_starts() {
    let says = ModelChoice::Tier(Tier::Flagship);
    for (harness, model) in [("some-agent", "large"), ("other-agent", "vast")] {
        let w = the_uac_runs(says.clone());

        assert_eq!(opened_on(&w, harness).as_deref(), Some(model));
    }
    // One the daemon starts by itself runs on the harness its role names.
    let w = the_uac_runs(says);
    let own = w.coordinating("s-1");
    assert_eq!(started_with(&w, &own).run.model.as_deref(), Some("large"));
}

/// The role is written for one harness. On another its tier may stand for
/// nothing: then that one chooses, and the session starts all the same.
#[test]
fn a_harness_chosen_at_opening_without_a_table_runs_on_its_own_default() {
    let w = the_uac_runs(ModelChoice::Tier(Tier::Flagship));

    assert_eq!(opened_on(&w, "third-agent"), None);
}

/// A name of a model is a word of one harness, and means nothing to another.
#[test]
fn a_model_the_role_names_counts_on_the_harness_it_names_and_on_no_other() {
    let says = ModelChoice::Named("special".to_owned());
    for (harness, model) in [
        ("some-agent", Some("special")),
        ("other-agent", None),
        ("third-agent", None),
    ] {
        let w = the_uac_runs(says.clone());

        assert_eq!(opened_on(&w, harness).as_deref(), model, "{harness}");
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
fn opening_a_seat_the_daemon_fills_starts_nothing_and_says_which_session_runs() {
    let w = world();
    let tracker = w.tracker();
    let own = w.coordinating("s-1");
    let opening = opening(&w, &tracker, "o-1");
    let open = |at: u64| (w.engine()).open_seat(&uac(), opening.clone(), choice(), token(), t(at));
    let before = w.ledger.state();

    // The session the daemon started by itself is at work. The Slayer is
    // told which one it is, and may go there.
    assert_eq!(open(3), Ok(Opened::Runs { id: own.clone() }));

    // It is not made one of his: it was started without a word of his, and
    // it ends with its report. The ledger is as it was.
    assert_eq!(w.ledger.state(), before);
    assert_eq!(w.mux.started(), [(ganymede(), own.clone())]);
    (w.engine())
        .report(&parsed("s-1"), Report::Done { head: None }, t(4))
        .expect("the report is taken");

    // It reported, and its program is not gone yet: there is nothing to go
    // to any more.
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
fn only_a_seat_of_the_project_without_a_bead_is_opened() {
    let w = world();
    let tracker = w.tracker();
    w.catch_up();
    let open = |seat: &str, arena: ArenaName| {
        let seat = parsed(seat);
        let opening = Seated {
            arena,
            ..opening_of(&w, &seat, &tracker, "o-1")
        };
        (w.engine()).open_seat(&seat, opening, choice(), token(), t(0))
    };

    for (seat, arena) in [
        // A role with one seat per bead, with the bead and without one.
        ("sentinel@maykr/maykr-1", triton()),
        ("sentinel@maykr", triton()),
        // A role with one seat for the Project has none on a bead.
        ("uac@maykr/maykr-1", ganymede()),
        // Another Project's, and a role nobody configured.
        ("uac@elsewhere", ganymede()),
        ("critic@maykr", ganymede()),
        // Its own seat, in another Arena than the role's.
        ("pm@maykr", triton()),
    ] {
        assert_eq!(open(seat, arena), Err(SeatError::NoSuchSeat), "{seat}");
    }
    assert!(w.ledger.state().seated.is_empty());
    assert_eq!(w.mux.started(), []);

    // Any other role with one seat for the Project, whether it coordinates
    // or not. Each has its own session.
    for seat in ["uac@maykr", "pm@maykr"] {
        assert_eq!(open(seat, ganymede()), Ok(Opened::New), "{seat}");
        let id = &w.ledger.state().seated[&parsed(seat)].id;
        assert_eq!(id.seat(), &parsed(seat));
    }
    assert_eq!(w.mux.started().len(), 2);
}

/// The Slayer opens the planner. It is no other session than an opened one
/// of the coordinating role: what wakes its seat is typed into it.
#[test]
fn an_opened_pm_gets_the_wakes_of_its_seat_as_pointers_and_no_second_one_starts() {
    let w = world();
    let tracker = w.tracker();
    w.catch_up();
    let pm: SeatAddress = parsed("pm@maykr");
    let opening = opening_of(&w, &pm, &tracker, "o-1");
    let done = w
        .engine()
        .open_seat(&pm, opening.clone(), choice(), token(), t(0));
    assert_eq!(done, Ok(Opened::New));

    // A go on an idea wakes the planner, by a rule of the default set.
    let idea = w.add(BeadKind::Idea, "A dark mode", None);
    w.steer(Action::Go, &idea);
    let wake = summon(w.last_change(), "r1", &pm);
    let pumped = w.engine().pump(t(1)).expect("pump");

    let to = opening.id.clone();
    assert_eq!(pumped.summons, [(wake.clone(), Step::Delivered { to })]);
    assert_eq!(typed(&w, &opening.id), [pointer(&wake)]);
    assert_eq!(w.mux.started(), [(ganymede(), opening.id.clone())]);
    // It fetches the brief and reports. That ends neither it nor its seat.
    let mut engine = w.engine();
    let brief = engine.brief(&wake, &session(), t(2)).expect("a brief");
    assert_eq!(brief.bead, idea);
    (engine.report(&session(), Report::Done { head: None }, t(3))).expect("the report is taken");
    engine.tick(t(600)).expect("tick");
    assert_eq!(w.mux.state(&ganymede(), &opening.id), SessionState::Running);
    assert_eq!(w.ledger.state().seated[&pm], kept(&opening));
}

#[test]
fn opening_a_seat_again_forgets_the_one_that_was_quit_and_not_the_new_one_under_the_same_id() {
    let w = world();
    let (first, tracker) = opened(&w);
    let open = |session: &str, at: u64| {
        let opening = opening(&w, &tracker, session);
        let id = opening.id.clone();
        let done = (w.engine()).open_seat(&uac(), opening, choice(), token(), t(at));
        assert_eq!(done, Ok(Opened::New));
        id
    };
    let listed = || {
        let sessions = w.mux.list(&ganymede()).expect("the arena answers");
        let of_seat = sessions.into_iter().filter(|s| s.spec.seat == uac());
        of_seat.map(|s| (s.id, s.running)).collect::<Vec<_>>()
    };

    // He quits the program: its tab stays, with what it showed last. No
    // change came since, so the next one runs under the same id, and takes
    // its place. Nobody forgets that id: it is the new session's.
    w.mux.end(&ganymede(), &first);
    assert_eq!(open("o-2", 1), first);
    assert_eq!(listed(), [(first.clone(), true)]);
    assert_eq!(w.mux.forgotten(), []);

    // He quits that one, too, and something happened since: the new one has
    // another id. The dead tab goes, so that two of one name never stand
    // side by side.
    w.mux.end(&ganymede(), &first);
    w.add(BeadKind::Idea, "A dark mode", None);
    let second = open("o-3", 2);
    assert_ne!(second, first);
    assert_eq!(listed(), [(second.clone(), true)]);
    assert_eq!(w.mux.forgotten(), [(ganymede(), first)]);
    // Nobody waits for the one that is gone now: it was seen ended.
    assert!(w.ledger.state().ran.into_keys().eq([second]));
}

/// What ended for another seat is not looked at, and an opening that
/// started nothing keeps the record of what ran there before.
#[test]
fn an_opening_forgets_nothing_of_another_seat_and_nothing_when_it_starts_nothing() {
    let w = world();
    let (first, tracker) = opened(&w);
    let pm: SeatAddress = parsed("pm@maykr");
    let planner = summon(w.last_change(), "r1", &pm);
    let spec = LaunchSpec::for_summon(&planner, &tracker);
    (w.mux.clone())
        .start(&ganymede(), &planner, &spec)
        .expect("start");
    w.mux.end(&ganymede(), &planner);
    w.mux.end(&ganymede(), &first);
    w.add(BeadKind::Idea, "A dark mode", None);
    let opening = opening(&w, &tracker, "o-2");
    let open = |at: u64| (w.engine()).open_seat(&uac(), opening.clone(), choice(), token(), t(at));

    w.mux.starts_nothing(&ganymede(), true);
    let failed = open(1);
    assert!(
        matches!(failed, Err(SeatError::Unknown { .. })),
        "{failed:?}"
    );
    assert_eq!(w.mux.forgotten(), []);

    w.mux.starts_nothing(&ganymede(), false);
    w.engine().tick(t(2)).expect("tick");
    assert_eq!(open(3), Ok(Opened::New));
    assert_eq!(w.mux.forgotten(), [(ganymede(), first)]);
    let ended = SessionState::Ended(Ending::Exited { code: Some(0) });
    assert_eq!(w.mux.state(&ganymede(), &planner), ended);
}

/// Only what the Slayer does brings a session before him. The daemon wakes,
/// types, reports, stops and starts beside him, and no app moves for it.
#[test]
fn no_tick_no_pump_and_no_rule_switches_to_a_session() {
    let w = world();
    for arena in [ganymede(), triton()] {
        w.mux.shows(&arena, &["laptop"]);
    }
    let (carrier, _) = opened(&w);
    let mail = mail(&w, 1);
    w.at_work(&w.one, "s-1");
    beat(&w, 3, 3);
    w.engine().brief(&mail, &session(), t(6)).expect("a brief");
    (w.engine())
        .report(&session(), Report::Done { head: None }, t(7))
        .expect("the report is taken");
    (w.engine())
        .report(&parsed("s-1"), Report::Done { head: None }, t(8))
        .expect("the report is taken");
    beat(&w, 9, 10);
    w.mux.end(&ganymede(), &carrier);
    beat(&w, 20, 3);

    assert!(w.mux.started().len() >= 2);
    assert_eq!(w.mux.stopped().len(), 1);
    assert_eq!(w.mux.switched(), []);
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
                assert_eq!(*id, opening.id);
                assert_eq!(state.seated[&uac()], kept(&opening), "after {after}");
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

/// The Slayer closes the tab of the session and does not quit its program: an
/// app keeps it for a while, with its agent at work (`hidden`).
#[test]
fn an_opened_session_closed_in_an_app_holds_its_seat_until_it_can_run_no_longer() {
    let w = world();
    let (carrier, tracker) = opened(&w);
    let again = |at: u64| {
        let opening = opening(&w, &tracker, "o-2");
        w.engine()
            .open_seat(&uac(), opening, choice(), token(), t(at))
    };
    w.mux.close_in_app(&ganymede(), &carrier);

    // No second one is opened beside it, before a tick has looked and
    // after, and no terminal of his takes the seat. He is told why.
    let refused = |done: Result<(), SeatError>| {
        let Err(SeatError::Unknown { reason }) = done else {
            panic!("nobody can tell whether the seat is free, got: {done:?}");
        };
        let says = reason.contains(&carrier.to_string()) && reason.contains("can be undone");
        assert!(says, "{reason}");
    };
    refused(again(1).map(drop));
    for second in [2, 2 + HIDDEN - 1] {
        assert_eq!(w.engine().tick(t(second)).expect("tick").crashed, []);
        refused(again(second).map(drop));
        let taken = by_hand(&w, &tracker);
        refused(w.engine().take_seat(&uac(), taken, t(second)).map(drop));
    }
    assert_eq!(w.ledger.state().seated[&uac()].id, carrier);
    assert_eq!(w.mux.started().len(), 1);

    // He undoes the close: it is the session of the seat, as it was.
    w.mux.undo_close(&ganymede(), &carrier);
    assert!(matches!(again(300), Ok(Opened::Already(open)) if open.id == carrier));

    // Closed for good, it is stopped once more, and the seat is free.
    w.mux.close_in_app(&ganymede(), &carrier);
    w.engine().tick(t(301)).expect("tick");
    w.mux.vanish(&ganymede(), &carrier);
    w.engine().tick(t(301 + HIDDEN)).expect("tick");
    assert_eq!(w.mux.told_to_stop(), [(ganymede(), carrier)]);
    assert!(w.ledger.state().seated.is_empty());
    assert_eq!(again(302 + HIDDEN), Ok(Opened::New));
    assert_eq!(w.mux.running().len(), 1);
}

/// Mail for that seat waits: nothing is typed to the program nobody sees and
/// none is started beside it, also when it has ended before the time is over,
/// for the mux tells nobody. Then the mail brings a session of the daemon's
/// own.
#[test]
fn mail_for_an_opened_session_closed_in_an_app_waits_until_that_can_run_no_longer() {
    let w = world();
    let (carrier, _) = opened(&w);
    w.mux.close_in_app(&ganymede(), &carrier);
    w.engine().tick(t(1)).expect("tick");
    let id = mail(&w, 2);

    for second in [3, 30, 60, HIDDEN] {
        if second == 60 {
            w.mux.vanish(&ganymede(), &carrier);
        }
        w.engine().pump(t(second)).expect("pump");
        w.engine().tick(t(second)).expect("tick");
        assert_eq!(w.mux.started().len(), 1, "started at second {second}");
        assert_eq!(typed(&w, &carrier), Vec::<String>::new());
    }

    for second in [1 + HIDDEN, 2 + HIDDEN, 3 + HIDDEN] {
        w.engine().tick(t(second)).expect("tick");
        w.engine().pump(t(second)).expect("pump");
    }
    assert_eq!(running(&w), std::slice::from_ref(&id));
    assert_eq!(w.mux.started().len(), 2);
    let launched = w.mux.launched(&ganymede(), &id).expect("launched");
    assert_eq!(launched.run.opened, None);
}

/// It takes no place under the cap while it is there, and none when it is
/// gone and may run on.
#[test]
fn an_opened_session_closed_in_an_app_takes_no_place_under_the_cap() {
    let mut w = world();
    w.config.cap = 1;
    let (carrier, _) = opened(&w);
    w.mux.close_in_app(&ganymede(), &carrier);

    let id = w.assign(&w.one);

    let pumped = w.engine().pump(t(2)).expect("pump");
    assert_eq!(pumped.summons, [(id, Step::Started)]);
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
    assert!(state.ending.is_empty());
    assert_eq!(running(&w), std::slice::from_ref(&again.id));
    assert_eq!(state.seated[&uac()], kept(&again));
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
