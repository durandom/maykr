//! The wire: every request and every response has one line of JSON that
//! reads back, and the transport in memory carries both.

use maykr_api::wire::{answer_line, read_line, request_line, response_of};
use maykr_api::{
    CameFrom, Credentials, Envelope, ErrorCode, InMemory, OpeningView, ProjectProblem, Reply,
    Request, Response, SeatOpenedView, ShownView, SwitchedView, Transport, Verb, WhichSession,
};
use maykr_core::harness::Choice;

use super::{World, every_verb, opening, parsed, sentinel, t, uac, world};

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
        "sessions",
        "session_shown",
        "session_switched",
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

/// What the opener and the switch say on the wire, in letters: a surface
/// of another version than the daemon's reads these lines.
#[test]
fn the_new_verbs_and_answers_read_back_as_written() {
    let requests = [
        (
            Request::new(Verb::Openings {}).in_project(parsed("maykr")),
            r#"{"project":"maykr","verb":{"type":"openings"}}"#,
        ),
        (
            Request::new(Verb::SeatOpen {
                interactive: Some(true),
                role: parsed("uac"),
                harness: Some("alpha".to_owned()),
                yolo: Some(false),
                asked_from: Some("terminal:1".to_owned()),
            }),
            r#"{"verb":{"type":"seat_open","role":"uac","harness":"alpha","yolo":false,"interactive":true,"asked_from":"terminal:1"}}"#,
        ),
        // What was not chosen is not there, and not chosen is not "no".
        (
            Request::new(opening("uac")),
            r#"{"verb":{"type":"seat_open","role":"uac"}}"#,
        ),
        (
            Request::new(Verb::SessionSwitch {
                session: WhichSession::Seat(sentinel(&parsed("maykr-7"))),
                asked_from: Some("terminal:1".to_owned()),
            }),
            r#"{"verb":{"type":"session_switch","session":{"seat":"sentinel@maykr/maykr-7"},"asked_from":"terminal:1"}}"#,
        ),
        (
            Request::new(Verb::SessionSwitch {
                session: WhichSession::Summon(parsed("7:opened:uac@maykr")),
                asked_from: None,
            }),
            r#"{"verb":{"type":"session_switch","session":{"summon":"7:opened:uac@maykr"}}}"#,
        ),
    ];
    for (request, line) in requests {
        assert_eq!(serde_json::to_string(&request).unwrap(), line);
        assert_eq!(serde_json::from_str::<Request>(line).unwrap(), request);
    }

    let opened = SeatOpenedView {
        seat: uac(),
        summon: parsed("7:opened:uac@maykr"),
        arena: parsed("ganymede"),
        started: Some(Choice {
            interactive: true,
            harness: "alpha".to_owned(),
            yolo: false,
        }),
        stays: true,
        shown: ShownView::Yes {
            apps: vec!["laptop".to_owned()],
        },
    };
    let switched = |shown| {
        Reply::SessionSwitched(Box::new(SwitchedView {
            seat: uac(),
            summon: parsed("7:opened:uac@maykr"),
            arena: parsed("ganymede"),
            shown,
        }))
    };
    let replies = [
        (
            Reply::Openings {
                openings: vec![OpeningView {
                    interactive: true,
                    role: parsed("uac"),
                    seat: uac(),
                    arena: parsed("ganymede"),
                    harness: "alpha".to_owned(),
                    harnesses: vec!["alpha".to_owned(), "beta".to_owned()],
                    yolo: true,
                }],
            },
            r#"{"type":"openings","openings":[{"role":"uac","seat":"uac@maykr","arena":"ganymede","harness":"alpha","harnesses":["alpha","beta"],"yolo":true,"interactive":true}]}"#,
        ),
        // An empty list is left out, also one of what can be chosen.
        (
            Reply::Openings { openings: vec![] },
            r#"{"type":"openings"}"#,
        ),
        (
            Reply::Openings {
                openings: vec![OpeningView {
                    interactive: false,
                    role: parsed("uac"),
                    seat: uac(),
                    arena: parsed("ganymede"),
                    harness: "alpha".to_owned(),
                    harnesses: vec![],
                    yolo: false,
                }],
            },
            r#"{"type":"openings","openings":[{"role":"uac","seat":"uac@maykr","arena":"ganymede","harness":"alpha","yolo":false,"interactive":false}]}"#,
        ),
        (
            Reply::SeatOpened(Box::new(opened.clone())),
            r#"{"type":"seat_opened","seat":"uac@maykr","summon":"7:opened:uac@maykr","arena":"ganymede","started":{"harness":"alpha","yolo":false,"interactive":true},"stays":true,"shown":{"is":"yes","apps":["laptop"]}}"#,
        ),
        // One ran already, and the daemon ends it as it does any other.
        (
            Reply::SeatOpened(Box::new(SeatOpenedView {
                started: None,
                stays: false,
                shown: ShownView::No {
                    why: "no app is connected".to_owned(),
                },
                ..opened
            })),
            r#"{"type":"seat_opened","seat":"uac@maykr","summon":"7:opened:uac@maykr","arena":"ganymede","stays":false,"shown":{"is":"no","why":"no app is connected"}}"#,
        ),
        (
            switched(ShownView::Yes {
                apps: vec!["laptop".to_owned()],
            }),
            r#"{"type":"session_switched","seat":"uac@maykr","summon":"7:opened:uac@maykr","arena":"ganymede","shown":{"is":"yes","apps":["laptop"]}}"#,
        ),
        (
            switched(ShownView::No {
                why: "no app is connected".to_owned(),
            }),
            r#"{"type":"session_switched","seat":"uac@maykr","summon":"7:opened:uac@maykr","arena":"ganymede","shown":{"is":"no","why":"no app is connected"}}"#,
        ),
        // A Project that cannot be opened is named beside the sessions of
        // the others, and only then.
        (
            Reply::Sessions {
                arenas: vec![],
                sessions: vec![],
                problems: vec![ProjectProblem {
                    project: parsed("other"),
                    problem: "its rules cannot be read".to_owned(),
                }],
            },
            r#"{"type":"sessions","arenas":[],"sessions":[],"problems":[{"project":"other","problem":"its rules cannot be read"}]}"#,
        ),
        (
            Reply::Sessions {
                arenas: vec![],
                sessions: vec![],
                problems: vec![],
            },
            r#"{"type":"sessions","arenas":[],"sessions":[]}"#,
        ),
    ];
    for (reply, line) in replies {
        assert_eq!(serde_json::to_string(&reply).unwrap(), line);
        assert_eq!(serde_json::from_str::<Reply>(line).unwrap(), reply);
    }

    assert_eq!(ErrorCode::NoHarness.as_str(), "no_harness");
}

/// A surface makes its lines of the types the daemon reads them with. So one
/// that cannot be read comes from another version, from a browser that was
/// open while maykr was installed for one, and the Slayer in front of it can
/// make nothing of the name of a field alone.
#[test]
fn a_request_of_another_version_is_told_so() {
    let refusal = |verb: &str| {
        let line = format!(r#"{{"request":{{"verb":{verb}}}}}"#);
        let refused = read_line(&line).expect_err(verb);
        assert_eq!(refused.code, ErrorCode::BadRequest);
        refused.message
    };
    for (verb, what) in [
        // What the surfaces of the version before sent for an opening.
        (r#"{"type":"seat_open"}"#, "missing field `role`"),
        // What those of this version send to a daemon that knows less.
        (
            r#"{"type":"health","role":"uac"}"#,
            "unknown field `role`, there are no fields",
        ),
        (r#"{"type":"shutdown"}"#, "unknown variant `shutdown`"),
    ] {
        let said = refusal(verb);
        assert!(said.contains(what), "{verb}: {said}");
        assert!(said.contains("of another version"), "{verb}: {said}");
        assert!(said.contains("start it again"), "{verb}: {said}");
    }
}

/// There is no role an opening means when it names none: a line of an older
/// surface is refused, and opens nothing.
#[test]
fn seat_open_without_a_role_is_a_bad_request() {
    let w = world();
    let mut api = w.api();
    let token = w.slayer().token.expect("a token");
    let mut code = |verb: &str| {
        let line = format!(r#"{{"token":"{token}","request":{{"verb":{verb}}}}}"#);
        let answer = answer_line(&line, |request: &Request, who: &Credentials| {
            api.handle(request, who, t(1))
        });
        match response_of(&answer) {
            Ok(Response::Refused(error)) => Some(error.code),
            Ok(Response::Done(_)) => None,
            other => panic!("no answer: {other:?}"),
        }
    };
    let bad = Some(ErrorCode::BadRequest);

    for verb in [
        r#"{"type":"seat_open"}"#,
        r#"{"type":"seat_open","yolo":true}"#,
        // Nor is there a seat in place of the role, or a yes in letters.
        r#"{"type":"seat_open","role":"uac@maykr"}"#,
        r#"{"type":"seat_open","role":"uac","yolo":"yes"}"#,
        r#"{"type":"seat_open","role":"uac","token":"x"}"#,
        r#"{"type":"openings","role":"uac"}"#,
        r#"{"type":"session_switch"}"#,
    ] {
        assert_eq!(code(verb), bad, "{verb}");
    }
    assert_eq!(w.projects.mux().started(), []);

    assert_eq!(code(r#"{"type":"seat_open","role":"uac"}"#), None);
    assert_eq!(w.projects.mux().started().len(), 1);
}

/// Which way a call came decides who a call without a token is. The
/// daemon's listener says it, and never the caller.
#[test]
fn no_line_can_say_where_it_came_from() {
    let plain = r#"{"request":{"verb":{"type":"home"}}}"#;
    let (_, credentials) = read_line(plain).expect(plain);
    assert_eq!(credentials.from, CameFrom::Network);
    let word = r#""from":"socket""#;
    for line in [
        format!(r#"{{{word},"request":{{"verb":{{"type":"home"}}}}}}"#),
        format!(r#"{{"request":{{{word},"verb":{{"type":"home"}}}}}}"#),
        format!(r#"{{"request":{{"verb":{{{word},"type":"home"}}}}}}"#),
        format!(r#"{{"token":{{{word}}},"request":{{"verb":{{"type":"home"}}}}}}"#),
        r#"{"came_from":"Socket","request":{"verb":{"type":"home"}}}"#.to_owned(),
        r#"{"credentials":{"from":"Socket"},"request":{"verb":{"type":"home"}}}"#.to_owned(),
    ] {
        let refused = read_line(&line).expect_err(&line);
        assert_eq!(refused.code, ErrorCode::BadRequest, "{line}");
    }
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
