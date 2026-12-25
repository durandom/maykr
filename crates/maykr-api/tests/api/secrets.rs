//! The keys of the tools a Session calls: who is given which is decided
//! from the seat behind the token, only the Slayer sets a value, and a
//! value is in nothing but the answer to `secret_env`.

use std::collections::BTreeMap;

use maykr_api::wire::{answer_line, response_of};
use maykr_api::{
    Api, ApiError, CameFrom, Credentials, ErrorCode, Reply, Request, Response, SecretValue,
    SecretView, Settings, Trust, Verb,
};
use maykr_core::{ArenaName, Declared, SecretName, SecretState, VariableName};
use maykr_testkit::FakeSecrets;

use super::{TestApi, World, ganymede, parsed, t, triton, uac, world};

/// A secret for the purpose `catalog`, whose variable is its name in
/// capital letters.
fn declare(secrets: &FakeSecrets, name: &str, arenas: &[ArenaName]) {
    secrets.declare(Declared {
        name: parsed(name),
        variable: parsed(&name.to_ascii_uppercase()),
        purposes: [parsed("catalog")].into(),
        arenas: arenas.iter().cloned().collect(),
    });
}

/// The API of a daemon that has these secrets.
fn api(w: &World, secrets: &FakeSecrets) -> TestApi {
    w.api().with_secrets(Box::new(secrets.clone()))
}

fn call(
    w: &World,
    secrets: &FakeSecrets,
    who: &Credentials,
    verb: Verb,
) -> Result<Reply, ApiError> {
    api(w, secrets)
        .handle(&Request::new(verb), who, t(5))
        .into_result()
}

fn env(purpose: &str) -> Verb {
    Verb::SecretEnv {
        purpose: parsed(purpose),
    }
}

fn set(name: &str, value: &str) -> Verb {
    Verb::SecretSet {
        name: parsed(name),
        value: SecretValue::new(value),
    }
}

/// The Slayer sets a value through the API.
fn put(w: &World, secrets: &FakeSecrets, name: &str, value: &str) {
    let name: SecretName = parsed(name);
    let set = call(w, secrets, &w.slayer(), set(name.as_str(), value));
    assert_eq!(set, Ok(Reply::SecretSet { name }));
}

/// What the caller is given for `catalog`: a line `NAME=value` for each
/// variable, then the name of each secret that is for another Arena.
fn given(w: &World, secrets: &FakeSecrets, who: &Credentials) -> Result<Vec<String>, ErrorCode> {
    match call(w, secrets, who, env("catalog")) {
        Ok(Reply::SecretEnv { env, elsewhere }) => {
            let pair =
                |(name, value): (&VariableName, &SecretValue)| format!("{name}={}", value.expose());
            let elsewhere = elsewhere.iter().map(SecretName::to_string);
            Ok(env.iter().map(pair).chain(elsewhere).collect())
        }
        Ok(other) => panic!("no variables: {other:?}"),
        Err(error) => Err(error.code),
    }
}

fn lines(lines: &[&str]) -> Result<Vec<String>, ErrorCode> {
    Ok(lines.iter().map(|line| (*line).to_owned()).collect())
}

/// A Sentinel at work in one Arena, and the coordinator in another.
fn sessions(w: &World) -> (Credentials, Credentials) {
    let sentinel = w.sentinel_at_work(&w.one);
    w.call(&sentinel, Verb::Brief { summon: None })
        .expect("brief");
    let post = Verb::Post {
        to: uac(),
        about: Some(w.one.clone()),
        text: "The workspace is in.".to_owned(),
    };
    w.call(&sentinel, post).expect("post");
    w.beat(t(2));
    (sentinel, w.session(&uac()))
}

#[test]
fn the_arena_is_the_one_of_the_seat_and_never_the_callers_word() {
    let w = world();
    let secrets = FakeSecrets::new();
    declare(&secrets, "books", &[triton()]);
    put(&w, &secrets, "books", "for the Sentinel");
    let (sentinel, coordinator) = sessions(&w);

    let there = given(&w, &secrets, &sentinel);
    assert_eq!(there, lines(&["BOOKS=for the Sentinel"]));
    // The same purpose, asked for by a seat in another Arena.
    let refused = call(&w, &secrets, &coordinator, env("catalog")).unwrap_err();
    assert_eq!(refused.code, ErrorCode::NoSecret);
    let said = refused.message;
    assert!(said.contains(ganymede().as_str()), "{said}");

    // A request has no word for an Arena, and one that has is no request.
    let (token, arena) = (coordinator.token.as_deref().unwrap(), triton());
    let line = format!(
        r#"{{"token":"{token}","request":{{"verb":{{"type":"secret_env","purpose":"catalog","arena":"{arena}"}}}}}}"#
    );
    let mut api = api(&w, &secrets);
    let answer = answer_line(&line, |request: &Request, who: &Credentials| {
        api.handle(request, who, t(5))
    });
    let Ok(Response::Refused(error)) = response_of(&answer) else {
        panic!("answered: {answer}");
    };
    assert_eq!(error.code, ErrorCode::BadRequest);
}

#[test]
fn a_session_hears_of_the_secrets_that_are_for_another_arena() {
    let w = world();
    let secrets = FakeSecrets::new();
    declare(&secrets, "books", &[triton(), ganymede()]);
    declare(&secrets, "rare", &[ganymede()]);
    put(&w, &secrets, "books", "common");
    put(&w, &secrets, "rare", "precious");
    let (sentinel, coordinator) = sessions(&w);

    let given = |who: &Credentials| given(&w, &secrets, who);
    assert_eq!(given(&sentinel), lines(&["BOOKS=common", "rare"]));
    let both = lines(&["BOOKS=common", "RARE=precious"]);
    assert_eq!(given(&coordinator), both);
    assert_eq!(given(&w.slayer()), both);
}

#[test]
fn a_secret_without_an_arena_is_for_the_slayer_and_for_no_session() {
    let w = world();
    let secrets = FakeSecrets::new();
    declare(&secrets, "books", &[]);
    put(&w, &secrets, "books", "mine");
    let (sentinel, _) = sessions(&w);

    assert_eq!(given(&w, &secrets, &sentinel), Err(ErrorCode::NoSecret));
    assert_eq!(given(&w, &secrets, &w.slayer()), lines(&["BOOKS=mine"]));

    // Where the daemon trusts its host, a call without a token that came
    // by its socket is the Slayer, and a Session is its seat all the same.
    let settings = Settings {
        trust: Trust::None,
        ..Settings::default()
    };
    let (projects, tokens) = (w.projects.clone(), w.tokens.clone());
    let trusting = Api::new(projects, tokens, w.proof.clone(), settings);
    let mut trusting = trusting.with_secrets(Box::new(secrets));
    let mut ask = |who: &Credentials| {
        let answer = trusting.handle(&Request::new(env("catalog")), who, t(5));
        answer.into_result().map_err(|error| error.code)
    };
    let nobody = Credentials {
        from: CameFrom::Socket,
        ..Credentials::none()
    };
    assert!(matches!(ask(&nobody), Ok(Reply::SecretEnv { .. })));
    assert_eq!(ask(&sentinel), Err(ErrorCode::NoSecret));
}

/// Which Arena a session runs in is what the configuration of its Project
/// says of its role. Where that says nothing, nothing is known of it, and
/// it is taken for nobody else: not for the Slayer, who gets everything.
#[test]
fn a_session_whose_arena_cannot_be_told_is_given_nothing() {
    let w = world();
    let secrets = FakeSecrets::new();
    declare(&secrets, "books", &[triton()]);
    declare(&secrets, "mine", &[]);
    put(&w, &secrets, "books", "common");
    put(&w, &secrets, "mine", "for the Slayer");
    let (sentinel, _) = sessions(&w);
    let before = given(&w, &secrets, &sentinel);
    assert_eq!(before, lines(&["BOOKS=common", "mine"]));

    // The Slayer takes the role out of the configuration.
    let gone = |config: &mut maykr_engine::Config| {
        config.roles.remove(&parsed("sentinel"));
    };
    w.projects.configure(&w.project, gone);
    for verb in [env("catalog"), Verb::SecretList {}] {
        let refused = call(&w, &secrets, &sentinel, verb).unwrap_err();
        assert_eq!(refused.code, ErrorCode::NoSeat, "{}", refused.message);
    }
    // The Project cannot be opened.
    w.projects.make_unavailable(&w.project);
    for verb in [env("catalog"), Verb::SecretList {}] {
        let refused = call(&w, &secrets, &sentinel, verb).unwrap_err();
        assert_eq!(refused.code, ErrorCode::Unavailable, "{}", refused.message);
    }
    // The Slayer needs no Project to be given a secret.
    let all = lines(&["BOOKS=common", "MINE=for the Slayer"]);
    assert_eq!(given(&w, &secrets, &w.slayer()), all);
}

#[test]
fn nothing_is_given_while_a_secret_that_is_due_is_missing() {
    let w = world();
    let secrets = FakeSecrets::new();
    declare(&secrets, "account", &[]);
    declare(&secrets, "books", &[]);
    put(&w, &secrets, "account", "me");
    let slayer = w.slayer();

    let refused = call(&w, &secrets, &slayer, env("catalog")).unwrap_err();
    assert_eq!(refused.code, ErrorCode::NoSecret);
    assert!(refused.message.contains("books"), "{}", refused.message);

    put(&w, &secrets, "books", "common");
    assert!(given(&w, &secrets, &slayer).is_ok());
    secrets.make_unreadable(&parsed("books"));
    let refused = call(&w, &secrets, &slayer, env("catalog")).unwrap_err();
    assert_eq!(refused.code, ErrorCode::Unavailable);
    assert!(refused.message.contains("books"), "{}", refused.message);

    // Nothing is declared for the word that was asked with.
    let refused = call(&w, &secrets, &slayer, env("katalog")).unwrap_err();
    assert_eq!(refused.code, ErrorCode::NoSecret);
}

#[test]
fn only_the_slayer_sets_a_value() {
    let w = world();
    let secrets = FakeSecrets::new();
    let books: SecretName = parsed("books");
    declare(&secrets, "books", &[triton()]);
    let session = w.sentinel_at_work(&w.one);

    let refused = call(&w, &secrets, &session, set("books", "mine now"));
    assert_eq!(refused.unwrap_err().code, ErrorCode::NotSlayer);
    assert_eq!(secrets.value(&books), None);

    put(&w, &secrets, "books", "common");
    assert_eq!(secrets.value(&books).as_deref(), Some("common"));
    // What is not declared takes none.
    let refused = call(&w, &secrets, &w.slayer(), set("katalog", "common"));
    let error = refused.unwrap_err();
    assert_eq!(error.code, ErrorCode::NoSecret);
    assert!(error.message.contains("katalog"), "{}", error.message);
}

#[test]
fn a_value_that_is_empty_or_fits_in_no_variable_is_refused() {
    let w = world();
    let secrets = FakeSecrets::new();
    declare(&secrets, "books", &[]);
    for value in ["", "com\0mon"] {
        let refused = call(&w, &secrets, &w.slayer(), set("books", value));
        assert_eq!(refused.unwrap_err().code, ErrorCode::BadRequest);
    }
    assert_eq!(secrets.value(&parsed("books")), None);
    // A key of more than one line does fit.
    put(&w, &secrets, "books", "one\ntwo\n");
    assert_eq!(
        secrets.value(&parsed("books")).as_deref(),
        Some("one\ntwo\n")
    );
}

#[test]
fn the_list_says_what_the_caller_would_get_and_shows_no_value() {
    let w = world();
    let secrets = FakeSecrets::new();
    declare(&secrets, "account", &[triton()]);
    declare(&secrets, "books", &[triton()]);
    declare(&secrets, "rare", &[ganymede()]);
    put(&w, &secrets, "books", "common");
    put(&w, &secrets, "rare", "precious");
    let (sentinel, _) = sessions(&w);

    let list = |who: &Credentials| match call(&w, &secrets, who, Verb::SecretList {}) {
        Ok(Reply::Secrets { secrets }) => secrets,
        other => panic!("no list: {other:?}"),
    };
    let seen = list(&sentinel);
    let books = SecretView {
        name: parsed("books"),
        env: parsed("BOOKS"),
        purposes: [parsed("catalog")].into(),
        arenas: [triton()].into(),
        set: Some(t(5)),
        state: SecretState::Ok,
    };
    assert_eq!(seen[1], books);
    let states: Vec<_> = seen.iter().map(|secret| secret.state).collect();
    let (ok, no_value) = (SecretState::Ok, SecretState::NoValue);
    assert_eq!(states, [no_value, ok, SecretState::NotForArena]);
    let states: Vec<_> = list(&w.slayer()).iter().map(|s| s.state).collect();
    assert_eq!(states, [no_value, ok, ok]);

    // The words are those of the file the Slayer writes.
    let line = serde_json::to_string(&seen[1]).unwrap();
    let words = r#"{"name":"books","env":"BOOKS","for":["catalog"],"arenas":["#;
    assert!(line.starts_with(words), "{line}");
    let all = serde_json::to_string(&seen).unwrap();
    assert!(!all.contains("common") && !all.contains("precious"));
}

#[test]
fn a_value_is_in_no_bead_and_in_no_debug_form() {
    let w = world();
    let secrets = FakeSecrets::new();
    declare(&secrets, "books", &[triton()]);
    let session = w.sentinel_at_work(&w.one);
    let changes = w.changes();
    let ledger = w.projects.ledger(&w.project).state();
    let value = "a value of the test";

    let verb = set("books", value);
    assert!(!format!("{:?}", Request::new(verb.clone())).contains(value));
    call(&w, &secrets, &w.slayer(), verb).expect("set");
    let reply = call(&w, &secrets, &session, env("catalog")).expect("the variables");

    assert!(!format!("{reply:?}").contains(value), "{reply:?}");
    // The answer itself has it: that is what it is for.
    let expected = Reply::SecretEnv {
        env: BTreeMap::from([(parsed("BOOKS"), SecretValue::new(value))]),
        elsewhere: Vec::new(),
    };
    assert_eq!(reply, expected);
    assert_eq!(w.changes(), changes);
    assert_eq!(w.projects.ledger(&w.project).state(), ledger);
}

#[test]
fn a_value_that_is_no_text_is_refused_without_repeating_it() {
    let w = world();
    let mut api = api(&w, &FakeSecrets::new());
    for value in ["4711471147", "[\"4711471147\"]", "{\"4711471147\":1}"] {
        let line = format!(
            r#"{{"request":{{"verb":{{"type":"secret_set","name":"books","value":{value}}}}}}}"#
        );
        let answer = answer_line(&line, |request: &Request, who: &Credentials| {
            api.handle(request, who, t(5))
        });
        let Ok(Response::Refused(error)) = response_of(&answer) else {
            panic!("answered: {answer}");
        };
        assert_eq!(error.code, ErrorCode::BadRequest);
        assert!(!error.message.contains("4711471147"), "{}", error.message);
        assert!(error.message.contains("text"), "{}", error.message);
    }
}

#[test]
fn a_daemon_without_secrets_gives_none_and_takes_none() {
    let w = world();
    for verb in [Verb::SecretList {}, env("catalog"), set("books", "common")] {
        let refused = w.call(&w.slayer(), verb).unwrap_err();
        assert_eq!(refused.code, ErrorCode::Unavailable);
        assert!(
            refused.message.contains("no secrets"),
            "{}",
            refused.message
        );
    }
}
