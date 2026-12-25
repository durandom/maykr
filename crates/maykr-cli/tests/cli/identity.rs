//! Who is calling is for the daemon to say, and the CLI has no word in it:
//! without the token of the Slayer nobody is the Slayer, without the token
//! of a session nobody is a seat, for every command there is.

use maykr_api::{Envelope, Response, Transport, TransportError};
use maykr_cli::args::{Command, For};
use maykr_cli::commands::COMMANDS;
use maykr_cli::{Env, TOKEN_ENV, USAGE};

use super::{BIN, Busy, busy, command_of};

/// What the daemon held before a run: every change, and every live token.
fn held(b: &Busy) -> (usize, usize) {
    let sessions = maykr_api::Tokens::sessions(&b.m.w.tokens).expect("sessions");
    (b.m.w.changes().len(), sessions.len())
}

/// Runs every command with a token, each in a world of its own, and
/// expects the code `code` and nothing written. The commands that need
/// nobody are let through.
fn nobody_with(token: impl Fn(&Busy) -> Option<String>, code: &str) {
    let lines = busy().lines();
    assert_eq!(lines.len(), COMMANDS.len());
    for (nth, _) in lines.iter().enumerate() {
        let b = busy();
        let token = token(&b);
        let line = &b.lines()[nth];
        let line: Vec<&str> = line.iter().map(String::as_str).collect();
        let before = held(&b);
        let name = command_of(&b.lines()[nth]).name();
        match name.as_str() {
            // Whether the daemon answers, and the first step of the proof.
            "health" | "login" => {
                let out = b.m.w.run(token.as_deref(), &line);
                assert_eq!(out.code, 0, "{name}: {}", out.stdout);
            }
            _ => {
                let (exit, said) = b.m.w.fails(token.as_deref(), &line);
                assert_eq!((exit, said.as_str()), (1, code), "maykr {}", line.join(" "));
            }
        }
        assert_eq!(held(&b), before, "maykr {} wrote something", line.join(" "));
    }
    // The home view and the second step of the proof.
    let b = busy();
    let token = token(&b);
    let before = held(&b);
    let (exit, said) = b.m.w.fails(token.as_deref(), &[]);
    assert_eq!((exit, said.as_str()), (1, code));
    let login = ["login", "--challenge", "made-up", "--proof", "made-up"];
    let (exit, said) = b.m.w.fails(token.as_deref(), &login);
    assert_eq!((exit, said.as_str()), (1, "bad_proof"));
    assert_eq!(held(&b), before);
}

#[test]
fn without_a_token_every_command_is_refused_and_nothing_is_written() {
    nobody_with(|_| None, "no_token");
}

#[test]
fn with_a_token_the_daemon_never_issued_every_command_is_refused() {
    nobody_with(|_| Some("session-token-9999".to_owned()), "unknown_token");
    // Not even one that looks like the Slayer's, or says so.
    for guess in ["slayer", "Slayer", "slayer-token-0001", "root", "*"] {
        nobody_with(|_| Some(guess.to_owned()), "unknown_token");
    }
}

#[test]
fn with_the_token_of_a_session_that_has_ended_every_command_is_refused() {
    let reported = |b: &Busy| {
        b.m.w.ok(&b.session, &["report", "done"]);
        Some(b.session.clone())
    };
    nobody_with(reported, "dead_token");
}

#[test]
fn with_the_token_of_a_session_that_crashed_every_command_is_refused() {
    let crashed = |b: &Busy| {
        b.m.w.exit(&super::sentinel(&b.m.one));
        b.m.w.pass(1);
        b.m.w.beat();
        Some(b.session.clone())
    };
    nobody_with(crashed, "dead_token");
}

#[test]
fn with_a_slayer_token_that_was_given_back_every_command_is_refused() {
    let logged_out = |b: &Busy| {
        let token = b.m.w.login();
        b.m.w.ok(&token, &["logout"]);
        Some(token)
    };
    nobody_with(logged_out, "dead_token");
}

#[test]
fn a_slayer_token_has_no_time_after_which_it_ends() {
    let b = busy();
    // The login lasts until the logout: an hour and a year change nothing.
    for seconds in [3601, 365 * 24 * 3600] {
        b.m.w.pass(seconds);
        b.m.w.slayer(&["list"]);
    }
}

#[test]
fn the_token_of_a_session_never_does_what_only_the_slayer_does() {
    let lines = busy().lines();
    for (nth, _) in lines.iter().enumerate() {
        let b = busy();
        let line = &b.lines()[nth];
        let command = command_of(line);
        let name = command.name();
        // Three of the Slayer's commands are open to everybody who is
        // known: the two steps of the proof prove nothing here, a session
        // may give its own token back, and the notices of a seat are its
        // mail, not the Inbox.
        let open = ["login", "logout", "notify list"].contains(&name.as_str());
        if command.who != For::Slayer || open {
            continue;
        }
        let line: Vec<&str> = line.iter().map(String::as_str).collect();
        let before = held(&b);
        let (exit, said) = b.m.w.fails(Some(&b.session), &line);
        assert_eq!(
            (exit, said.as_str()),
            (1, "not_slayer"),
            "maykr {}",
            line.join(" ")
        );
        assert_eq!(held(&b), before, "maykr {} wrote something", line.join(" "));
    }
    // What a session sees with `notify list` and `inbox` is its own mail.
    let b = busy();
    let out = b.m.w.toon(&b.session, &["inbox"]);
    assert!(out.starts_with("mail[1]{id,about,from,at,text}:"), "{out}");
    assert!(!out.contains("Left or right?"), "{out}");
    let out = b.m.w.ok(&b.session, &["notify", "list"]);
    assert_eq!(out["type"], "mail");
}

#[test]
fn a_session_cannot_steer_by_writing_the_label_or_the_answer_itself() {
    let b = busy();
    let (one, mission) = (b.m.one.to_string(), b.m.mission.to_string());
    let two = b.m.two.to_string();
    let before = held(&b);
    let lines: [&[&str]; 7] = [
        &["label", "add", &one, "steer:go"],
        &["label", "add", &mission, "steer:hold"],
        &["label", "remove", &mission, "steer:go"],
        // Nor takes a bead out of the Inbox, or writes a note into it.
        &["label", "remove", &one, "inbox"],
        &["update", &two, "--set", "inbox.1=notice: Look here."],
        &["update", &b.decision, "--set", "answer=left"],
        &["update", &mission, "--set", "steer:go=1"],
    ];
    for line in lines {
        let (exit, said) = b.m.w.fails(Some(&b.session), line);
        assert_eq!(exit, 1, "maykr {}", line.join(" "));
        assert!(
            ["reserved", "refused"].contains(&said.as_str()),
            "{said}: {line:?}"
        );
    }
    assert_eq!(held(&b), before);
}

#[test]
fn the_token_of_the_slayer_does_not_make_a_seat() {
    let lines = busy().lines();
    for (nth, _) in lines.iter().enumerate() {
        let b = busy();
        let line = &b.lines()[nth];
        if command_of(line).who != For::Agent {
            continue;
        }
        let line: Vec<&str> = line.iter().map(String::as_str).collect();
        let before = held(&b);
        let (exit, said) = b.m.w.fails(Some(&b.m.w.slayer), &line);
        assert_eq!(
            (exit, said.as_str()),
            (1, "not_a_seat"),
            "maykr {}",
            line.join(" ")
        );
        assert_eq!(held(&b), before);
    }
}

#[test]
fn every_command_gets_past_the_door_for_the_one_who_may_call_it() {
    // The control of the tests above: the same lines, with the right
    // token, are not turned away for who is calling.
    let doors = [
        "no_token",
        "unknown_token",
        "dead_token",
        "not_slayer",
        "not_a_seat",
    ];
    let lines = busy().lines();
    for (nth, _) in lines.iter().enumerate() {
        let b = busy();
        let line = &b.lines()[nth];
        let command = command_of(line);
        let line: Vec<&str> = line.iter().map(String::as_str).collect();
        let tokens = match command.who {
            For::Agent => vec![&b.session],
            For::Slayer => vec![&b.m.w.slayer],
            For::Both => vec![&b.m.w.slayer, &b.session],
        };
        for token in tokens {
            let mut json = line.clone();
            json.push("--json");
            let out = b.m.w.run(Some(token), &json);
            let said: serde_json::Value = serde_json::from_str(&out.stdout).expect(&out.stdout);
            let code = said["error"]["code"].as_str().unwrap_or("none");
            assert!(!doors.contains(&code), "maykr {}: {code}", line.join(" "));
        }
    }
}

#[test]
fn no_command_has_a_flag_that_says_who_is_calling() {
    /// A daemon that must not be asked.
    struct Never;
    impl Transport for Never {
        fn call(&mut self, envelope: &Envelope) -> Result<Response, TransportError> {
            panic!("the daemon was asked: {envelope:?}");
        }
    }
    let said = [
        "actor", "as", "from", "session", "token", "who", "user", "role", "sudo",
    ];
    // `--who` exists once: for whose changes the history is searched.
    let searched = |command: &Command, flag: &str| command.path == ["history"] && flag == "who";
    for command in COMMANDS {
        for flag in command.flags {
            assert!(
                !said.contains(&flag.name) || searched(command, flag.name),
                "{} has --{}",
                command.name(),
                flag.name
            );
        }
        for flag in said.into_iter().filter(|flag| !searched(command, flag)) {
            for value in [Some("slayer"), None] {
                let mut args: Vec<String> = command.path.iter().map(|w| (*w).to_owned()).collect();
                args.push(format!("--{flag}"));
                args.extend(value.map(str::to_owned));
                let env = Env::new(BIN).with(TOKEN_ENV, "a-token");
                let out = maykr_cli::run(&args, &env, &mut Never);
                assert_eq!(out.code, USAGE, "maykr {}: {}", args.join(" "), out.stdout);
            }
        }
    }
    // `--seat` and `--slayer` exist once: for what a waiting seat waits
    // on. They say nothing about the caller, and the Slayer cannot use
    // them to report for a seat.
    let with: Vec<String> = COMMANDS
        .iter()
        .filter(|c| c.flags.iter().any(|f| ["seat", "slayer"].contains(&f.name)))
        .map(|c| c.name())
        .collect();
    assert_eq!(with, ["report waiting"]);
    let b = busy();
    let (exit, code) =
        b.m.w
            .fails(Some(&b.m.w.slayer), &["report", "waiting", "--slayer"]);
    assert_eq!((exit, code.as_str()), (1, "not_a_seat"));
    // `--who` says nothing about the caller either: a session that searches
    // for the Slayer stays in its own Project, and without a token nobody
    // is let in.
    let line = ["history", "--who", "slayer", "--project", "other"];
    let (exit, code) = b.m.w.fails(Some(&b.session), &line);
    assert_eq!((exit, code.as_str()), (1, "other_project"));
    let (exit, code) = b.m.w.fails(None, &line);
    assert_eq!((exit, code.as_str()), (1, "no_token"));
}

#[test]
fn a_session_writes_as_its_seat_and_the_slayer_as_the_slayer() {
    let b = busy();
    let one = b.m.one.to_string();
    let last = |w: &super::World| w.changes().pop().expect("a change").actor;
    b.m.w.ok(&b.session, &["comment", &one, "From the seat."]);
    let seat = super::sentinel(&b.m.one);
    assert!(
        matches!(last(&b.m.w), maykr_core::Actor::Seat { seat: by, session: Some(_) } if by == seat)
    );
    b.m.w.slayer(&["comment", &one, "From the Slayer."]);
    assert_eq!(last(&b.m.w), maykr_core::Actor::Slayer);
    // The home view says who the daemon takes each for.
    let home = b.m.w.ok(&b.session, &[]);
    assert_eq!(home["actor"]["seat"], seat.to_string());
    let home = b.m.w.slayer(&[]);
    assert_eq!(home["actor"]["type"], "slayer");
}
