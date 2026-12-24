//! The hints of a Session: what the daemon adds to its answers, for whom,
//! and how they go over the wire.

use maykr_api::wire::{answer_line, answer_of, request_line, response_of};
use maykr_api::{
    Answer, ApiError, Credentials, Envelope, ErrorCode, Hint, InMemory, MAX_HINTS, Reply, Request,
    Response, Transport, Verb,
};
use maykr_core::steering::Action;
use maykr_core::{ClaimNumber, Report, Timestamp};

use super::{World, sentinel, t, world};

/// What the daemon adds to the answer of one call.
fn hints_at(w: &World, who: &Credentials, verb: Verb, now: Timestamp) -> Vec<Hint> {
    w.api().answer(&Request::new(verb), who, now).hints
}

fn hints(w: &World, who: &Credentials, verb: Verb) -> Vec<Hint> {
    hints_at(w, who, verb, t(2))
}

/// A call that does nothing: what a Session asks is beside the point.
fn look(w: &World) -> Verb {
    Verb::Show {
        bead: w.two.clone(),
    }
}

fn brief(w: &World, session: &Credentials) {
    let fetched = w.call(session, Verb::Brief { summon: None });
    assert!(fetched.is_ok(), "{fetched:?}");
}

/// The Slayer writes to the Sentinel of the first task.
fn post(w: &World, text: &str) {
    let post = Verb::Post {
        to: sentinel(&w.one),
        about: Some(w.one.clone()),
        text: text.to_owned(),
    };
    let posted = w.call(&w.slayer(), post);
    assert!(posted.is_ok(), "{posted:?}");
}

#[test]
fn a_session_without_a_brief_is_told_so_until_it_fetched_it() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);

    assert_eq!(hints(&w, &session, look(&w)), [Hint::NoBrief {}]);
    assert_eq!(hints(&w, &session, Verb::Home {}), [Hint::NoBrief {}]);
    // The answer says what holds after the request: the brief is the claim.
    assert_eq!(hints(&w, &session, Verb::Brief { summon: None }), []);
    assert_eq!(hints(&w, &session, look(&w)), []);
    assert_eq!(hints(&w, &session, Verb::Home {}), []);
}

#[test]
fn a_hold_on_the_bead_of_a_session_is_said_with_every_answer() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    brief(&w, &session);
    w.steer(&w.slayer(), Action::Hold, &w.mission);

    let said = hints(&w, &session, look(&w));

    let [Hint::Stopped { why }] = &said[..] else {
        panic!("one hint that the work stopped: {said:?}");
    };
    assert_eq!(why.code, ErrorCode::Held);
    // The answer to the question itself says it already.
    let asked = w
        .api()
        .answer(&Request::new(Verb::MayWork {}), &session, t(2));
    assert!(matches!(
        &asked.response,
        Response::Done(Reply::Work { allowed: false, .. })
    ));
    assert_eq!(asked.hints, []);
    // The hold is taken away: nothing is said any more.
    w.steer(&w.slayer(), Action::ClearHold, &w.mission);
    assert_eq!(hints(&w, &session, look(&w)), []);
}

#[test]
fn mail_that_waits_is_said_until_it_is_acknowledged() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    brief(&w, &session);
    post(&w, "Mind the other task.");

    assert_eq!(hints(&w, &session, look(&w)), [Hint::Mail { waiting: 1 }]);
    post(&w, "And the third.");
    assert_eq!(hints(&w, &session, look(&w)), [Hint::Mail { waiting: 2 }]);
    // Where the mail is shown anyway, it is not said again.
    assert_eq!(hints(&w, &session, Verb::Home {}), []);
    let inbox = w
        .api()
        .answer(&Request::new(Verb::Inbox {}), &session, t(2));
    assert_eq!(inbox.hints, []);
    let Response::Done(Reply::Mail { mail }) = inbox.response else {
        panic!("no mail");
    };
    // The answer to the last acknowledgement has no mail to speak of.
    let [first, second] = &mail[..] else {
        panic!("two mails: {mail:?}");
    };
    assert_eq!(
        hints(&w, &session, Verb::Ack { mail: first.id }),
        [Hint::Mail { waiting: 1 }]
    );
    assert_eq!(hints(&w, &session, Verb::Ack { mail: second.id }), []);
}

#[test]
fn a_lease_that_ends_soon_is_said_until_it_is_renewed() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    // The claim is made at second 1 and holds for an hour.
    brief(&w, &session);
    let until = t(3601);

    // Three quarters of the lease are gone: not yet. One second more: soon.
    assert_eq!(hints_at(&w, &session, look(&w), t(2700)), []);
    let soon = Hint::LeaseEnds {
        bead: w.one.clone(),
        claim: ClaimNumber(1),
        until,
    };
    let soon = [soon];
    assert_eq!(hints_at(&w, &session, look(&w), t(2701)), soon);
    assert_eq!(hints_at(&w, &session, look(&w), t(3601)), soon);
    // Renewed, the answer to the renewal itself says nothing of it.
    let renew = Verb::Renew {
        claim: ClaimNumber(1),
    };
    assert_eq!(hints_at(&w, &session, renew, t(3000)), []);
    assert_eq!(hints_at(&w, &session, look(&w), t(3001)), []);
}

#[test]
fn an_answer_carries_two_hints_at_most_the_most_pressing_first() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    brief(&w, &session);
    post(&w, "Mind the other task.");
    w.steer(&w.slayer(), Action::Hold, &w.mission);

    // A hold, a lease that ends and mail: the mail can wait.
    let said = hints_at(&w, &session, look(&w), t(3000));

    assert_eq!(said.len(), MAX_HINTS);
    assert!(matches!(&said[0], Hint::Stopped { why } if why.code == ErrorCode::Held));
    assert!(matches!(&said[1], Hint::LeaseEnds { .. }), "{said:?}");
    // Without the hold the mail is the second.
    w.steer(&w.slayer(), Action::ClearHold, &w.mission);
    let said = hints_at(&w, &session, look(&w), t(3000));
    assert!(matches!(&said[0], Hint::LeaseEnds { .. }), "{said:?}");
    assert_eq!(said[1], Hint::Mail { waiting: 1 });
}

#[test]
fn only_a_session_that_lives_gets_hints() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    // Nobody, a token nobody issued, and the Slayer.
    let unknown = Credentials::token("made-up-token");
    for who in [&Credentials::none(), &unknown, &w.slayer()] {
        assert_eq!(hints(&w, who, look(&w)), [], "{who:?}");
        assert_eq!(hints(&w, who, Verb::Home {}), [], "{who:?}");
    }
    // Where nobody reads a hint, none is made: the steps before a login,
    // the question `git` asks for a credential, and what a command is
    // started with.
    let credential = Verb::ForgeCredential {
        repository: "forge.example/slayer/maykr".parse().unwrap(),
    };
    let secrets = Verb::SecretEnv {
        purpose: "catalog".parse().unwrap(),
    };
    for verb in [Verb::Health {}, Verb::Challenge {}, credential, secrets] {
        assert_eq!(hints(&w, &session, verb.clone()), [], "{verb:?}");
    }
    // A Session that ends with its report is told nothing more, and its
    // token gets nothing after it.
    brief(&w, &session);
    post(&w, "Too late.");
    assert_eq!(hints(&w, &session, look(&w)), [Hint::Mail { waiting: 1 }]);
    let report = Verb::Report {
        report: Report::Done { head: None },
    };
    let last = w.api().answer(&Request::new(report), &session, t(3));
    assert!(matches!(last.response, Response::Done(_)), "{last:?}");
    assert_eq!(last.hints, []);
    assert_eq!(hints(&w, &session, look(&w)), []);
}

#[test]
fn a_refusal_is_not_said_twice() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    // A report without a brief is refused for that reason.
    let report = Verb::Report {
        report: Report::Done { head: None },
    };
    let answer = w.api().answer(&Request::new(report), &session, t(2));
    let Response::Refused(error) = &answer.response else {
        panic!("a report without a brief: {answer:?}");
    };
    assert_eq!(error.code, ErrorCode::NoSession);
    assert_eq!(answer.hints, []);
}

// The wire.

fn hinted() -> Answer {
    Answer {
        response: Response::Done(Reply::Work {
            allowed: true,
            why: None,
        }),
        hints: vec![
            Hint::Stopped {
                why: ApiError::new(ErrorCode::Held, "a hold by \"maykr-1\"\nis in effect"),
            },
            Hint::Mail { waiting: 3 },
        ],
    }
}

#[test]
fn an_answer_without_hints_is_the_line_of_its_response_alone() {
    let responses = [
        Response::Done(Reply::LoggedOut),
        Response::Refused(ApiError::new(
            ErrorCode::NotFound,
            "there is no bead maykr-9",
        )),
    ];
    for response in responses {
        let answer = Answer::from(response.clone());
        let line = serde_json::to_string(&answer).unwrap();
        assert_eq!(line, serde_json::to_string(&response).unwrap());
        assert_eq!(answer_of(&line), Ok(answer));
        assert_eq!(response_of(&line), Ok(response));
    }
}

#[test]
fn hints_go_over_the_wire_beside_the_response_and_read_back() {
    let answer = hinted();

    let line = serde_json::to_string(&answer).unwrap();

    assert!(!line.contains('\n'), "{line}");
    assert!(
        line.starts_with(
            r#"{"done":{"type":"work","allowed":true,"why":null},"hints":[{"hint":"stopped","#
        ),
        "{line}"
    );
    assert!(line.ends_with(r#"{"hint":"mail","waiting":3}]}"#), "{line}");
    assert_eq!(answer_of(&line), Ok(answer.clone()));
    // Who asks for the response alone gets it whole.
    assert_eq!(response_of(&line), Ok(answer.response));
    // Every hint has a line that reads back.
    let all = [
        Hint::NoBrief {},
        Hint::LeaseEnds {
            bead: "maykr-1".parse().unwrap(),
            claim: ClaimNumber(4),
            until: t(60),
        },
    ];
    for hint in all {
        let line = serde_json::to_string(&hint).unwrap();
        assert_eq!(serde_json::from_str::<Hint>(&line).unwrap(), hint, "{line}");
    }
    // What is no answer is no answer with hints either.
    assert!(answer_of(r#"{"hints":[]}"#).is_err());
    assert!(answer_of(r#"{"done":{"type":"logged_out"},"hints":[{"hint":"made_up"}]}"#).is_err());
}

#[test]
fn the_transport_in_memory_carries_the_hints_of_the_daemon() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    let mut api = w.api();
    let mut transport =
        InMemory::new(|request: &Request, who: &Credentials| api.answer(request, who, t(2)));
    let envelope = Envelope {
        token: session.token.clone(),
        request: Request::new(look(&w)),
    };

    let answer = transport.ask(&envelope).expect("an answer");

    assert_eq!(answer.hints, [Hint::NoBrief {}]);
    assert!(matches!(answer.response, Response::Done(Reply::Bead(_))));
    // A call for the response alone is the same call without them.
    assert_eq!(transport.call(&envelope), Ok(answer.response));
    // The line of the daemon is made from an answer or from a response.
    let line = request_line(&envelope);
    let plain = answer_line(&line, |_: &Request, _: &Credentials| {
        Response::Done(Reply::LoggedOut)
    });
    assert_eq!(plain, r#"{"done":{"type":"logged_out"}}"#);
    let with = answer_line(&line, |_: &Request, _: &Credentials| hinted());
    assert_eq!(answer_of(&with), Ok(hinted()));
    // A line that is no request is refused, without hints.
    let refused = answer_line("not json", |_: &Request, _: &Credentials| hinted());
    assert!(refused.starts_with(r#"{"refused":{"code":"bad_request","#));
    assert!(!refused.contains("hints"), "{refused}");
}
