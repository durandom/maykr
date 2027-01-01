//! A seat taken by hand: the Slayer opens a session himself, in a terminal
//! of the mux, and `maykr seat take` makes it the session of the role
//! that coordinates. The token of that session is kept in a file per
//! terminal, for the user alone, and from then on every command in that
//! terminal is the seat's and none is the Slayer's, until `maykr seat
//! leave`.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use maykr_api::{
    Api, ApiError, CameFrom, Credentials, Envelope, ErrorCode, InMemory, Request, Response,
    Settings, Transport, TransportError, Trust,
};
use maykr_cli::{Env, Output, TOKEN_ENV, login};
use maykr_client::checkout::{Checkout, Remote};
use maykr_core::ProjectKey;
use maykr_testkit::FakeProjects;
use serde_json::{Value, json};

use super::{BIN, World, ganymede, mission, parsed, project, text};

/// The terminal the Slayer opened, as the mux calls it, and the process
/// of the harness in it.
const NAME: &str = "terminal:1";
const PROGRAM: u32 = 4711;

/// A device of the Slayer: a directory that plays the configuration
/// directory of the user, and goes when it is dropped. The Slayer has
/// logged in on it.
struct Desk(PathBuf);

impl Desk {
    fn of(w: &World) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("maykr-cli-seat-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("a directory");
        let desk = Self(dir);
        login::write(&desk.login(), &w.slayer).expect("the login is kept");
        desk
    }

    fn login(&self) -> PathBuf {
        self.0.join("maykr-cli/slayer-token")
    }

    fn seats(&self) -> PathBuf {
        self.0.join("maykr-cli/seats")
    }

    /// Where the token of the seat taken in a terminal is kept.
    fn seat_file(&self, terminal: &str) -> PathBuf {
        self.seats().join(terminal)
    }

    /// The environment of a shell of the Slayer that runs in no terminal
    /// of the mux.
    fn elsewhere(&self) -> Env {
        Env::new(BIN)
            .with_login_file(self.login())
            .with_seats_dir(self.seats())
    }

    /// The environment of a command the harness runs in a terminal of
    /// the mux: the name of the terminal, and the processes above.
    fn terminal(&self, name: &str, program: u32) -> Env {
        let above = vec![program + 7, program, 1];
        self.elsewhere().in_terminal(name).run_under(above)
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn mode(path: &Path) -> u32 {
    let held = fs::metadata(path).expect("it is there");
    held.permissions().mode() & 0o777
}

fn said(out: &Output) -> Value {
    serde_json::from_str(&out.stdout).unwrap_or_else(|e| panic!("{e}: {}", out.stdout))
}

fn code(out: &Output) -> String {
    text(&said(out)["error"]["code"]).to_owned()
}

/// The lines of help of a refusal, as one text.
fn help(out: &Output) -> String {
    let lines = said(out)["help"].as_array().cloned().unwrap_or_default();
    let lines: Vec<&str> = lines.iter().filter_map(Value::as_str).collect();
    lines.join("\n")
}

fn kept(desk: &Desk) -> Option<String> {
    let token = fs::read_to_string(desk.seat_file(NAME)).ok()?;
    Some(token.trim().to_owned())
}

/// A person opens the terminal `NAME` on ganymede and starts a harness in
/// it. Gives the environment of a command that harness runs.
fn opened(w: &World, desk: &Desk) -> Env {
    w.projects.terminals().open(&ganymede(), NAME, PROGRAM);
    desk.terminal(NAME, PROGRAM)
}

/// The same, and the harness takes the seat.
fn taken(w: &World, desk: &Desk) -> Env {
    let terminal = opened(w, desk);
    let out = w.run_in(&terminal, &["seat", "take"]);
    assert_eq!(out.code, 0, "{}", out.stdout);
    terminal
}

/// Who the daemon takes a command of an environment for.
fn actor(w: &World, env: &Env) -> Value {
    said(&w.run_in(env, &["--json"]))["actor"].clone()
}

fn seated(projects: &FakeProjects, project: &str) -> Vec<String> {
    let state = projects.ledger(&parsed::<ProjectKey>(project)).state();
    state.seated.keys().map(ToString::to_string).collect()
}

#[test]
fn the_token_of_a_taken_seat_is_kept_for_the_user_alone_and_not_shown() {
    let (w, _) = project();
    let desk = Desk::of(&w);
    let terminal = opened(&w, &desk);
    assert_eq!(actor(&w, &terminal)["type"], "slayer");

    let out = w.run_in(&terminal, &["seat", "take"]);

    assert_eq!((out.code, out.stderr.as_str()), (0, ""), "{}", out.stdout);
    let token = kept(&desk).expect("the token is kept");
    assert_eq!(mode(&desk.seat_file(NAME)), 0o600);
    assert_eq!(mode(&desk.seats()), 0o700);
    assert!(!out.stdout.contains(&token), "{}", out.stdout);
    // It is the token of the session in the seat, and from now on every
    // command in that terminal goes with it.
    let seat = json!({ "type": "seat", "seat": "uac@maykr" });
    let in_seat = |actor: Value| json!({ "type": actor["type"], "seat": actor["seat"] });
    assert_eq!(
        in_seat(said(&w.run(Some(&token), &["--json"]))["actor"].clone()),
        seat
    );
    assert_eq!(in_seat(actor(&w, &terminal)), seat);
    // Another terminal of the device is the Slayer's as before.
    assert_eq!(actor(&w, &desk.elsewhere())["type"], "slayer");

    // With --json a take says the same, and no token.
    let again = w.run_in(&terminal, &["seat", "take", "--json"]);
    assert_eq!(again.code, 0, "{}", again.stdout);
    let new = kept(&desk).expect("the new token is kept");
    assert!(!again.stdout.contains(&new), "{}", again.stdout);
    assert_eq!(said(&again)["type"], "seat_taken");
    assert_eq!(said(&again)["seat"], "uac@maykr");
    assert_eq!(said(&again)["token"], "not shown");
}

#[test]
fn taking_says_what_the_role_is_told_and_what_differs_in_a_seat_taken_by_hand() {
    let (w, tracker) = project();
    let desk = Desk::of(&w);
    let terminal = opened(&w, &desk);

    let out = w.run_in(&terminal, &["seat", "take"]);

    let wanted = format!(
        "seat: uac@maykr\n\
         arena: ganymede\n\
         terminal: \"terminal:1\"\n\
         tracker: {tracker}\n\
         token: kept for this terminal alone, not shown\n\
         prompt: You coordinate the Project.\n\
         by_hand[4]:\n  \
           The Slayer started this session, not the daemon: it ends when its terminal closes, and the seat is given back then\n  \
           `maykr brief` lists the summons that wait, `maykr brief <summon>` fetches one; a report finishes what was fetched and ends neither this session nor the seat\n  \
           The daemon types a line into this terminal when something waits for the seat, and only while its input is empty\n  \
           No tool is fenced here as in a session of the daemon: keep to what the role may do\n\
         help[3]:\n  \
           Run `maykr inbox` to read the mail that waits for the seat\n  \
           Run `maykr brief` to see the summons that wait\n  \
           Run `maykr seat leave` to give the seat back\n"
    );
    assert_eq!(out.stdout, wanted);
}

#[test]
fn in_that_terminal_no_command_is_the_slayers_even_when_the_token_is_dead() {
    let m = mission();
    let w = &m.w;
    let desk = Desk::of(w);
    let terminal = taken(w, &desk);
    // What only the Slayer does is refused there, with the login of the
    // device beside it.
    let one = m.one.to_string();
    let go = ["go", one.as_str(), "--json"];
    let refused = w.run_in(&terminal, &go);
    assert_eq!((refused.code, code(&refused).as_str()), (1, "not_slayer"));
    assert!(
        help(&refused).contains("`maykr seat leave`"),
        "{}",
        refused.stdout
    );

    // The Slayer gives the seat back from elsewhere: the token of the
    // terminal is dead, and its file is still there.
    w.run_in(&desk.elsewhere(), &["seat", "leave", "uac@maykr"]);
    assert!(kept(&desk).is_some());
    let before = w.changes().len();
    let lines: [&[&str]; 4] = [
        &["--json"],
        &["list", "--json"],
        &["create", "task", "One more", "--json"],
        &go,
    ];
    for line in lines {
        let out = w.run_in(&terminal, line);
        assert_eq!(
            (out.code, code(&out).as_str()),
            (1, "dead_token"),
            "{line:?}"
        );
        // The way on and the way back are both named.
        let help = help(&out);
        assert!(help.contains("`maykr seat take`"), "{help}");
        assert!(help.contains("`maykr seat leave`"), "{help}");
    }
    assert_eq!(w.changes().len(), before);
    // The login of the device was not touched.
    assert_eq!(actor(w, &desk.elsewhere())["type"], "slayer");

    // Leaving removes the file, whatever the daemon says of the token,
    // and the terminal is the Slayer's again.
    let left = w.run_in(&terminal, &["seat", "leave", "--json"]);
    assert_eq!((left.code, code(&left).as_str()), (1, "dead_token"));
    assert!(
        help(&left).contains("removed from this terminal"),
        "{}",
        left.stdout
    );
    assert_eq!(kept(&desk), None);
    assert_eq!(actor(w, &terminal)["type"], "slayer");
}

#[test]
fn outside_a_checkout_the_project_must_be_named() {
    let (w, _) = project();
    w.slayer(&["project", "add", "other"]);
    let desk = Desk::of(&w);
    let terminal = opened(&w, &desk);

    // Two Projects, and nothing says which one is meant.
    let out = w.run_in(&terminal, &["seat", "take", "--json"]);
    assert_eq!((out.code, code(&out).as_str()), (1, "project_required"));
    assert!(help(&out).contains("--project <key>"), "{}", out.stdout);
    assert_eq!(kept(&desk), None);

    // In a checkout it is the Project of its repository.
    let checkout = Checkout {
        name: Some("other-seat".to_owned()),
        remotes: vec![Remote::origin("https://forge.example/acme/other.git")],
        ..Checkout::default()
    };
    let there = terminal.clone().in_checkout(checkout);
    let out = w.run_in(&there, &["seat", "take", "--json"]);
    assert_eq!(said(&out)["seat"], "uac@other", "{}", out.stdout);
    assert_eq!(seated(&w.projects, "other"), ["uac@other"]);

    // A Project that is named is the one, in a checkout too.
    assert_eq!(w.run_in(&there, &["seat", "leave"]).code, 0);
    let named = ["seat", "take", "--project", "maykr", "--json"];
    let out = w.run_in(&there, &named);
    assert_eq!(said(&out)["seat"], "uac@maykr", "{}", out.stdout);
    assert_eq!(seated(&w.projects, "other"), [""; 0]);

    // A checkout of a repository the factory does not know takes nothing.
    assert_eq!(w.run_in(&there, &["seat", "leave"]).code, 0);
    let unknown = Checkout {
        remotes: vec![Remote::origin("https://forge.example/acme/unknown.git")],
        ..Checkout::default()
    };
    let out = w.run_in(&terminal.in_checkout(unknown), &["seat", "take", "--json"]);
    assert_eq!((out.code, code(&out).as_str()), (1, "no_project"));
}

/// A daemon that cannot be reached, and counts how often it was tried.
struct Gone(u32);

impl Transport for Gone {
    fn call(&mut self, _: &Envelope) -> Result<Response, TransportError> {
        self.0 += 1;
        let reason = "unix:/nowhere/maykrd.sock: no such file".to_owned();
        Err(TransportError::Unreachable { reason })
    }
}

#[test]
fn leaving_removes_the_file_even_when_the_daemon_cannot_be_told() {
    let (w, _) = project();
    let desk = Desk::of(&w);
    let terminal = taken(&w, &desk);
    let token = kept(&desk).expect("the token is kept");

    let mut gone = Gone(0);
    let args = ["seat".to_owned(), "leave".to_owned(), "--json".to_owned()];
    let out = maykr_cli::run(&args, &terminal, &mut gone);

    assert_eq!(
        (out.code, code(&out).as_str(), gone.0),
        (1, "unreachable", 1)
    );
    assert_eq!(kept(&desk), None);
    let help = help(&out);
    assert!(
        help.contains("removed from this terminal all the same"),
        "{help}"
    );
    assert!(help.contains("the daemon was not told"), "{help}");
    // The terminal is the Slayer's again. The daemon still holds the seat
    // for it, and the Slayer gives it back when the daemon answers.
    assert_eq!(actor(&w, &terminal)["type"], "slayer");
    assert_eq!(seated(&w.projects, "maykr"), ["uac@maykr"]);
    let left = said(&w.run_in(&terminal, &["seat", "leave", "--json"]));
    assert_eq!(left["was_taken"], true, "{left}");
    assert_eq!(
        w.fails(Some(&token), &["list"]),
        (1, "dead_token".to_owned())
    );
}

#[test]
fn a_second_take_in_that_terminal_is_the_slayers_and_gives_a_new_token() {
    let (w, _) = project();
    let desk = Desk::of(&w);
    let terminal = taken(&w, &desk);
    let first = kept(&desk).expect("the token is kept");

    // The answer of the first take was lost, or its token died: the take
    // is asked again, with the login of the device.
    let out = w.run_in(&terminal, &["seat", "take"]);

    assert_eq!(out.code, 0, "{}", out.stdout);
    let second = kept(&desk).expect("the new token is kept");
    assert_ne!(first, second);
    assert_eq!(
        w.fails(Some(&first), &["list"]),
        (1, "dead_token".to_owned())
    );
    assert_eq!(actor(&w, &terminal)["type"], "seat");
}

#[test]
fn a_token_that_cannot_be_kept_gives_the_seat_back() {
    let (w, _) = project();
    let desk = Desk::of(&w);
    let terminal = opened(&w, &desk);
    // Where the directory of the seats would be, there is a file.
    fs::write(desk.seats(), "in the way\n").expect("a file");

    let out = w.run_in(&terminal, &["seat", "take", "--json"]);

    assert_eq!(
        (out.code, code(&out).as_str()),
        (1, "seat_file"),
        "{}",
        out.stdout
    );
    let help = help(&out);
    assert!(help.contains("The seat was given back"), "{help}");
    // Nobody holds the token, so the daemon holds no seat for it.
    assert_eq!(seated(&w.projects, "maykr"), [""; 0]);
    assert_eq!(
        maykr_api::Tokens::sessions(&w.tokens)
            .expect("sessions")
            .len(),
        0
    );
    assert_eq!(actor(&w, &terminal)["type"], "slayer");
}

#[test]
fn where_there_is_no_place_to_keep_the_token_the_seat_is_given_back_too() {
    let (w, _) = project();
    let desk = Desk::of(&w);
    opened(&w, &desk);
    // The device has no directory for the files of the seats.
    let nowhere = Env::new(BIN)
        .with_login_file(desk.login())
        .in_terminal(NAME)
        .run_under(vec![PROGRAM]);

    let out = w.run_in(&nowhere, &["seat", "take", "--json"]);

    assert_eq!(
        (out.code, code(&out).as_str()),
        (1, "seat_file"),
        "{}",
        out.stdout
    );
    let help = help(&out);
    assert!(help.contains("The seat was given back"), "{help}");
    assert_eq!(seated(&w.projects, "maykr"), [""; 0]);
}

/// A daemon that gives the seat and cannot be reached afterwards.
struct Once(u32);

impl Transport for Once {
    fn call(&mut self, _: &Envelope) -> Result<Response, TransportError> {
        self.0 += 1;
        if self.0 > 1 {
            let reason = "unix:/nowhere/maykrd.sock: no such file".to_owned();
            return Err(TransportError::Unreachable { reason });
        }
        let taken = maykr_api::SeatTakenView {
            seat: parsed("uac@maykr"),
            summon: parsed("7:by-hand:uac@maykr"),
            session: parsed("s-1"),
            token: "session-token-0077".to_owned(),
            arena: ganymede(),
            terminal: NAME.to_owned(),
            tracker: parsed("maykr-1"),
            prompt: String::new(),
        };
        Ok(Response::Done(maykr_api::Reply::SeatTaken(Box::new(taken))))
    }
}

#[test]
fn a_seat_that_could_not_be_given_back_is_said_to_be_held_still() {
    let (w, _) = project();
    let desk = Desk::of(&w);
    let terminal = desk.terminal(NAME, PROGRAM);
    fs::write(desk.seats(), "in the way\n").expect("a file");

    let mut once = Once(0);
    let args = ["seat", "take", "--json"].map(str::to_owned);
    let out = maykr_cli::run(&args, &terminal, &mut once);

    assert_eq!((out.code, code(&out).as_str(), once.0), (1, "seat_file", 2));
    assert!(!out.stdout.contains("session-token-0077"), "{}", out.stdout);
    let help = help(&out);
    assert!(help.contains("still holds the seat"), "{help}");
    assert!(help.contains("`maykr seat leave uac@maykr`"), "{help}");
}

#[test]
fn a_seat_the_daemon_fills_is_not_taken_and_the_refusal_says_what_frees_it() {
    let (w, _) = project();
    w.catch_up();
    let desk = Desk::of(&w);
    let terminal = opened(&w, &desk);
    // Mail for the seat: the daemon starts a session of its own for it.
    w.slayer(&["post", "uac@maykr", "Look at this."]);
    w.pass(1);
    w.beat();
    assert!(w.running(&super::uac()).is_some());

    let out = w.run_in(&terminal, &["seat", "take", "--json"]);

    assert_eq!(
        (out.code, code(&out).as_str()),
        (1, "in_use"),
        "{}",
        out.stdout
    );
    assert_eq!(kept(&desk), None);
    let help = help(&out);
    assert!(help.contains("once it has reported"), "{help}");
    assert!(help.contains("`maykr seat leave <seat>`"), "{help}");
}

/// Two sessions for one seat there are not: he sits in it already.
#[test]
fn a_seat_in_use_is_not_opened_and_the_refusal_says_what_frees_it() {
    let (w, _) = project();
    let desk = Desk::of(&w);
    taken(&w, &desk);

    let out = w.run_in(&desk.elsewhere(), &["open", "uac", "--json"]);

    assert_eq!((out.code, code(&out).as_str()), (1, "in_use"));
    // What fills the seat is named, and the way to free it.
    let message = text(&said(&out)["error"]["message"]).to_owned();
    assert!(message.contains(NAME), "{message}");
    let help = help(&out);
    assert!(help.contains("`maykr seat leave <seat>`"), "{help}");
    assert!(help.contains("once it has reported"), "{help}");
    assert!(w.projects.mux().started().is_empty());
    // A command of that terminal itself is the seat's, and opens nothing.
    let own = w.run_in(&desk.terminal(NAME, PROGRAM), &["open", "uac", "--json"]);
    assert_eq!((own.code, code(&own).as_str()), (1, "not_slayer"));
}

#[test]
fn what_frees_a_seat_is_said_to_a_take_and_to_no_other_command_that_is_refused_so() {
    /// A daemon that finds what it is asked for in use.
    struct InUse;
    impl Transport for InUse {
        fn call(&mut self, _: &Envelope) -> Result<Response, TransportError> {
            let error = ApiError::new(ErrorCode::InUse, "a session works there");
            Ok(Response::Refused(error))
        }
    }
    let env = Env::new(BIN).with(TOKEN_ENV, "a-token");
    let run = |line: &[&str]| {
        let args: Vec<String> = line.iter().map(|arg| (*arg).to_owned()).collect();
        maykr_cli::run(&args, &env, &mut InUse)
    };

    let take = run(&["seat", "take", "--json"]);
    let seat = "sentinel@maykr/maykr-7";
    let discard = run(&["worktree", "discard", seat, "00c0ffee00c0ffee", "--json"]);

    assert_eq!((take.code, code(&take).as_str()), (1, "in_use"));
    assert!(help(&take).contains("`maykr seat leave <seat>`"));
    // A worktree in use is no seat to give back.
    assert_eq!((discard.code, code(&discard).as_str()), (1, "in_use"));
    assert_eq!(help(&discard), "");
}

#[test]
fn a_command_that_runs_in_no_terminal_of_the_mux_takes_no_seat() {
    let (w, _) = project();
    let desk = Desk::of(&w);

    let out = w.run_in(&desk.elsewhere(), &["seat", "take", "--json"]);

    assert_eq!((out.code, code(&out).as_str()), (1, "no_terminal"));
    assert!(help(&out).contains("`maykr seat take`"), "{}", out.stdout);
    // Nor does a name that could be no name of a file: it is not asked
    // about, and nothing is written anywhere.
    w.projects
        .terminals()
        .open(&ganymede(), "../terminal", PROGRAM);
    let out = w.run_in(
        &desk.terminal("../terminal", PROGRAM),
        &["seat", "take", "--json"],
    );
    assert_eq!((out.code, code(&out).as_str()), (1, "no_terminal"));
    assert!(!desk.seats().exists());
    assert_eq!(seated(&w.projects, "maykr"), [""; 0]);
}

#[test]
fn a_brief_without_an_id_in_a_taken_seat_says_what_waits() {
    let (w, tracker) = project();
    w.catch_up();
    let desk = Desk::of(&w);
    let terminal = taken(&w, &desk);

    let none = w.run_in(&terminal, &["brief"]);
    assert_eq!(none.code, 0, "{}", none.stdout);
    let wanted = "summons: 0 wait for this seat\n\
                  help[1]: Run `maykr inbox` to read the mail of the seat\n";
    assert_eq!(none.stdout, wanted);

    w.run_in(&desk.elsewhere(), &["post", "uac@maykr", "Look at this."]);
    w.pass(1);
    w.beat();
    let waits = said(&w.run_in(&terminal, &["brief", "--json"]));
    let [one] = &waits["summons"].as_array().expect("summons")[..] else {
        panic!("{waits}");
    };
    assert_eq!(
        (&one["bead"], &one["received"]),
        (&json!(tracker.to_string()), &json!(false))
    );
    let listed = w.run_in(&terminal, &["brief"]).stdout;
    let head = "summons[1]{summon,bead,reason,received}:\n";
    assert!(listed.starts_with(head), "{listed}");
    let fetch = format!("Run `maykr brief {}` to fetch it", text(&one["summon"]));
    assert!(listed.contains(&fetch), "{listed}");

    // Fetched by its id it is a brief, as in every seat.
    let brief = said(&w.run_in(&terminal, &["brief", text(&one["summon"]), "--json"]));
    assert_eq!(brief["type"], "brief", "{brief}");
    let waits = said(&w.run_in(&terminal, &["brief", "--json"]));
    assert_eq!(waits["summons"][0]["received"], true, "{waits}");
}

#[test]
fn a_report_from_a_taken_seat_says_that_the_session_goes_on() {
    let (w, tracker) = project();
    w.catch_up();
    let desk = Desk::of(&w);
    let terminal = taken(&w, &desk);
    w.run_in(&desk.elsewhere(), &["post", "uac@maykr", "Look at this."]);
    w.pass(1);
    w.beat();
    let waits = said(&w.run_in(&terminal, &["brief", "--json"]));
    let summon = text(&waits["summons"][0]["summon"]).to_owned();
    assert_eq!(w.run_in(&terminal, &["brief", &summon]).code, 0);

    let out = w.run_in(&terminal, &["report", "done"]);

    let wanted = format!(
        "report: recorded\n\
         seat: uac@maykr\n\
         recorded_on: {tracker}\n\
         session: goes on, the seat stays taken by hand\n\
         help[1]: Run `maykr seat leave` to give the seat back\n"
    );
    assert_eq!((out.code, out.stdout), (0, wanted));
    // And so it does: the next command is the seat's as before.
    assert_eq!(actor(&w, &terminal)["seat"], "uac@maykr");
    // A session of the daemon is told that it has ended, as before.
    let reported = said(&w.run_in(&terminal, &["report", "done", "--json"]));
    assert_eq!(reported["error"]["code"], "no_session", "{reported}");
}

#[test]
fn a_session_of_the_daemon_in_that_terminal_goes_with_the_token_it_was_given() {
    let m = mission();
    let w = &m.w;
    let desk = Desk::of(w);
    let terminal = taken(w, &desk);
    let sentinel = w.sentinel_at_work(&m.one);

    // The daemon started a program there with a token of its own: that
    // one counts, and the file of the terminal is not looked at.
    let session = terminal.clone().with(TOKEN_ENV, sentinel.as_str());

    let seat = format!("sentinel@maykr/{}", m.one);
    assert_eq!(actor(w, &session)["seat"], seat.as_str());
    // Nor does it leave the seat of the terminal, or touch its file.
    let left = said(&w.run_in(&session, &["seat", "leave", "--json"]));
    assert_eq!(left["was_taken"], false, "{left}");
    assert!(kept(&desk).is_some());
    assert_eq!(actor(w, &terminal)["seat"], "uac@maykr");
}

#[test]
fn the_slayer_gives_a_seat_back_from_elsewhere_and_no_file_is_touched() {
    let (w, _) = project();
    let desk = Desk::of(&w);
    taken(&w, &desk);

    let out = w.run_in(&desk.elsewhere(), &["seat", "leave", "uac@maykr"]);

    let wanted = "seat: uac@maykr\n\
                  left: true\n\
                  help[1]: The daemon starts a session of its own for the seat when work comes for it\n";
    assert_eq!((out.code, out.stdout.as_str()), (0, wanted));
    assert_eq!(seated(&w.projects, "maykr"), [""; 0]);
    assert!(kept(&desk).is_some());
    // Once more changes nothing, and says so.
    let again = w.run_in(&desk.elsewhere(), &["seat", "leave", "uac@maykr"]);
    let wanted = "seat: uac@maykr\nleft: false (no-op: it was neither taken by hand nor opened)\n";
    assert_eq!((again.code, again.stdout.as_str()), (0, wanted));
}

/// He sits in it, and the tab is his own, whatever he called it.
#[test]
fn a_switch_to_a_taken_seat_names_no_tab_for_it() {
    let (w, _) = project();
    let desk = Desk::of(&w);
    taken(&w, &desk);

    let out = w.run_in(&desk.elsewhere(), &["session", "switch", "uac@maykr"]);

    assert_eq!(out.code, 0, "{}", out.stdout);
    let first = "result: \"uac of maykr · not shown: ";
    assert!(out.stdout.starts_with(first), "{}", out.stdout);
    assert!(!out.stdout.contains("tab"), "{}", out.stdout);
    // Nor can its screen be read from here: the daemon did not start it.
    assert!(!out.stdout.contains("help["), "{}", out.stdout);
    let show = w.run_in(&desk.elsewhere(), &["session", "show", "uac@maykr"]);
    assert_eq!(show.code, 0, "{}", show.stdout);
    let told = "\nstate: running\n";
    assert!(show.stdout.contains(told), "{}", show.stdout);
    for unknown in ["harness", "model", "effort", "branch", "context"] {
        let line = format!("\n{unknown}: unknown\n");
        assert!(show.stdout.contains(&line), "{}", show.stdout);
    }
    let screen = "\nscreen: \"unknown: the Slayer sits in that terminal";
    assert!(show.stdout.contains(screen), "{}", show.stdout);
    // Nobody is sent to the terminal they sit at.
    assert!(!show.stdout.contains("session switch"), "{}", show.stdout);
    let list = w.run_in(&desk.elsewhere(), &["session", "list"]).stdout;
    assert!(list.contains("\n  uac@maykr,nobody,"), "{list}");
}

#[test]
fn a_leave_with_a_name_touches_no_file_in_that_terminal_either() {
    let (w, _) = project();
    let desk = Desk::of(&w);
    let terminal = taken(&w, &desk);

    // The seat of another: only the Slayer gives it back, and what is
    // typed in this terminal is its seat's.
    let out = w.run_in(&terminal, &["seat", "leave", "uac@other", "--json"]);

    assert_eq!((out.code, code(&out).as_str()), (1, "not_slayer"));
    // The refusal took nothing off the terminal: it is the seat's still.
    assert!(kept(&desk).is_some());
    assert_eq!(actor(&w, &terminal)["seat"], "uac@maykr");
    assert_eq!(seated(&w.projects, "maykr"), ["uac@maykr"]);
}

#[test]
fn a_file_of_a_seat_that_cannot_be_used_makes_nobody_the_slayer() {
    let (w, _) = project();
    let desk = Desk::of(&w);
    let terminal = taken(&w, &desk);
    let file = desk.seat_file(NAME);

    // Others can read it: what is in it is no secret any more.
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).expect("a mode");
    let out = w.run_in(&terminal, &["list", "--json"]);
    assert_eq!(
        (out.code, code(&out).as_str()),
        (1, "seat_file"),
        "{}",
        out.stdout
    );
    let help = help(&out);
    assert!(help.contains("`maykr seat leave`"), "{help}");
    assert!(help.contains("`maykr seat take`"), "{help}");

    // It holds nothing: the same.
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).expect("a mode");
    fs::write(&file, "").expect("an empty file");
    let out = w.run_in(&terminal, &["list", "--json"]);
    assert_eq!(
        (out.code, code(&out).as_str()),
        (1, "seat_file"),
        "{}",
        out.stdout
    );

    // Leaving removes it all the same, and says why the seat could not
    // be given back with it.
    let left = w.run_in(&terminal, &["seat", "leave", "--json"]);
    assert_eq!((left.code, code(&left).as_str()), (1, "seat_file"));
    assert!(!file.exists());
    assert_eq!(actor(&w, &terminal)["type"], "slayer");
}

/// One run of the CLI against a daemon that takes a call without a token
/// for the Slayer's, as a factory does that trusts its host. The call
/// comes by the socket in the daemon's home.
fn run_trusting(w: &World, env: &Env, args: &[&str]) -> Output {
    let settings = Settings {
        trust: Trust::None,
        ..Settings::default()
    };
    let (projects, tokens, proof) = (w.projects.clone(), w.tokens.clone(), w.proof.clone());
    let mut api = Api::new(projects, tokens, proof, settings);
    let now = w.now();
    let mut transport = InMemory::new(|request: &Request, who: &Credentials| {
        let who = Credentials {
            from: CameFrom::Socket,
            ..who.clone()
        };
        api.answer(request, &who, now)
    });
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    maykr_cli::run(&args, env, &mut transport)
}

#[test]
fn leaving_with_a_file_that_cannot_be_used_asks_the_daemon_nothing() {
    let (w, _) = project();
    let desk = Desk::of(&w);
    let terminal = taken(&w, &desk);
    let file = desk.seat_file(NAME);
    fs::write(&file, "").expect("an empty file");

    // Without the token the call would be the Slayer's here, and would
    // give back the seat of the Project, whichever terminal holds it.
    let left = run_trusting(&w, &terminal, &["seat", "leave", "--json"]);

    assert_eq!(
        (left.code, code(&left).as_str()),
        (1, "seat_file"),
        "{}",
        left.stdout
    );
    assert_eq!(seated(&w.projects, "maykr"), ["uac@maykr"]);
    // The file is gone all the same, and the terminal is the Slayer's.
    assert!(!file.exists());
    let help = help(&left);
    assert!(help.contains("removed from this terminal"), "{help}");
    assert!(help.contains("the daemon was not asked"), "{help}");
    assert!(help.contains("`maykr seat leave`"), "{help}");
    // Asked again, as the Slayer now, the seat is given back.
    let again = said(&run_trusting(&w, &terminal, &["seat", "leave", "--json"]));
    assert_eq!(again["was_taken"], true, "{again}");
    assert_eq!(seated(&w.projects, "maykr"), [""; 0]);
}

#[test]
fn a_logout_in_that_terminal_leaves_the_login_of_the_device_alone() {
    let (w, _) = project();
    let desk = Desk::of(&w);
    let terminal = taken(&w, &desk);

    let out = w.run_in(&terminal, &["logout"]);

    assert_eq!(out.code, 0, "{}", out.stdout);
    // The token of the seat is given back, as a session may. The login
    // of the device is neither used nor removed.
    assert_eq!(actor(&w, &desk.elsewhere())["type"], "slayer");
    let refused = w.run_in(&terminal, &["list", "--json"]);
    assert_eq!((refused.code, code(&refused).as_str()), (1, "dead_token"));
}

#[test]
fn only_the_binary_asks_which_terminal_it_runs_in() {
    // The libraries of the CLI and of the client know no mux and read no
    // process table: what the binary found is handed to them as values.
    let cli = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut asking = Vec::new();
    for dir in [cli.join("src"), cli.join("../maykr-client/src")] {
        for entry in fs::read_dir(&dir).expect("the sources") {
            let path = entry.expect("a file").path();
            let text = fs::read_to_string(&path).unwrap_or_default();
            if text.contains("maykr_terminal") {
                asking.push(path.strip_prefix(cli).unwrap_or(&path).to_owned());
            }
        }
    }
    assert_eq!(asking, [Path::new("src/main.rs")]);
}
