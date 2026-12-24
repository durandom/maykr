//! The contract of the Transport facade (`maykr_api::Transport`): what every
//! transport must do, the one in memory and the one over a socket alike.
//!
//! ```text
//! maykr_testkit::transport_contract!(|| Box::new(my_transport_to(echo)));
//! ```
//!
//! The expression is called once per case and must give a transport whose
//! other end answers every request with `echo`.

use maykr_api::{
    Answer, ApiError, Credentials, Envelope, ErrorCode, Hint, Reply, Request, Response, Transport,
    Verb,
};
use maykr_core::{BeadId, ProjectKey};

/// Lists the cases once; see `bead_contract`.
macro_rules! cases {
    ($($name:ident),+ $(,)?) => {
        /// Every case of the contract, by name.
        pub const CASES: &[(&str, fn(&mut dyn Transport))] = &[
            $((stringify!($name), $name)),+
        ];

        /// Expands to one test per case of the Transport contract. The
        /// argument is an expression that can be called without arguments
        /// and gives a transport in a box whose other end answers with
        /// `maykr_testkit::transport_contract::echo`.
        #[macro_export]
        macro_rules! transport_contract {
            ($make:expr) => {
                $(
                    #[test]
                    fn $name() {
                        $crate::transport_contract::run_case(stringify!($name), &mut *($make)());
                    }
                )+
            };
        }
    };
}

cases![
    a_call_brings_the_answer_back,
    the_token_arrives_as_it_was_sent,
    the_request_arrives_as_it_was_sent,
    a_refusal_comes_back_as_a_refusal,
    a_text_with_line_breaks_and_quotes_arrives_whole,
    a_long_request_arrives_whole,
    one_call_after_the_other_each_gets_its_own_answer,
    the_hints_of_the_daemon_arrive_with_the_answer,
];

/// Runs one case of the contract. Panics when the transport breaks the
/// contract, and when there is no case of that name.
pub fn run_case(name: &str, transport: &mut dyn Transport) {
    let Some((_, case)) = CASES.iter().find(|(case, _)| *case == name) else {
        panic!("the Transport contract has no case {name:?}");
    };
    case(transport);
}

/// What the other end of a transport under the contract answers: it says
/// back what it was handed, so a case can tell what arrived.
///
/// - health: the token, or `nobody`;
/// - a comment: its text;
/// - show: a refusal that names the bead;
/// - may-work: a yes, with the hints of `echo_hints`;
/// - anything else: the Project of the request.
pub fn echo(request: &Request, who: &Credentials) -> Answer {
    if request.verb == (Verb::MayWork {}) {
        return Answer {
            response: Response::Done(Reply::Work {
                allowed: true,
                why: None,
            }),
            hints: echo_hints(),
        };
    }
    echo_response(request, who).into()
}

/// The hints the other end adds to its answer to may-work.
pub fn echo_hints() -> Vec<Hint> {
    let why = ApiError::new(ErrorCode::Held, "a hold on \"maykr-1\"\nis in effect");
    vec![Hint::Stopped { why }, Hint::Mail { waiting: 2 }]
}

fn echo_response(request: &Request, who: &Credentials) -> Response {
    match &request.verb {
        Verb::Health {} => Response::Done(Reply::Health {
            version: who.token.clone().unwrap_or_else(|| "nobody".to_owned()),
        }),
        Verb::Comment { text, .. } => Response::Done(Reply::Health {
            version: text.clone(),
        }),
        Verb::Show { bead } => {
            let message = format!("there is no bead {bead}");
            Response::Refused(ApiError::new(ErrorCode::NotFound, message))
        }
        _ => Response::Done(Reply::Projects {
            projects: request.project.iter().cloned().collect(),
        }),
    }
}

fn bead() -> BeadId {
    "maykr-1".parse().expect("a bead id")
}

fn call(transport: &mut dyn Transport, token: Option<&str>, request: Request) -> Response {
    let envelope = Envelope {
        token: token.map(str::to_owned),
        request,
    };
    transport.call(&envelope).expect("an answer")
}

fn said(response: Response) -> String {
    match response {
        Response::Done(Reply::Health { version }) => version,
        other => panic!("the other end did not echo: {other:?}"),
    }
}

fn comment(text: &str) -> Request {
    Request::new(Verb::Comment {
        bead: bead(),
        text: text.to_owned(),
    })
}

fn a_call_brings_the_answer_back(transport: &mut dyn Transport) {
    let answer = call(transport, None, Request::new(Verb::Health {}));
    assert_eq!(said(answer), "nobody");
}

fn the_token_arrives_as_it_was_sent(transport: &mut dyn Transport) {
    let token = "session-token-0042";
    let answer = call(transport, Some(token), Request::new(Verb::Health {}));
    assert_eq!(said(answer), token);
}

fn the_request_arrives_as_it_was_sent(transport: &mut dyn Transport) {
    let project: ProjectKey = "maykr".parse().expect("a project key");
    let request = Request::new(Verb::ProjectList {}).in_project(project.clone());
    let answer = call(transport, None, request);
    let projects = vec![project];
    assert_eq!(answer, Response::Done(Reply::Projects { projects }));
    let answer = call(transport, None, Request::new(Verb::ProjectList {}));
    let projects = Vec::new();
    assert_eq!(answer, Response::Done(Reply::Projects { projects }));
}

fn a_refusal_comes_back_as_a_refusal(transport: &mut dyn Transport) {
    let answer = call(transport, None, Request::new(Verb::Show { bead: bead() }));
    let refusal = ApiError::new(ErrorCode::NotFound, "there is no bead maykr-1");
    assert_eq!(answer, Response::Refused(refusal));
}

fn a_text_with_line_breaks_and_quotes_arrives_whole(transport: &mut dyn Transport) {
    let text = "first line\nsecond \"line\"\r\n\ttabbed \\ and {\"json\":1}\n\nübér — 終";
    assert_eq!(said(call(transport, None, comment(text))), text);
}

fn a_long_request_arrives_whole(transport: &mut dyn Transport) {
    let text = "all work and no play\n".repeat(20_000);
    assert_eq!(said(call(transport, None, comment(&text))), text);
}

fn one_call_after_the_other_each_gets_its_own_answer(transport: &mut dyn Transport) {
    for n in 0..20 {
        let text = format!("call {n}");
        assert_eq!(said(call(transport, None, comment(&text))), text);
        let token = format!("token-{n}");
        let answer = call(transport, Some(&token), Request::new(Verb::Health {}));
        assert_eq!(said(answer), token);
    }
}

fn the_hints_of_the_daemon_arrive_with_the_answer(transport: &mut dyn Transport) {
    let envelope = |verb| Envelope {
        token: Some("session-token-0042".to_owned()),
        request: Request::new(verb),
    };
    let answer = transport
        .ask(&envelope(Verb::MayWork {}))
        .expect("an answer");
    assert_eq!(answer.hints, echo_hints());
    let may = Response::Done(Reply::Work {
        allowed: true,
        why: None,
    });
    assert_eq!(answer.response, may);
    // Who asks for the response alone gets the same response.
    assert_eq!(transport.call(&envelope(Verb::MayWork {})), Ok(may));
    // An answer without hints comes with none.
    let plain = transport
        .ask(&envelope(Verb::Health {}))
        .expect("an answer");
    assert_eq!(plain.hints, []);
    assert_eq!(said(plain.response), "session-token-0042");
}
