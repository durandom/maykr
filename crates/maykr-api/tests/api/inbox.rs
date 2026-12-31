//! Post and the Inbox through the API.

use maykr_api::{Credentials, ErrorCode, InboxView, MailView, Reply, Request, Response, Verb};
use maykr_core::{Actor, BeadKind, BeadState, BeadStore, ChangeSeq, InboxKind, ProjectKey};

use super::{World, parsed, sentinel, t, uac, world};

fn mail(w: &World, session: &Credentials) -> Vec<MailView> {
    match w.call(session, Verb::Inbox {}) {
        Ok(Reply::Mail { mail }) => mail,
        other => panic!("no mail: {other:?}"),
    }
}

fn inbox(w: &World, slayer: &Credentials) -> Vec<InboxView> {
    match w.call(slayer, Verb::Inbox {}) {
        Ok(Reply::Inbox { items }) => items,
        other => panic!("no inbox: {other:?}"),
    }
}

fn posted(reply: Result<Reply, maykr_api::ApiError>) -> ChangeSeq {
    match reply {
        Ok(Reply::Posted { mail }) => mail,
        other => panic!("nothing posted: {other:?}"),
    }
}

#[test]
fn a_post_reaches_the_inbox_of_its_seat_until_it_is_acknowledged() {
    let w = world();
    let one = w.sentinel_at_work(&w.one);
    w.call(&one, Verb::Brief { summon: None }).unwrap();
    let post = Verb::Post {
        to: uac(),
        about: Some(w.one.clone()),
        text: "The workspace is in.".to_owned(),
    };
    let sent = posted(w.call(&one, post));
    w.beat(t(2));
    let coordinator = w.session(&uac());
    let got = mail(&w, &coordinator);
    let [letter] = &got[..] else {
        panic!("one mail: {got:?}");
    };
    assert_eq!(letter.id, sent);
    assert_eq!(letter.about, w.one);
    assert_eq!(letter.text, "The workspace is in.");
    assert!(matches!(&letter.from, Actor::Seat { seat, .. } if *seat == sentinel(&w.one)));
    // The sender has no mail, and acknowledges none of another seat.
    assert_eq!(mail(&w, &one), []);
    assert_eq!(w.refused(&one, Verb::Ack { mail: sent }), ErrorCode::NoMail);

    assert_eq!(
        w.call(&coordinator, Verb::Ack { mail: sent }),
        Ok(Reply::Acked { mail: sent })
    );
    assert_eq!(mail(&w, &coordinator), []);
    // Again: harmless.
    assert!(w.call(&coordinator, Verb::Ack { mail: sent }).is_ok());
}

#[test]
fn a_reply_goes_to_the_author_on_the_same_bead() {
    let w = world();
    let one = w.sentinel_at_work(&w.one);
    w.call(&one, Verb::Brief { summon: None }).unwrap();
    let post = Verb::Post {
        to: uac(),
        about: Some(w.one.clone()),
        text: "May I split it?".to_owned(),
    };
    let asked = posted(w.call(&one, post));
    w.beat(t(2));
    let coordinator = w.session(&uac());
    let reply = Verb::Reply {
        mail: asked,
        text: "Yes.".to_owned(),
    };
    let answered = posted(w.call(&coordinator, reply));
    let got = mail(&w, &one);
    assert_eq!(got.len(), 1);
    assert_eq!((got[0].id, got[0].about.clone()), (answered, w.one.clone()));
    assert_eq!(got[0].text, "Yes.");
    let none = Verb::Reply {
        mail: ChangeSeq(9999),
        text: "?".to_owned(),
    };
    assert_eq!(w.refused(&coordinator, none), ErrorCode::NoMail);
}

#[test]
fn a_post_without_a_subject_goes_on_the_tracker_and_one_to_no_seat_is_refused() {
    let w = world();
    let slayer = w.slayer();
    let post = Verb::Post {
        to: uac(),
        about: None,
        text: "Good morning.".to_owned(),
    };
    posted(w.call(&slayer, post));
    let comments = w.store().show(&w.tracker).unwrap().comments;
    assert_eq!(comments.len(), 1);
    assert_eq!(comments[0].author, Actor::Slayer);
    let nobody = Verb::Post {
        to: parsed("medic@maykr"),
        about: None,
        text: "Anyone?".to_owned(),
    };
    assert_eq!(w.refused(&slayer, nobody), ErrorCode::NoSeat);
}

#[test]
fn a_question_goes_to_the_slayer_and_the_answer_wakes_the_seat_that_asked() {
    let w = world();
    let slayer = w.slayer();
    let one = w.sentinel_at_work(&w.one);
    w.call(&one, Verb::Brief { summon: None }).unwrap();
    let ask = Verb::Ask {
        about: w.one.clone(),
        question: "Keep the old API?".to_owned(),
        options: vec!["keep".to_owned(), "break".to_owned()],
        recommendation: Some("keep".to_owned()),
    };
    let Ok(Reply::Asked { decision }) = w.call(&one, ask) else {
        panic!("no decision");
    };
    let report = maykr_core::Report::Waiting {
        on: maykr_core::WaitingOn::Bead {
            bead: decision.clone(),
        },
    };
    w.call(&one, Verb::Report { report }).unwrap();
    w.exit(&sentinel(&w.one));
    w.beat(t(2));

    let items = inbox(&w, &slayer);
    let [item] = &items[..] else {
        panic!("one decision: {items:?}");
    };
    assert_eq!(item.project, w.project);
    assert_eq!(item.bead, decision);
    assert_eq!(item.kind, InboxKind::Decision);
    assert_eq!(item.text, "Keep the old API?");
    assert_eq!(item.about, Some(w.one.clone()));
    assert_eq!(item.options, ["keep", "break"]);
    assert_eq!(item.recommendation.as_deref(), Some("keep"));
    assert_eq!(item.asked_by, Some(sentinel(&w.one)));
    let Ok(Reply::Home(home)) = w.call(&slayer, Verb::Home {}) else {
        panic!("no home");
    };
    assert_eq!(home.inbox, Some(1));

    let answer = |option: &str| Verb::Answer {
        decision: decision.clone(),
        option: Some(option.to_owned()),
        text: None,
    };
    assert_eq!(w.refused(&slayer, answer("maybe")), ErrorCode::NoOption);
    let answered = w.call_at(&slayer, answer("keep"), t(3));
    assert_eq!(
        answered,
        Ok(Reply::Answered {
            decision: decision.clone()
        })
    );
    // The same answer again changes nothing; another one is refused.
    assert!(w.call(&slayer, answer("keep")).is_ok());
    assert_eq!(w.refused(&slayer, answer("break")), ErrorCode::Answered);
    assert_eq!(inbox(&w, &slayer), []);
    let held = w.store().show(&decision).unwrap();
    assert_eq!(held.state, BeadState::Closed);
    assert_eq!(
        held.metadata.get("answer").map(String::as_str),
        Some("keep")
    );
    let answered_by = w.changes().into_iter().rev().find(|c| c.bead == decision);
    assert_eq!(answered_by.unwrap().actor, Actor::Slayer);

    w.beat(t(4));
    assert!(
        w.running(&sentinel(&w.one)).is_some(),
        "the answer wakes the seat"
    );
    let not_one = Verb::Answer {
        decision: w.one.clone(),
        option: None,
        text: Some("x".to_owned()),
    };
    assert_eq!(w.refused(&slayer, not_one), ErrorCode::NotADecision);
}

#[test]
fn a_note_of_a_session_waits_for_the_slayer_under_the_name_of_its_seat() {
    let w = world();
    let slayer = w.slayer();
    let one = w.sentinel_at_work(&w.one);
    w.call(&one, Verb::Brief { summon: None }).unwrap();
    let note = |kind| Verb::Notify {
        bead: w.one.clone(),
        kind,
        text: "The plan is ready.".to_owned(),
    };
    let bead = w.one.clone();
    assert_eq!(
        w.call(&one, note(InboxKind::Reply)),
        Ok(Reply::Notified { bead })
    );
    assert_eq!(
        w.refused(&one, note(InboxKind::Decision)),
        ErrorCode::BadRequest
    );
    let items = inbox(&w, &slayer);
    let [item] = &items[..] else {
        panic!("one note: {items:?}");
    };
    assert_eq!((&item.bead, item.kind), (&w.one, InboxKind::Reply));
    assert_eq!(
        item.text,
        format!("{}: The plan is ready.", sentinel(&w.one))
    );
    // The daemon wrote it: an agent writes no entry of the Inbox itself.
    let written = w.changes().into_iter().rev().find(|c| c.bead == w.one);
    assert_eq!(written.unwrap().actor, Actor::Daemon);

    let dismiss = Verb::Dismiss {
        bead: w.one.clone(),
    };
    let bead = w.one.clone();
    assert_eq!(w.call(&slayer, dismiss), Ok(Reply::Dismissed { bead }));
    assert_eq!(inbox(&w, &slayer), []);
}

#[test]
fn the_inbox_of_the_slayer_spans_every_project() {
    let w = world();
    let slayer = w.slayer();
    let other: ProjectKey = parsed("other");
    let add = Verb::ProjectAdd {
        project: other.clone(),
    };
    w.call(&slayer, add).unwrap();
    // Something waits in each Project. The daemon puts it there.
    for project in [&w.project, &other] {
        let parts = maykr_api::Projects::open(&w.projects, project).unwrap();
        let tracker = parts.store.list(&maykr_core::BeadFilter {
            kind: Some(BeadKind::Tracker),
            ..Default::default()
        });
        let tracker = tracker.unwrap().remove(0).id;
        let mut store = w.projects.store(project);
        let daemon = Actor::Daemon;
        let update = maykr_core::BeadUpdate::new().set_metadata("inbox.1", "notice: Look here.");
        store.update(&daemon, &tracker, update, t(1)).unwrap();
        store.add_label(&daemon, &tracker, "inbox", t(1)).unwrap();
    }
    let everywhere = inbox(&w, &slayer);
    let projects: Vec<&ProjectKey> = everywhere.iter().map(|item| &item.project).collect();
    assert_eq!(projects, [&w.project, &other]);
    // Named, it is that Project's alone.
    let request = Request::new(Verb::Inbox {}).in_project(other.clone());
    let Response::Done(Reply::Inbox { items }) = w.api().handle(&request, &slayer, t(1)) else {
        panic!("no inbox");
    };
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].project, other);
}

#[test]
fn what_waits_in_one_project_is_what_the_slayer_finds_in_its_inbox() {
    let w = world();
    let slayer = w.slayer();
    assert_eq!(w.api().waiting(&w.project), Ok(Vec::new()));
    let one = w.sentinel_at_work(&w.one);
    w.call(&one, Verb::Brief { summon: None }).unwrap();
    let ask = Verb::Ask {
        about: w.one.clone(),
        question: "Keep the old API?".to_owned(),
        options: vec!["keep".to_owned(), "break".to_owned()],
        recommendation: None,
    };
    w.call(&one, ask).unwrap();
    let note = Verb::Notify {
        bead: w.one.clone(),
        kind: InboxKind::Notice,
        text: "The plan is ready.".to_owned(),
    };
    w.call(&one, note).unwrap();

    let waiting = w.api().waiting(&w.project).unwrap();

    let mut kinds: Vec<InboxKind> = waiting.iter().map(|item| item.kind).collect();
    kinds.sort();
    assert_eq!(kinds, [InboxKind::Decision, InboxKind::Notice]);
    assert_eq!(waiting, inbox(&w, &slayer));
    // An Inbox that cannot be read is no empty one.
    w.projects.make_unavailable(&w.project);
    let error = w.api().waiting(&w.project).unwrap_err();
    assert_eq!(error.code, ErrorCode::Unavailable);
}

#[test]
fn a_session_writes_down_what_the_slayer_decided_in_it() {
    let w = world();
    let slayer = w.slayer();
    let one = w.sentinel_at_work(&w.one);
    w.call(&one, Verb::Brief { summon: None }).unwrap();
    let ask = Verb::Ask {
        about: w.one.clone(),
        question: "Keep the old API?".to_owned(),
        options: vec!["keep".to_owned(), "break".to_owned()],
        recommendation: None,
    };
    let Ok(Reply::Asked { decision }) = w.call(&one, ask) else {
        panic!("no decision");
    };
    let decided = |option: &str| Verb::Decided {
        decision: decision.clone(),
        option: Some(option.to_owned()),
        text: None,
        why: Some("Two teams use it.".to_owned()),
    };
    // The Slayer has a command of their own.
    assert_eq!(w.refused(&slayer, decided("keep")), ErrorCode::NotASeat);
    assert_eq!(w.refused(&one, decided("maybe")), ErrorCode::NoOption);
    assert_eq!(
        w.call(&one, decided("keep")),
        Ok(Reply::Answered {
            decision: decision.clone()
        })
    );
    assert_eq!(w.refused(&one, decided("break")), ErrorCode::Answered);
    assert_eq!(inbox(&w, &slayer), []);
    let held = w.store().show(&decision).unwrap();
    assert_eq!(held.metadata["answer"], "keep");
    assert_eq!(held.metadata["why"], "Two teams use it.");
    assert_eq!(held.metadata["noted-by"], sentinel(&w.one).to_string());
    // Its answer is not on its way any more: a wait for it would never end.
    let on = maykr_core::WaitingOn::Bead { bead: decision };
    let report = maykr_core::Report::Waiting { on };
    assert_eq!(w.refused(&one, Verb::Report { report }), ErrorCode::Closed);
}
