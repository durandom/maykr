//! The scenarios of `docs/scenarios.md` that run on the session lifecycle,
//! Post and the Inbox, each as one test from the first change to the last.

use maykr_core::{
    Actor, BeadState, BeadStore, ChangeKind, ClaimNumber, Report, SeatAddress, WaitingOn,
};
use maykr_engine::{InboxItem, WAITING_ON};

use super::{LEASE, World, ganymede, sentinel, t, triton, uac, world};

fn agent(seat: &SeatAddress) -> Actor {
    Actor::Seat {
        seat: seat.clone(),
        session: None,
    }
}

/// The bead has the one owner it had from the start: the Sentinel seat,
/// under its first claim, and nobody ever claimed it again.
fn one_owner_throughout(w: &World, what: &str) {
    let owner = w
        .owner(&w.two)
        .unwrap_or_else(|| panic!("{what}: no owner"));
    assert_eq!(owner.seat, sentinel(&w.two), "{what}");
    assert_eq!(owner.claim, ClaimNumber(1), "{what}");
    let claims = w.changes_to(&w.two);
    let claimed = |(_, what): &&(Actor, ChangeKind)| matches!(what, ChangeKind::Claimed { .. });
    assert_eq!(claims.iter().filter(claimed).count(), 1, "{what}");
    // And no seat ever has two sessions.
    let mut seats: Vec<SeatAddress> = Vec::new();
    for (_, id) in w.mux.running() {
        assert!(
            !seats.contains(id.seat()),
            "{what}: two sessions for {}",
            id.seat()
        );
        seats.push(id.seat().clone());
    }
}

/// Scenario 3: a question in the middle of the build goes from the Sentinel
/// over the coordinating role to the Slayer, and the answer flows back.
#[test]
fn a_question_mid_build_reaches_the_slayer_and_the_answer_flows_back() {
    let w = world();
    let sentinel = sentinel(&w.two);
    // Start: the Sentinel runs on triton and owns its bead.
    w.at_work(&w.two, "s-1");
    let mut engine = w.engine();
    one_owner_throughout(&w, "start");

    // 1. The Sentinel posts its question to the coordinating role and
    //    reports that it waits on it. Its session ends.
    let (_, s1) = w.session_of(&sentinel).unwrap();
    let question = engine
        .post(
            &agent(&sentinel),
            &uac(),
            Some(&w.two),
            "Old API or new?",
            t(10),
        )
        .unwrap();
    let waiting = Report::Waiting {
        on: WaitingOn::Seat { seat: uac() },
    };
    engine.report(&s1, waiting, t(11)).unwrap();
    w.exit(&sentinel);
    engine.pump(t(12)).unwrap();
    assert_eq!(engine.tick(t(12)).unwrap().crashed, [], "it reported");
    let bead = w.store.show(&w.two).unwrap();
    assert_eq!(bead.metadata[WAITING_ON], "uac@maykr");
    assert_eq!(bead.state, BeadState::InProgress);
    one_owner_throughout(&w, "the Sentinel waits");

    // 2. The post woke the coordinating role, and only it.
    assert_eq!(w.mux.running().len(), 1);
    assert_eq!(w.mux.running()[0].0, ganymede());
    let briefs = w.fetch(&mut engine, &uac(), t(13));
    assert_eq!(briefs.len(), 1);
    assert_eq!(briefs[0].bead, w.two);
    assert_eq!(briefs[0].mail.len(), 1);
    assert_eq!(briefs[0].mail[0].id, question);
    assert_eq!(briefs[0].mail[0].text, "Old API or new?");

    // 3. It cannot decide and asks the Slayer. With the question on a
    //    bead, the mail is handled. It reports waiting and ends.
    let options = ["Old".to_owned(), "New".to_owned()];
    let decision = engine
        .ask(
            &uac(),
            &w.two,
            "Old API or new?",
            &options,
            Some("New"),
            t(14),
        )
        .unwrap();
    engine.ack(&uac(), question, t(15)).unwrap();
    let (_, u1) = w.session_of(&uac()).unwrap();
    let on_decision = WaitingOn::Bead {
        bead: decision.clone(),
    };
    engine
        .report(&u1, Report::Waiting { on: on_decision }, t(16))
        .unwrap();
    w.exit(&uac());

    // The decision waits in the Inbox. No model runs or is woken, the
    // decision is no ready work, and the Sentinel does not expire.
    let pumped = engine.pump(t(17)).unwrap();
    assert_eq!(pumped.summons, []);
    let far = t(17 + 10 * LEASE);
    let ticked = engine.tick(far).unwrap();
    assert_eq!(
        (ticked.crashed, ticked.expired, ticked.summons),
        (vec![], vec![], vec![])
    );
    assert_eq!(w.mux.running(), []);
    let waits = engine.inbox_slayer().unwrap();
    assert_eq!(
        waits,
        [InboxItem::Decision {
            bead: decision.clone(),
            about: Some(w.two.clone()),
            question: "Old API or new?".to_owned(),
            options: options.to_vec(),
            recommendation: Some("New".to_owned()),
            asked_by: Some(uac()),
        }]
    );
    let ready = w.store.ready().unwrap();
    assert!(ready.iter().all(|bead| bead.id != decision));
    one_owner_throughout(&w, "the decision waits");

    // 4. The Slayer answers. The coordinating role is woken: a new
    //    session, the old one is gone.
    engine
        .answer(&decision, Some("New"), None, &Actor::Slayer, far)
        .unwrap();
    engine.pump(far).unwrap();
    assert_eq!(engine.inbox_slayer().unwrap(), []);
    let running = w.mux.running();
    assert_eq!(running.len(), 1);
    assert_eq!((&running[0].0, running[0].1.seat()), (&ganymede(), &uac()));
    let briefs = w.fetch(&mut engine, &uac(), far);
    assert_eq!(briefs.len(), 1);
    assert_eq!(briefs[0].bead, decision);
    assert_eq!(briefs[0].reason, "The Slayer answered this decision.");
    assert_eq!(briefs[0].mail, [], "the question was handled");
    assert_eq!(w.store.show(&decision).unwrap().metadata["answer"], "New");

    // 5. It relays the answer by post, in reply to the question, and ends.
    let answer = engine
        .reply(&agent(&uac()), question, "The Slayer says: new.", far)
        .unwrap();
    let (_, u2) = w.session_of(&uac()).unwrap();
    assert_ne!(u2, u1);
    engine
        .report(&u2, Report::Done { head: None }, far)
        .unwrap();
    w.exit(&uac());

    // 6. The Sentinel seat is woken again, on its Arena, with the answer
    //    in its mail and its old claim.
    engine.pump(far).unwrap();
    engine.tick(far).unwrap();
    let running = w.mux.running();
    assert_eq!(running.len(), 1);
    assert_eq!((&running[0].0, running[0].1.seat()), (&triton(), &sentinel));
    let briefs = w.fetch(&mut engine, &sentinel, far);
    assert_eq!(briefs.len(), 1);
    assert_eq!(briefs[0].claim, Some(ClaimNumber(1)));
    assert_eq!(briefs[0].mail.len(), 1);
    assert_eq!(briefs[0].mail[0].id, answer);
    assert_eq!(briefs[0].mail[0].text, "The Slayer says: new.");
    assert_eq!(briefs[0].mail[0].from, agent(&uac()));
    let (_, s2) = w.session_of(&sentinel).unwrap();
    assert_eq!(engine.may_work(&s2, far), Ok(()));
    // It has a session again: it no longer waits, and its lease runs.
    let bead = w.store.show(&w.two).unwrap();
    assert!(!bead.metadata.contains_key(WAITING_ON));
    assert!(bead.owner.unwrap().lease_until > far);
    engine.ack(&sentinel, answer, far).unwrap();
    assert_eq!(engine.inbox(&sentinel).unwrap(), []);
    one_owner_throughout(&w, "the answer is back");

    // Four sessions carried it: the Sentinel, the coordinating role
    // twice, the Sentinel again. No human typed into any of them.
    let seats: Vec<SeatAddress> = w
        .mux
        .started()
        .iter()
        .map(|(_, id)| id.seat().clone())
        .collect();
    assert_eq!(seats, [sentinel.clone(), uac(), uac(), sentinel]);
    assert_eq!(engine.pump(far).unwrap().summons, []);
}
