//! The life of a session: it reports done, waiting or gave up, or it ends
//! without a word, which is a crash. The seat keeps the bead either way.

use maykr_core::rule::SeatScope;
use maykr_core::{
    Actor, BeadStore, ChangeKind, ClaimNumber, CommitId, InboxKind, Reaction, Report, SeatAddress,
    SessionEnd, SessionId, WaitingOn,
};
use maykr_engine::{EngineError, InboxItem, NoWork, Pumped, RoleConfig, Step, WAITING_ON};
use maykr_testkit::Crash;

use super::{World, ganymede, parsed, sentinel, summon, t, triton, uac, world};

const HEAD: &str = "0123456789abcdef0123456789abcdef01234567";

fn s1() -> SessionId {
    parsed("s-1")
}

fn done() -> Report {
    Report::Done { head: None }
}

fn ended(seat: &SeatAddress, report: Report) -> ChangeKind {
    ChangeKind::SessionEnded {
        seat: seat.clone(),
        end: SessionEnd::Reported { report },
    }
}

fn crashed(seat: &SeatAddress) -> ChangeKind {
    ChangeKind::SessionEnded {
        seat: seat.clone(),
        end: SessionEnd::Crashed,
    }
}

// The report.

#[test]
fn a_report_is_recorded_as_a_fact_on_the_bead_and_finishes_the_summon() {
    let w = world();
    let id = w.at_work(&w.one, "s-1");

    let reported = w.engine().report(&s1(), done(), t(9)).unwrap();

    assert_eq!(reported.seat, sentinel(&w.one));
    assert_eq!(reported.recorded_on, Some(w.one.clone()));
    // The fact is the daemon's, stamped with the time of the report.
    assert_eq!(w.facts(&w.one), [ended(&sentinel(&w.one), done())]);
    let changes = w.store.changes_since(maykr_core::ChangeSeq(0)).unwrap();
    let fact = changes.last().unwrap();
    assert_eq!((&fact.actor, fact.at), (&Actor::Daemon, t(9)));
    // The summon is finished: nothing is left in the ledger.
    let state = w.ledger.state();
    assert!(!state.intents.contains_key(&id));
    assert!(state.facts.is_empty());
}

#[test]
fn done_with_a_head_and_gave_up_release_nothing() {
    for report in [
        Report::Done {
            head: Some(parsed(HEAD)),
        },
        Report::GaveUp {
            reason: "The acceptance contradicts itself.".to_owned(),
        },
    ] {
        let w = world();
        w.at_work(&w.one, "s-1");

        w.engine().report(&s1(), report.clone(), t(9)).unwrap();

        let owner = w.owner(&w.one).expect("the seat keeps the bead");
        assert_eq!(owner.seat, sentinel(&w.one), "{report:?}");
        assert_eq!(owner.claim, ClaimNumber(1), "{report:?}");
        assert_eq!(w.facts(&w.one), [ended(&sentinel(&w.one), report)]);
        // Nothing was written to the bead but the fact.
        assert!(
            !w.store
                .show(&w.one)
                .unwrap()
                .metadata
                .contains_key(WAITING_ON)
        );
    }
}

#[test]
fn done_with_a_head_lets_the_gate_rule_react() {
    let w = world();
    w.at_work(&w.one, "s-1");
    let head: CommitId = parsed(HEAD);
    let report = Report::Done {
        head: Some(head.clone()),
    };
    w.engine().report(&s1(), report, t(9)).unwrap();

    let pumped = w.engine().pump(t(10)).unwrap();

    let gate = Reaction::RunGate {
        bead: w.one.clone(),
        head,
    };
    assert_eq!(pumped.reactions, [(w.last_change(), gate.clone())]);
    assert_eq!(pumped.summons, []);
    // The engine does not run the gate yet: the reaction waits in the ledger.
    let held: Vec<Reaction> = w
        .engine()
        .reactions()
        .unwrap()
        .into_iter()
        .map(|r| r.reaction)
        .collect();
    assert_eq!(held, [gate]);
}

#[test]
fn waiting_keeps_the_owner_and_says_on_the_bead_what_it_waits_on() {
    let cases = |w: &World| {
        [
            (
                WaitingOn::Bead {
                    bead: w.two.clone(),
                },
                w.two.to_string(),
            ),
            (WaitingOn::Seat { seat: uac() }, "uac@maykr".to_owned()),
            (WaitingOn::Slayer, "slayer".to_owned()),
        ]
    };
    for case in 0..3 {
        let w = world();
        w.at_work(&w.one, "s-1");
        let (on, text) = cases(&w)[case].clone();
        let report = Report::Waiting { on };

        w.engine().report(&s1(), report.clone(), t(9)).unwrap();

        let bead = w.store.show(&w.one).unwrap();
        assert_eq!(bead.metadata.get(WAITING_ON), Some(&text));
        assert_eq!(bead.owner.unwrap().seat, sentinel(&w.one));
        // The seat says what it waits on; the daemon records the fact.
        let seat = Actor::Seat {
            seat: sentinel(&w.one),
            session: Some(s1()),
        };
        let changes = w.changes_to(&w.one);
        let (wrote, _) = &changes[changes.len() - 2];
        assert_eq!(wrote, &seat);
        assert_eq!(
            changes.last().unwrap(),
            &(Actor::Daemon, ended(&sentinel(&w.one), report))
        );
    }
}

#[test]
fn the_brief_of_the_next_session_ends_the_waiting() {
    let w = world();
    let first = w.at_work(&w.one, "s-1");
    let report = Report::Waiting {
        on: WaitingOn::Slayer,
    };
    w.engine().report(&s1(), report, t(9)).unwrap();
    w.mux.end(&triton(), &first);
    // The Slayer comments on the bead: its owner is woken.
    w.store()
        .comment(&Actor::Slayer, &w.one, None, "Take the second way.", t(10))
        .unwrap();
    let second = summon(w.last_change(), "r2", &sentinel(&w.one));
    w.engine().pump(t(11)).unwrap();

    let brief = w.engine().brief(&second, &parsed("s-2"), t(12)).unwrap();

    assert_eq!(brief.claim, Some(ClaimNumber(1)), "the same claim");
    assert!(
        !w.store
            .show(&w.one)
            .unwrap()
            .metadata
            .contains_key(WAITING_ON)
    );
}

#[test]
fn a_session_the_ledger_knows_no_receipt_of_has_nothing_to_report() {
    let w = world();
    let id = w.assign(&w.one);
    w.engine().pump(t(1)).unwrap();

    // It runs, and it has not fetched its brief.
    let refused = w.engine().report(&s1(), done(), t(2)).unwrap_err();

    assert_eq!(refused, EngineError::NoSession { session: s1() });
    assert_eq!(w.facts(&w.one), []);
    assert!(w.ledger.state().intents.contains_key(&id));
}

#[test]
fn a_report_made_twice_is_taken_once() {
    let w = world();
    w.at_work(&w.one, "s-1");
    w.engine().report(&s1(), done(), t(9)).unwrap();

    let again = w.engine().report(&s1(), done(), t(10)).unwrap_err();

    assert_eq!(again, EngineError::NoSession { session: s1() });
    assert_eq!(w.facts(&w.one), [ended(&sentinel(&w.one), done())]);
}

#[test]
fn a_session_that_reported_and_then_ended_is_no_crash() {
    let w = world();
    let id = w.at_work(&w.one, "s-1");
    let waiting = Report::Waiting {
        on: WaitingOn::Slayer,
    };
    w.engine().report(&s1(), waiting.clone(), t(9)).unwrap();
    w.mux.end(&triton(), &id);

    let ticked = w.engine().tick(t(10)).unwrap();

    assert_eq!(ticked.crashed, []);
    assert_eq!(w.facts(&w.one), [ended(&sentinel(&w.one), waiting)]);
    assert_eq!(w.engine().pump(t(11)).unwrap().summons, []);
    assert_eq!(w.mux.started().len(), 1);
}

#[test]
fn work_that_was_given_up_brings_the_coordinating_role_whose_own_report_wakes_nobody() {
    let w = world();
    w.tracker();
    w.catch_up();
    w.at_work(&w.one, "s-1");
    let gave_up = Report::GaveUp {
        reason: "The test host is gone.".to_owned(),
    };
    w.engine().report(&s1(), gave_up, t(3)).unwrap();
    w.exit(&sentinel(&w.one));

    let told = summon(w.last_change(), "gave-up", &uac());
    let pumped = w.engine().pump(t(4)).unwrap();

    assert_eq!(pumped.summons, [(told.clone(), Step::Started)]);
    let brief = w.engine().brief(&told, &parsed("s-2"), t(5)).unwrap();
    assert_eq!(brief.bead, w.one);

    // It has seen what there is to see. Its report lies on the tracker, and
    // nobody is started again for that.
    w.engine().report(&parsed("s-2"), done(), t(6)).unwrap();
    w.exit(&uac());
    for second in 7..12 {
        assert_eq!(w.engine().pump(t(second)).unwrap().summons, []);
        assert_eq!(w.engine().tick(t(second)).unwrap().summons, []);
    }
    assert_eq!(w.mux.started().len(), 2);
}

#[test]
fn the_report_of_a_seat_without_a_bead_goes_on_the_tracker_bead() {
    let w = world();
    let tracker = w.tracker();
    let id = w.go_on_a_new_epic("One more Mission");
    w.engine().pump(t(1)).unwrap();
    let epic = w.intent_bead(&id);
    w.engine().brief(&id, &s1(), t(2)).unwrap();

    let reported = w.engine().report(&s1(), done(), t(3)).unwrap();

    // The coordinating role owns no bead; what its session did is not
    // recorded on a bead that may have an owner to wake.
    assert_eq!(reported.recorded_on, Some(tracker.clone()));
    assert_eq!(w.facts(&tracker), [ended(&uac(), done())]);
    assert_eq!(w.facts(&epic), []);
    assert!(w.ledger.state().intents.is_empty());
}

#[test]
fn without_a_tracker_bead_the_report_of_such_a_seat_is_taken_and_not_recorded() {
    let w = world();
    let id = w.go_on_a_new_epic("One more Mission");
    w.engine().pump(t(1)).unwrap();
    w.engine().brief(&id, &s1(), t(2)).unwrap();
    let before = w.last_change();

    let reported = w.engine().report(&s1(), done(), t(3)).unwrap();

    assert_eq!(reported.recorded_on, None);
    assert_eq!(w.last_change(), before);
    assert!(w.ledger.state().intents.is_empty());
}

#[test]
fn a_seat_that_waits_without_owning_a_bead_writes_nothing_on_a_bead() {
    let w = world();
    let tracker = w.tracker();
    let id = w.go_on_a_new_epic("One more Mission");
    w.engine().pump(t(1)).unwrap();
    w.engine().brief(&id, &s1(), t(2)).unwrap();
    let report = Report::Waiting {
        on: WaitingOn::Slayer,
    };

    w.engine().report(&s1(), report.clone(), t(3)).unwrap();

    assert_eq!(
        w.changes_to(&tracker)[1..],
        [(Actor::Daemon, ended(&uac(), report))]
    );
}

#[test]
fn a_report_cut_short_by_a_crash_of_the_daemon_is_recorded_once() {
    let waiting = Report::Waiting {
        on: WaitingOn::Seat { seat: uac() },
    };
    // What the seat says on the bead, the save that takes the report, the
    // fact, the save that takes the fact out of the ledger.
    let w = world();
    w.at_work(&w.one, "s-1");
    let before = w.crash.effects();
    w.engine().report(&s1(), waiting.clone(), t(9)).unwrap();
    let points = w.crash.effects() - before;
    assert_eq!(points, 4);

    for point in 1..=points {
        let w = world();
        let id = w.at_work(&w.one, "s-1");
        w.crash.after(point);
        let died = Crash::catch(|| w.engine().report(&s1(), waiting.clone(), t(9)));
        assert!(died.is_err(), "crash after side effect {point}");

        // The session got no answer and reports again, to the next daemon.
        let again = w.engine().report(&s1(), waiting.clone(), t(10));
        match again {
            Ok(_) | Err(EngineError::NoSession { .. }) => {}
            other => panic!("crash after side effect {point}: {other:?}"),
        }
        w.mux.end(&triton(), &id);
        let ticked = w.engine().tick(t(11)).unwrap();

        // One report, one fact, and no crash made of it.
        assert_eq!(ticked.crashed, [], "crash after side effect {point}");
        let facts = w.facts(&w.one);
        assert_eq!(
            facts,
            [ended(&sentinel(&w.one), waiting.clone())],
            "crash after side effect {point}"
        );
        let state = w.ledger.state();
        assert!(state.intents.is_empty() && state.facts.is_empty());
        assert_eq!(w.owner(&w.one).unwrap().claim, ClaimNumber(1));
    }
}

// The crash: a session that ends without a report.

#[test]
fn a_session_that_ends_without_a_report_has_crashed() {
    let w = world();
    let id = w.at_work(&w.one, "s-1");
    let seat = sentinel(&w.one);
    w.mux.end(&triton(), &id);

    let ticked = w.engine().tick(t(9)).unwrap();

    assert_eq!(ticked.crashed, std::slice::from_ref(&seat));
    assert_eq!(
        w.changes_to(&w.one).last().unwrap(),
        &(Actor::Daemon, crashed(&sentinel(&w.one)))
    );
    assert!(w.ledger.state().intents.is_empty());
    // The seat keeps the bead, and the rule wakes the same seat again.
    assert_eq!(w.owner(&w.one).unwrap().seat, seat);
    let again = summon(w.last_change(), "r7", &seat);
    let pumped = w.engine().pump(t(10)).unwrap();
    assert_eq!(pumped.summons, [(again.clone(), Step::Started)]);
    assert_eq!(w.mux.running(), [(triton(), again)]);

    // Found once: the next ticks record nothing more.
    let facts = w.facts(&w.one).len();
    assert_eq!(w.engine().tick(t(11)).unwrap().crashed, []);
    assert_eq!(w.facts(&w.one).len(), facts);
}

/// Scenario 5a: the session dies three times in a row.
#[test]
fn three_crashes_in_a_row_give_two_restarts_then_the_coordinating_role() {
    let w = world();
    let seat = sentinel(&w.one);
    let mut running = w.at_work(&w.one, "s-1");
    let mut woken = Vec::new();

    for (round, session) in ["s-2", "s-3", "s-4"].into_iter().enumerate() {
        let second = 10 * (round as u64 + 1);
        // The session process dies. Only the mux knows.
        w.mux.end(&triton(), &running);
        let mut engine = w.engine();
        let ticked = engine.tick(t(second)).unwrap();
        assert_eq!(ticked.crashed, std::slice::from_ref(&seat));
        let pumped = engine.pump(t(second + 1)).unwrap();
        assert_eq!(pumped.summons.len(), 1, "round {round}");
        let (id, step) = pumped.summons[0].clone();
        assert_eq!(step, Step::Started);
        woken.push(id.seat().clone());
        if id.seat() != &seat {
            break;
        }
        // The same seat again: a new session, the same claim.
        let brief = engine.brief(&id, &parsed(session), t(second + 2)).unwrap();
        assert_eq!(brief.claim, Some(ClaimNumber(1)));
        assert!(brief.reason.contains("ended without a report"));
        running = id;
    }

    // Two restarts of the seat, then the coordinating role hears of it.
    assert_eq!(woken, [seat.clone(), seat.clone(), uac()]);
    assert_eq!(
        w.facts(&w.one),
        [
            crashed(&sentinel(&w.one)),
            crashed(&sentinel(&w.one)),
            crashed(&sentinel(&w.one))
        ]
    );
    assert_eq!(w.ledger.state().attempts[&w.one][&parsed("r7")], 3);
    // Three sessions for the seat, one after the other, and one for the
    // coordinating role. Nothing else runs.
    let started: Vec<_> = w
        .mux
        .started()
        .into_iter()
        .map(|(arena, _)| arena)
        .collect();
    assert_eq!(started, [triton(), triton(), triton(), ganymede()]);
    assert_eq!(w.mux.running().len(), 1);
    // Never a second owner: one claim, by the seat, to this day.
    let claimed = |(_, what): &(Actor, ChangeKind)| matches!(what, ChangeKind::Claimed { .. });
    assert_eq!(
        w.changes_to(&w.one).iter().filter(|c| claimed(c)).count(),
        1
    );
    let owner = w.owner(&w.one).unwrap();
    assert_eq!((owner.seat, owner.claim), (seat, ClaimNumber(1)));
    // And it stays quiet.
    assert_eq!(w.engine().tick(t(100)).unwrap().crashed, []);
    assert_eq!(w.engine().pump(t(101)).unwrap().summons, []);
}

#[test]
fn a_session_nobody_can_ask_about_has_not_crashed() {
    let w = world();
    let id = w.at_work(&w.one, "s-1");
    w.mux.end(&triton(), &id);
    w.mux.make_unreachable(&triton());

    let ticked = w.engine().tick(t(9)).unwrap();

    // Unknown stops: no fact, no restart, the summon stays as it is.
    assert_eq!(ticked.crashed, []);
    assert_eq!(w.facts(&w.one), []);
    assert!(w.ledger.state().intents.contains_key(&id));

    w.mux.make_reachable(&triton());
    assert_eq!(w.engine().tick(t(10)).unwrap().crashed, [sentinel(&w.one)]);
}

#[test]
fn a_new_session_in_the_seat_shows_that_the_one_before_crashed() {
    let w = world();
    let first = w.at_work(&w.one, "s-1");
    // The session dies, and before any tick the Slayer comments: the pump
    // finds no session for the seat and starts one.
    w.mux.end(&triton(), &first);
    w.store()
        .comment(&Actor::Slayer, &w.one, None, "One more thing.", t(6))
        .unwrap();
    let second = summon(w.last_change(), "r2", &sentinel(&w.one));
    w.engine().pump(t(7)).unwrap();

    w.engine().brief(&second, &parsed("s-2"), t(8)).unwrap();

    // The first session never reported and its seat has a new session.
    assert_eq!(w.facts(&w.one), [crashed(&sentinel(&w.one))]);
    let state = w.ledger.state();
    assert!(!state.intents.contains_key(&first));
    assert_eq!(w.intent(&second).receipt.unwrap().session, parsed("s-2"));
    // The tick finds nothing more to record, and the new session reports.
    assert_eq!(w.engine().tick(t(9)).unwrap().crashed, []);
    w.engine().report(&parsed("s-2"), done(), t(10)).unwrap();
    assert_eq!(
        w.facts(&w.one),
        [crashed(&sentinel(&w.one)), ended(&sentinel(&w.one), done())]
    );
}

#[test]
fn the_crash_of_a_seat_without_a_bead_is_recorded_on_the_tracker_bead() {
    let w = world();
    let tracker = w.tracker();
    let id = w.go_on_a_new_epic("One more Mission");
    w.engine().pump(t(1)).unwrap();
    let epic = w.intent_bead(&id);
    w.engine().brief(&id, &s1(), t(2)).unwrap();
    w.mux.end(&ganymede(), &id);

    let ticked = w.engine().tick(t(3)).unwrap();

    assert_eq!(ticked.crashed, [uac()]);
    assert_eq!(w.facts(&tracker), [crashed(&uac())]);
    assert_eq!(w.facts(&epic), []);
    // The rule for a seat without a bead wakes the same seat again.
    let again = summon(w.last_change(), "r7-seat", &uac());
    let pumped = w.engine().pump(t(4)).unwrap();
    assert_eq!(pumped.summons, [(again.clone(), Step::Started)]);
    let brief = w.engine().brief(&again, &parsed("s-2"), t(5)).unwrap();
    assert_eq!(brief.bead, tracker);
    assert!(brief.reason.contains("ended without a report"));
}

/// The coordinating role is at work as `session`, then its process dies
/// and the daemon finds that out. Gives what the next pump did.
fn the_coordinating_role_dies(w: &World, id: &maykr_core::SummonId, second: u64) -> Pumped {
    w.mux.end(&ganymede(), id);
    let mut engine = w.engine();
    assert_eq!(engine.tick(t(second)).unwrap().crashed, [uac()]);
    engine.pump(t(second + 1)).unwrap()
}

#[test]
fn a_seat_without_a_bead_that_crashes_is_started_again_twice_then_the_slayer_hears_of_it() {
    let w = world();
    let tracker = w.tracker();
    let mut running = w.coordinating("s-1");

    for (round, session) in ["s-2", "s-3"].into_iter().enumerate() {
        let second = 10 * (round as u64 + 1);
        let pumped = the_coordinating_role_dies(&w, &running, second);
        assert_eq!(pumped.summons.len(), 1, "round {round}");
        let (id, step) = pumped.summons[0].clone();
        assert_eq!((id.rule().as_str(), id.seat()), ("r7-seat", &uac()));
        assert_eq!(step, Step::Started);
        w.engine()
            .brief(&id, &parsed(session), t(second + 2))
            .unwrap();
        running = id;
    }

    // The third crash in a row starts nothing: the Slayer gets a notice.
    let pumped = the_coordinating_role_dies(&w, &running, 30);
    assert_eq!(pumped.summons, []);
    let text = format!("Rule r7-seat reached its bound of 2 attempts on {tracker}.");
    let notice = InboxItem::Note {
        bead: tracker.clone(),
        kind: InboxKind::Notice,
        text,
    };
    assert_eq!(w.engine().inbox_slayer().unwrap(), [notice]);
    assert_eq!(w.mux.started().len(), 3);
    assert_eq!(w.mux.running(), []);
    assert_eq!(w.facts(&tracker).len(), 3);
}

#[test]
fn a_report_starts_the_count_of_crashes_anew() {
    let w = world();
    let tracker = w.tracker();
    let mut running = w.coordinating("s-1");
    for (round, session) in ["s-2", "s-3"].into_iter().enumerate() {
        let second = 10 * (round as u64 + 1);
        let pumped = the_coordinating_role_dies(&w, &running, second);
        let (id, _) = pumped.summons[0].clone();
        w.engine()
            .brief(&id, &parsed(session), t(second + 2))
            .unwrap();
        running = id;
    }
    assert_eq!(w.ledger.state().attempts[&tracker][&parsed("r7-seat")], 2);

    // This one ends well: the chain of crashes is broken.
    w.engine().report(&parsed("s-3"), done(), t(30)).unwrap();
    w.mux.end(&ganymede(), &running);
    w.engine().pump(t(31)).unwrap();
    let attempts = w.ledger.state().attempts;
    let counted = attempts
        .get(&tracker)
        .and_then(|a| a.get(&parsed("r7-seat")));
    assert_eq!(counted, None);

    // The next crash is a first one again.
    let next = w.go_on_a_new_epic("And another");
    w.engine().pump(t(40)).unwrap();
    w.engine().brief(&next, &parsed("s-4"), t(41)).unwrap();
    let pumped = the_coordinating_role_dies(&w, &next, 50);
    assert_eq!(pumped.summons.len(), 1);
    assert_eq!(pumped.summons[0].0.rule().as_str(), "r7-seat");
    assert_eq!(pumped.summons[0].1, Step::Started);
    assert_eq!(w.engine().inbox_slayer().unwrap(), []);
}

#[test]
fn a_report_of_the_owner_starts_the_count_of_its_crashes_anew() {
    let w = world();
    let seat = sentinel(&w.one);
    let first = w.at_work(&w.one, "s-1");
    w.mux.end(&triton(), &first);
    w.engine().tick(t(10)).unwrap();
    let pumped = w.engine().pump(t(11)).unwrap();
    let (second, _) = pumped.summons[0].clone();
    w.engine().brief(&second, &parsed("s-2"), t(12)).unwrap();
    assert_eq!(w.ledger.state().attempts[&w.one][&parsed("r7")], 1);

    let waiting = Report::Waiting {
        on: WaitingOn::Slayer,
    };
    w.engine().report(&parsed("s-2"), waiting, t(13)).unwrap();
    w.mux.end(&triton(), &second);
    w.engine().pump(t(14)).unwrap();

    let attempts = w.ledger.state().attempts;
    assert_eq!(
        attempts.get(&w.one).and_then(|a| a.get(&parsed("r7"))),
        None
    );
    assert_eq!(w.owner(&w.one).unwrap().seat, seat);
}

#[test]
fn a_summon_that_was_refused_is_finished_when_its_session_has_ended() {
    let w = world();
    let id = w.assign(&w.one);
    w.engine().pump(t(1)).unwrap();
    let other = parsed("sentinel@maykr/bead-3");
    w.store()
        .claim(&Actor::Daemon, &w.one, &other, t(600), t(2))
        .unwrap();
    w.engine().brief(&id, &s1(), t(3)).unwrap_err();

    // While the session still runs, the refusal is kept for it.
    w.engine().tick(t(4)).unwrap();
    assert!(w.intent(&id).refused.is_some());

    w.mux.end(&triton(), &id);
    let ticked = w.engine().tick(t(5)).unwrap();

    assert_eq!(ticked.crashed, [], "it never worked, so it did not crash");
    assert!(w.ledger.state().intents.is_empty());
    assert_eq!(w.facts(&w.one), []);
}

// Where the ownership ends: the bead is closed, or it is handed on.

/// A second role with a seat per bead that claims: a seat a bead can be
/// handed to.
fn with_medic() -> (World, SeatAddress) {
    let mut w = world();
    let role = RoleConfig {
        arena: triton(),
        scope: SeatScope::Bead,
        claims: true,
        model: Default::default(),
        tiers: None,
    };
    w.config.roles.insert(parsed("medic"), role);
    let medic = parsed(&format!("medic@maykr/{}", w.one));
    (w, medic)
}

fn agent(seat: &SeatAddress) -> Actor {
    Actor::Seat {
        seat: seat.clone(),
        session: None,
    }
}

#[test]
fn closing_the_bead_ends_the_ownership() {
    let w = world();
    w.at_work(&w.one, "s-1");
    let gave_up = Report::GaveUp {
        reason: "I cannot reproduce it.".to_owned(),
    };
    w.engine().report(&s1(), gave_up, t(3)).unwrap();
    assert!(w.owner(&w.one).is_some(), "the report released nothing");

    w.store().close(&Actor::Slayer, &w.one, t(4)).unwrap();

    assert_eq!(w.owner(&w.one), None);
}

#[test]
fn the_coordinating_role_hands_an_owned_bead_to_another_seat() {
    for by in [agent(&uac()), Actor::Slayer] {
        let (w, medic) = with_medic();
        w.at_work(&w.one, "s-1");
        let gave_up = Report::GaveUp {
            reason: "I cannot reproduce it.".to_owned(),
        };
        w.engine().report(&s1(), gave_up, t(3)).unwrap();
        assert_eq!(w.owner(&w.one).unwrap().seat, sentinel(&w.one));

        w.store().assign(&by, &w.one, &medic, t(4)).unwrap();
        let id = summon(w.last_change(), "r4-assign", &medic);
        let pumped = w.engine().pump(t(5)).unwrap();

        // The claim of the old owner is released by the daemon, and the
        // rule for an assignment wakes the new seat: the bead is free.
        assert!(
            pumped.summons.contains(&(id.clone(), Step::Started)),
            "{by}"
        );
        let changes = w.changes_to(&w.one);
        assert!(changes.contains(&(Actor::Daemon, ChangeKind::Released)));
        let brief = w.engine().brief(&id, &parsed("s-2"), t(6)).unwrap();
        // A new owner, under a higher claim number.
        assert_eq!(brief.claim, Some(ClaimNumber(2)));
        let owner = w.owner(&w.one).unwrap();
        assert_eq!((owner.seat, owner.claim), (medic, ClaimNumber(2)));
    }
}

#[test]
fn a_session_of_the_seat_that_lost_the_bead_can_neither_work_nor_have_its_head_gated() {
    let (w, medic) = with_medic();
    let tracker = w.tracker();
    w.catch_up();
    let old = w.at_work(&w.one, "s-1");
    // The old owner is still at work when the bead is handed on.
    w.store()
        .assign(&agent(&uac()), &w.one, &medic, t(4))
        .unwrap();
    let id = summon(w.last_change(), "r4-assign", &medic);
    w.engine().pump(t(5)).unwrap();
    w.engine().brief(&id, &parsed("s-2"), t(6)).unwrap();

    let refused = w.engine().may_work(&s1(), t(7)).unwrap_err();
    assert_eq!(
        refused,
        NoWork::NotOwner {
            bead: w.one.clone(),
            owner: Some(medic.clone())
        }
    );

    // Its report is taken, and not recorded on the bead it lost: no rule
    // reacts to a head from an old owner.
    let head = Report::Done {
        head: Some(parsed(HEAD)),
    };
    let reported = w.engine().report(&s1(), head.clone(), t(8)).unwrap();
    assert_eq!(reported.recorded_on, Some(tracker.clone()));
    assert_eq!(w.facts(&w.one), []);
    assert_eq!(w.facts(&tracker), [ended(&sentinel(&w.one), head)]);
    assert_eq!(w.engine().pump(t(9)).unwrap().reactions, []);
    // One owner at a time, the whole way.
    assert_eq!(w.owner(&w.one).unwrap().seat, medic);
    assert!(w.mux.running().contains(&(triton(), old)));
}

#[test]
fn an_assignment_by_any_other_agent_takes_the_bead_from_nobody() {
    let (w, medic) = with_medic();
    w.at_work(&w.one, "s-1");
    let other = sentinel(&w.two);

    w.store()
        .assign(&agent(&other), &w.one, &medic, t(4))
        .unwrap();
    let pumped = w.engine().pump(t(5)).unwrap();

    // The bead has its owner, so the rule for an assignment wakes nobody.
    assert_eq!(pumped.summons, []);
    let owner = w.owner(&w.one).unwrap();
    assert_eq!(
        (owner.seat, owner.claim),
        (sentinel(&w.one), ClaimNumber(1))
    );
}

#[test]
fn an_assignment_that_was_overtaken_releases_nothing() {
    let (w, medic) = with_medic();
    w.at_work(&w.one, "s-1");
    // Handed on and handed back before the daemon reads either change.
    let mut store = w.store();
    store.assign(&agent(&uac()), &w.one, &medic, t(4)).unwrap();
    let back = sentinel(&w.one);
    store.assign(&agent(&uac()), &w.one, &back, t(4)).unwrap();

    let pumped = w.engine().pump(t(5)).unwrap();

    assert_eq!(pumped.summons, []);
    assert_eq!(w.owner(&w.one).unwrap().claim, ClaimNumber(1));
}

#[test]
fn a_release_the_daemon_died_right_after_is_not_made_twice() {
    let (w, medic) = with_medic();
    w.at_work(&w.one, "s-1");
    w.store()
        .assign(&agent(&uac()), &w.one, &medic, t(4))
        .unwrap();
    let id = summon(w.last_change(), "r4-assign", &medic);
    // The release is the first side effect of this pump.
    w.crash.after(1);
    assert!(Crash::catch(|| w.engine().pump(t(5))).is_err());
    assert_eq!(w.owner(&w.one), None);

    let pumped = w.engine().pump(t(6)).unwrap();

    assert_eq!(pumped.summons, [(id, Step::Started)]);
    let released = |(_, what): &(Actor, ChangeKind)| *what == ChangeKind::Released;
    assert_eq!(
        w.changes_to(&w.one).iter().filter(|c| released(c)).count(),
        1
    );
}
