//! From a command line to the one request it makes: every verb of the API
//! has a command, and a request carries the token of the environment, the
//! Project meant and nothing about who is calling.

use std::collections::{BTreeMap, BTreeSet};

use maykr_api::{
    Envelope, ErrorCode, Reply, Request, Response, Transport, TransportError, Verb, WhichSession,
};
use maykr_cli::{Env, PROJECT_ENV, TOKEN_ENV};
use maykr_core::steering::Action;
use maykr_core::{BeadKind, BeadState, ChangeSeq, ClaimNumber, InboxKind, Report, WaitingOn};

use super::{BIN, adopt, asking, busy, command_of, parsed};

/// A daemon that keeps what it is sent and says the same to everything.
#[derive(Default)]
struct Recorder {
    seen: Vec<Envelope>,
}

impl Transport for Recorder {
    fn call(&mut self, envelope: &Envelope) -> Result<Response, TransportError> {
        self.seen.push(envelope.clone());
        let version = "recorded".to_owned();
        Ok(Response::Done(Reply::Health { version }))
    }
}

/// The one request a command line makes, in an environment.
fn sent_in(env: &Env, line: &[&str]) -> Envelope {
    let args: Vec<String> = line.iter().map(|arg| (*arg).to_owned()).collect();
    let mut recorder = Recorder::default();
    let out = maykr_cli::run(&args, env, &mut recorder);
    assert_eq!(out.code, 0, "maykr {}: {}", line.join(" "), out.stdout);
    let [envelope] = &recorder.seen[..] else {
        panic!(
            "maykr {} made {} requests",
            line.join(" "),
            recorder.seen.len()
        );
    };
    envelope.clone()
}

pub(super) fn verb(line: &[&str]) -> Verb {
    let env = Env::new(BIN).with(TOKEN_ENV, "a-token");
    let envelope = sent_in(&env, line);
    assert_eq!(envelope.token.as_deref(), Some("a-token"));
    assert_eq!(envelope.request.project, None);
    envelope.request.verb
}

#[test]
fn every_example_of_the_help_is_a_command_line_that_makes_one_request() {
    for command in asking() {
        for example in command.examples {
            // The examples quote as a shell does.
            let mut words: Vec<String> = Vec::new();
            let mut quoted = false;
            let mut word = String::new();
            for c in example.strip_prefix("maykr ").expect(example).chars() {
                match c {
                    '\\' => {}
                    '"' => quoted = !quoted,
                    ' ' if !quoted => words.push(std::mem::take(&mut word)),
                    c => word.push(c),
                }
            }
            words.push(word);
            // What stands for a value in an example is no value.
            let stands_in = |word: &String| word.contains("...") || word.starts_with('<');
            if words.iter().any(stands_in) {
                continue;
            }
            let line: Vec<&str> = words.iter().map(String::as_str).collect();
            let made = sent_in(&adopt::env(), &line).request.verb;
            // With a role `open` opens, without one it lists.
            let opens = command.path == ["open"] && line.len() > 1;
            // And with `--apply` `onboard open` opens, without it it looks.
            let applies = command.path == ["onboard", "open"] && line.contains(&"--apply");
            let own = (command.build)(&Default::default()).map(|verb| verb.name());
            if let Ok(own) = own {
                let own = match (opens, applies) {
                    (true, _) => "seat_open",
                    (_, true) => "onboard_open",
                    _ => own,
                };
                assert_eq!(made.name(), own, "{example}");
            }
        }
    }
}

#[test]
fn every_verb_of_the_api_has_a_command() {
    let b = busy();
    let mut made = BTreeSet::from(["home"]);
    let env = super::piped();
    assert_eq!(sent_in(&env, &[]).request.verb, Verb::Home {});
    let mut commands = BTreeSet::new();
    for line in b.lines() {
        let line: Vec<&str> = line.iter().map(String::as_str).collect();
        made.insert(sent_in(&env, &line).request.verb.name());
        commands.insert(command_of(&b.lines()[commands.len()]).name());
    }
    // The second step of the proof is the same command with its flags.
    let login = ["login", "--challenge", "c", "--proof", "p"];
    made.insert(sent_in(&env, &login).request.verb.name());
    // So is the logout from every device.
    let everywhere = ["logout", "--everywhere"];
    made.insert(sent_in(&env, &everywhere).request.verb.name());
    // And what can be opened: `open` without a role.
    made.insert(sent_in(&env, &["open"]).request.verb.name());
    // And a move: an update with another parent.
    let moved = ["update", "maykr-7", "--no-parent"];
    made.insert(sent_in(&env, &moved).request.verb.name());
    // And the opening of an onboarding session: the look with `--apply`.
    let opening = ["onboard", "open", "~/work/widget", "--apply"];
    made.insert(sent_in(&env, &opening).request.verb.name());
    let verbs: BTreeSet<&str> = Verb::NAMES.iter().copied().collect();
    assert_eq!(made, verbs);
    // And the lines of the tests are one per command.
    let all: BTreeSet<String> = asking().map(|command| command.name()).collect();
    assert_eq!(commands, all);
    assert_eq!(b.lines().len(), asking().count());
}

#[test]
fn a_request_carries_the_token_of_the_environment_and_names_no_actor() {
    let none = sent_in(&Env::new(BIN), &["inbox"]);
    assert_eq!(none.token, None);
    let empty = sent_in(&Env::new(BIN).with(TOKEN_ENV, ""), &["inbox"]);
    assert_eq!(empty.token, None);
    let env = Env::new(BIN).with(TOKEN_ENV, "session-token-0007");
    let some = sent_in(&env, &["inbox"]);
    assert_eq!(some.token.as_deref(), Some("session-token-0007"));
    // What goes over the wire has the token, the verb, and nothing else:
    // no word about who is calling.
    let line = maykr_api::wire::request_line(&some);
    let wire = r#"{"token":"session-token-0007","request":{"verb":{"type":"inbox"}}}"#;
    assert_eq!(line, wire);
    // Nothing else in the environment makes it into the request.
    let env = Env::new(BIN)
        .with("VEGA_ACTOR", "slayer")
        .with("MAYKR_ACTOR", "slayer")
        .with("USER", "slayer")
        .with("MAYKR_SEAT", "uac@maykr")
        .with("MAYKR_SESSION", "s1");
    assert_eq!(sent_in(&env, &["inbox"]), none);
}

#[test]
fn the_project_comes_from_the_flag_or_the_environment_and_the_flag_wins() {
    let env = Env::new(BIN).with(PROJECT_ENV, "maykr");
    let project = |env: &Env, line: &[&str]| sent_in(env, line).request.project;
    assert_eq!(project(&Env::new(BIN), &["ready"]), None);
    assert_eq!(project(&env, &["ready"]), Some(parsed("maykr")));
    assert_eq!(
        project(&env, &["ready", "--project", "other"]),
        Some(parsed("other"))
    );
    assert_eq!(
        project(&env, &["--project=other", "ready"]),
        Some(parsed("other"))
    );
    assert_eq!(
        project(&Env::new(BIN), &["--project", "other"]),
        Some(parsed("other"))
    );
}

#[test]
fn the_arguments_and_flags_of_a_command_become_the_fields_of_its_verb() {
    let head = "a".repeat(40);
    let cases: Vec<(Vec<&str>, Verb)> = vec![
        (vec!["brief"], Verb::Brief { summon: None }),
        (
            vec!["brief", "41:r4-assign:sentinel@maykr/maykr-7"],
            Verb::Brief {
                summon: Some(parsed("41:r4-assign:sentinel@maykr/maykr-7")),
            },
        ),
        (
            vec!["renew", "--claim", "3"],
            Verb::Renew {
                claim: ClaimNumber(3),
            },
        ),
        (
            vec!["release", "--claim=3"],
            Verb::Release {
                claim: ClaimNumber(3),
            },
        ),
        (
            vec!["report", "done"],
            Verb::Report {
                report: Report::Done { head: None },
            },
        ),
        (
            vec!["report", "done", "--head", &head],
            Verb::Report {
                report: Report::Done {
                    head: Some(parsed(&head)),
                },
            },
        ),
        (
            vec!["report", "waiting", "--bead", "maykr-12"],
            Verb::Report {
                report: Report::Waiting {
                    on: WaitingOn::Bead {
                        bead: parsed("maykr-12"),
                    },
                },
            },
        ),
        (
            vec!["report", "waiting", "--seat", "uac@maykr"],
            Verb::Report {
                report: Report::Waiting {
                    on: WaitingOn::Seat {
                        seat: parsed("uac@maykr"),
                    },
                },
            },
        ),
        (
            vec!["report", "waiting", "--slayer"],
            Verb::Report {
                report: Report::Waiting {
                    on: WaitingOn::Slayer,
                },
            },
        ),
        (
            vec!["report", "gave-up", "--reason", "The host is gone."],
            Verb::Report {
                report: Report::GaveUp {
                    reason: "The host is gone.".to_owned(),
                },
            },
        ),
        (
            vec!["post", "uac@maykr", "The model is in."],
            Verb::Post {
                to: parsed("uac@maykr"),
                about: None,
                text: "The model is in.".to_owned(),
            },
        ),
        (
            vec!["post", "--about", "maykr-7", "uac@maykr", "In."],
            Verb::Post {
                to: parsed("uac@maykr"),
                about: Some(parsed("maykr-7")),
                text: "In.".to_owned(),
            },
        ),
        (
            vec!["reply", "57", "Yes."],
            Verb::Reply {
                mail: ChangeSeq(57),
                text: "Yes.".to_owned(),
            },
        ),
        (
            vec!["ack", "57"],
            Verb::Ack {
                mail: ChangeSeq(57),
            },
        ),
        (
            vec![
                "ask",
                "maykr-7",
                "Keep it?",
                "--option",
                "keep",
                "--option",
                "break",
                "--recommend",
                "keep",
            ],
            Verb::Ask {
                about: parsed("maykr-7"),
                question: "Keep it?".to_owned(),
                options: vec!["keep".to_owned(), "break".to_owned()],
                recommendation: Some("keep".to_owned()),
            },
        ),
        (
            vec!["notify", "maykr-7", "Done."],
            Verb::Notify {
                bead: parsed("maykr-7"),
                kind: InboxKind::Notice,
                text: "Done.".to_owned(),
            },
        ),
        (
            vec!["notify", "maykr-7", "The plan.", "--kind", "reply"],
            Verb::Notify {
                bead: parsed("maykr-7"),
                kind: InboxKind::Reply,
                text: "The plan.".to_owned(),
            },
        ),
        (vec!["notify", "list"], Verb::Inbox {}),
        (
            vec![
                "answer",
                "maykr-12",
                "--option",
                "keep",
                "--text",
                "As before.",
            ],
            Verb::Answer {
                decision: parsed("maykr-12"),
                option: Some("keep".to_owned()),
                text: Some("As before.".to_owned()),
            },
        ),
        (
            vec![
                "decided",
                "maykr-12",
                "--option",
                "keep",
                "--why",
                "Two teams use it.",
            ],
            Verb::Decided {
                decision: parsed("maykr-12"),
                option: Some("keep".to_owned()),
                text: None,
                why: Some("Two teams use it.".to_owned()),
            },
        ),
        (
            vec!["list"],
            Verb::List {
                kind: None,
                state: None,
                label: None,
                parent: None,
                assigned: None,
                steering: false,
                limit: Some(100),
            },
        ),
        (
            vec![
                "list",
                "--kind",
                "task",
                "--state",
                "in_progress",
                "--label",
                "parser",
                "--parent",
                "maykr-1",
                "--assigned",
                "sentinel@maykr/maykr-7",
                "--limit",
                "5",
                "--fields",
                "owner",
            ],
            Verb::List {
                kind: Some(BeadKind::Task),
                state: Some(BeadState::InProgress),
                label: Some("parser".to_owned()),
                parent: Some(parsed("maykr-1")),
                assigned: Some(parsed("sentinel@maykr/maykr-7")),
                steering: false,
                limit: Some(5),
            },
        ),
        (
            vec!["list", "--kind", "epic", "--fields", "steering"],
            Verb::List {
                kind: Some(BeadKind::Epic),
                state: None,
                label: None,
                parent: None,
                assigned: None,
                steering: true,
                limit: Some(100),
            },
        ),
        (vec!["ready"], Verb::Ready { limit: Some(100) }),
        (vec!["waits"], Verb::Waits { limit: Some(100) }),
        (
            vec!["waits", "--limit", "5"],
            Verb::Waits { limit: Some(5) },
        ),
        (vec!["session", "list"], Verb::Sessions {}),
        (
            vec!["session", "show", "uac@maykr"],
            Verb::SessionShow {
                session: WhichSession::Seat(parsed("uac@maykr")),
            },
        ),
        (
            vec!["session", "show", "41:r4-assign:sentinel@maykr/maykr-7"],
            Verb::SessionShow {
                session: WhichSession::Summon(parsed("41:r4-assign:sentinel@maykr/maykr-7")),
            },
        ),
        (
            vec!["session", "switch", "uac@maykr"],
            Verb::SessionSwitch {
                session: WhichSession::Seat(parsed("uac@maykr")),
                asked_from: None,
            },
        ),
        (
            vec!["session", "switch", "41:r4-assign:sentinel@maykr/maykr-7"],
            Verb::SessionSwitch {
                session: WhichSession::Summon(parsed("41:r4-assign:sentinel@maykr/maykr-7")),
                asked_from: None,
            },
        ),
        (vec!["open"], Verb::Openings {}),
        (
            // What is not said is left to the role file.
            vec!["open", "uac"],
            Verb::SeatOpen {
                interactive: None,
                role: parsed("uac"),
                harness: None,
                yolo: None,
                asked_from: None,
            },
        ),
        (
            vec!["open", "pm", "--harness", "beta", "--yolo", "on"],
            Verb::SeatOpen {
                interactive: None,
                role: parsed("pm"),
                harness: Some("beta".to_owned()),
                yolo: Some(true),
                asked_from: None,
            },
        ),
        (
            vec!["open", "pm", "--yolo=off", "--interactive", "off"],
            Verb::SeatOpen {
                interactive: Some(false),
                role: parsed("pm"),
                harness: None,
                yolo: Some(false),
                asked_from: None,
            },
        ),
        (
            vec!["changes"],
            Verb::Changes {
                since: ChangeSeq(0),
                bead: None,
                limit: Some(100),
            },
        ),
        (
            vec!["changes", "--since", "120", "--limit", "10"],
            Verb::Changes {
                since: ChangeSeq(120),
                bead: None,
                limit: Some(10),
            },
        ),
        (
            vec!["changes", "--bead", "maykr-7"],
            Verb::Changes {
                since: ChangeSeq(0),
                bead: Some(parsed("maykr-7")),
                limit: Some(100),
            },
        ),
        (
            vec!["history"],
            Verb::History {
                bead: None,
                who: None,
                since: None,
                limit: Some(100),
            },
        ),
        (
            vec![
                "history", "--bead", "maykr-1", "--who", "slayer", "--since", "2h", "--limit", "10",
            ],
            Verb::History {
                bead: Some(parsed("maykr-1")),
                who: Some(maykr_core::Actor::Slayer),
                since: Some(maykr_api::Since::Span { millis: 7_200_000 }),
                limit: Some(10),
            },
        ),
        (
            vec![
                "create",
                "task",
                "Add the model",
                "--parent",
                "maykr-1",
                "--description",
                "Why.",
                "--acceptance",
                "Green.",
            ],
            Verb::Create {
                kind: BeadKind::Task,
                title: "Add the model".to_owned(),
                description: "Why.".to_owned(),
                acceptance: "Green.".to_owned(),
                parent: Some(parsed("maykr-1")),
            },
        ),
        (
            vec![
                "update", "maykr-7", "--title", "New", "--set", "a=1", "--set", "b=x=y", "--unset",
                "c", "--unset", "d",
            ],
            Verb::Update {
                bead: parsed("maykr-7"),
                title: Some("New".to_owned()),
                description: None,
                acceptance: None,
                set: BTreeMap::from([
                    ("a".to_owned(), "1".to_owned()),
                    ("b".to_owned(), "x=y".to_owned()),
                ]),
                unset: vec!["c".to_owned(), "d".to_owned()],
            },
        ),
        (
            vec![
                "comment",
                "maykr-7",
                "--",
                "- a text that starts with a dash",
            ],
            Verb::Comment {
                bead: parsed("maykr-7"),
                text: "- a text that starts with a dash".to_owned(),
            },
        ),
        (
            vec!["update", "maykr-7", "--parent", "maykr-3"],
            Verb::Move {
                bead: parsed("maykr-7"),
                parent: Some(parsed("maykr-3")),
            },
        ),
        (
            vec!["update", "maykr-7", "--no-parent"],
            Verb::Move {
                bead: parsed("maykr-7"),
                parent: None,
            },
        ),
        (
            vec!["dep", "add", "maykr-9", "maykr-7"],
            Verb::DepAdd {
                bead: parsed("maykr-9"),
                on: parsed("maykr-7"),
            },
        ),
        (
            vec!["assign", "maykr-7", "sentinel@maykr/maykr-7"],
            Verb::Assign {
                bead: parsed("maykr-7"),
                seat: parsed("sentinel@maykr/maykr-7"),
            },
        ),
        (
            vec!["go", "maykr-1"],
            Verb::Preview {
                action: Action::Go,
                bead: parsed("maykr-1"),
            },
        ),
        (
            vec!["hold", "maykr-1"],
            Verb::Preview {
                action: Action::Hold,
                bead: parsed("maykr-1"),
            },
        ),
        (
            vec!["clear", "go", "maykr-1"],
            Verb::Preview {
                action: Action::ClearGo,
                bead: parsed("maykr-1"),
            },
        ),
        (
            vec!["clear", "hold", "maykr-1"],
            Verb::Preview {
                action: Action::ClearHold,
                bead: parsed("maykr-1"),
            },
        ),
        (
            vec!["apply", "go:00c0ffee00c0ffee:maykr-1"],
            Verb::Apply {
                token: "go:00c0ffee00c0ffee:maykr-1".to_owned(),
            },
        ),
        (vec!["login"], Verb::Challenge {}),
        (
            vec!["login", "--challenge", "c-1", "--proof", "signed"],
            Verb::Login {
                challenge: "c-1".to_owned(),
                proof: "signed".to_owned(),
                device: None,
            },
        ),
        (
            vec![
                "login",
                "--challenge",
                "c-1",
                "--proof",
                "signed",
                "--device",
                "desk",
            ],
            Verb::Login {
                challenge: "c-1".to_owned(),
                proof: "signed".to_owned(),
                device: Some("desk".to_owned()),
            },
        ),
        (vec!["login", "list"], Verb::LoginList {}),
        (vec!["logout", "--everywhere"], Verb::LogoutEverywhere {}),
        (
            vec!["rule", "explain", "120"],
            Verb::ExplainRule {
                change: ChangeSeq(120),
            },
        ),
        (
            vec![
                "secret", "run", "--for", "catalog", "--", "sync", "--for", "x",
            ],
            Verb::SecretEnv {
                purpose: parsed("catalog"),
            },
        ),
        (
            vec!["project", "add", "other"],
            Verb::ProjectAdd {
                project: parsed("other"),
            },
        ),
    ];
    for (line, wanted) in cases {
        assert_eq!(verb(&line), wanted, "maykr {}", line.join(" "));
    }
}

#[test]
fn a_request_that_is_refused_ends_with_exit_code_1_and_the_code_of_the_refusal() {
    struct Refusing;
    impl Transport for Refusing {
        fn call(&mut self, _: &Envelope) -> Result<Response, TransportError> {
            let error = maykr_api::ApiError::new(ErrorCode::Held, "a hold is in effect");
            Ok(Response::Refused(error))
        }
    }
    let args = ["land".to_owned(), "maykr-1".to_owned()];
    let out = maykr_cli::run(&args, &Env::new(BIN), &mut Refusing);
    assert_eq!(out.code, 1);
    assert!(
        out.stdout
            .starts_with("error: a hold is in effect\ncode: held\n"),
        "{}",
        out.stdout
    );
    let _ = Request::new(Verb::Health {});
}
