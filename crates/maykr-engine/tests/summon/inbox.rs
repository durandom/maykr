//! The Inbox: a seat asks the Slayer for a decision, the Slayer answers and
//! the seat that asked is woken; notices and replies wait on their beads
//! until the Slayer dismisses them.

use maykr_core::steering::{Guarded, Refusal, Steering};
use maykr_core::{
    Actor, BeadError, BeadId, BeadKind, BeadState, BeadStore, InboxKind, SeatAddress, SessionId,
};
use maykr_engine::{EngineError, INBOX, InboxItem, Step};
use maykr_testkit::Crash;

use super::{World, parsed, sentinel, t, uac, world};

fn agent(seat: &SeatAddress) -> Actor {
    Actor::Seat {
        seat: seat.clone(),
        session: None,
    }
}

fn options() -> Vec<String> {
    vec!["Keep the old API".to_owned(), "Break it now".to_owned()]
}

/// The coordinating role asks about the first task.
fn asked(w: &World) -> BeadId {
    let recommendation = Some("Break it now: nobody uses it yet.");
    (w.engine())
        .ask(
            &uac(),
            &w.one,
            "Which way?",
            &options(),
            recommendation,
            t(5),
        )
        .unwrap()
}

fn decision_item(w: &World, decision: &BeadId) -> InboxItem {
    InboxItem::Decision {
        bead: decision.clone(),
        about: Some(w.one.clone()),
        question: "Which way?".to_owned(),
        options: options(),
        recommendation: Some("Break it now: nobody uses it yet.".to_owned()),
        asked_by: Some(uac()),
    }
}

// Asking.

#[test]
fn asking_makes_a_decision_bead_below_the_bead_it_concerns() {
    let w = world();

    let decision = asked(&w);

    let bead = w.store.show(&decision).unwrap();
    assert_eq!(bead.kind, BeadKind::Decision);
    assert_eq!(bead.parent, Some(w.one.clone()));
    assert_eq!(bead.title, "Which way?");
    assert_eq!(bead.metadata["reply-to"], "uac@maykr");
    assert_eq!(bead.metadata["options"], "Keep the old API\nBreak it now");
    assert_eq!(
        bead.metadata["recommendation"],
        "Break it now: nobody uses it yet."
    );
    assert!(bead.labels.contains(INBOX));
    // Every write is the asking seat's.
    let writers = w.changes_to(&decision);
    assert!(writers.iter().all(|(actor, _)| *actor == agent(&uac())));
    assert_eq!(
        w.engine().inbox_slayer().unwrap(),
        [decision_item(&w, &decision)]
    );
}

#[test]
fn a_decision_wakes_no_model_and_is_never_ready_work() {
    let w = world();
    let decision = asked(&w);

    let pumped = w.engine().pump(t(6)).unwrap();

    // It is addressed to the Slayer: it waits in the Inbox.
    assert_eq!(pumped.summons, []);
    assert_eq!(w.mux.started(), []);
    // End to end: go is in effect for it, it is open and waits for nothing,
    // and still nothing lists it as work to start.
    let steering = Steering::default();
    assert!(
        steering
            .effective(&w.store, &decision)
            .unwrap()
            .go_in_effect()
    );
    let ready: Vec<BeadId> = w.store.ready().unwrap().into_iter().map(|b| b.id).collect();
    assert!(!ready.contains(&decision));
    assert_eq!(ready, [w.mission.clone(), w.one.clone(), w.two.clone()]);
    // Assigned to a seat like work, it still starts nobody.
    w.store()
        .assign(&Actor::Slayer, &decision, &sentinel(&decision), t(7))
        .unwrap();
    assert_eq!(w.engine().pump(t(8)).unwrap().summons, []);
}

#[test]
fn the_same_question_about_the_same_bead_is_the_same_decision() {
    let w = world();
    let first = asked(&w);
    let changes = w.last_change();

    let again = asked(&w);

    assert_eq!(again, first);
    assert_eq!(w.last_change(), changes, "nothing was written again");
    // Another question, another seat or another bead is another decision.
    let mut engine = w.engine();
    let other = engine.ask(&uac(), &w.one, "And when?", &[], None, t(6));
    assert_ne!(other.unwrap(), first);
    let theirs = engine.ask(&sentinel(&w.one), &w.one, "Which way?", &[], None, t(6));
    assert_ne!(theirs.unwrap(), first);
    let there = engine.ask(&uac(), &w.two, "Which way?", &[], None, t(6));
    assert_ne!(there.unwrap(), first);
    assert_eq!(engine.inbox_slayer().unwrap().len(), 4);
}

#[test]
fn an_ask_cut_short_at_any_point_is_completed_by_asking_again() {
    // The bead, what it carries, the label.
    for point in 1..=3 {
        let w = world();
        w.crash.after(point);
        assert!(Crash::catch(|| asked(&w)).is_err(), "point {point}");

        let decision = asked(&w);

        let waits = w.engine().inbox_slayer().unwrap();
        assert_eq!(waits, [decision_item(&w, &decision)], "point {point}");
        let filter = maykr_core::BeadFilter {
            kind: Some(BeadKind::Decision),
            ..Default::default()
        };
        assert_eq!(w.store.list(&filter).unwrap().len(), 1, "point {point}");
    }
}

#[test]
fn asking_about_a_bead_that_is_not_there_is_refused() {
    let w = world();
    let nowhere: BeadId = parsed("no-such-bead");
    let refused = w
        .engine()
        .ask(&uac(), &nowhere, "Which way?", &[], None, t(5));
    let not_found = BeadError::NotFound { id: nowhere };
    assert_eq!(refused, Err(EngineError::Store(not_found)));
}

// Answering.

#[test]
fn the_answer_of_the_slayer_wakes_the_seat_that_asked_and_closes_the_decision() {
    let w = world();
    let decision = asked(&w);
    w.engine().pump(t(6)).unwrap();

    let slayer = Actor::Slayer;
    w.engine()
        .answer(&decision, Some("Break it now"), None, &slayer, t(7))
        .unwrap();

    let bead = w.store.show(&decision).unwrap();
    assert_eq!(bead.metadata["answer"], "Break it now");
    assert_eq!(bead.state, BeadState::Closed);
    assert!(!bead.labels.contains(INBOX));
    assert_eq!(w.engine().inbox_slayer().unwrap(), []);
    // The answer is a change like any other; the rule for it wakes the seat
    // named on the decision.
    let pumped = w.engine().pump(t(8)).unwrap();
    assert_eq!(pumped.summons.len(), 1);
    let (id, step) = pumped.summons[0].clone();
    assert_eq!(
        (id.rule().as_str(), id.seat(), step),
        ("r5", &uac(), Step::Started)
    );
    let brief = w.engine().brief(&id, &parsed("s-1"), t(9)).unwrap();
    assert_eq!(brief.bead, decision);
    assert_eq!(brief.reason, "The Slayer answered this decision.");
}

#[test]
fn an_answer_is_an_option_a_text_or_both() {
    let cases: [(Option<&str>, Option<&str>, &str); 3] = [
        (Some("Keep the old API"), None, "Keep the old API"),
        (
            None,
            Some("Neither: drop the feature."),
            "Neither: drop the feature.",
        ),
        (
            Some("Break it now"),
            Some("But keep a shim for a week."),
            "Break it now\nBut keep a shim for a week.",
        ),
    ];
    for (chosen, text, recorded) in cases {
        let w = world();
        let decision = asked(&w);
        w.engine()
            .answer(&decision, chosen, text, &Actor::Slayer, t(7))
            .unwrap();
        assert_eq!(
            w.store.show(&decision).unwrap().metadata["answer"],
            recorded
        );
    }
}

#[test]
fn an_answer_that_says_nothing_or_names_no_option_is_refused() {
    let w = world();
    let decision = asked(&w);
    let before = w.last_change();
    let mut engine = w.engine();
    let slayer = Actor::Slayer;

    let empty = engine.answer(&decision, None, None, &slayer, t(7));
    let unknown = engine.answer(&decision, Some("Flip a coin"), None, &slayer, t(7));
    let no_decision = engine.answer(&w.one, None, Some("Yes."), &slayer, t(7));

    let bead = || decision.clone();
    assert_eq!(empty, Err(EngineError::NoAnswer { bead: bead() }));
    let option = "Flip a coin".to_owned();
    assert_eq!(
        unknown,
        Err(EngineError::NoSuchOption {
            bead: bead(),
            option
        })
    );
    let not_one = EngineError::NotADecision {
        bead: w.one.clone(),
    };
    assert_eq!(no_decision, Err(not_one));
    assert_eq!(w.last_change(), before);
}

#[test]
fn only_the_slayer_answers() {
    let w = world();
    let decision = asked(&w);
    let before = w.last_change();

    for actor in [agent(&uac()), agent(&sentinel(&w.one)), Actor::Daemon] {
        let refused = w
            .engine()
            .answer(&decision, Some("Break it now"), None, &actor, t(7));

        // The answer is steering: the write guard refuses it.
        let reserved = Refusal::ReservedMetadata {
            key: "answer".to_owned(),
        };
        let refusal = EngineError::Store(BeadError::Refused(reserved));
        assert_eq!(refused, Err(refusal), "{actor}");
    }
    assert_eq!(w.last_change(), before);
    assert_eq!(w.engine().inbox_slayer().unwrap().len(), 1);
    assert_eq!(w.engine().pump(t(8)).unwrap().summons, []);
}

#[test]
fn an_agent_cannot_answer_around_the_engine_either() {
    let w = world();
    let decision = asked(&w);
    // The store the engine hands out is behind the guard.
    let mut engine = w.engine();
    let store: &mut Guarded<_> = engine.store_mut();
    let update = maykr_core::BeadUpdate::new().set_metadata("answer", "Break it now");
    let refused = store.update(&agent(&uac()), &decision, update, t(7));
    assert!(matches!(refused, Err(BeadError::Refused(_))));
}

#[test]
fn the_same_answer_again_changes_nothing_and_another_one_is_refused() {
    let w = world();
    let decision = asked(&w);
    let slayer = Actor::Slayer;
    let mut engine = w.engine();
    engine
        .answer(&decision, Some("Break it now"), None, &slayer, t(7))
        .unwrap();
    let before = w.last_change();

    assert_eq!(
        engine.answer(&decision, Some("Break it now"), None, &slayer, t(8)),
        Ok(())
    );
    let other = engine.answer(&decision, Some("Keep the old API"), None, &slayer, t(8));

    assert_eq!(other, Err(EngineError::Answered { bead: decision }));
    assert_eq!(w.last_change(), before);
}

#[test]
fn an_answer_cut_short_at_any_point_wakes_the_asking_seat_once() {
    // The answer, the label, the close.
    for point in 1..=3 {
        let w = world();
        let decision = asked(&w);
        w.engine().pump(t(6)).unwrap();
        let slayer = Actor::Slayer;
        w.crash.after(point);
        let died = Crash::catch(|| {
            w.engine()
                .answer(&decision, Some("Break it now"), None, &slayer, t(7))
        });
        assert!(died.is_err(), "point {point}");
        // The daemon that comes up reads what was written so far.
        w.engine().pump(t(8)).unwrap();

        // The Slayer's HUD got no reply and sends the answer again.
        w.engine()
            .answer(&decision, Some("Break it now"), None, &slayer, t(9))
            .unwrap();
        w.engine().pump(t(10)).unwrap();

        let bead = w.store.show(&decision).unwrap();
        assert_eq!(bead.state, BeadState::Closed, "point {point}");
        assert!(!bead.labels.contains(INBOX), "point {point}");
        // One wake for the one answer.
        assert_eq!(w.mux.started().len(), 1, "point {point}");
        assert_eq!(w.mux.started()[0].1.seat(), &uac());
    }
}

// Notices, replies and dismissing.

#[test]
fn a_notice_waits_on_the_bead_it_concerns() {
    let w = world();
    let mut engine = w.engine();

    engine
        .notify(&w.one, InboxKind::Notice, "The Arena triton is full.", t(5))
        .unwrap();
    engine
        .notify(&w.one, InboxKind::Notice, "A second thing.", t(6))
        .unwrap();
    engine
        .notify(
            &w.mission,
            InboxKind::Reply,
            "uac@maykr: Done by Friday.",
            t(7),
        )
        .unwrap();

    let note = |bead: &BeadId, kind, text: &str| InboxItem::Note {
        bead: bead.clone(),
        kind,
        text: text.to_owned(),
    };
    // In the order of the beads, and on one bead in the order they came.
    assert_eq!(
        engine.inbox_slayer().unwrap(),
        [
            note(&w.mission, InboxKind::Reply, "uac@maykr: Done by Friday."),
            note(&w.one, InboxKind::Notice, "The Arena triton is full."),
            note(&w.one, InboxKind::Notice, "A second thing."),
        ]
    );
    // The daemon wrote them, and nobody is woken by them.
    assert!(w.store.show(&w.one).unwrap().labels.contains(INBOX));
    assert_eq!(w.changes_to(&w.one).last().unwrap().0, Actor::Daemon);
    assert_eq!(engine.pump(t(8)).unwrap().summons, []);
}

#[test]
fn the_same_notice_is_not_put_there_twice() {
    let w = world();
    let mut engine = w.engine();
    engine
        .notify(&w.one, InboxKind::Notice, "The Arena triton is full.", t(5))
        .unwrap();
    let before = w.last_change();

    engine
        .notify(&w.one, InboxKind::Notice, "The Arena triton is full.", t(6))
        .unwrap();

    assert_eq!(w.last_change(), before);
    assert_eq!(engine.inbox_slayer().unwrap().len(), 1);
}

#[test]
fn a_notice_on_an_answered_decision_does_not_ask_it_again() {
    let w = world();
    let decision = asked(&w);
    let mut engine = w.engine();
    engine
        .answer(&decision, None, Some("Neither."), &Actor::Slayer, t(6))
        .unwrap();
    // The seat that asked was to be woken with the answer, and was not.
    let text = "Nobody fetched the brief.";
    engine
        .notify(&decision, InboxKind::Notice, text, t(7))
        .unwrap();

    let notice = InboxItem::Note {
        bead: decision.clone(),
        kind: InboxKind::Notice,
        text: text.to_owned(),
    };
    assert_eq!(engine.inbox_slayer().unwrap(), [notice]);
    engine.dismiss(&decision, &Actor::Slayer, t(8)).unwrap();
    assert_eq!(engine.inbox_slayer().unwrap(), []);
    // The answer stands.
    let held = w.store.show(&decision).unwrap();
    assert_eq!(held.metadata["answer"], "Neither.");
    assert_eq!(held.state, BeadState::Closed);
}

#[test]
fn a_decision_is_asked_for_not_notified() {
    let w = world();
    let refused = w
        .engine()
        .notify(&w.one, InboxKind::Decision, "Which way?", t(5));
    assert_eq!(refused, Err(EngineError::NotANote));
}

#[test]
fn a_reply_to_the_slayer_is_a_comment_and_a_reply_in_the_inbox() {
    let w = world();
    let owner = sentinel(&w.one);
    w.store()
        .comment(&Actor::Slayer, &w.one, None, "How far are you?", t(5))
        .unwrap();
    let asked = w.last_change();

    let reply = w
        .engine()
        .reply(&agent(&owner), asked, "Half way.", t(6))
        .unwrap();

    let comment = w.store.show(&w.one).unwrap().comments.pop().unwrap();
    assert_eq!((comment.seq, comment.to.clone()), (reply, None));
    assert_eq!(
        (comment.author, comment.text.as_str()),
        (agent(&owner), "Half way.")
    );
    let text = format!("{owner}: Half way.");
    assert_eq!(
        w.engine().inbox_slayer().unwrap(),
        [InboxItem::Note {
            bead: w.one.clone(),
            kind: InboxKind::Reply,
            text
        }]
    );
}

#[test]
fn the_slayer_dismisses_what_is_on_a_bead() {
    let w = world();
    let mut engine = w.engine();
    engine
        .notify(&w.one, InboxKind::Notice, "The Arena triton is full.", t(5))
        .unwrap();
    engine
        .notify(&w.one, InboxKind::Notice, "A second thing.", t(6))
        .unwrap();
    engine
        .notify(&w.two, InboxKind::Notice, "Something else.", t(7))
        .unwrap();

    engine.dismiss(&w.one, &Actor::Slayer, t(8)).unwrap();

    let left = engine.inbox_slayer().unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].bead(), &w.two);
    let bead = w.store.show(&w.one).unwrap();
    assert!(!bead.labels.contains(INBOX));
    assert!(bead.metadata.keys().all(|key| !key.starts_with("inbox.")));
    assert_eq!(bead.state, BeadState::Open, "the work is not touched");
    // A notice that comes later is a new one.
    engine
        .notify(&w.one, InboxKind::Notice, "The Arena triton is full.", t(9))
        .unwrap();
    assert_eq!(engine.inbox_slayer().unwrap().len(), 2);
}

#[test]
fn a_dismissed_decision_closes_without_an_answer_and_wakes_nobody() {
    let w = world();
    let decision = asked(&w);
    w.engine().pump(t(6)).unwrap();

    w.engine().dismiss(&decision, &Actor::Slayer, t(7)).unwrap();

    let bead = w.store.show(&decision).unwrap();
    assert_eq!(bead.state, BeadState::Closed);
    assert!(!bead.metadata.contains_key("answer"));
    assert_eq!(w.engine().inbox_slayer().unwrap(), []);
    assert_eq!(w.engine().pump(t(8)).unwrap().summons, []);
}

#[test]
fn only_the_slayer_dismisses() {
    let w = world();
    let decision = asked(&w);
    let before = w.last_change();
    for actor in [agent(&uac()), Actor::Daemon] {
        let refused = w.engine().dismiss(&decision, &actor, t(7));
        assert_eq!(refused, Err(EngineError::NotSlayer { actor }));
    }
    assert_eq!(w.last_change(), before);
    assert_eq!(w.engine().inbox_slayer().unwrap().len(), 1);
}

#[test]
fn a_notice_reaction_the_daemon_died_before_carrying_out_is_carried_out_by_the_tick_once() {
    let w = world();
    w.at_work(&w.one, "s-1");
    w.mux.make_unreachable(&super::triton());
    w.engine().tick(t(2 + super::LEASE + 1)).unwrap();
    // The pump saves the notice with the cursor and dies; then it dies
    // again after each write of the notice.
    for point in 1..=3 {
        w.crash.after(1);
        let late = t(2 + super::LEASE + 1 + point);
        let _ = Crash::catch(|| {
            let mut engine = w.engine();
            engine.pump(late).unwrap();
            engine.tick(late).unwrap();
        });
    }
    w.crash.disarm();
    w.engine().tick(t(3 * super::LEASE)).unwrap();

    let waits = w.engine().inbox_slayer().unwrap();
    assert_eq!(waits.len(), 1, "{waits:?}");
    assert!(w.ledger.state().reactions.is_empty());
}

#[test]
fn a_decision_asked_in_a_session_names_that_session_on_every_write() {
    let w = world();
    let seat = sentinel(&w.one);
    let session: SessionId = parsed("s-7");
    let question = ("Left or right?", &["left".to_owned()][..], None);
    let decision = w
        .engine()
        .ask_in(&seat, Some(&session), &w.one, question, t(1))
        .unwrap();
    let writes = w.changes_to(&decision);
    assert!(!writes.is_empty());
    let asking = Actor::Seat {
        seat,
        session: Some(session),
    };
    for (actor, what) in writes {
        assert_eq!(actor, asking, "{what:?}");
    }
}

// What the Slayer decided in a session, written down by the agent.

/// The Slayer said it to this seat.
fn said_to(w: &World, seat: &SeatAddress, decision: &BeadId) -> Result<(), EngineError> {
    let words = (
        Some("Break it now"),
        Some("But tell them."),
        Some("Nobody uses it."),
    );
    w.engine().decided(seat, None, decision, words, t(7))
}

#[test]
fn what_was_decided_in_a_session_is_kept_with_the_reason_and_who_wrote_it_down() {
    let w = world();
    let decision = asked(&w);
    w.engine().pump(t(6)).unwrap();

    said_to(&w, &uac(), &decision).unwrap();

    let bead = w.store.show(&decision).unwrap();
    assert_eq!(bead.metadata["answer"], "Break it now\nBut tell them.");
    assert_eq!(bead.metadata["why"], "Nobody uses it.");
    assert_eq!(bead.metadata["noted-by"], "uac@maykr");
    assert_eq!(bead.state, BeadState::Closed);
    assert_eq!(w.engine().inbox_slayer().unwrap(), []);
    // It never passes for the Slayer's own hand.
    let writers = w.changes_to(&decision);
    assert!(writers.iter().all(|(actor, _)| *actor == agent(&uac())));
    // Who wrote it down knows it: nobody is woken.
    assert_eq!(w.engine().pump(t(8)).unwrap().summons, []);
}

#[test]
fn the_coordinating_role_writes_down_for_another_seat_and_that_seat_hears_it_once() {
    // The answer, the comment, the label, the close.
    for point in 1..=4 {
        let w = world();
        let asker = sentinel(&w.one);
        let decision = w
            .engine()
            .ask(&asker, &w.one, "Which way?", &options(), None, t(5))
            .unwrap();
        w.engine().pump(t(6)).unwrap();
        w.crash.after(point);
        assert!(
            Crash::catch(|| said_to(&w, &uac(), &decision)).is_err(),
            "point {point}"
        );

        said_to(&w, &uac(), &decision).unwrap();

        let bead = w.store.show(&decision).unwrap();
        assert_eq!(bead.state, BeadState::Closed, "point {point}");
        assert!(!bead.labels.contains(INBOX), "point {point}");
        let [told] = &bead.comments[..] else {
            panic!("one comment at point {point}: {:?}", bead.comments);
        };
        assert_eq!(told.to.as_ref(), Some(&asker));
        assert!(told.text.contains("Break it now"), "{}", told.text);
        assert!(told.text.contains("Nobody uses it."), "{}", told.text);
        let summons = w.engine().pump(t(8)).unwrap().summons;
        assert!(
            summons.iter().all(|(id, _)| id.seat() == &asker),
            "point {point}: {summons:?}"
        );
        assert_eq!(summons.len(), 1, "point {point}");
    }
}

#[test]
fn only_who_asked_and_the_coordinating_role_write_a_decision_down() {
    let w = world();
    let decision = asked(&w);
    let before = w.last_change();
    let other = sentinel(&w.two);
    assert_eq!(
        said_to(&w, &other, &decision),
        Err(EngineError::NotAsked {
            bead: decision.clone(),
            seat: other
        })
    );
    let not_one = said_to(&w, &uac(), &w.one);
    assert_eq!(
        not_one,
        Err(EngineError::NotADecision {
            bead: w.one.clone()
        })
    );
    let words = (Some("Flip a coin"), None, None);
    let unknown = w.engine().decided(&uac(), None, &decision, words, t(7));
    assert!(matches!(unknown, Err(EngineError::NoSuchOption { .. })));
    let words = (None, None, Some("Because."));
    let empty = w.engine().decided(&uac(), None, &decision, words, t(7));
    assert!(matches!(empty, Err(EngineError::NoAnswer { .. })));
    assert_eq!(w.last_change(), before);
}

#[test]
fn what_is_answered_is_not_written_down_anew() {
    let w = world();
    let decision = asked(&w);
    w.engine()
        .answer(
            &decision,
            Some("Keep the old API"),
            None,
            &Actor::Slayer,
            t(6),
        )
        .unwrap();
    let before = w.last_change();
    let refused = said_to(&w, &uac(), &decision);
    assert_eq!(refused, Err(EngineError::Answered { bead: decision }));
    assert_eq!(w.last_change(), before);
}
