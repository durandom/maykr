//! Scenario 4: a hold stops running work. The session on a held bead is
//! told to checkpoint and stop, and stopped at the deadline. The owner
//! keeps the bead, nothing starts under the hold, and clearing it wakes
//! the owners.

use maykr_core::steering::Action;
use maykr_core::{
    Actor, BeadKind, BeadStore, BlockedOn, ChangeKind, ClaimNumber, DialogKind, ProgramStatus,
    Reaction, Report, SeatAddress, SessionEnd, WaitingOn,
};
use maykr_engine::{DEFAULT_HOLD_DEADLINE, HOLD_TEXT, NoWork, Pending, Step, WAITING_ON};
use maykr_testkit::Interference;
use maykr_testkit::mux_contract::Shown;

use super::{HOLD_DEADLINE, LEASE, World, parsed, sentinel, summon, t, triton, uac, world};

fn agent(seat: &SeatAddress) -> Actor {
    Actor::Seat {
        seat: seat.clone(),
        session: None,
    }
}

fn stop(bead: &maykr_core::BeadId) -> Reaction {
    Reaction::StopSession { bead: bead.clone() }
}

/// The bead still has the owner of the first claim, and was claimed once.
fn owner_kept(w: &World, bead: &maykr_core::BeadId) {
    let owner = w.owner(bead).expect("an owner");
    assert_eq!((owner.seat, owner.claim), (sentinel(bead), ClaimNumber(1)));
    let changes = w.changes_to(bead);
    let claimed = |(_, what): &&(Actor, ChangeKind)| matches!(what, ChangeKind::Claimed { .. });
    assert_eq!(changes.iter().filter(claimed).count(), 1);
}

/// The deadline passes: the sessions that still run are stopped, the next
/// tick finds that they ended without a report, and the pump reads that
/// while the hold is in effect.
fn stopped_at_the_deadline(w: &World) {
    let mut engine = w.engine();
    engine.tick(t(11 + HOLD_DEADLINE)).unwrap();
    engine.tick(t(12 + HOLD_DEADLINE)).unwrap();
    let pumped = engine.pump(t(13 + HOLD_DEADLINE)).unwrap();
    all_held(&pumped.summons);
    assert_eq!(w.mux.running(), []);
}

/// Every summon listed is kept under a hold: none started, none delivered.
fn all_held(summons: &[(maykr_core::SummonId, Step)]) {
    for (id, step) in summons {
        let held = matches!(step, Step::Pending(Pending::Held { .. }));
        assert!(held, "{id}: {step:?}");
    }
}

#[test]
fn the_text_and_the_deadline_have_defaults() {
    assert_eq!(HOLD_TEXT, "hold: checkpoint and stop");
    assert_eq!(DEFAULT_HOLD_DEADLINE.as_secs(), 120);
}

// A hold on a bead in work.

#[test]
fn a_hold_on_a_bead_in_work_tells_its_session_to_checkpoint_and_stop() {
    let w = world();
    let id = w.at_work(&w.two, "s-1");
    assert_eq!(w.engine().may_work(&parsed("s-1"), t(9)), Ok(()));

    w.steer(Action::Hold, &w.two);
    let held = w.last_change();
    // The check a session makes before it works refuses at once: no pump
    // has run, the daemon has not told anybody yet.
    let refused = w.engine().may_work(&parsed("s-1"), t(10));
    assert_eq!(refused, Err(NoWork::Held { by: w.two.clone() }));

    let pumped = w.engine().pump(t(11)).unwrap();

    assert_eq!(pumped.reactions, [(held, stop(&w.two))]);
    assert_eq!(pumped.summons, []);
    assert_eq!(w.mux.sent(&triton(), &id), [HOLD_TEXT]);
    // The session still runs: it has until the deadline.
    assert_eq!(w.mux.running(), [(triton(), id)]);
    let reactions = w.engine().reactions().unwrap();
    assert_eq!(reactions.len(), 1);
    assert_eq!(reactions[0].reaction, stop(&w.two));
    assert_eq!(reactions[0].reason, "The Slayer applied a hold.");
    assert_eq!(reactions[0].deadline, Some(t(11 + HOLD_DEADLINE)));
    owner_kept(&w, &w.two);
}

#[test]
fn a_session_that_still_runs_at_the_deadline_is_stopped_and_the_owner_keeps_the_bead() {
    let w = world();
    let id = w.at_work(&w.two, "s-1");
    w.steer(Action::Hold, &w.two);
    w.engine().pump(t(11)).unwrap();

    // Before the deadline it is left alone, and told only once.
    w.engine().tick(t(11 + HOLD_DEADLINE - 1)).unwrap();
    assert_eq!(w.mux.sent(&triton(), &id), [HOLD_TEXT]);
    assert_eq!(w.mux.stopped(), []);

    w.engine().tick(t(11 + HOLD_DEADLINE)).unwrap();

    assert_eq!(w.mux.stopped(), [(triton(), id.clone())]);
    assert_eq!(w.mux.running(), []);
    assert_eq!(w.engine().reactions().unwrap(), []);
    owner_kept(&w, &w.two);

    // It ended without a report. That is recorded, and under the hold
    // nobody is woken for it: not the seat, not the coordinating role.
    let ticked = w.engine().tick(t(12 + HOLD_DEADLINE)).unwrap();
    assert_eq!(ticked.crashed, [sentinel(&w.two)]);
    let crashed = ChangeKind::SessionEnded {
        seat: sentinel(&w.two),
        end: SessionEnd::Crashed,
    };
    assert_eq!(w.facts(&w.two), [crashed]);
    // The wake for the crash is kept for when the hold is cleared.
    for later in [13 + HOLD_DEADLINE, 10 * LEASE] {
        let mut engine = w.engine();
        all_held(&engine.pump(t(later)).unwrap().summons);
        let ticked = engine.tick(t(later)).unwrap();
        assert_eq!(ticked.summons.len(), 1);
        assert_eq!(ticked.summons[0].0.rule().as_str(), "r7");
        all_held(&ticked.summons);
        assert_eq!(ticked.expired, []);
    }
    assert_eq!(w.mux.started().len(), 1);
    assert_eq!(w.engine().inbox_slayer().unwrap(), []);
    owner_kept(&w, &w.two);
}

#[test]
fn a_session_that_checkpoints_and_ends_by_itself_is_not_stopped() {
    let w = world();
    let id = w.at_work(&w.two, "s-1");
    w.steer(Action::Hold, &w.two);
    w.engine().pump(t(11)).unwrap();

    // It commits what it has, reports and ends.
    let waiting = Report::Waiting {
        on: WaitingOn::Slayer,
    };
    w.engine().report(&parsed("s-1"), waiting, t(20)).unwrap();
    w.mux.end(&triton(), &id);
    let ticked = w.engine().tick(t(11 + HOLD_DEADLINE)).unwrap();

    assert_eq!(w.mux.stopped(), []);
    assert_eq!(ticked.crashed, []);
    assert_eq!(w.engine().reactions().unwrap(), []);
    assert!(w.ledger.state().intents.is_empty());
    owner_kept(&w, &w.two);
}

#[test]
fn clearing_the_hold_wakes_the_owner_under_its_old_claim() {
    let w = world();
    let id = w.at_work(&w.two, "s-1");
    w.steer(Action::Hold, &w.two);
    w.engine().pump(t(11)).unwrap();
    stopped_at_the_deadline(&w);
    assert_eq!(w.mux.running(), []);

    w.steer(Action::ClearHold, &w.two);
    let cleared = w.last_change();
    let pumped = w.engine().pump(t(500)).unwrap();

    let again = summon(cleared, "r6", &sentinel(&w.two));
    assert_eq!(pumped.summons, [(again.clone(), Step::Started)]);
    assert_ne!(again, id);
    let brief = w.engine().brief(&again, &parsed("s-2"), t(501)).unwrap();
    assert_eq!(brief.claim, Some(ClaimNumber(1)));
    assert_eq!(
        brief.reason,
        "The hold on this bead was cleared. Go on from your last checkpoint."
    );
    assert_eq!(w.engine().may_work(&parsed("s-2"), t(502)), Ok(()));
    owner_kept(&w, &w.two);
}

#[test]
fn a_hold_cleared_before_the_deadline_stops_nothing() {
    let w = world();
    let id = w.at_work(&w.two, "s-1");
    w.steer(Action::Hold, &w.two);
    w.engine().pump(t(11)).unwrap();

    w.steer(Action::ClearHold, &w.two);
    let pumped = w.engine().pump(t(20)).unwrap();
    w.engine().tick(t(11 + HOLD_DEADLINE)).unwrap();

    // The session that still runs is pointed to the summon: go on.
    assert_eq!(pumped.summons.len(), 1);
    assert_eq!(pumped.summons[0].1, Step::Delivered { to: id.clone() });
    assert_eq!(w.mux.stopped(), []);
    assert_eq!(w.mux.running(), [(triton(), id)]);
    assert_eq!(w.engine().reactions().unwrap(), []);
}

#[test]
fn a_stop_waits_while_the_arena_cannot_be_asked() {
    let w = world();
    let id = w.at_work(&w.two, "s-1");
    w.steer(Action::Hold, &w.two);
    w.mux.make_unreachable(&triton());

    w.engine().pump(t(11)).unwrap();
    w.engine().tick(t(11 + 2 * HOLD_DEADLINE)).unwrap();

    // Nothing was told and no deadline runs: the stop stands.
    let reactions = w.engine().reactions().unwrap();
    assert_eq!(reactions.len(), 1);
    assert_eq!(reactions[0].deadline, None);

    // The Arena is back: the session is told, and gets its whole time.
    w.mux.make_reachable(&triton());
    let back = 11 + 3 * HOLD_DEADLINE;
    w.engine().tick(t(back)).unwrap();
    assert_eq!(w.mux.sent(&triton(), &id), [HOLD_TEXT]);
    assert_eq!(w.mux.stopped(), []);
    w.engine().tick(t(back + HOLD_DEADLINE)).unwrap();
    assert_eq!(w.mux.stopped(), [(triton(), id)]);
}

// The hold text is typed under the rules a pointer is typed under.

/// The Slayer held the second task while its Sentinel works, and the test
/// made the session something before the daemon looks.
fn held_while(set: impl Fn(&World, &maykr_core::SummonId)) -> (World, maykr_core::SummonId) {
    let w = world();
    let id = w.at_work(&w.two, "s-1");
    set(&w, &id);
    w.steer(Action::Hold, &w.two);
    (w, id)
}

fn told(w: &World, id: &maykr_core::SummonId) -> usize {
    let sent = w.mux.sent(&triton(), id);
    sent.iter().filter(|text| *text == HOLD_TEXT).count()
}

#[test]
fn a_hold_is_typed_into_no_draft_no_dialog_and_no_blocked_or_unknown_session() {
    let blocked = |w: &World, id: &_| {
        let status = ProgramStatus::Blocked(BlockedOn::Permission);
        w.mux.report(&triton(), id, status);
    };
    let dialog = |w: &World, id: &_| {
        w.mux.report(&triton(), id, ProgramStatus::Unknown);
        w.mux
            .show(&triton(), id, Shown::Dialog(DialogKind::Unrecognized));
    };
    let draft = |w: &World, id: &_| w.mux.show(&triton(), id, Shown::Draft);
    let unknown = |w: &World, id: &_| {
        w.mux.report(&triton(), id, ProgramStatus::Unknown);
        w.mux.show(&triton(), id, Shown::Output);
    };
    type Made<'a> = &'a dyn Fn(&World, &maykr_core::SummonId);
    let states: [Made; 4] = [&blocked, &dialog, &draft, &unknown];
    for (nth, set) in states.into_iter().enumerate() {
        let (w, id) = held_while(set);

        w.engine().pump(t(11)).unwrap();
        w.engine().tick(t(12)).unwrap();
        assert_eq!(told(&w, &id), 0, "state {nth}");
        assert!(w.session_of(&sentinel(&w.two)).is_some());

        // Free again, it is told, once.
        w.mux.report(&triton(), &id, ProgramStatus::Idle);
        w.mux.show(&triton(), &id, Shown::EmptyInput);
        for second in 20..25 {
            w.engine().tick(t(second)).unwrap();
        }
        assert_eq!(told(&w, &id), 1, "state {nth}");
    }
}

#[test]
fn a_session_that_can_never_be_told_is_stopped_at_the_same_deadline() {
    let (w, id) = held_while(|w, id| w.mux.show(&triton(), id, Shown::Draft));
    w.engine().pump(t(11)).unwrap();
    let reactions = w.engine().reactions().unwrap();
    assert_eq!(reactions[0].deadline, Some(t(11 + HOLD_DEADLINE)));
    assert!(!reactions[0].told);

    // The time does not begin anew with every look.
    for second in (12..11 + HOLD_DEADLINE).step_by(10) {
        w.engine().tick(t(second)).unwrap();
        assert_eq!(w.mux.stopped(), [], "at second {second}");
    }
    w.engine().tick(t(11 + HOLD_DEADLINE)).unwrap();

    assert_eq!(w.mux.stopped(), [(triton(), id.clone())]);
    assert_eq!(told(&w, &id), 0);
    owner_kept(&w, &w.two);
}

#[test]
fn a_session_whose_screen_cannot_be_read_is_not_typed_into_and_stopped_in_time() {
    let (w, id) = held_while(|w, _| w.mux.hides_screens(&triton(), true));

    w.engine().pump(t(11)).unwrap();
    w.engine().tick(t(10 + HOLD_DEADLINE)).unwrap();
    assert_eq!(w.mux.stopped(), []);
    w.engine().tick(t(11 + HOLD_DEADLINE)).unwrap();

    assert_eq!(told(&w, &id), 0);
    assert_eq!(w.mux.stopped(), [(triton(), id)]);
    owner_kept(&w, &w.two);
}

#[test]
fn a_draft_that_appears_between_the_look_and_the_typing_is_left_alone() {
    let draft = Interference::Shows(Shown::Draft);
    let (w, id) = held_while(|w, id| w.mux.interfere(&triton(), id, draft));

    w.engine().pump(t(11)).unwrap();
    assert_eq!(told(&w, &id), 0);
    assert!(!w.engine().reactions().unwrap()[0].told);

    w.mux.show(&triton(), &id, Shown::EmptyInput);
    w.engine().tick(t(12)).unwrap();
    assert_eq!(told(&w, &id), 1);
}

#[test]
fn a_hold_text_nobody_knows_the_fate_of_is_not_typed_at_every_tick() {
    let (w, id) = held_while(|w, id| w.mux.interfere(&triton(), id, Interference::Garbles));

    w.engine().pump(t(11)).unwrap();
    for second in 12..20 {
        w.engine().tick(t(second)).unwrap();
    }

    assert_eq!(told(&w, &id), 1);
}

// A hold on the Mission above.

#[test]
fn a_hold_on_the_mission_stops_the_session_of_every_owned_bead_below() {
    let w = world();
    let first = w.at_work(&w.one, "s-1");
    let second = w.at_work(&w.two, "s-2");

    w.steer(Action::Hold, &w.mission);
    let held = w.last_change();
    for session in ["s-1", "s-2"] {
        let refused = w.engine().may_work(&parsed(session), t(10));
        let by = w.mission.clone();
        assert_eq!(refused, Err(NoWork::Held { by }));
    }
    let pumped = w.engine().pump(t(11)).unwrap();

    // The Mission has no owner; the stops are for the beads below it.
    assert_eq!(
        pumped.reactions,
        [(held, stop(&w.one)), (held, stop(&w.two))]
    );
    assert_eq!(w.mux.sent(&triton(), &first), [HOLD_TEXT]);
    assert_eq!(w.mux.sent(&triton(), &second), [HOLD_TEXT]);

    // One checkpoints and ends, the other does not.
    w.engine()
        .report(&parsed("s-1"), Report::Done { head: None }, t(20))
        .unwrap();
    w.mux.end(&triton(), &first);
    w.engine().tick(t(11 + HOLD_DEADLINE)).unwrap();

    assert_eq!(w.mux.stopped(), [(triton(), second)]);
    assert_eq!(w.mux.running(), []);
    assert_eq!(w.engine().reactions().unwrap(), []);
    owner_kept(&w, &w.one);
    owner_kept(&w, &w.two);
}

#[test]
fn clearing_the_hold_on_the_mission_wakes_the_owner_of_every_owned_bead_below() {
    let w = world();
    w.at_work(&w.one, "s-1");
    w.at_work(&w.two, "s-2");
    w.steer(Action::Hold, &w.mission);
    w.engine().pump(t(11)).unwrap();
    stopped_at_the_deadline(&w);
    assert_eq!(w.mux.running(), []);

    w.steer(Action::ClearHold, &w.mission);
    let cleared = w.last_change();
    let pumped = w.engine().pump(t(500)).unwrap();

    // One wake per owned bead, for its owner. The Mission has none.
    let one = summon(cleared, "r6", &sentinel(&w.one));
    let two = summon(cleared, "r6", &sentinel(&w.two));
    assert_eq!(
        pumped.summons,
        [(one.clone(), Step::Started), (two.clone(), Step::Started)]
    );
    assert_eq!(w.mux.started().len(), 4);
    assert_eq!(w.intent(&one).bead, w.one);
    assert_eq!(w.intent(&two).bead, w.two);
    owner_kept(&w, &w.one);
    owner_kept(&w, &w.two);
    // Read again, the change gives the same summons, not new ones.
    w.ledger.set(maykr_core::LedgerState {
        cursor: maykr_core::ChangeSeq(cleared.0 - 1),
        ..w.ledger.state()
    });
    let again = w.engine().pump(t(501)).unwrap();
    assert_eq!(again.summons, [(one, Step::Running), (two, Step::Running)]);
    let state = w.ledger.state();
    let cleared = |id: &&maykr_core::SummonId| id.rule().as_str() == "r6";
    assert_eq!(state.intents.keys().filter(cleared).count(), 2);
    assert_eq!(w.mux.started().len(), 4);
}

#[test]
fn a_bead_that_another_hold_still_covers_is_not_woken() {
    let w = world();
    w.at_work(&w.one, "s-1");
    w.at_work(&w.two, "s-2");
    w.steer(Action::Hold, &w.mission);
    w.steer(Action::Hold, &w.two);
    w.engine().pump(t(11)).unwrap();
    stopped_at_the_deadline(&w);

    w.steer(Action::ClearHold, &w.mission);
    let pumped = w.engine().pump(t(500)).unwrap();

    assert_eq!(pumped.summons.len(), 1);
    assert_eq!(pumped.summons[0].0.seat(), &sentinel(&w.one));

    // Its own hold cleared, the other is woken too.
    w.steer(Action::ClearHold, &w.two);
    let pumped = w.engine().pump(t(501)).unwrap();
    assert_eq!(pumped.summons.len(), 1);
    assert_eq!(pumped.summons[0].0.seat(), &sentinel(&w.two));
}

// A bead the Slayer moves under a hold, and out of one.

#[test]
fn a_move_under_a_hold_stops_what_is_moved_and_a_move_out_wakes_its_owner() {
    let w = world();
    let low = w.add(BeadKind::Task, "A step of it", Some(&w.two));
    let first = w.at_work(&w.two, "s-1");
    let second = w.at_work(&low, "s-2");
    let beside = w.at_work(&w.one, "s-3");
    let parked = w.add(BeadKind::Epic, "Parked", None);
    w.steer(Action::Go, &parked);
    w.steer(Action::Hold, &parked);
    w.engine().pump(t(9)).unwrap();
    let move_to = |parent: &maykr_core::BeadId, at: u64| {
        let mut store = w.store();
        (store.set_parent(&Actor::Slayer, &w.two, Some(parent), t(at))).unwrap();
        w.last_change()
    };

    let moved = move_to(&parked, 10);
    let pumped = w.engine().pump(t(11)).unwrap();
    assert_eq!(
        pumped.reactions,
        [(moved, stop(&low)), (moved, stop(&w.two))]
    );
    assert_eq!(w.mux.sent(&triton(), &first), [HOLD_TEXT]);
    assert_eq!(w.mux.sent(&triton(), &second), [HOLD_TEXT]);
    assert!(w.mux.sent(&triton(), &beside).is_empty());
    let mut engine = w.engine();
    engine.tick(t(11 + HOLD_DEADLINE)).unwrap();
    engine.tick(t(12 + HOLD_DEADLINE)).unwrap();
    all_held(&engine.pump(t(13 + HOLD_DEADLINE)).unwrap().summons);
    assert_eq!(w.mux.stopped().len(), 2);

    let back = move_to(&w.mission, 500);
    let pumped = w.engine().pump(t(501)).unwrap();
    let of = |bead| (summon(back, "r6", &sentinel(bead)), Step::Started);
    assert_eq!(pumped.summons, [of(&low), of(&w.two)]);
    owner_kept(&w, &w.two);
    owner_kept(&w, &low);
}

// A hold that arrives while no session runs.

#[test]
fn under_a_hold_that_came_while_no_session_ran_nothing_starts_until_it_is_cleared() {
    let w = world();
    let seat = sentinel(&w.two);
    let id = w.at_work(&w.two, "s-1");
    let waiting = Report::Waiting {
        on: WaitingOn::Seat { seat: uac() },
    };
    w.engine().report(&parsed("s-1"), waiting, t(5)).unwrap();
    w.mux.end(&triton(), &id);
    w.engine().tick(t(6)).unwrap();

    w.steer(Action::Hold, &w.two);
    let pumped = w.engine().pump(t(11)).unwrap();

    // There is nobody to tell and nothing to stop.
    assert_eq!(pumped.reactions.len(), 1);
    assert_eq!(w.engine().reactions().unwrap(), []);
    assert_eq!(w.mux.sent(&triton(), &id), Vec::<String>::new());

    // What would wake the seat wakes nobody now: mail, the Slayer
    // assigning it again, a comment by the Slayer.
    let mut engine = w.engine();
    let mail = engine
        .post(
            &agent(&uac()),
            &seat,
            Some(&w.two),
            "Go on with the new API.",
            t(12),
        )
        .unwrap();
    let store = engine.store_mut();
    store.assign(&Actor::Slayer, &w.two, &seat, t(13)).unwrap();
    store
        .comment(&Actor::Slayer, &w.two, Some(&seat), "Any news?", t(14))
        .unwrap();
    // The two comments are kept under the hold; the assignment of a bead
    // that has its owner asks for nothing.
    for later in [15, 15 + HOLD_DEADLINE, 10 * LEASE] {
        all_held(&engine.pump(t(later)).unwrap().summons);
        let ticked = engine.tick(t(later)).unwrap();
        assert_eq!(ticked.summons.len(), 2);
        all_held(&ticked.summons);
        assert_eq!(ticked.expired, []);
    }
    assert_eq!(w.mux.started().len(), 1);
    assert_eq!(w.mux.running(), []);
    owner_kept(&w, &w.two);

    // Cleared: the owner is woken, and what came meanwhile is in its mail.
    w.steer(Action::ClearHold, &w.two);
    let cleared = w.last_change();
    let pumped = engine.pump(t(10 * LEASE + 1)).unwrap();
    let again = summon(cleared, "r6", &seat);
    assert_eq!(pumped.summons, [(again.clone(), Step::Started)]);
    let brief = engine
        .brief(&again, &parsed("s-2"), t(10 * LEASE + 2))
        .unwrap();
    let got: Vec<_> = brief.mail.iter().map(|mail| mail.id).collect();
    assert_eq!(got.len(), 2);
    assert_eq!(got[0], mail);
    assert_eq!(brief.claim, Some(ClaimNumber(1)));
    assert!(
        !w.store
            .show(&w.two)
            .unwrap()
            .metadata
            .contains_key(WAITING_ON)
    );
    owner_kept(&w, &w.two);
}

// A start that was saved before the hold.

#[test]
fn a_start_saved_as_an_intent_before_the_hold_does_not_start_under_it() {
    let w = world();
    // The Arena is off the network: the summon is saved and not started.
    w.mux.make_unreachable(&triton());
    let id = w.assign(&w.two);
    let pumped = w.engine().pump(t(1)).unwrap();
    assert!(matches!(pumped.summons[0].1, Step::Unknown { .. }));
    assert!(w.ledger.state().intents.contains_key(&id));

    w.steer(Action::Hold, &w.mission);
    w.mux.make_reachable(&triton());
    w.engine().pump(t(2)).unwrap();

    let held = Step::Pending(Pending::Held {
        by: w.mission.clone(),
    });
    for later in [3, 300, 10 * LEASE] {
        let ticked = w.engine().tick(t(later)).unwrap();
        assert_eq!(ticked.summons, [(id.clone(), held.clone())]);
    }
    assert_eq!(w.mux.started(), []);
    assert_eq!(w.owner(&w.two), None);

    // It was not dropped: cleared, it starts.
    w.steer(Action::ClearHold, &w.mission);
    w.engine().pump(t(10 * LEASE + 1)).unwrap();
    let ticked = w.engine().tick(t(10 * LEASE + 2)).unwrap();
    assert_eq!(ticked.summons, [(id.clone(), Step::Started)]);
    assert_eq!(w.mux.started(), [(triton(), id)]);
}

#[test]
fn a_session_that_died_before_its_brief_is_not_started_again_under_a_hold() {
    let w = world();
    let id = w.assign(&w.two);
    w.engine().pump(t(1)).unwrap();
    // Started, and dead before it fetched its brief. Then the hold.
    w.mux.end(&triton(), &id);
    w.steer(Action::Hold, &w.two);
    w.engine().pump(t(2)).unwrap();

    let ticked = w.engine().tick(t(3)).unwrap();

    let held = Step::Pending(Pending::Held { by: w.two.clone() });
    assert_eq!(ticked.summons, [(id.clone(), held)]);
    assert_eq!(w.mux.started().len(), 1);

    w.steer(Action::ClearHold, &w.two);
    w.engine().pump(t(4)).unwrap();
    assert_eq!(
        w.engine().tick(t(5)).unwrap().summons,
        [(id, Step::Started)]
    );
}

#[test]
fn a_hold_label_from_an_agent_stops_nothing() {
    let w = world();
    let id = w.at_work(&w.two, "s-1");
    // The write guard refuses the label; nothing reaches the changes.
    let mut engine = w.engine();
    let store = engine.store_mut();
    let refused = store.add_label(&agent(&uac()), &w.mission, "steer:hold", t(10));
    assert!(refused.is_err());

    let pumped = w.engine().pump(t(11)).unwrap();

    assert_eq!(pumped.reactions, []);
    assert_eq!(w.mux.sent(&triton(), &id), Vec::<String>::new());
    assert_eq!(w.engine().may_work(&parsed("s-1"), t(12)), Ok(()));
}
