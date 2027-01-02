//! Waits end. An owner that reported what it waits for is woken when that is
//! closed, once, and a wait that could never end is refused. Work that was
//! assigned before its go starts with the go.

use maykr_core::steering::{ANSWER, Action, DEFAULT_NARROW_LABEL, STEER_GO, key};
use maykr_core::{
    Actor, BeadError, BeadId, BeadKind, BeadStore, BeadUpdate, ChangeKind, ClaimNumber, Fact,
    FactIntent, InboxKind, Report, SeatAddress, SessionId, SummonId, WaitingOn,
};
use maykr_engine::{EngineError, NoSeat, REPLY_TO, Step, WAITING_ON};
use maykr_testkit::Crash;

use super::{
    World, beat, dismissed_for_good, notices, parsed, sentinel, summon, t, the_notice, uac, world,
};

fn s1() -> SessionId {
    parsed("s-1")
}

/// How often it was recorded on a bead that it waits for nothing any more.
fn ready(w: &World, bead: &BeadId) -> usize {
    let facts = w.facts(bead).into_iter();
    facts
        .filter(|what| *what == ChangeKind::BecameReady)
        .count()
}

fn on_bead(bead: &BeadId) -> WaitingOn {
    WaitingOn::Bead { bead: bead.clone() }
}

fn on_seat(seat: SeatAddress) -> WaitingOn {
    WaitingOn::Seat { seat }
}

/// The Sentinel of `one` reports at second 5 that it waits, and ends.
fn waits_on(w: &World, on: WaitingOn) {
    w.at_work(&w.one, "s-1");
    let report = Report::Waiting { on };
    w.engine().report(&s1(), report, t(5)).unwrap();
    w.exit(&sentinel(&w.one));
    beat(w, 6, 2);
}

/// The Slayer closes a bead at second 10 and the daemon reads it at once.
fn closes(w: &World, bead: &BeadId) {
    w.store().close(&Actor::Slayer, bead, t(10)).unwrap();
    w.engine().pump(t(11)).unwrap();
}

/// The owner of `one` is woken once, and its brief ends the wait.
fn goes_on(w: &World) {
    assert_eq!(ready(w, &w.one), 1);
    let wake = summon(w.last_change(), "wait-over", &sentinel(&w.one));
    let pumped = w.engine().pump(t(12)).unwrap();
    assert_eq!(pumped.summons, [(wake.clone(), Step::Started)]);
    let brief = w.engine().brief(&wake, &parsed("s-2"), t(13)).unwrap();
    assert_eq!((&brief.bead, brief.claim), (&w.one, Some(ClaimNumber(1))));
    let held = w.store.show(&w.one).unwrap();
    assert!(!held.metadata.contains_key(WAITING_ON));
    beat(w, 14, 5);
    assert_eq!(ready(w, &w.one), 1);
    assert_eq!(w.mux.started().len(), 2);
}

#[test]
fn an_owner_is_woken_once_when_the_bead_it_waits_for_closes() {
    let w = world();
    waits_on(&w, on_bead(&w.two));
    assert_eq!(ready(&w, &w.one), 0);

    closes(&w, &w.two);

    goes_on(&w);
}

#[test]
fn an_owner_that_waits_for_a_seat_is_woken_when_the_bead_of_that_seat_closes() {
    let w = world();
    waits_on(&w, on_seat(sentinel(&w.two)));

    closes(&w, &w.two);

    goes_on(&w);
}

#[test]
fn another_bead_that_closes_ends_no_wait() {
    let w = world();
    let other = w.add(BeadKind::Task, "Something else", Some(&w.mission));
    waits_on(&w, on_bead(&w.two));

    closes(&w, &other);
    beat(&w, 12, 3);

    assert_eq!(ready(&w, &w.one), 0);
    assert_eq!(w.mux.started().len(), 1);
}

#[test]
fn a_daemon_killed_after_any_side_effect_wakes_the_waiting_owner_once() {
    let mut points = 0;
    for point in 1.. {
        let w = world();
        waits_on(&w, on_bead(&w.two));
        w.store().close(&Actor::Slayer, &w.two, t(10)).unwrap();
        w.crash.after(point);
        let died = Crash::catch(|| beat(&w, 11, 3)).is_err();
        w.crash.disarm();
        beat(&w, 14, 3);
        assert_eq!(ready(&w, &w.one), 1, "killed after {point}");
        assert_eq!(w.mux.started().len(), 2, "killed after {point}");
        if !died {
            break;
        }
        points = point;
    }
    // The save with the fact, the fact, the save that takes it out, the
    // save of the wake, that of the start, the start.
    assert!(points >= 6, "{points} side effects");
}

#[test]
fn an_owner_that_works_is_not_woken_when_a_bead_its_own_depends_on_closes() {
    let w = world();
    w.at_work(&w.one, "s-1");
    // It is found out while the work is under way, and it goes on without.
    (w.store())
        .add_dependency(&Actor::Slayer, &w.one, &w.two, t(3))
        .unwrap();

    closes(&w, &w.two);
    beat(&w, 12, 3);

    assert_eq!(ready(&w, &w.one), 0);
    assert!(w.ledger.state().intents.len() == 1, "its own summon only");
}

#[test]
fn an_answer_wakes_who_asked_once() {
    let w = world();
    let seat = sentinel(&w.one);
    w.at_work(&w.one, "s-1");
    let decision = asks(&w, &seat);
    let waiting = Report::Waiting {
        on: on_bead(&decision),
    };
    w.engine().report(&s1(), waiting, t(4)).unwrap();
    w.exit(&seat);
    beat(&w, 5, 2);

    (w.engine())
        .answer(&decision, Some("New"), None, &Actor::Slayer, t(10))
        .unwrap();
    beat(&w, 11, 4);

    let intents = w.ledger.state().intents;
    let rules: Vec<&str> = intents.keys().map(|id| id.rule().as_str()).collect();
    assert_eq!(rules, ["r5"]);
    assert_eq!(ready(&w, &w.one), 0);
    assert_eq!(w.mux.started().len(), 2);
}

#[test]
fn a_dismissed_question_wakes_nobody_not_even_who_waits_for_it() {
    let w = world();
    let seat = sentinel(&w.one);
    w.at_work(&w.one, "s-1");
    let decision = asks(&w, &seat);
    let waiting = Report::Waiting {
        on: on_bead(&decision),
    };
    w.engine().report(&s1(), waiting, t(4)).unwrap();
    w.exit(&seat);

    (w.engine())
        .dismiss(&decision, &Actor::Slayer, t(10))
        .unwrap();
    beat(&w, 11, 4);

    assert_eq!(ready(&w, &w.one), 0);
    assert_eq!(w.mux.started().len(), 1);
}

/// The Sentinel of `one` asks the Slayer, at second 3.
fn asks(w: &World, seat: &SeatAddress) -> BeadId {
    let options = ["Old".to_owned(), "New".to_owned()];
    (w.engine())
        .ask(seat, &w.one, "Old API or new?", &options, None, t(3))
        .unwrap()
}

// The Slayer answers before who asked has reported. Both are requests to one
// daemon, and nothing puts the report first.

/// The Sentinel of `one` works as `s-1` and has asked. The Slayer answers at
/// second 4: the session still runs and has not reported.
fn answered_at_work(w: &World) -> BeadId {
    w.at_work(&w.one, "s-1");
    let decision = asks(w, &sentinel(&w.one));
    (w.engine())
        .answer(&decision, Some("New"), None, &Actor::Slayer, t(4))
        .unwrap();
    decision
}

/// The summon the ledger holds for an answer.
fn for_the_answer(w: &World) -> SummonId {
    let intents = w.ledger.state().intents;
    let mut answers = intents.into_keys().filter(|id| id.rule().as_str() == "r5");
    answers.next().expect("a summon for the answer")
}

fn is_closed(bead: &BeadId) -> EngineError {
    EngineError::Store(BeadError::Closed { id: bead.clone() })
}

#[test]
fn a_wait_for_a_question_answered_a_moment_before_is_taken_and_the_answer_ends_it() {
    // The daemon has not read the answer when the report comes. Or it has,
    // and the summon for it waits behind the session that still runs.
    for read in [false, true] {
        let w = world();
        let seat = sentinel(&w.one);
        let decision = answered_at_work(&w);
        if read {
            beat(&w, 5, 1);
        }
        let waiting = Report::Waiting {
            on: on_bead(&decision),
        };

        let taken = w.engine().report(&s1(), waiting, t(6));

        assert!(taken.is_ok(), "read: {read}, {taken:?}");
        w.exit(&seat);
        beat(&w, 7, 3);
        // As when the answer comes after the report: one session more, and
        // its brief ends the wait.
        assert_eq!(w.mux.started().len(), 2, "read: {read}");
        let wake = for_the_answer(&w);
        let brief = w.engine().brief(&wake, &parsed("s-2"), t(10)).unwrap();
        assert_eq!(brief.bead, decision);
        let held = w.store.show(&w.one).unwrap();
        assert!(!held.metadata.contains_key(WAITING_ON));
        assert_eq!(w.ledger.state().intents.len(), 1, "read: {read}");
        assert_eq!(ready(&w, &w.one), 0);
    }
}

#[test]
fn a_wait_for_a_question_whose_answer_its_seat_has_fetched_is_refused() {
    let w = world();
    let seat = sentinel(&w.one);
    let decision = answered_at_work(&w);
    beat(&w, 5, 1);
    let wake = for_the_answer(&w);
    w.engine().brief(&wake, &s1(), t(6)).unwrap();
    let post = |to: &SeatAddress, about: &BeadId, at: u64| {
        let (slayer, about) = (Actor::Slayer, Some(about));
        (w.engine())
            .post(&slayer, to, about, "See this.", t(at))
            .unwrap();
    };
    // Nothing else stands for an answer on its way. Not what waits for
    // another seat about that decision, nor what waits for this seat about
    // another bead.
    post(&uac(), &decision, 6);
    post(&seat, &w.one, 6);
    w.engine().pump(t(7)).unwrap();
    // Nor what the daemon has yet to read: the answer to another question
    // of the seat, and another change to that decision.
    let options = ["Yes".to_owned(), "No".to_owned()];
    let other = (w.engine())
        .ask(&seat, &w.one, "With tests?", &options, None, t(7))
        .unwrap();
    (w.engine())
        .answer(&other, Some("Yes"), None, &Actor::Slayer, t(7))
        .unwrap();
    post(&uac(), &decision, 7);
    let waiting = Report::Waiting {
        on: on_bead(&decision),
    };

    let refused = w.engine().report(&s1(), waiting, t(8));

    assert_eq!(refused, Err(is_closed(&decision)));
}

#[test]
fn a_wait_for_what_closed_a_moment_before_and_answers_nobody_who_waits_is_refused() {
    let waiting = |bead: &BeadId| Report::Waiting { on: on_bead(bead) };

    // The Slayer dismissed the question: nothing wakes who asked. A post
    // about it that waits for the seat is no answer.
    let w = world();
    let seat = sentinel(&w.one);
    w.at_work(&w.one, "s-1");
    let decision = asks(&w, &seat);
    let slayer = Actor::Slayer;
    w.engine().dismiss(&decision, &slayer, t(4)).unwrap();
    (w.engine())
        .post(&slayer, &seat, Some(&decision), "Not now.", t(4))
        .unwrap();
    w.engine().pump(t(5)).unwrap();
    let refused = w.engine().report(&s1(), waiting(&decision), t(6));
    assert_eq!(refused, Err(is_closed(&decision)));

    // Another seat asked the question: the answer wakes that one.
    let w = world();
    w.at_work(&w.one, "s-1");
    let decision = asks(&w, &uac());
    (w.engine())
        .answer(&decision, Some("New"), None, &slayer, t(4))
        .unwrap();
    let refused = w.engine().report(&s1(), waiting(&decision), t(5));
    assert_eq!(refused, Err(is_closed(&decision)));

    // Work closed: it is done, and nothing is on its way to who would wait,
    // whatever entries a hand put on the bead. Only a decision is answered.
    let w = world();
    w.at_work(&w.one, "s-1");
    let entries = BeadUpdate::new()
        .set_metadata(REPLY_TO, sentinel(&w.one).to_string())
        .set_metadata(ANSWER, "New");
    w.store().update(&slayer, &w.two, entries, t(4)).unwrap();
    w.store().close(&slayer, &w.two, t(4)).unwrap();
    let refused = w.engine().report(&s1(), waiting(&w.two), t(5));
    assert_eq!(refused, Err(is_closed(&w.two)));
}

// What is no wait at all.

#[test]
fn a_wait_for_its_own_a_closed_or_an_unknown_bead_is_refused_and_the_session_goes_on() {
    let w = world();
    let closed = w.add(BeadKind::Task, "Done long ago", Some(&w.mission));
    w.store().close(&Actor::Slayer, &closed, t(0)).unwrap();
    let unknown: BeadId = parsed("no-such-bead");
    let own = sentinel(&w.one);
    w.at_work(&w.one, "s-1");
    let on_itself = || EngineError::WaitsForItself { seat: own.clone() };
    let is_closed = || EngineError::Store(BeadError::Closed { id: closed.clone() });
    let not_found = BeadError::NotFound {
        id: unknown.clone(),
    };
    let no_seat = |seat: &SeatAddress, why| EngineError::NoSuchSeat {
        seat: seat.clone(),
        why,
    };
    let nobody = NoSeat::NoSuchBead {
        bead: unknown.clone(),
    };
    let ghost: SeatAddress = parsed("ghost@maykr");
    let cases = [
        (on_bead(&w.one), on_itself()),
        (on_seat(own.clone()), on_itself()),
        (on_bead(&closed), is_closed()),
        (on_seat(sentinel(&closed)), is_closed()),
        (on_bead(&unknown), EngineError::Store(not_found)),
        (
            on_seat(sentinel(&unknown)),
            no_seat(&sentinel(&unknown), nobody),
        ),
        (on_seat(ghost.clone()), no_seat(&ghost, NoSeat::UnknownRole)),
    ];
    let before = (w.last_change(), w.ledger.state());

    for (on, why) in cases {
        let report = Report::Waiting { on };
        let refused = w.engine().report(&s1(), report.clone(), t(9));
        assert_eq!(refused, Err(why), "{report:?}");
    }

    // Nothing was written, and the session works on and reports later.
    assert_eq!((w.last_change(), w.ledger.state()), before);
    assert_eq!(w.engine().may_work(&s1(), t(9)), Ok(()));
    let waiting = Report::Waiting {
        on: on_bead(&w.two),
    };
    assert!(w.engine().report(&s1(), waiting, t(10)).is_ok());
}

// Waiting for the Slayer.

#[test]
fn who_waits_for_the_slayer_and_asked_nothing_is_told_in_the_inbox() {
    let w = world();
    let seat = sentinel(&w.one);

    waits_on(&w, WaitingOn::Slayer);

    let post = format!(
        "`maykr post {seat} \"<what it shall do>\" --about {}`",
        w.one
    );
    the_notice(&w, &w.one, &["waits for the Slayer", &post]);
    // At the report, and not again as long as it waits.
    dismissed_for_good(&w, &w.one, 20);
    assert_eq!(w.mux.started().len(), 1);

    // What the notice names wakes the seat, and the wait is over.
    (w.engine())
        .post(
            &Actor::Slayer,
            &seat,
            Some(&w.one),
            "Take the old API.",
            t(9000),
        )
        .unwrap();
    beat(&w, 9001, 1);
    let briefs = w.fetch(&mut w.engine(), &seat, t(9002));
    assert_eq!(briefs[0].mail[0].text, "Take the old API.");
    let held = w.store.show(&w.one).unwrap();
    assert!(!held.metadata.contains_key(WAITING_ON));
}

#[test]
fn a_seat_without_a_bead_that_waits_for_the_slayer_is_told_of_on_the_tracker() {
    let w = world();
    let tracker = w.tracker();
    w.coordinating("s-1");
    let waiting = Report::Waiting {
        on: WaitingOn::Slayer,
    };

    w.engine().report(&s1(), waiting, t(5)).unwrap();
    beat(&w, 6, 2);

    the_notice(&w, &tracker, &["uac@maykr", "waits for the Slayer"]);
}

#[test]
fn who_has_something_in_the_inbox_and_waits_for_the_slayer_is_not_told_of() {
    // A question it asked.
    let w = world();
    w.at_work(&w.one, "s-1");
    asks(&w, &sentinel(&w.one));
    let waiting = || Report::Waiting {
        on: WaitingOn::Slayer,
    };
    w.engine().report(&s1(), waiting(), t(5)).unwrap();
    beat(&w, 6, 2);
    assert_eq!(notices(&w), []);

    // A note it left, on whatever bead: it begins with its address.
    let w = world();
    w.at_work(&w.one, "s-1");
    let note = format!("{}: The test host is down.", sentinel(&w.one));
    (w.engine())
        .notify(&w.mission, InboxKind::Notice, &note, t(4))
        .unwrap();
    w.engine().report(&s1(), waiting(), t(5)).unwrap();
    beat(&w, 6, 2);
    assert_eq!(notices(&w), [(w.mission.clone(), note)]);
}

#[test]
fn who_stops_on_a_hold_and_waits_for_the_slayer_is_not_told_of() {
    let w = world();
    w.at_work(&w.one, "s-1");
    w.steer(Action::Hold, &w.mission);
    beat(&w, 3, 1);

    let waiting = Report::Waiting {
        on: WaitingOn::Slayer,
    };
    w.engine().report(&s1(), waiting, t(5)).unwrap();
    beat(&w, 6, 3);

    // The Slayer made it stop and knows.
    assert_eq!(notices(&w), []);
}

#[test]
fn the_question_of_another_seat_does_not_speak_for_who_waits() {
    let w = world();
    let options = ["Yes".to_owned(), "No".to_owned()];
    (w.engine())
        .ask(&uac(), &w.one, "Go on with it?", &options, None, t(0))
        .unwrap();

    waits_on(&w, WaitingOn::Slayer);

    the_notice(&w, &w.one, &["waits for the Slayer"]);
}

#[test]
fn a_bead_that_waited_for_two_is_ready_once_when_both_close_together() {
    let w = world();
    let third = w.add(BeadKind::Task, "Release it", Some(&w.mission));
    w.assign(&third);
    let mut store = w.store();
    for on in [&w.one, &w.two] {
        (store.add_dependency(&Actor::Slayer, &third, on, t(1))).unwrap();
    }
    // The daemon reads both closes at once.
    for on in [&w.one, &w.two] {
        store.close(&Actor::Slayer, on, t(2)).unwrap();
    }
    beat(&w, 3, 3);
    assert_eq!(ready(&w, &third), 1);
    assert_eq!(started(&w), [sentinel(&third)]);
}

#[test]
fn every_bead_that_waited_for_the_one_that_closes_is_ready() {
    let w = world();
    let third = w.add(BeadKind::Task, "Release it", Some(&w.mission));
    let mut store = w.store();
    for bead in [&w.two, &third] {
        w.assign(bead);
        (store.add_dependency(&Actor::Slayer, bead, &w.one, t(1))).unwrap();
    }
    store.close(&Actor::Slayer, &w.one, t(2)).unwrap();
    beat(&w, 3, 3);
    assert_eq!((ready(&w, &w.two), ready(&w, &third)), (1, 1));
    assert_eq!(started(&w), [sentinel(&w.two), sentinel(&third)]);
}

// The go that comes after the assignment.

/// An epic without a go, with one task below it that is assigned.
fn assigned_without_go(w: &World) -> (BeadId, BeadId) {
    let epic = w.add(BeadKind::Epic, "One more part", None);
    let task = w.add(BeadKind::Task, "Its first task", Some(&epic));
    w.assign(&task);
    w.engine().pump(t(1)).unwrap();
    assert_eq!(w.mux.started(), []);
    (epic, task)
}

/// The seats a session was started for, in the order of their starts.
fn started(w: &World) -> Vec<SeatAddress> {
    let started = w.mux.started().into_iter();
    started.map(|(_, id)| id.seat().clone()).collect()
}

#[test]
fn a_go_starts_the_work_that_was_assigned_before_it() {
    let w = world();
    let (epic, task) = assigned_without_go(&w);
    let unassigned = w.add(BeadKind::Task, "Its second task", Some(&epic));
    let waits = w.add(BeadKind::Task, "Its third task", Some(&epic));
    w.assign(&waits);
    (w.store())
        .add_dependency(&Actor::Slayer, &waits, &task, t(1))
        .unwrap();

    w.steer(Action::Go, &epic);
    beat(&w, 2, 4);

    // The coordinating role hears of the go, as before, and the Sentinel of
    // the one task that can start is started.
    assert_eq!(started(&w), [uac(), sentinel(&task)]);
    assert_eq!(ready(&w, &task), 1);
    assert_eq!((ready(&w, &unassigned), ready(&w, &waits)), (0, 0));
    let briefs = w.fetch(&mut w.engine(), &sentinel(&task), t(6));
    let [brief] = &briefs[..] else {
        panic!("not one brief: {briefs:?}");
    };
    assert_eq!((&brief.bead, brief.claim), (&task, Some(ClaimNumber(1))));
    let true_of_a_go = "This bead is assigned to your seat and can start now. \
                        Claim it and do the work.";
    assert_eq!(brief.reason, true_of_a_go);

    // Its go taken back and given again starts nothing a second time.
    w.steer(Action::ClearGo, &epic);
    w.steer(Action::Go, &epic);
    beat(&w, 7, 3);
    assert_eq!(ready(&w, &task), 1);
}

#[test]
fn a_move_by_the_slayer_under_a_go_starts_the_work_that_was_assigned() {
    let w = world();
    let (epic, task) = assigned_without_go(&w);
    let other = w.add(BeadKind::Epic, "A part without a go", None);
    beat(&w, 1, 2);
    assert_eq!(started(&w), []);

    let move_to = |parent: &BeadId, at: u64| {
        let mut store = w.store();
        (store.set_parent(&Actor::Slayer, &epic, Some(parent), t(at))).unwrap();
    };
    // Below a bead without a go it is no news.
    move_to(&other, 3);
    beat(&w, 4, 2);
    assert_eq!((started(&w), ready(&w, &task)), (Vec::new(), 0));

    move_to(&w.mission, 6);
    beat(&w, 7, 3);
    assert_eq!(started(&w), [sentinel(&task)]);
    assert_eq!(ready(&w, &task), 1);
}

#[test]
fn a_go_makes_ready_neither_what_is_no_work_nor_what_is_closed() {
    let w = world();
    let (epic, task) = assigned_without_go(&w);
    let idea = w.add(BeadKind::Idea, "A thought for later", Some(&epic));
    w.assign(&idea);
    let done = w.add(BeadKind::Task, "Done by hand", Some(&epic));
    w.assign(&done);
    w.store().close(&Actor::Slayer, &done, t(1)).unwrap();
    w.engine().pump(t(1)).unwrap();

    w.steer(Action::Go, &epic);
    beat(&w, 2, 4);

    assert_eq!((ready(&w, &idea), ready(&w, &done)), (0, 0));
    assert_eq!(started(&w), [uac(), sentinel(&task)]);
}

#[test]
fn a_go_given_anew_after_a_change_starts_what_was_assigned_meanwhile() {
    let w = world();
    let epic = w.add(BeadKind::Epic, "One more part", None);
    let task = w.add(BeadKind::Task, "Its first task", Some(&epic));
    w.steer(Action::Go, &epic);
    beat(&w, 1, 1);
    // The Slayer words the epic anew: the go is void until it is given for
    // the new text. The label stays on the bead all the while.
    let update = BeadUpdate::new().description("With the new API.");
    (w.store())
        .update(&Actor::Slayer, &epic, update, t(2))
        .unwrap();
    w.assign(&task);
    beat(&w, 2, 2);
    assert_eq!(started(&w), [uac()]);

    w.steer(Action::Go, &epic);
    beat(&w, 4, 3);

    assert_eq!(started(&w), [uac(), sentinel(&task)]);
    assert_eq!(ready(&w, &task), 1);
}

#[test]
fn a_go_that_is_read_with_what_came_after_it_starts_the_work_too() {
    let w = world();
    let (epic, task) = assigned_without_go(&w);
    let second = w.add(BeadKind::Task, "Its second task", Some(&epic));
    w.steer(Action::Go, &epic);
    w.assign(&second);
    beat(&w, 2, 3);
    // The second was assigned after the go, and that starts it.
    assert_eq!((ready(&w, &task), ready(&w, &second)), (1, 0));
    let started = started(&w);
    assert!(started.contains(&sentinel(&task)) && started.contains(&sentinel(&second)));
}

#[test]
fn a_go_puts_down_no_second_fact_beside_one_that_is_not_recorded_yet() {
    let w = world();
    let (epic, task) = assigned_without_go(&w);
    // What it waited for closed, and the daemon had no time to write it down.
    let mut state = w.ledger.state();
    state.facts.push(FactIntent {
        bead: task.clone(),
        fact: Fact::BecameReady,
        at: t(1),
        after: state.cursor,
    });
    w.ledger.set(state);
    w.steer(Action::Go, &epic);
    beat(&w, 2, 3);
    assert_eq!(ready(&w, &task), 1);
}

#[test]
fn a_go_that_is_taken_back_before_the_daemon_looks_starts_nothing() {
    let w = world();
    let (epic, task) = assigned_without_go(&w);
    w.steer(Action::Go, &epic);
    w.steer(Action::ClearGo, &epic);
    beat(&w, 2, 3);
    assert_eq!(ready(&w, &task), 0);
    assert_eq!(started(&w), []);
}

/// The Sentinel of the first task gave its work back: the bead has no owner
/// and is still assigned to the seat. The go on the Mission covers it.
fn given_back(w: &World) {
    w.at_work(&w.one, "s-1");
    (w.store())
        .release(&Actor::Slayer, &w.one, ClaimNumber(1), t(3))
        .unwrap();
    let gave_up = Report::GaveUp {
        reason: "The test host is gone.".to_owned(),
    };
    w.engine().report(&s1(), gave_up, t(3)).unwrap();
    w.exit(&sentinel(&w.one));
    beat(w, 4, 2);
    assert_eq!(ready(w, &w.one), 0);
}

#[test]
fn a_go_that_is_taken_back_starts_nothing_though_another_covers_the_work() {
    let w = world();
    w.steer(Action::Go, &w.one);
    given_back(&w);
    w.steer(Action::ClearGo, &w.one);
    beat(&w, 6, 3);
    assert_eq!(ready(&w, &w.one), 0);
}

/// An epic whose go is narrow: it covers the epic as it was, and not the
/// task that was added below it and assigned since.
fn assigned_beside_a_narrow_go(w: &World) -> (BeadId, BeadId) {
    let epic = w.add(BeadKind::Epic, "One more part", None);
    (w.store())
        .add_label(&Actor::Slayer, &epic, DEFAULT_NARROW_LABEL, t(0))
        .unwrap();
    w.steer(Action::Go, &epic);
    let task = w.add(BeadKind::Task, "Its first task", Some(&epic));
    w.assign(&task);
    beat(w, 1, 2);
    assert_eq!(started(w), [uac()]);
    (epic, task)
}

#[test]
fn a_narrow_go_given_anew_starts_what_it_covers_now() {
    let w = world();
    let (epic, task) = assigned_beside_a_narrow_go(&w);

    w.steer(Action::Go, &epic);
    beat(&w, 4, 3);

    assert_eq!(ready(&w, &task), 1);
    assert_eq!(started(&w), [uac(), sentinel(&task)]);
}

#[test]
fn a_narrow_go_that_is_given_for_all_below_starts_what_was_assigned_meanwhile() {
    let w = world();
    let (epic, task) = assigned_beside_a_narrow_go(&w);

    // The Slayer takes the narrowing off and says go again. The label of the
    // go stays, and only the list of what it covered leaves the bead.
    (w.store())
        .remove_label(&Actor::Slayer, &epic, DEFAULT_NARROW_LABEL, t(3))
        .unwrap();
    w.steer(Action::Go, &epic);
    beat(&w, 4, 3);

    assert_eq!(ready(&w, &task), 1);
    assert_eq!(started(&w), [uac(), sentinel(&task)]);
}

#[test]
fn a_narrow_go_that_is_taken_back_starts_nothing_though_another_covers_the_work() {
    let w = world();
    (w.store())
        .add_label(&Actor::Slayer, &w.one, DEFAULT_NARROW_LABEL, t(0))
        .unwrap();
    w.steer(Action::Go, &w.one);
    given_back(&w);
    // Its list of what it covered leaves the bead here too, with its label.
    w.steer(Action::ClearGo, &w.one);
    beat(&w, 6, 3);
    assert_eq!(ready(&w, &w.one), 0);
}

#[test]
fn a_narrow_go_that_an_agent_widens_starts_nothing() {
    // It went around the daemon and took the list away.
    let w = world();
    let (epic, task) = assigned_beside_a_narrow_go(&w);
    let agent = Actor::Seat {
        seat: uac(),
        session: None,
    };
    let record = BeadUpdate::new().remove_metadata(key::GO_COVERS);
    w.store().update(&agent, &epic, record, t(3)).unwrap();
    beat(&w, 4, 3);
    assert_eq!(ready(&w, &task), 0);
    assert_eq!(started(&w), [uac()]);
}

#[test]
fn another_entry_the_slayer_takes_off_a_bead_with_a_go_is_no_go() {
    let w = world();
    given_back(&w);
    let mut store = w.store();
    let note = BeadUpdate::new().set_metadata("note", "Ask who owns the old API.");
    (store.update(&Actor::Slayer, &w.mission, note, t(6))).unwrap();
    let gone = BeadUpdate::new().remove_metadata("note");
    (store.update(&Actor::Slayer, &w.mission, gone, t(7))).unwrap();
    beat(&w, 8, 3);
    assert_eq!(ready(&w, &w.one), 0);
}

#[test]
fn another_word_of_the_slayer_is_no_go_and_starts_nothing() {
    let w = world();
    given_back(&w);
    let update = BeadUpdate::new().title("Add the workspace first");
    (w.store())
        .update(&Actor::Slayer, &w.one, update, t(6))
        .unwrap();
    beat(&w, 6, 3);
    assert_eq!(ready(&w, &w.one), 0);
}

#[test]
fn a_go_by_an_agent_starts_nothing() {
    // It went around the daemon and wrote what the Slayer would have.
    let w = world();
    let (epic, task) = assigned_without_go(&w);
    let agent = Actor::Seat {
        seat: uac(),
        session: None,
    };
    let mut store = w.store();
    let held = store.show(&epic).unwrap();
    let record = BeadUpdate::new()
        .set_metadata("steer:go.kind", held.kind.as_str())
        .set_metadata("steer:go.title", held.title)
        .set_metadata("steer:go.description", held.description)
        .set_metadata("steer:go.acceptance", held.acceptance);
    store.update(&agent, &epic, record, t(2)).unwrap();
    store.add_label(&agent, &epic, STEER_GO, t(2)).unwrap();
    beat(&w, 2, 3);
    assert_eq!(ready(&w, &task), 0);
    assert_eq!(started(&w), []);
}

#[test]
fn a_ready_fact_that_an_agent_wrote_does_not_stand_for_the_one_of_the_go() {
    // It went around the daemon and wrote what the daemon would have, right
    // behind the go. That wakes nobody, and the go starts the work all the same.
    let w = world();
    let (epic, task) = assigned_without_go(&w);
    w.steer(Action::Go, &epic);
    let agent = Actor::Seat {
        seat: uac(),
        session: None,
    };
    (w.store())
        .record_fact(&agent, &task, Fact::BecameReady, t(2))
        .unwrap();
    beat(&w, 2, 3);
    assert_eq!(ready(&w, &task), 1);
    assert_eq!(started(&w), [uac(), sentinel(&task)]);
}

#[test]
fn another_fact_of_the_daemon_behind_the_go_does_not_stand_for_the_ready_fact() {
    let w = world();
    let (epic, task) = assigned_without_go(&w);
    w.steer(Action::Go, &epic);
    (w.store())
        .record_fact(&Actor::Daemon, &task, Fact::TimerFired, t(2))
        .unwrap();
    beat(&w, 2, 3);
    assert_eq!(ready(&w, &task), 1);
    assert!(started(&w).contains(&sentinel(&task)), "{:?}", started(&w));
}

#[test]
fn an_owner_whose_wait_ended_without_a_go_is_woken_by_the_next_go() {
    let w = world();
    waits_on(&w, on_bead(&w.two));
    w.steer(Action::ClearGo, &w.mission);
    closes(&w, &w.two);
    beat(&w, 12, 3);
    assert_eq!(w.mux.started().len(), 1, "without a go nobody goes on");

    w.steer(Action::Go, &w.mission);
    beat(&w, 20, 3);

    assert_eq!(started(&w), [sentinel(&w.one), uac(), sentinel(&w.one)]);
    let briefs = w.fetch(&mut w.engine(), &sentinel(&w.one), t(23));
    let reason = "What you waited for on this bead is closed. Go on from your last checkpoint.";
    assert_eq!(briefs[0].reason, reason);
    beat(&w, 24, 3);
    assert_eq!(w.mux.started().len(), 3);
}

#[test]
fn a_go_wakes_no_owner_that_still_waits() {
    let waits: [fn(&World) -> WaitingOn; 3] = [
        |w| on_bead(&w.two),
        |_| on_seat(uac()),
        |_| WaitingOn::Slayer,
    ];
    for on in waits {
        let w = world();
        waits_on(&w, on(&w));
        w.steer(Action::ClearGo, &w.mission);
        beat(&w, 10, 1);

        w.steer(Action::Go, &w.mission);
        beat(&w, 20, 3);

        assert_eq!(started(&w), [sentinel(&w.one), uac()], "{:?}", on(&w));
        assert_eq!(ready(&w, &w.one), 0);
    }
}

#[test]
fn a_go_wakes_no_owner_whose_question_was_dismissed() {
    let w = world();
    let seat = sentinel(&w.one);
    w.at_work(&w.one, "s-1");
    let decision = asks(&w, &seat);
    let waiting = Report::Waiting {
        on: on_bead(&decision),
    };
    w.engine().report(&s1(), waiting, t(4)).unwrap();
    w.exit(&seat);
    (w.engine())
        .dismiss(&decision, &Actor::Slayer, t(10))
        .unwrap();
    beat(&w, 11, 4);

    // The question is closed, and that ends no wait: not with a go either.
    w.steer(Action::ClearGo, &w.mission);
    w.steer(Action::Go, &w.mission);
    beat(&w, 20, 3);

    assert_eq!(ready(&w, &w.one), 0);
    assert_eq!(started(&w), [seat, uac()]);
}

#[test]
fn a_go_wakes_no_owner_that_waits_for_nothing() {
    let w = world();
    w.at_work(&w.one, "s-1");
    let gave_up = Report::GaveUp {
        reason: "The test host is gone.".to_owned(),
    };
    w.engine().report(&s1(), gave_up, t(3)).unwrap();
    w.exit(&sentinel(&w.one));
    beat(&w, 4, 2);
    w.steer(Action::Go, &w.one);
    beat(&w, 6, 3);
    assert_eq!(ready(&w, &w.one), 0);
}

#[test]
fn a_seat_that_is_woken_anyway_is_not_woken_by_the_go_a_second_time() {
    // The coordinating role: the go itself wakes it.
    let w = world();
    let epic = w.add(BeadKind::Epic, "One more part", None);
    (w.store())
        .assign(&Actor::Slayer, &epic, &uac(), t(0))
        .unwrap();
    beat(&w, 1, 1);
    w.steer(Action::Go, &epic);
    beat(&w, 2, 3);
    assert_eq!(ready(&w, &epic), 0);
    assert_eq!(w.ledger.state().intents.len(), 1);

    // A Sentinel that is assigned right after the go: the assignment
    // starts it, though the daemon reads both at once.
    let w = world();
    let epic = w.add(BeadKind::Epic, "One more part", None);
    let task = w.add(BeadKind::Task, "Its first task", Some(&epic));
    w.steer(Action::Go, &epic);
    let assigned = w.assign(&task);
    beat(&w, 1, 3);
    assert_eq!(ready(&w, &task), 0);
    assert!(w.intent(&assigned).starts == 1);

    // One whose session was started and has not fetched its brief yet.
    let w = world();
    w.assign(&w.one);
    beat(&w, 1, 1);
    w.steer(Action::Go, &w.one);
    beat(&w, 2, 3);
    assert_eq!(ready(&w, &w.one), 0);
}

#[test]
fn a_go_under_a_hold_starts_the_assigned_work_when_the_hold_is_cleared() {
    let w = world();
    let (epic, task) = assigned_without_go(&w);
    w.steer(Action::Hold, &epic);
    w.steer(Action::Go, &epic);
    beat(&w, 2, 3);
    assert_eq!(started(&w), []);

    w.steer(Action::ClearHold, &epic);
    beat(&w, 5, 2);

    assert!(started(&w).contains(&sentinel(&task)));
}

#[test]
fn a_daemon_killed_after_any_side_effect_starts_the_assigned_work_once() {
    let mut points = 0;
    for point in 1.. {
        let w = world();
        let (epic, task) = assigned_without_go(&w);
        w.steer(Action::Go, &epic);
        w.crash.after(point);
        let died = Crash::catch(|| beat(&w, 2, 3)).is_err();
        w.crash.disarm();
        beat(&w, 5, 3);
        assert_eq!(ready(&w, &task), 1, "killed after {point}");
        let mut started = started(&w);
        started.sort();
        assert_eq!(started, [sentinel(&task), uac()], "killed after {point}");
        if !died {
            break;
        }
        points = point;
    }
    // Two saves and a start for the coordinating role, the fact and its
    // save, three for the Sentinel.
    assert!(points >= 8, "{points} side effects");
}
