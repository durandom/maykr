//! Post: an addressed comment on the bead it concerns. The addressee is
//! woken, and only the addressee; its inbox holds what it has not handled;
//! a session that ends with mail not handled leads to one more wake, and a
//! bead that closes over such mail to a word to the Slayer.

use maykr_core::{
    Actor, BeadStore, ChangeKind, ChangeSeq, InboxKind, Reaction, Report, SeatAddress, SessionId,
};
use maykr_engine::{EngineError, InboxItem, MAIL_RULE, Mail, NoSeat, Step, pointer};
use maykr_testkit::Crash;

use super::{World, commit, ganymede, parsed, sentinel, summon, t, triton, uac, world};

fn agent(seat: &SeatAddress) -> Actor {
    Actor::Seat {
        seat: seat.clone(),
        session: None,
    }
}

fn s(text: &str) -> SessionId {
    parsed(text)
}

fn done() -> Report {
    Report::Done { head: None }
}

/// The summon the daemon makes for mail that was not handled.
fn mail_summon(mail: ChangeSeq, seat: &SeatAddress) -> maykr_core::SummonId {
    summon(mail, MAIL_RULE, seat)
}

// Sending.

#[test]
fn a_post_is_an_addressed_comment_by_the_sender_on_the_bead_it_concerns() {
    let w = world();
    let from = agent(&sentinel(&w.one));

    let mail = w
        .engine()
        .post(&from, &uac(), Some(&w.one), "Which way?", t(5))
        .unwrap();

    assert_eq!(mail, w.last_change());
    let comment = w.store.show(&w.one).unwrap().comments.pop().unwrap();
    assert_eq!(comment.seq, mail);
    assert_eq!(comment.author, from);
    assert_eq!(comment.to, Some(uac()));
    assert_eq!(comment.text, "Which way?");
    assert_eq!(comment.at, t(5));
    // It is one change, and the engine has done nothing else yet.
    let added = ChangeKind::CommentAdded { to: Some(uac()) };
    assert_eq!(w.changes_to(&w.one).last().unwrap(), &(from, added));
    assert_eq!(w.mux.started(), []);
}

#[test]
fn a_post_wakes_its_addressee_and_nobody_else() {
    let w = world();
    // The Sentinel of the bead is at work; it is not the addressee.
    w.at_work(&w.one, "s-1");
    let from = agent(&sentinel(&w.two));
    let mail = (w.engine())
        .post(&from, &uac(), Some(&w.one), "Which way?", t(5))
        .unwrap();

    let pumped = w.engine().pump(t(6)).unwrap();

    let id = summon(mail, "r4-comment", &uac());
    assert_eq!(pumped.summons, [(id.clone(), Step::Started)]);
    assert_eq!(w.mux.running().len(), 2);
    // The owner of the bead got no pointer.
    let owner = w.mux.running()[1].1.clone();
    assert_eq!(w.mux.sent(&triton(), &owner), Vec::<String>::new());
    assert_eq!(
        w.intent(&id).reason,
        "A comment on this bead is addressed to your seat."
    );
}

#[test]
fn the_slayer_posts_like_anybody() {
    let w = world();
    let mail = (w.engine())
        .post(&Actor::Slayer, &uac(), Some(&w.mission), "How far?", t(5))
        .unwrap();

    let pumped = w.engine().pump(t(6)).unwrap();

    assert_eq!(
        pumped.summons,
        [(summon(mail, "r4-comment", &uac()), Step::Started)]
    );
}

#[test]
fn a_post_without_a_subject_goes_on_the_tracker_bead() {
    let w = world();
    let from = agent(&sentinel(&w.one));
    let refused = (w.engine())
        .post(&from, &uac(), None, "Anyone there?", t(5))
        .unwrap_err();
    assert_eq!(refused, EngineError::NoTracker);

    let tracker = w.tracker();
    let mail = (w.engine())
        .post(&from, &uac(), None, "Anyone there?", t(6))
        .unwrap();

    let comment = w.store.show(&tracker).unwrap().comments.pop().unwrap();
    assert_eq!((comment.seq, comment.to), (mail, Some(uac())));
    let inbox = w.engine().inbox(&uac()).unwrap();
    assert_eq!(inbox[0].about, tracker);
}

#[test]
fn a_post_to_a_seat_nobody_can_fill_is_refused_and_not_stored() {
    let w = world();
    let before = w.last_change();
    let seats: [(&str, NoSeat); 3] = [
        ("uac@other", NoSeat::OtherProject),
        ("ghost@maykr", NoSeat::UnknownRole),
        ("sentinel@maykr", NoSeat::BeadMissing),
    ];
    for (seat, why) in seats {
        let seat: SeatAddress = parsed(seat);
        let refused = (w.engine())
            .post(&agent(&uac()), &seat, Some(&w.one), "Hello?", t(5))
            .unwrap_err();
        assert_eq!(refused, EngineError::NoSuchSeat { seat, why });
    }
    assert_eq!(w.last_change(), before);
}

// The inbox of a seat, and what handled means.

/// Three posts: two to the coordinating role on two beads, one to a
/// Sentinel in between.
fn three_posts(w: &World) -> [ChangeSeq; 3] {
    let mut engine = w.engine();
    let from = agent(&sentinel(&w.one));
    let first = engine.post(&from, &uac(), Some(&w.two), "First.", t(5));
    let other = engine.post(
        &agent(&uac()),
        &sentinel(&w.one),
        Some(&w.one),
        "Yours.",
        t(6),
    );
    let second = engine.post(&from, &uac(), Some(&w.one), "Second.", t(7));
    [first.unwrap(), other.unwrap(), second.unwrap()]
}

#[test]
fn the_inbox_of_a_seat_holds_its_mail_oldest_first() {
    let w = world();
    let [first, other, second] = three_posts(&w);

    let inbox = w.engine().inbox(&uac()).unwrap();

    let from = agent(&sentinel(&w.one));
    let mail = |id, about: &maykr_core::BeadId, text: &str, at| Mail {
        id,
        about: about.clone(),
        from: from.clone(),
        to: uac(),
        at,
        text: text.to_owned(),
    };
    assert_eq!(
        inbox,
        [
            mail(first, &w.two, "First.", t(5)),
            mail(second, &w.one, "Second.", t(7))
        ]
    );
    let theirs = w.engine().inbox(&sentinel(&w.one)).unwrap();
    assert_eq!(theirs.len(), 1);
    assert_eq!((theirs[0].id, theirs[0].text.as_str()), (other, "Yours."));
    assert_eq!(w.engine().inbox(&sentinel(&w.two)).unwrap(), []);
}

#[test]
fn an_unaddressed_comment_is_nobodys_mail() {
    let w = world();
    w.store()
        .comment(&agent(&uac()), &w.one, None, "Noted.", t(5))
        .unwrap();
    assert_eq!(w.engine().inbox(&uac()).unwrap(), []);
    assert_eq!(w.engine().inbox(&sentinel(&w.one)).unwrap(), []);
}

#[test]
fn acknowledged_means_handled_and_the_mark_is_in_the_ledger() {
    let w = world();
    let [first, _, second] = three_posts(&w);

    w.engine().ack(&uac(), first, t(8)).unwrap();

    // A new engine over the same ledger: the mark is durable.
    let inbox = w.engine().inbox(&uac()).unwrap();
    assert_eq!(inbox.iter().map(|m| m.id).collect::<Vec<_>>(), [second]);
    assert!(w.ledger.state().handled[&uac()].contains(&first));
    // Nothing is written to the bead: the mail stays where it is.
    assert_eq!(w.store.show(&w.two).unwrap().comments.len(), 1);

    // Twice is harmless and writes nothing.
    let saved = w.ledger.saved();
    w.engine().ack(&uac(), first, t(9)).unwrap();
    assert_eq!(w.ledger.saved(), saved);
}

#[test]
fn a_seat_acknowledges_its_own_mail_only() {
    let w = world();
    let [first, other, _] = three_posts(&w);

    // Mail of another seat, and a number that names no mail at all.
    for (seat, mail) in [
        (uac(), other),
        (sentinel(&w.one), first),
        (uac(), ChangeSeq(1)),
    ] {
        let refused = w.engine().ack(&seat, mail, t(8)).unwrap_err();
        assert_eq!(refused, EngineError::NoSuchMail { mail });
    }
    assert!(w.ledger.state().handled.is_empty());
    assert_eq!(w.engine().inbox(&uac()).unwrap().len(), 2);
}

#[test]
fn a_reply_is_a_post_to_the_author_on_the_same_bead() {
    let w = world();
    let asker = sentinel(&w.one);
    let question = (w.engine())
        .post(&agent(&asker), &uac(), Some(&w.one), "Which way?", t(5))
        .unwrap();

    let answer = (w.engine())
        .reply(&agent(&uac()), question, "The second.", t(6))
        .unwrap();

    let inbox = w.engine().inbox(&asker).unwrap();
    assert_eq!(inbox.len(), 1);
    assert_eq!(inbox[0].id, answer);
    assert_eq!(inbox[0].about, w.one);
    assert_eq!(inbox[0].from, agent(&uac()));
    assert_eq!(inbox[0].text, "The second.");
    // Replying is not acknowledging: the question is still in the inbox.
    assert_eq!(w.engine().inbox(&uac()).unwrap().len(), 1);

    let nothing = w.engine().reply(&agent(&uac()), ChangeSeq(1), "Hm?", t(7));
    assert_eq!(nothing, Err(EngineError::NoSuchMail { mail: ChangeSeq(1) }));
}

#[test]
fn the_brief_carries_the_mail_of_the_seat() {
    let w = world();
    let from = agent(&sentinel(&w.one));
    let mail = (w.engine())
        .post(&from, &uac(), Some(&w.one), "Which way?", t(5))
        .unwrap();
    w.engine().pump(t(6)).unwrap();
    let id = summon(mail, "r4-comment", &uac());

    let brief = w.engine().brief(&id, &s("s-1"), t(7)).unwrap();

    assert_eq!(brief.bead, w.one);
    assert_eq!(brief.mail, w.engine().inbox(&uac()).unwrap());
    assert_eq!(brief.mail[0].text, "Which way?");
}

// A session ends while mail for its seat is not handled.

#[test]
fn mail_that_came_while_the_session_ran_and_was_never_fetched_wakes_the_seat_again() {
    let w = world();
    let running = w.coordinating("s-1");
    let from = agent(&sentinel(&w.one));
    let mail = (w.engine())
        .post(&from, &uac(), Some(&w.one), "Which way?", t(5))
        .unwrap();
    let id = summon(mail, "r4-comment", &uac());
    w.engine().pump(t(6)).unwrap();
    assert_eq!(w.mux.sent(&ganymede(), &running), [pointer(&id)]);

    // The session was winding down: it reports and ends, the pointer unread.
    w.engine().report(&s("s-1"), done(), t(7)).unwrap();
    w.mux.end(&ganymede(), &running);
    let ticked = w.engine().tick(t(8)).unwrap();

    // The summon of the post was never received, so it is carried out
    // again. That is the one wake: no second summon is made for the mail.
    assert_eq!(ticked.summons, [(id.clone(), Step::Started)]);
    assert_eq!(w.ledger.state().intents.len(), 1);
    let brief = w.engine().brief(&id, &s("s-2"), t(9)).unwrap();
    assert_eq!(brief.mail.len(), 1);
}

/// The coordinating role is woken by a post and fetches its brief. Gives
/// the mail and the summon its session runs under.
fn reading(w: &World) -> (ChangeSeq, maykr_core::SummonId) {
    let from = agent(&sentinel(&w.one));
    let mut engine = w.engine();
    let mail = engine.post(&from, &uac(), Some(&w.one), "Which way?", t(1));
    let mail = mail.unwrap();
    let id = summon(mail, "r4-comment", &uac());
    engine.pump(t(2)).unwrap();
    engine.brief(&id, &s("s-1"), t(3)).unwrap();
    (mail, id)
}

#[test]
fn a_session_that_handled_its_mail_and_ends_leaves_nothing_behind() {
    let w = world();
    let (mail, id) = reading(&w);
    w.engine().ack(&uac(), mail, t(4)).unwrap();

    w.engine().report(&s("s-1"), done(), t(5)).unwrap();
    w.mux.end(&ganymede(), &id);

    assert!(w.ledger.state().intents.is_empty());
    assert_eq!(w.engine().tick(t(6)).unwrap().summons, []);
    assert_eq!(w.mux.started().len(), 1);
}

#[test]
fn a_session_that_reports_with_mail_not_handled_gets_its_seat_woken_once_more() {
    let w = world();
    let (mail, id) = reading(&w);

    w.engine().report(&s("s-1"), done(), t(5)).unwrap();

    // A new summon for the seat, made by the daemon, saved with the end.
    let again = mail_summon(mail, &uac());
    let state = w.ledger.state();
    assert_eq!(state.intents.keys().collect::<Vec<_>>(), [&again]);
    assert_eq!(w.intent(&again).bead, w.one);
    assert_eq!(
        w.intent(&again).reason,
        "Your seat has mail that is not handled."
    );
    assert_eq!(state.mail_woken[&uac()], mail);

    w.mux.end(&ganymede(), &id);
    let ticked = w.engine().tick(t(6)).unwrap();
    assert_eq!(ticked.summons, [(again.clone(), Step::Started)]);
    let brief = w.engine().brief(&again, &s("s-2"), t(7)).unwrap();
    assert_eq!(brief.mail.iter().map(|m| m.id).collect::<Vec<_>>(), [mail]);
}

#[test]
fn a_session_that_crashes_with_mail_not_handled_gets_its_seat_woken_once_more() {
    let w = world();
    let (mail, id) = reading(&w);
    // It dies before it has done anything about the question.
    w.mux.end(&ganymede(), &id);

    let ticked = w.engine().tick(t(5)).unwrap();

    // The crash is found and the summon made in one save; the same tick
    // starts the session.
    let again = mail_summon(mail, &uac());
    assert_eq!(ticked.crashed, [uac()]);
    assert_eq!(ticked.summons, [(again.clone(), Step::Started)]);
    assert_eq!(w.mux.running(), [(ganymede(), again)]);
}

#[test]
fn a_seat_is_woken_once_for_the_same_mail_then_the_slayer_hears_of_it() {
    let w = world();
    let (mail, id) = reading(&w);
    w.engine().report(&s("s-1"), done(), t(5)).unwrap();
    w.mux.end(&ganymede(), &id);
    let again = mail_summon(mail, &uac());
    w.engine().tick(t(6)).unwrap();
    w.engine().brief(&again, &s("s-2"), t(7)).unwrap();

    // The second session ends without handling it either.
    w.engine().report(&s("s-2"), done(), t(8)).unwrap();
    w.mux.end(&ganymede(), &again);

    // Every chain is bounded: no third session. The Slayer gets a notice
    // about the bead the mail is on.
    let state = w.ledger.state();
    assert!(state.intents.is_empty());
    let notice = Reaction::NotifySlayer {
        bead: w.one.clone(),
        kind: InboxKind::Notice,
    };
    assert_eq!(state.reactions.len(), 1);
    assert_eq!(state.reactions[0].reaction, notice);
    assert!(state.reactions[0].reason.contains("uac@maykr"));
    assert_eq!(w.engine().tick(t(9)).unwrap().summons, []);
    assert_eq!(w.mux.started().len(), 2);
    // The mail is not lost: it waits in the inbox.
    assert_eq!(w.engine().inbox(&uac()).unwrap().len(), 1);

    // New mail is a new reason to wake the seat.
    let from = agent(&sentinel(&w.two));
    let newer = (w.engine())
        .post(&from, &uac(), Some(&w.two), "And this?", t(10))
        .unwrap();
    let pumped = w.engine().pump(t(11)).unwrap();
    assert_eq!(pumped.summons.len(), 1);
    let (third, _) = pumped.summons[0].clone();
    w.engine().brief(&third, &s("s-3"), t(12)).unwrap();
    w.engine().report(&s("s-3"), done(), t(13)).unwrap();
    assert!(
        w.ledger
            .state()
            .intents
            .contains_key(&mail_summon(newer, &uac()))
    );
}

#[test]
fn a_seat_that_a_wake_is_on_its_way_to_gets_no_second_one_for_its_mail() {
    let w = world();
    let (_, id) = reading(&w);
    // A second post arrives and is pointed to; the session ends on the
    // first without fetching it.
    let from = agent(&sentinel(&w.two));
    let second = (w.engine())
        .post(&from, &uac(), Some(&w.two), "And this?", t(4))
        .unwrap();
    w.engine().pump(t(5)).unwrap();

    w.engine().report(&s("s-1"), done(), t(6)).unwrap();
    w.mux.end(&ganymede(), &id);

    let pending = summon(second, "r4-comment", &uac());
    assert_eq!(
        w.ledger.state().intents.keys().collect::<Vec<_>>(),
        [&pending]
    );
    assert!(w.ledger.state().mail_woken.is_empty());
}

// A bead that closes under mail nobody read.

/// What the Slayer is told of mail to the seat of a bead that closed.
fn told_unread(w: &World) -> Vec<String> {
    let items = w.engine().inbox_slayer().unwrap();
    let texts = items.into_iter().filter_map(|item| match item {
        InboxItem::Note { text, .. } => Some(text),
        InboxItem::Decision { .. } => None,
    });
    texts.filter(|text| text.contains("not handled")).collect()
}

/// The head of a Sentinel waits for its landing. Late mail wakes the
/// Sentinel once more, and before its session has read a word the
/// coordinating role lands: the order the rehearsal saw once. Gives the
/// mail and the summon of that session.
fn landed_under_a_session_just_woken(w: &World) -> (ChangeSeq, maykr_core::SummonId) {
    let seat = sentinel(&w.one);
    w.judged(&w.one, "s-1", &commit('1'));
    let late = (w.engine())
        .post(&agent(&uac()), &seat, Some(&w.one), "Rename it.", t(6))
        .unwrap();
    let woken = summon(late, "r4-comment", &seat);
    let pumped = w.engine().pump(t(7)).unwrap();
    assert!(pumped.summons.contains(&(woken.clone(), Step::Started)));
    (w.engine())
        .request_landing(&agent(&uac()), &w.one, t(8))
        .unwrap();
    assert!(w.is_closed(&w.one));
    (late, woken)
}

#[test]
fn a_landing_waits_for_no_mail_and_the_slayer_hears_what_nobody_read() {
    let w = world();
    let (late, woken) = landed_under_a_session_just_woken(&w);

    w.engine().pump(t(9)).unwrap();

    // The seat of a closed bead is done: its session gets no brief.
    assert!(!w.ledger.state().intents.contains_key(&woken));
    let brief = w.engine().brief(&woken, &s("s-2"), t(9));
    assert!(brief.is_err(), "{brief:?}");
    // The mail is kept, and somebody knows that nobody will read it.
    let inbox = w.engine().inbox(&sentinel(&w.one)).unwrap();
    assert_eq!(inbox.iter().map(|m| m.id).collect::<Vec<_>>(), [late]);
    let told = told_unread(&w);
    assert_eq!(told.len(), 1, "{told:?}");
    let seat = sentinel(&w.one).to_string();
    assert!(
        told[0].contains(&seat) && told[0].contains("uac@maykr"),
        "{told:?}"
    );
    // Once, whatever comes after.
    w.mux.end(&triton(), &woken);
    for later in [10, 1000, 5000] {
        w.engine().pump(t(later)).unwrap();
        w.engine().tick(t(later)).unwrap();
    }
    assert_eq!(told_unread(&w), told);
}

#[test]
fn a_daemon_that_dies_at_any_point_of_that_tells_the_slayer_once() {
    for after in 1.. {
        let w = world();
        landed_under_a_session_just_woken(&w);
        w.crash.after(after);
        let died = Crash::catch(|| w.engine().pump(t(9))).is_err();
        w.crash.disarm();
        w.engine().pump(t(10)).unwrap();
        w.engine().tick(t(11)).unwrap();
        assert_eq!(told_unread(&w).len(), 1, "killed after effect {after}");
        if !died {
            assert!(after > 2, "the pump has {after} effects");
            break;
        }
    }
}

#[test]
fn mail_that_was_handled_or_told_of_before_the_bead_closed_is_no_news() {
    // Handled in time.
    let w = world();
    let (late, _) = landed_under_a_session_just_woken(&w);
    w.engine().ack(&sentinel(&w.one), late, t(8)).unwrap();
    w.engine().pump(t(9)).unwrap();
    assert_eq!(told_unread(&w), [] as [&str; 0]);

    // Read twice and left: the Slayer has heard of it when the head lands.
    let w = world();
    let seat = sentinel(&w.one);
    w.judged(&w.one, "s-1", &commit('1'));
    let from = agent(&uac());
    let late = (w.engine())
        .post(&from, &seat, Some(&w.one), "Thank you.", t(6))
        .unwrap();
    w.engine().pump(t(7)).unwrap();
    let woken = [summon(late, "r4-comment", &seat), mail_summon(late, &seat)];
    for (at, id) in (8..).step_by(3).zip(&woken) {
        let session = s(&format!("s-{at}"));
        w.engine().tick(t(at)).unwrap();
        w.engine().brief(id, &session, t(at)).unwrap();
        w.engine().report(&session, done(), t(at + 1)).unwrap();
        w.mux.end(&triton(), id);
    }
    w.engine().tick(t(20)).unwrap();
    let before = w.engine().inbox_slayer().unwrap().len();
    w.engine().request_landing(&from, &w.one, t(21)).unwrap();
    w.engine().pump(t(22)).unwrap();
    assert!(w.is_closed(&w.one));
    assert_eq!(told_unread(&w), [] as [&str; 0]);
    assert_eq!(w.engine().inbox_slayer().unwrap().len(), before);
}

#[test]
fn mail_on_another_bead_counts_and_a_bead_without_mail_closes_quietly() {
    let w = world();
    w.tracker();
    w.catch_up();
    w.at_work(&w.one, "s-1");
    w.at_work(&w.two, "s-2");
    // Without a subject it lies on the tracker bead.
    (w.engine())
        .post(&agent(&uac()), &sentinel(&w.two), None, "Stop.", t(3))
        .unwrap();
    for bead in [&w.one, &w.two] {
        w.store().close(&Actor::Slayer, bead, t(4)).unwrap();
    }

    w.engine().pump(t(5)).unwrap();

    let told = told_unread(&w);
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains(&sentinel(&w.two).to_string()), "{told:?}");
}
