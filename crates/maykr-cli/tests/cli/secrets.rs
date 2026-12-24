//! The secrets on the command line: a command is started with them in its
//! environment, a value comes in through a pipe, and nothing the CLI
//! prints holds one.

use std::collections::BTreeMap;

use maykr_api::{
    Credentials, Envelope, InMemory, Reply, Request, Response, Transport, TransportError,
};
use maykr_cli::secret::{self, Start};
use maykr_cli::{ERROR, Env, Output, TOKEN_ENV, USAGE};
use maykr_core::{ArenaName, Declared, Secret};
use serde_json::Value;

use super::{BIN, Mission, World, ganymede, mission, parsed, sentinel, triton};

/// The Slayer declares a secret for `catalog`. Its variable is its name in
/// capital letters.
fn declare(w: &World, name: &str, arenas: &[ArenaName]) {
    w.secrets.declare(Declared {
        name: parsed(name),
        variable: parsed(&name.to_ascii_uppercase()),
        purposes: [parsed("catalog")].into(),
        arenas: arenas.iter().cloned().collect(),
    });
}

/// The Slayer pipes a value into `maykr secret set`.
fn set(w: &World, name: &str, piped: &str) -> Output {
    let env = Env::new(BIN).with(TOKEN_ENV, &w.slayer);
    let env = env.with_piped(Secret::new(piped));
    w.run_in(&env, &["secret", "set", name])
}

/// The Mission with a Sentinel at work and three secrets for `catalog`:
/// one for its Arena, one for another, one for the Slayer alone.
fn at_work() -> (Mission, String) {
    let m = mission();
    let session = m.w.sentinel_at_work(&m.one);
    declare(&m.w, "books", &[triton()]);
    declare(&m.w, "rare", &[ganymede()]);
    declare(&m.w, "secluded", &[]);
    for (name, value) in [("books", "v-1"), ("rare", "v-2"), ("secluded", "v-3")] {
        assert_eq!(set(&m.w, name, value).code, 0);
    }
    (m, session)
}

fn owned(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

/// The binary, up to where the process would become the command.
fn start(w: &World, token: &str, args: &[&str]) -> Result<Start, Output> {
    let env = Env::new(BIN).with(TOKEN_ENV, token);
    let mut api = w.api();
    let now = w.now();
    let mut transport =
        InMemory::new(|request: &Request, who: &Credentials| api.answer(request, who, now));
    secret::run(&owned(args), &env, &mut transport)
}

/// The variables a command is started with, as `NAME=value`.
fn variables(start: &Start) -> Vec<String> {
    let pairs = start.secrets.iter();
    let pair = pairs.map(|(name, value)| format!("{name}={}", value.expose()));
    pair.collect()
}

/// A command line that starts nothing and asks nobody.
fn unasked(env: &Env, args: &[&str]) -> Output {
    /// A daemon that must not be asked.
    struct Never;
    impl Transport for Never {
        fn call(&mut self, envelope: &Envelope) -> Result<Response, TransportError> {
            panic!("the daemon was asked: {envelope:?}");
        }
    }
    let ended = secret::run(&owned(args), env, &mut Never);
    ended.expect_err("nothing to start")
}

fn shell() -> Env {
    Env::new(BIN)
}

fn session() -> Env {
    Env::new(BIN).with(TOKEN_ENV, "a-token")
}

#[test]
fn a_command_is_started_with_the_secrets_for_its_arena() {
    let (m, token) = at_work();
    let line = ["secret", "run", "--for", "catalog", "--", "catalog"];
    // What stands behind the two dashes is the command's own, also where
    // it looks like a flag of maykr.
    let own = ["sync", "--json", "--help", "--project", "x", "--", "-v"];

    let started = start(&m.w, &token, &[&line[..], &own[..]].concat()).expect("a command");

    assert_eq!(started.program, "catalog");
    assert_eq!(started.args, own);
    assert_eq!(variables(&started), ["BOOKS=v-1"]);
    // What is for another Arena is left out and named.
    assert_eq!(
        started.said,
        "maykr secret run: not for this Arena, and left out: rare, secluded\n"
    );
    // The Slayer gets all of them, wherever they are for. The flags of
    // maykr itself may stand in front.
    let line = [&["--project", "maykr"], &line[..]].concat();
    let started = start(&m.w, &m.w.slayer, &line).expect("a command");
    assert_eq!(
        variables(&started),
        ["BOOKS=v-1", "RARE=v-2", "SECLUDED=v-3"]
    );
    assert_eq!((started.args.len(), started.said.as_str()), (0, ""));
}

#[test]
fn nothing_the_cli_prints_holds_a_value() {
    let (m, token) = at_work();
    let w = &m.w;
    let run = ["secret", "run", "--for", "catalog", "--", "catalog"];
    let started = start(w, &token, &run).expect("a command");
    let mut said = format!("{started:?}");
    let json = |line: &[&str]| w.slayer(line).to_string();
    // Without a process to become the command, the names are all there is.
    said += &w.toon(&token, &run);
    said += &json(&run);
    said += &json(&["secret", "list"]);
    said += &w.toon(&token, &["secret", "list"]);
    let done = set(w, "books", "v-1");
    said += &(done.stdout + &done.stderr);
    for value in ["v-1", "v-2", "v-3"] {
        assert!(!said.contains(value), "{said}");
    }
    let shown = w.toon(&token, &run);
    let wanted = "variables[1]: BOOKS\nvalues: not shown\nelsewhere[2]: rare,secluded\n";
    assert_eq!(shown, wanted);
    assert_eq!(w.slayer(&run)["env"]["RARE"], "not shown");
}

#[test]
fn a_refusal_starts_nothing_and_goes_to_stderr() {
    let (m, token) = at_work();
    declare(&m.w, "fresh", &[triton()]);
    let line = ["secret", "run", "--for", "catalog", "--", "catalog"];

    // The stdout is the one of the command, and there is no command.
    let refused = start(&m.w, &token, &line).expect_err("a refusal");
    assert_eq!((refused.code, refused.stdout.as_str()), (ERROR, ""));
    assert_eq!(
        refused.stderr,
        "error: the secret fresh has no value yet\ncode: no_secret\nhelp[1]: Run `maykr secret \
         list` to see the secrets, who each is for and whether it has a value\n"
    );
    let json = [&["--json"], &line[..]].concat();
    let refused = start(&m.w, &token, &json).expect_err("a refusal");
    let error: Value = serde_json::from_str(&refused.stderr).expect(&refused.stderr);
    assert_eq!(error["error"]["code"], "no_secret");
    assert_eq!((refused.code, refused.stdout.as_str()), (ERROR, ""));

    // A command line that is wrong, and a daemon that is gone.
    let wrong = unasked(&session(), &["secret", "run", "--four", "catalog"]);
    assert_eq!((wrong.code, wrong.stdout.as_str()), (USAGE, ""));
    assert!(wrong.stderr.contains("unknown flag --four"));
    // It is that command behind the flags of maykr too, right or wrong.
    for front in [
        &["--project", "maykr"][..],
        &["--project=maykr", "--json"],
        &["--jsno"],
    ] {
        let line = [front, &["secret", "run", "--four", "catalog"]].concat();
        let wrong = unasked(&session(), &line);
        assert_eq!((wrong.code, wrong.stdout.as_str()), (USAGE, ""), "{line:?}");
        assert!(wrong.stderr.contains("unknown flag --"), "{line:?}");
    }
    struct Gone;
    impl Transport for Gone {
        fn call(&mut self, _: &Envelope) -> Result<Response, TransportError> {
            let reason = "no such file".to_owned();
            Err(TransportError::Unreachable { reason })
        }
    }
    let gone = secret::run(&owned(&line), &session(), &mut Gone).expect_err("no daemon");
    assert_eq!((gone.code, gone.stdout.as_str()), (ERROR, ""));
    assert!(
        gone.stderr.contains("\ncode: unreachable\n"),
        "{}",
        gone.stderr
    );
}

#[test]
fn every_other_command_line_is_what_it_is_without_a_command_to_start() {
    let (m, token) = at_work();
    let one = m.one.to_string();
    // Mail waits for the session, and the daemon says so with its answers:
    // what it adds for a session is not lost on the way through.
    let seat = sentinel(&m.one).to_string();
    m.w.slayer(&["post", &seat, "Mind the other task.", "--about", &one]);
    let told = start(&m.w, &token, &["show", &one]).expect_err("nothing to start");
    assert_eq!(told.stderr, "hint: 1 mail waits: run `maykr inbox`\n");
    for line in [
        &["show", &one][..],
        &["show", "maykr-999"],
        &["shew", "secret"],
        &["secret", "list"],
        &["secret", "run", "--help"],
        // The two words are the command only where the command stands: as
        // the text of another one they change nothing of its refusal.
        &["comment", &one, "secret", "run"],
        &["--json", "comment", &one, "secret", "run"],
        &["show", "secret", "run"],
    ] {
        let plain = m.w.run(Some(&token), line);
        assert!(!plain.stdout.is_empty(), "{line:?}");
        assert_eq!(start(&m.w, &token, line), Err(plain), "{line:?}");
    }
}

#[test]
fn the_command_stands_behind_two_dashes_and_names_what_it_needs() {
    let said = |args: &[&str]| {
        let out = unasked(&session(), args);
        assert_eq!(out.code, USAGE, "{}", out.stderr);
        out.stderr
    };
    let usage = "usage: maykr secret run [--for <name>] -- <command...>";
    // Without them its flags would be taken for flags of maykr.
    let bare = said(&["secret", "run", "--for", "catalog", "catalog", "--json"]);
    assert!(bare.contains(usage), "{bare}");
    assert!(
        bare.contains("Put -- before the command to start"),
        "{bare}"
    );
    let none = said(&["secret", "run", "--for", "catalog", "--"]);
    assert!(
        none.contains("`maykr secret run` needs <command...>"),
        "{none}"
    );
    let whose = said(&["secret", "run", "--", "catalog"]);
    assert!(whose.contains("--for is required"), "{whose}");
    // A flag of the command does not say how maykr prints.
    let wrong = said(&["secret", "run", "--four", "--", "catalog", "--json"]);
    assert!(wrong.starts_with("error: "), "{wrong}");
}

#[test]
fn a_session_is_nudged_from_printing_its_environment_to_the_list() {
    let line = |command: &[&'static str]| {
        let mut line = vec!["secret", "run", "--for", "catalog", "--"];
        line.extend(command);
        line
    };
    for command in [
        &["env"][..],
        &["/usr/bin/env"],
        &["printenv", "BOOKS"],
        &["env", "catalog", "sync"],
    ] {
        let out = unasked(&session(), &line(command));
        assert_eq!((out.code, out.stdout.as_str()), (USAGE, ""));
        assert!(out.stderr.contains("maykr secret list"), "{}", out.stderr);
    }
    let (m, token) = at_work();
    // It is no wall, and the help says so.
    for command in [&["sh", "-c", "env"][..], &["direnv", "dump"], &["envsubst"]] {
        let started = start(&m.w, &token, &line(command));
        assert_eq!(started.expect("a command").program, command[0]);
    }
    let help = m.w.toon(&token, &["secret", "run", "--help"]);
    assert!(help.contains("a nudge, no wall"), "{help}");
    // The shell of the Slayer is no session.
    struct Gives;
    impl Transport for Gives {
        fn call(&mut self, _: &Envelope) -> Result<Response, TransportError> {
            let (env, elsewhere) = (BTreeMap::new(), Vec::new());
            Ok(Response::Done(Reply::SecretEnv { env, elsewhere }))
        }
    }
    let started = secret::run(&owned(&line(&["env"])), &shell(), &mut Gives);
    assert_eq!(started.expect("a command").program, "env");
}

#[test]
fn a_value_comes_from_a_pipe_and_loses_the_line_end_the_pipe_gave_it() {
    let (m, _) = at_work();
    let w = &m.w;
    let value = || w.secrets.value(&parsed("books"));
    for (piped, kept) in [
        ("v-4", "v-4"),
        ("v-5\n", "v-5"),
        ("v-6\r\n", "v-6"),
        ("one\ntwo\n", "one\ntwo"),
        (" spaced \n", " spaced "),
    ] {
        let out = set(w, "books", piped);
        assert_eq!(
            (out.code, out.stdout.as_str()),
            (
                0,
                "secret: books\nvalue: set\nhelp[1]: Run `maykr secret list` to see it\n"
            )
        );
        assert_eq!(value().as_deref(), Some(kept));
    }
    // Nothing is piped in, or nothing that is a value.
    let nothing = |env: &Env| {
        let out = unasked(env, &["secret", "set", "books"]);
        assert_eq!(out.code, USAGE);
        let way = "`<password manager> | maykr secret set <name>`";
        assert!(out.stdout.contains(way), "{}", out.stdout);
    };
    nothing(&shell());
    for piped in ["", "\n", "\r\n\n"] {
        nothing(&shell().with_piped(Secret::new(piped)));
    }
    assert_eq!(value().as_deref(), Some(" spaced "));
}

/// A pipe that stays open keeps whoever reads it waiting.
#[test]
fn the_pipe_is_read_only_for_a_value_that_is_going_to_be_set() {
    let wants = |line: &[&str]| secret::wants_a_value(&owned(line));
    assert!(wants(&["secret", "set", "books"]));
    assert!(wants(&["--project", "maykr", "secret", "set", "books"]));
    for line in [
        &["secret", "set", "--help"][..],
        &["secret", "set"],
        &["secret", "set", "books", "V-ON-THE-LINE"],
        &["secret", "list"],
        &["secret", "run", "--for", "catalog", "--", "secret", "set"],
        &["comment", "maykr-1", "secret set"],
    ] {
        assert!(!wants(line), "{line:?}");
    }
}

/// The request did change something, if it was carried out, and the pipe
/// it came from is spent.
#[test]
fn a_value_the_daemon_did_not_answer_for_is_looked_up_and_not_set_blindly_again() {
    struct Silent;
    impl Transport for Silent {
        fn call(&mut self, _: &Envelope) -> Result<Response, TransportError> {
            let waited = maykr_api::CLIENT_WAIT;
            Err(TransportError::NoAnswer { waited })
        }
    }
    let env = shell().with_piped(Secret::new("v-8"));
    let line = owned(&["secret", "set", "books"]);

    let out = secret::run(&line, &env, &mut Silent).expect_err("nothing to start");

    assert_eq!(out.code, ERROR);
    let said = out.stdout + &out.stderr;
    assert!(said.contains("\ncode: no_answer\n"), "{said}");
    let look = "Do not repeat it blindly. Run `maykr secret list` to see when its value was set";
    assert!(said.contains(look), "{said}");
    assert!(!said.contains("changes nothing"), "{said}");
    assert!(!said.contains("v-8"), "{said}");
}

#[test]
fn a_value_on_the_command_line_is_refused_and_not_repeated() {
    let env = shell().with_piped(Secret::new("v-7"));
    for line in [
        &["secret", "set", "books", "V-ON-THE-LINE"][..],
        &["secret", "set", "V-ON-THE-LINE"],
        &["secret", "set", "books", "--value=V-ON-THE-LINE"],
        &["secret", "set", "books", "V-ON-THE-LINE", "--json"],
    ] {
        let out = unasked(&env, line);
        assert_eq!(out.code, USAGE);
        let said = out.stdout + &out.stderr;
        assert!(!said.contains("V-ON-THE-LINE"), "{said}");
    }
    let out = unasked(&env, &["secret", "set", "books", "V-ON-THE-LINE"]);
    assert!(out.stdout.contains("from a pipe"), "{}", out.stdout);
}

#[test]
fn the_list_shows_who_each_secret_is_for_and_what_the_caller_would_get() {
    let (m, token) = at_work();
    declare(&m.w, "fresh", &[ganymede(), triton()]);
    m.w.secrets.make_unreadable(&parsed("books"));
    let set = "\"2026-12-23T04:26:41Z\"";
    let (here, there) = (triton(), ganymede());

    let list = m.w.toon(&token, &["secret", "list"]);

    let wanted = format!(
        "secrets[4]{{name,env,for,arenas,set,state}}:\n  \
         books,BOOKS,catalog,{here},{set},unreadable\n  \
         fresh,FRESH,catalog,{there}|{here},\"\",no_value\n  \
         rare,RARE,catalog,{there},{set},not_for_arena\n  \
         secluded,SECLUDED,catalog,the Slayer alone,{set},not_for_arena\n\
         help[2]:\n  \
         The Slayer sets a value: `<password manager> | maykr secret set <name>`\n  \
         Run `maykr secret run --for <for> -- <command>` to start a command with the secrets for it\n"
    );
    assert_eq!(list, wanted);

    // Nothing is declared: say so, and where it is done.
    let m = mission();
    let none = m.w.toon(&m.w.slayer, &["secret", "list"]);
    assert_eq!(
        none,
        "secrets: 0 secrets, none is declared\nhelp[1]: The Slayer declares one in `secrets.toml` \
         in the configuration of the daemon\n"
    );
}
