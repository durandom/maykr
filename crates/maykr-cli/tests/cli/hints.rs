//! The hints of a Session: whatever it runs, the CLI ends with at most two
//! short lines on stderr about what matters to it now. stdout and the exit
//! code are what they are without them.

use maykr_api::{Api, Credentials, InMemory, Request};
use maykr_cli::{Env, TOKEN_ENV, credential};
use serde_json::Value;

use super::{BIN, Mission, mission, sentinel};

const MAIL: &str = "hint: 1 mail waits: run `maykr inbox`\n";

/// The Mission with a Sentinel at work on its first task. Gives the token
/// of its session.
fn at_work() -> (Mission, String) {
    let m = mission();
    let session = m.w.sentinel_at_work(&m.one);
    (m, session)
}

/// The Slayer writes to the Sentinel of the first task.
fn post(m: &Mission, text: &str) {
    let seat = sentinel(&m.one).to_string();
    let about = m.one.to_string();
    m.w.slayer(&["post", &seat, text, "--about", &about]);
}

#[test]
fn a_hint_is_one_line_on_stderr_and_changes_neither_stdout_nor_the_exit_code() {
    let (m, session) = at_work();
    let w = &m.w;
    let two = m.two.to_string();
    let calls: [&[&str]; 4] = [
        &["show", &two],
        &["show", &two, "--json"],
        &["may-work"],
        // A refusal, and a command line that is wrong.
        &["show", "maykr-999"],
    ];
    let before: Vec<_> = calls
        .iter()
        .map(|call| w.run(Some(&session), call))
        .collect();
    for out in &before {
        assert_eq!(out.stderr, "");
    }

    post(&m, "Mind the other task.");

    for (call, before) in calls.iter().zip(&before) {
        let after = w.run(Some(&session), call);
        assert_eq!(after.stderr, MAIL, "{call:?}");
        assert_eq!(after.stdout, before.stdout, "{call:?}");
        assert_eq!(after.code, before.code, "{call:?}");
        assert!(!after.stdout.contains("hint"), "{call:?}: {}", after.stdout);
    }
    assert_eq!(before[3].code, 1);
    // With --json, stdout is the one line of JSON it always was.
    let json = w.run(Some(&session), calls[1]);
    assert_eq!(json.stdout.lines().count(), 1);
    let read: Value = serde_json::from_str(&json.stdout).expect("JSON on stdout");
    assert_eq!(read["type"], "bead");
}

#[test]
fn a_session_is_told_to_stop_under_a_hold_and_to_fetch_its_brief_without_one() {
    let m = mission();
    let w = &m.w;
    // A session the daemon started, before it fetched its brief.
    let seat = sentinel(&m.one);
    w.slayer(&["assign", &m.one.to_string(), &seat.to_string()]);
    w.pass(1);
    w.beat();
    let session = w.session(&seat);
    let two = m.two.to_string();

    let out = w.run(Some(&session), &["show", &two]);

    assert_eq!(out.code, 0);
    assert_eq!(
        out.stderr,
        "hint: no brief fetched, so no claim and no work yet: run `maykr brief` first\n"
    );
    // The brief is the claim: its own answer says nothing more.
    assert_eq!(w.run(Some(&session), &["brief"]).stderr, "");
    assert_eq!(w.run(Some(&session), &["show", &two]).stderr, "");

    w.steer(&["hold"], &m.mission);
    let out = w.run(Some(&session), &["show", &two]);
    assert_eq!(out.code, 0);
    assert!(
        out.stderr
            .starts_with("hint: stop working and end the turn: "),
        "{}",
        out.stderr
    );
    assert!(
        out.stderr
            .ends_with("; the daemon wakes the seat when the hold is gone\n"),
        "{}",
        out.stderr
    );
    assert_eq!(out.stderr.lines().count(), 1);
    // The answer to the question itself says it on stdout, once.
    let asked = w.run(Some(&session), &["may-work"]);
    assert_eq!((asked.code, asked.stderr.as_str()), (1, ""));
}

#[test]
fn a_claim_that_runs_out_names_the_command_that_keeps_it() {
    let (m, session) = at_work();
    let w = &m.w;
    let two = m.two.to_string();
    assert_eq!(w.run(Some(&session), &["show", &two]).stderr, "");

    // The lease is an hour: most of it passes.
    w.pass(3000);
    let out = w.run(Some(&session), &["show", &two]);

    let said = out.stderr;
    let start = format!("hint: the claim on {} runs out at ", m.one);
    assert!(said.starts_with(&start), "{said}");
    assert!(
        said.ends_with(": run `maykr renew --claim 1` to keep it\n"),
        "{said}"
    );
    // The command it names is one the CLI has, and after it nothing is said.
    let renewed = w.run(Some(&session), &["renew", "--claim", "1"]);
    assert_eq!((renewed.code, renewed.stderr.as_str()), (0, ""));
    assert_eq!(w.run(Some(&session), &["show", &two]).stderr, "");
}

#[test]
fn no_run_says_more_than_two_hints() {
    let (m, session) = at_work();
    let w = &m.w;
    post(&m, "Mind the other task.");
    w.steer(&["hold"], &m.mission);
    w.pass(3000);

    let out = w.run(Some(&session), &["show", &m.two.to_string()]);

    let lines: Vec<&str> = out.stderr.lines().collect();
    assert_eq!(lines.len(), 2, "{}", out.stderr);
    assert!(lines[0].starts_with("hint: stop working"), "{}", lines[0]);
    assert!(lines[1].starts_with("hint: the claim on "), "{}", lines[1]);
    assert!(lines.iter().all(|line| line.len() < 200), "{lines:?}");
}

#[test]
fn nobody_but_a_session_gets_hints_and_no_run_without_the_daemon_has_any() {
    let (m, session) = at_work();
    let w = &m.w;
    post(&m, "Mind the other task.");
    let two = m.two.to_string();
    // The Slayer, and nobody.
    assert_eq!(w.run(Some(&w.slayer), &["show", &two]).stderr, "");
    assert_eq!(w.run(None, &["show", &two]).stderr, "");
    // What the CLI answers by itself.
    for call in [&["--help"][..], &["show", "--help"], &["no-such-command"]] {
        assert_eq!(w.run(Some(&session), call).stderr, "", "{call:?}");
    }
    // A daemon that is not there.
    let args = vec!["show".to_owned(), two];
    let env = Env::new(BIN).with(TOKEN_ENV, &session);
    let mut nowhere = maykr_cli::connect(&env.clone().with("MAYKR_DAEMON", "unix:/nowhere/d.sock"));
    let out = maykr_cli::run(&args, &env, &mut *nowhere);
    assert_eq!((out.code, out.stderr.as_str()), (1, ""));
}

#[test]
fn git_is_told_nothing_when_it_asks_for_a_credential() {
    let (m, session) = at_work();
    post(&m, "Mind the other task.");
    let mut api: Api<_, _, _> = m.w.api();
    let now = m.w.now();
    let mut transport =
        InMemory::new(|request: &Request, who: &Credentials| api.answer(request, who, now));
    let env = Env::new(BIN).with(TOKEN_ENV, &session);
    let asked = "protocol=https\nhost=forge.example\npath=slayer/maykr.git\n";

    let out = credential::run(&["get".to_owned()], asked, &env, &mut transport);

    assert!(!out.stderr.contains("hint"), "{}", out.stderr);
    assert!(!out.stdout.contains("hint"), "{}", out.stdout);
}
