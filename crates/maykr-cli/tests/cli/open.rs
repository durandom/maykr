//! A seat the daemon opens: `maykr seat open` has the daemon start a
//! session of the role that coordinates the Project, for the Slayer to sit
//! at. The answer says where to switch to and in which mode the session
//! was asked to start, and holds no token. `maykr seat leave` ends it.

use maykr_cli::{Env, Output, TOKEN_ENV};
use maykr_testkit::FakeProjects;
use serde_json::{Value, json};

use super::{BIN, World, ganymede, project, text, uac};

const SWITCH: &str =
    "Switch to the window uac@maykr in the mux of the Arena ganymede to talk to it";
const LEAVE: &str =
    "Run `maykr seat leave uac@maykr` to end it; it ends too when you quit its program";

fn said(out: &Output) -> Value {
    serde_json::from_str(&out.stdout).unwrap_or_else(|e| panic!("{e}: {}", out.stdout))
}

/// The Slayer has a session opened. Gives the id it runs under.
fn open(w: &World) -> String {
    let out = w.run(Some(&w.slayer), &["seat", "open"]);
    assert_eq!(out.code, 0, "{}", out.stdout);
    w.running(&uac()).expect("a session").to_string()
}

#[test]
fn seat_open_says_where_to_switch_to_and_in_which_mode() {
    let (w, _) = project();
    // The file of the role says yolo for a session the Slayer opens.
    w.projects.open_in_yolo(&w.project);

    let out = w.run(Some(&w.slayer), &["seat", "open"]);

    let id = w.running(&uac()).expect("a session");
    let wanted = format!(
        "seat: uac@maykr\n\
         arena: ganymede\n\
         session: \"{id}\"\n\
         opened: true\n\
         mode: started with yolo\n\
         help[3]:\n  \
           {SWITCH}\n  \
           Its status line says `bypass permissions on` when the checks of its harness are off: the daemon asked for that and cannot see it\n  \
           {LEAVE}\n"
    );
    assert_eq!((out.code, out.stderr.as_str()), (0, ""), "{}", out.stdout);
    assert_eq!(out.stdout, wanted);
    // The id is the one of an opened session, and the answer holds no
    // token: the session got its own at its launch.
    assert!(id.to_string().ends_with(":opened:uac@maykr"), "{id}");
    let token = w.session(&uac());
    assert!(!out.stdout.contains(&token), "{}", out.stdout);
}

#[test]
fn without_yolo_in_the_role_file_the_answer_says_that_the_session_asks_and_names_the_line() {
    let (w, _) = project();

    let out = w.run(Some(&w.slayer), &["seat", "open"]);

    let id = w.running(&uac()).expect("a session");
    let wanted = format!(
        "seat: uac@maykr\n\
         arena: ganymede\n\
         session: \"{id}\"\n\
         opened: true\n\
         mode: started asking\n\
         help[3]:\n  \
           {SWITCH}\n  \
           It asks you before what its role may not do; `yolo = true` under [open] in roles/uac.toml of the Project switches the checks of its harness off, from the next start of the daemon\n  \
           {LEAVE}\n"
    );
    assert_eq!((out.code, out.stdout.as_str()), (0, wanted.as_str()));
}

#[test]
fn a_seat_that_is_open_is_not_opened_twice_and_the_answer_says_where_it_is() {
    let (w, _) = project();
    w.projects.open_in_yolo(&w.project);
    let id = open(&w);

    // The answer to the first opening was lost, say.
    let out = w.run(Some(&w.slayer), &["seat", "open"]);

    // Nothing was started, so no mode is said: the file of the role may
    // have changed since.
    let wanted = format!(
        "seat: uac@maykr\n\
         arena: ganymede\n\
         session: \"{id}\"\n\
         opened: false (no-op: one was open already)\n\
         help[2]:\n  \
           {SWITCH}\n  \
           {LEAVE}\n"
    );
    assert_eq!((out.code, out.stdout.as_str()), (0, wanted.as_str()));
    assert_eq!(open(&w), id);
}

#[test]
fn with_json_an_opening_is_one_line_without_a_token() {
    let (w, _) = project();
    w.projects.open_in_yolo(&w.project);

    let out = w.run(Some(&w.slayer), &["seat", "open", "--json"]);

    assert_eq!(out.code, 0, "{}", out.stdout);
    assert_eq!(out.stdout.lines().count(), 1);
    let opened = said(&out);
    assert_eq!(opened["type"], "seat_opened");
    assert_eq!(opened["seat"], "uac@maykr");
    assert_eq!(opened["arena"], "ganymede");
    let started = json!({ "harness": FakeProjects::HARNESS, "yolo": true });
    assert_eq!(opened["started"], started);
    // Whether an app shows it is said there, too.
    assert_eq!(opened["shown"]["is"], "no");
    let id = w.running(&uac()).expect("a session").to_string();
    assert_eq!(text(&opened["summon"]), id);
    assert_eq!(opened.get("token"), None);
    assert!(!out.stdout.contains(&w.session(&uac())), "{}", out.stdout);
    // Asked again, the same session, and no word on how it runs.
    let again = said(&w.run(Some(&w.slayer), &["seat", "open", "--json"]));
    assert_eq!(text(&again["summon"]), id);
    assert_eq!(again.get("started"), None);
}

/// The mux asks the app of that terminal, where it knows one, to show the
/// session. Outside of a terminal nothing is said of one.
#[test]
fn the_terminal_the_slayer_asked_from_reaches_the_mux() {
    for terminal in [None, Some("terminal:1")] {
        let (w, _) = project();
        let mut env = Env::new(BIN).with(TOKEN_ENV, w.slayer.as_str());
        if let Some(name) = terminal {
            env = env.in_terminal(name);
        }

        let out = w.run_in(&env, &["seat", "open"]);

        assert_eq!(out.code, 0, "{}", out.stdout);
        let id = w.running(&uac()).expect("a session");
        let asked = (ganymede(), id, terminal.map(str::to_owned));
        assert_eq!(w.projects.mux().switched(), [asked]);
    }
}

#[test]
fn a_named_project_is_carried_on_to_the_command_that_ends_the_session() {
    let (w, _) = project();

    let out = w.run(Some(&w.slayer), &["seat", "open", "--project", "maykr"]);

    assert_eq!(out.code, 0, "{}", out.stdout);
    let leave = "Run `maykr seat leave uac@maykr --project maykr` to end it";
    assert!(out.stdout.contains(leave), "{}", out.stdout);
    // And that command ends it.
    let left = w.run(
        Some(&w.slayer),
        &["seat", "leave", "uac@maykr", "--project", "maykr"],
    );
    assert_eq!(left.code, 0, "{}", left.stdout);
    assert!(left.stdout.contains("\nleft: true\n"), "{}", left.stdout);
}

#[test]
fn leaving_an_opened_seat_says_that_the_daemon_ends_its_session() {
    let (w, _) = project();
    open(&w);
    let session = w.session(&uac());

    let out = w.run(Some(&w.slayer), &["seat", "leave", "uac@maykr"]);

    let wanted = "seat: uac@maykr\n\
                  left: true\n\
                  session: ends, the daemon stops its program in a moment\n\
                  help[1]: The daemon starts a session of its own for the seat when work comes for it\n";
    assert_eq!((out.code, out.stdout.as_str()), (0, wanted));
    assert_eq!(
        w.fails(Some(&session), &["list"]),
        (1, "dead_token".to_owned())
    );
    // Once more changes nothing, and says so.
    let again = w.run(Some(&w.slayer), &["seat", "leave", "uac@maykr"]);
    let wanted = "seat: uac@maykr\nleft: false (no-op: it was neither taken by hand nor opened)\n";
    assert_eq!((again.code, again.stdout.as_str()), (0, wanted));
}

#[test]
fn a_seat_in_use_is_not_opened_and_the_refusal_says_what_frees_it() {
    let (w, _) = project();
    w.catch_up();
    // Mail for the seat: the daemon starts a session of its own for it.
    w.slayer(&["post", "uac@maykr", "Look at this."]);
    w.pass(1);
    w.beat();
    let own = w.running(&uac()).expect("a session of the daemon");

    let out = w.run(Some(&w.slayer), &["seat", "open", "--json"]);

    let refused = said(&out);
    assert_eq!(out.code, 1, "{refused}");
    assert_eq!(refused["error"]["code"], "in_use");
    // The session that fills the seat is named by its id.
    let message = text(&refused["error"]["message"]);
    assert!(message.contains(&own.to_string()), "{message}");
    let help = refused["help"].to_string();
    assert!(help.contains("once it has reported"), "{help}");
    assert!(help.contains("`maykr seat leave <seat>`"), "{help}");
}

#[test]
fn every_brief_of_an_opened_session_ends_with_what_it_never_does() {
    let (w, _) = project();
    open(&w);
    let session = w.session(&uac());
    let reminder = "hint: this session never steers, changes no file in a repository, pushes to \
                    no main line, and lands only with `maykr land`\n";

    let out = w.run(Some(&session), &["brief"]);

    assert_eq!(out.code, 0, "{}", out.stdout);
    assert_eq!(out.stderr, reminder);
    // On stdout it is told what waits, as a seat taken by hand is.
    assert!(out.stdout.starts_with("summons: 0 wait for this seat\n"));
    // With --json too, and nothing of it on stdout.
    let json = w.run(Some(&session), &["brief", "--json"]);
    assert_eq!(json.stderr, reminder);
    assert_eq!(json.stdout.lines().count(), 1);
    // No other command of the session says it.
    assert_eq!(w.run(Some(&session), &["inbox"]).stderr, "");
}

#[test]
fn a_report_from_an_opened_session_says_that_it_goes_on_and_names_no_leave() {
    let (w, tracker) = project();
    w.catch_up();
    open(&w);
    let session = w.session(&uac());
    w.slayer(&["post", "uac@maykr", "Look at this."]);
    w.pass(1);
    w.beat();
    let waits = w.ok(&session, &["brief"]);
    let summon = text(&waits["summons"][0]["summon"]).to_owned();
    assert_eq!(w.run(Some(&session), &["brief", &summon]).code, 0);

    let out = w.run(Some(&session), &["report", "done"]);

    // A leave would end the session that reads this: it is not named.
    let wanted = format!(
        "report: recorded\n\
         seat: uac@maykr\n\
         recorded_on: {tracker}\n\
         session: goes on, the Slayer opened it and it stays until he leaves the seat\n"
    );
    assert_eq!((out.code, out.stdout), (0, wanted));
    // And so it does: its next command is the seat's as before.
    let home = w.ok(&session, &[]);
    assert_eq!(home["actor"]["seat"], "uac@maykr", "{home}");
}
