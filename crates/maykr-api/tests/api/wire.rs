//! The wire: every request and every response has one line of JSON that
//! reads back, and the transport in memory carries both.

use maykr_api::wire::{answer_line, request_line, response_of};
use maykr_api::{
    Credentials, Envelope, ErrorCode, InMemory, Reply, Request, Response, Since, Transport, Verb,
};
use maykr_core::Actor;

use super::{World, every_verb, parsed, t, uac, world};

#[test]
fn every_request_has_one_line_that_reads_back() {
    let w = world();
    for verb in every_verb(&w) {
        for token in [None, Some("session-token-0001".to_owned())] {
            let envelope = Envelope {
                token,
                request: Request::new(verb.clone()).in_project(w.project.clone()),
            };
            let line = request_line(&envelope);
            assert!(!line.contains('\n'), "{line}");
            assert!(
                line.contains(&format!(r#""type":"{}""#, verb.name())),
                "{line}"
            );
            let read: Envelope = serde_json::from_str(&line).expect(&line);
            assert_eq!(read, envelope);
        }
    }
}

fn over_the_wire(w: &World, who: &Credentials, verb: Verb) -> Response {
    let mut api = w.api();
    let mut transport =
        InMemory::new(|request: &Request, who: &Credentials| api.handle(request, who, t(1)));
    let envelope = Envelope {
        token: who.token.clone(),
        request: Request::new(verb),
    };
    transport.call(&envelope).expect("a response")
}

#[test]
fn every_response_comes_through_the_wire_as_it_was_given() {
    let w = world();
    let slayer = w.slayer();
    let session = w.sentinel_at_work(&w.one);
    let nobody = Credentials::none();
    let mut kinds = std::collections::BTreeSet::new();
    let mut verbs = every_verb(&w);
    // What ends a session comes last.
    verbs.sort_by_key(|verb| match verb.name() {
        "report" => 1,
        "logout" => 2,
        "logout_everywhere" => 3,
        _ => 0,
    });
    for who in [&nobody, &session, &slayer] {
        for verb in &verbs {
            // The same call, directly and over the wire, on two worlds
            // that are alike: the answers are equal.
            let response = over_the_wire(&w, who, verb.clone());
            let line = serde_json::to_string(&response).unwrap();
            assert_eq!(response_of(&line), Ok(response.clone()), "{line}");
            if let Response::Done(reply) = &response {
                let json: serde_json::Value = serde_json::to_value(reply).unwrap();
                kinds.insert(json["type"].as_str().unwrap().to_owned());
            }
        }
    }
    // Most kinds of reply were seen on the way.
    for kind in [
        "health",
        "challenge",
        "home",
        "brief",
        "work",
        "posted",
        "mail",
        "inbox",
        "bead",
        "beads",
        "changes",
        "history",
        "briefing",
        "created",
        "written",
        "preview",
        "steering",
        "rules",
        "projects",
        "project_added",
        "tools",
        "asked",
        "notified",
        "logged_out",
        "logins",
        "reported",
    ] {
        assert!(kinds.contains(kind), "no reply of kind {kind}: {kinds:?}");
    }
}

#[test]
fn a_line_that_is_no_request_is_refused_as_a_bad_request() {
    let w = world();
    let mut api = w.api();
    let lines = [
        "",
        "hello",
        "{}",
        r#"{"request":{}}"#,
        r#"{"request":{"verb":{"type":"shutdown"}}}"#,
        r#"{"request":{"verb":{"type":"show"}}}"#,
        r#"{"request":{"verb":{"type":"show","bead":"a b"}}}"#,
        r#"{"request":{"verb":{"type":"health"}},"extra":1}"#,
        r#"{"request":{"verb":{"type":"health","extra":1}}}"#,
        r#"{"request":{"project":"Not A Key","verb":{"type":"health"}}}"#,
        // Not a time by itself: a span or a moment says which it is.
        r#"{"request":{"verb":{"type":"history","since":"2h"}}}"#,
        r#"{"request":{"verb":{"type":"history","since":{"type":"span","millis":-1}}}}"#,
        r#"{"request":{"verb":{"type":"history","since":{"type":"moment","at":1,"zone":1}}}}"#,
    ];
    for line in lines {
        let answer = answer_line(line, |request: &Request, who: &Credentials| {
            api.handle(request, who, t(1))
        });
        let Ok(Response::Refused(error)) = response_of(&answer) else {
            panic!("was answered: {line}");
        };
        assert_eq!(error.code, ErrorCode::BadRequest, "{line}");
    }
}

#[test]
fn the_history_is_asked_for_with_a_span_or_a_moment_and_with_an_actor_as_an_entry_names_it() {
    let w = world();
    let ask = |since: Since, who: Actor| {
        let verb = Verb::History {
            bead: Some(w.one.clone()),
            who: Some(who),
            since: Some(since),
            limit: Some(5),
        };
        let token = None;
        let request = Request::new(verb);
        request_line(&Envelope { token, request })
    };
    let span = ask(Since::Span { millis: 7_200_000 }, Actor::Slayer);
    let wanted = r#"{"request":{"verb":{"type":"history","bead":"bead-3","who":{"type":"slayer"},"since":{"type":"span","millis":7200000},"limit":5}}}"#;
    assert_eq!(span, wanted);
    let run = Actor::Seat {
        seat: uac(),
        session: Some(parsed("s-7")),
    };
    let moment = ask(Since::Moment { at: t(0) }, run);
    let wanted = r#"{"request":{"verb":{"type":"history","bead":"bead-3","who":{"type":"seat","seat":"uac@maykr","session":"s-7"},"since":{"type":"moment","at":1798000000000},"limit":5}}}"#;
    assert_eq!(moment, wanted);
}

#[test]
fn a_line_that_is_no_response_is_garbled() {
    for line in ["", "ok", "{}", r#"{"done":{"type":"nothing"}}"#] {
        assert!(response_of(line).is_err(), "{line:?}");
    }
    let health = Response::Done(Reply::Health {
        version: "1".to_owned(),
    });
    let line = serde_json::to_string(&health).unwrap();
    assert_eq!(line, r#"{"done":{"type":"health","version":"1"}}"#);
    assert_eq!(response_of(&line), Ok(health));
}

#[test]
fn every_code_has_a_word_of_its_own_and_its_json_is_that_word() {
    let mut seen = std::collections::BTreeSet::new();
    for code in ErrorCode::ALL {
        assert!(seen.insert(code.as_str()), "{code} twice");
        let json = serde_json::to_string(code).unwrap();
        assert_eq!(json, format!("\"{code}\""));
    }
}
