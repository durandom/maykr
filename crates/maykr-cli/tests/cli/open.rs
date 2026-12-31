//! A session the daemon opens for the Slayer to sit at: `maykr open` lists
//! which roles that may be, `maykr open <role>` opens one, or goes to it
//! when it is open. The first line of the answer is for him: what came of
//! it, and whether an app was asked to show it. The answer holds no token.
//! `maykr seat leave` ends the session.

use std::collections::BTreeMap;

use maykr_api::{MayOpen, Reply, SeatOpenedView, ShownView, SwitchedView};
use maykr_cli::commands::command;
use maykr_cli::{Env, Output, TOKEN_ENV};
use maykr_core::harness::Choice;
use maykr_testkit::FakeProjects;
use serde_json::{Value, json};

use super::output::shown;
use super::usage::{maykr, wrong};
use super::{BIN, World, ganymede, parsed, project, text, uac};

const WHERE: &str = "It is the tab `uac` in the session `maykr` of the mux on ganymede";
const LEAVE: &str =
    "Run `maykr seat leave uac@maykr` to end it; it ends too when you quit its program";

fn said(out: &Output) -> Value {
    serde_json::from_str(&out.stdout).unwrap_or_else(|e| panic!("{e}: {}", out.stdout))
}

/// The Slayer has a session opened. Gives the id it runs under.
fn open(w: &World) -> String {
    let out = w.run(Some(&w.slayer), &["open", "uac"]);
    assert_eq!(out.code, 0, "{}", out.stdout);
    w.running(&uac()).expect("a session").to_string()
}

/// From now on the Slayer may open this role. `harness` is the one its role
/// file names, `harnesses` those that may run it.
fn lets_open(w: &World, role: &str, harness: &str, harnesses: &[&str], yolo: bool) {
    let may = MayOpen {
        interactive: true,
        harness: harness.to_owned(),
        harnesses: harnesses.iter().map(|&name| name.to_owned()).collect(),
        yolo,
        refused: BTreeMap::new(),
    };
    (w.projects).configure_openings(&w.project, |openings| {
        openings.insert(parsed(role), may);
    });
}

/// The words of the mux on why no app shows the session. They are its own,
/// so no test here says what they are.
fn why(w: &World) -> String {
    let went = w.slayer(&["session", "switch", "uac@maykr"]);
    text(&went["shown"]["why"]).to_owned()
}

#[test]
fn open_without_a_role_lists_what_can_be_opened() {
    let (w, _) = project();
    lets_open(&w, "uac", "alpha", &["alpha", "beta"], true);
    lets_open(&w, "pm", "beta", &["beta"], false);

    let list = w.toon(&w.slayer, &["open"]);

    let wanted = "\
openings[2]{role,arena,harness,harnesses,yolo,interactive}:
  uac,ganymede,alpha,alpha|beta,on,on
  pm,ganymede,beta,beta,off,on
help[2]:
  Run `maykr open <role>` to open one, or to go to it when it is open
  Add `--harness <name>`, `--yolo on|off` or `--interactive on|off` to open it otherwise than its role file says
";
    assert_eq!(list, wanted);
    // Nothing was opened by looking.
    assert_eq!(w.running(&uac()), None);
    assert_eq!(w.projects.mux().switched(), []);

    // A Project that was named is carried on.
    let list = w.toon(&w.slayer, &["open", "--project", "maykr"]);
    let run = "Run `maykr open <role> --project maykr` to open one";
    assert!(list.contains(run), "{list}");
    // With --json it is the answer as it came.
    let list = w.slayer(&["open"]);
    assert_eq!(list["type"], "openings");
    assert_eq!(list["openings"][1]["seat"], "pm@maykr");
}

/// Which harness may run a role changes with the daemon, and its role file
/// stays as it is.
#[test]
fn a_role_whose_own_harness_may_not_run_says_which_one_to_name() {
    let (w, _) = project();
    lets_open(&w, "uac", "gamma", &["alpha", "beta"], true);
    lets_open(&w, "pm", "gamma", &[], false);

    let list = w.toon(&w.slayer, &["open"]);

    let rows = "\n  uac,ganymede,gamma,alpha|beta,on,on\n  pm,ganymede,gamma,\"\",off,on\n";
    assert!(list.contains(rows), "{list}");
    let other = "\n  The harness gamma may not run uac now: name another with `--harness alpha`\n";
    assert!(list.contains(other), "{list}");
    let none = "\n  The harness gamma may not run pm now, and there is no other for it\n";
    assert!(list.contains(none), "{list}");
    // And that is so.
    let refused = w.fails(Some(&w.slayer), &["open", "uac"]);
    assert_eq!(refused, (1, "no_harness".to_owned()));
    let line = ["open", "uac", "--harness", "alpha"];
    assert!(w.toon(&w.slayer, &line).contains("\nharness: alpha\n"));
}

#[test]
fn where_no_role_is_opened_by_hand_the_list_says_what_would_make_one() {
    let (w, _) = project();
    (w.projects).configure_openings(&w.project, BTreeMap::clear);

    let list = w.toon(&w.slayer, &["open"]);

    let wanted = "\
openings: 0 roles are opened by hand
help[1]: One whose role file has a table [open] is, from the next start of the daemon
";
    assert_eq!(list, wanted);
}

#[test]
fn open_says_where_it_is_and_whether_it_is_shown() {
    let (w, _) = project();
    lets_open(&w, "uac", "alpha", &["alpha", "beta"], true);

    let out = w.run(Some(&w.slayer), &["open", "uac"]);

    let id = w.running(&uac()).expect("a session");
    let wanted = format!(
        "result: \"uac of maykr is open · not shown: {}\"\n\
         seat: uac@maykr\n\
         arena: ganymede\n\
         session: \"{id}\"\n\
         opened: true\n\
         harness: alpha\n\
         yolo: on\n\
         interactive: on\n\
         help[2]:\n  \
           {WHERE}\n  \
           {LEAVE}\n",
        why(&w)
    );
    // That no app shows it is no error: the session is open.
    assert_eq!((out.code, out.stderr.as_str()), (0, ""), "{}", out.stdout);
    assert_eq!(out.stdout, wanted);
    // The id is the one of an opened session, and the answer holds no
    // token: the session got its own at its launch.
    assert!(id.to_string().ends_with(":opened:uac@maykr"), "{id}");
    let token = w.session(&uac());
    assert!(!out.stdout.contains(&token), "{}", out.stdout);
}

/// An app that was asked is named: a jump of the wrong one is then seen at
/// once. What it shows nobody can see, and so nobody says it.
#[test]
fn the_answer_names_the_app_that_went_there() {
    let (w, _) = project();
    let mux = w.projects.mux();
    let first = |line: &[&str]| {
        let out = w.toon(&w.slayer, line);
        out.lines().next().expect("a line").to_owned()
    };

    mux.shows(&ganymede(), &["laptop"]);
    let opened = first(&["open", "uac"]);
    assert_eq!(
        opened,
        "result: uac of maykr is open · asked laptop to show it"
    );

    // The one that is open is gone to, and the line says so.
    mux.shows(&ganymede(), &["laptop", "tablet"]);
    let again = first(&["open", "uac"]);
    let wanted = "result: uac of maykr was open already · asked laptop and tablet to show it";
    assert_eq!(again, wanted);

    mux.shows(&ganymede(), &["laptop", "tablet", "desk"]);
    let went = first(&["session", "switch", "uac@maykr"]);
    let wanted = "result: \"uac of maykr · asked laptop, tablet and desk to show it\"";
    assert_eq!(went, wanted);
}

/// A mux that names no app leaves no hole in the line.
#[test]
fn an_app_without_a_name_is_an_app() {
    let went = Reply::SessionSwitched(Box::new(SwitchedView {
        seat: uac(),
        summon: parsed("7:opened:uac@maykr"),
        arena: ganymede(),
        shown: ShownView::Yes { apps: vec![] },
    }));

    let out = shown(went, &["session", "switch", "uac@maykr"]);

    let wanted = "result: uac of maykr · asked an app to show it\n";
    assert!(out.starts_with(wanted), "{out}");
}

/// A look that stopped says what it stopped at, with the names of what is
/// there: all a person has to find the tab.
#[test]
fn why_it_is_not_shown_is_printed_to_its_last_word() {
    let ids = "a label of the mux, and what its server calls it ".repeat(30);
    let shown_view = || ShownView::No {
        why: format!("the look stopped at {ids}\nand here it ends"),
    };
    let opened = Reply::SeatOpened(Box::new(SeatOpenedView {
        seat: uac(),
        summon: parsed("7:opened:uac@maykr"),
        arena: ganymede(),
        started: None,
        stays: true,
        shown: shown_view(),
    }));
    let switched = Reply::SessionSwitched(Box::new(SwitchedView {
        seat: uac(),
        summon: parsed("7:opened:uac@maykr"),
        arena: ganymede(),
        shown: shown_view(),
    }));
    let switch: &[&str] = &["session", "switch", "uac@maykr"];
    for (reply, line) in [(opened, &["open", "uac"][..]), (switched, switch)] {
        let out = shown(reply, line);
        let first = out.lines().next().expect("a line");
        // One line, whatever the mux wrote.
        let whole = format!(" · not shown: the look stopped at {ids}and here it ends\"");
        assert!(first.ends_with(&whole), "{first}");
    }
}

#[test]
fn a_seat_that_is_open_is_not_opened_twice_and_the_answer_says_where_it_is() {
    let (w, _) = project();
    w.projects.open_in_yolo(&w.project);
    let id = open(&w);

    // The answer to the first opening was lost, say.
    let out = w.run(Some(&w.slayer), &["open", "uac"]);

    // Nothing was started, so nobody says how it runs: he may have chosen
    // otherwise then.
    let wanted = format!(
        "result: \"uac of maykr was open already · not shown: {}\"\n\
         seat: uac@maykr\n\
         arena: ganymede\n\
         session: \"{id}\"\n\
         opened: false (no-op: one was open already)\n\
         help[2]:\n  \
           {WHERE}\n  \
           {LEAVE}\n",
        why(&w)
    );
    assert_eq!((out.code, out.stdout.as_str()), (0, wanted.as_str()));
    assert_eq!(open(&w), id);

    // A choice that was made this time counted for nothing.
    for choice in [["--yolo", "off"], ["--harness", "alpha"]] {
        let out = w.toon(&w.slayer, &[&["open", "uac"][..], &choice].concat());
        let nothing = "\nopened: false (no-op: one was open already, and what you chose now \
                       counted for nothing)\n";
        assert!(out.contains(nothing), "{out}");
        assert!(!out.contains("\nyolo: "), "{out}");
        assert!(!out.contains("\nharness: "), "{out}");
    }
    assert_eq!(open(&w), id);
}

/// The daemon had started one by itself for the seat. That one is no
/// session of the Slayer's: a leave would end nothing.
#[test]
fn a_session_the_daemon_started_by_itself_is_said_to_end_with_its_report() {
    let own = SeatOpenedView {
        seat: uac(),
        summon: parsed("7:r3-post:uac@maykr"),
        arena: ganymede(),
        started: None,
        stays: false,
        shown: ShownView::Yes {
            apps: vec!["laptop".to_owned()],
        },
    };

    let out = shown(Reply::SeatOpened(Box::new(own)), &["open", "uac"]);

    let wanted = format!(
        "result: \"uac of maykr was open already, and ends with its report · asked laptop to \
         show it\"\n\
         seat: uac@maykr\n\
         arena: ganymede\n\
         session: \"7:r3-post:uac@maykr\"\n\
         opened: false (no-op: one was open already)\n\
         help[1]: {WHERE}\n"
    );
    assert_eq!(out, wanted);
}

#[test]
fn harness_and_yolo_are_carried_and_another_word_for_yolo_is_a_usage_error() {
    let (w, _) = project();
    lets_open(&w, "uac", "alpha", &["alpha", "beta"], true);

    let line = [
        "open",
        "uac",
        "--harness",
        "beta",
        "--yolo",
        "off",
        "--interactive",
        "off",
    ];
    let out = w.toon(&w.slayer, &line);

    assert!(
        out.contains("\nopened: true\nharness: beta\nyolo: off\ninteractive: off\n"),
        "{out}"
    );
    // That is what the session was started as.
    let id = w.running(&uac()).expect("a session");
    let launched = w.projects.mux().launched(&ganymede(), &id);
    let chosen = Choice {
        interactive: false,
        harness: "beta".to_owned(),
        yolo: false,
    };
    assert_eq!(launched.expect("a launch").run.opened, Some(chosen));

    for word in ["yes", "true", "ON", "", "--json"] {
        let said = wrong(&["open", "uac", "--yolo", word]);
        assert!(said.contains("--yolo takes on or off"), "{word:?}: {said}");
        let said = wrong(&["open", "uac", "--interactive", word]);
        assert!(
            said.contains("--interactive takes on or off"),
            "{word:?}: {said}"
        );
    }
    let said = wrong(&["open", "uac", "--yolo"]);
    assert!(said.contains("--yolo needs a value: <on|off>"), "{said}");
}

/// A list that looks as if it had listened to the choice would be wrong.
#[test]
fn a_choice_without_a_role_is_a_usage_error_that_says_how_to_make_one() {
    for choice in [["--harness", "alpha"], ["--yolo", "on"]] {
        let said = wrong(&["open", choice[0], choice[1]]);
        assert!(said.contains("belongs to a role"), "{said}");
        assert!(said.contains(choice[0]), "{said}");
        let usage = "usage: maykr open [<role>] [--harness <name>] [--yolo <on|off>]";
        assert!(said.contains(usage), "{said}");
    }
    // A seat is no role: the Project is named beside it.
    wrong(&["open", "uac@maykr"]);
}

#[test]
fn a_role_that_is_not_opened_by_hand_is_refused_with_the_way_to_those_that_are() {
    let (w, _) = project();
    // The file of the one has no table [open]. Of the other there is a seat
    // per bead.
    for role in ["pm", "sentinel"] {
        let out = w.run(Some(&w.slayer), &["open", role]);

        assert_eq!(out.code, 1, "{}", out.stdout);
        assert!(out.stdout.contains("\ncode: no_seat\n"), "{}", out.stdout);
        let first = out.stdout.lines().next().expect("a line");
        assert!(first.contains(&format!("the role {role} ")), "{first}");
        let way = "\nhelp[1]: Run `maykr open` to see the roles you can open\n";
        assert!(out.stdout.ends_with(way), "{}", out.stdout);
    }
    assert_eq!(w.projects.mux().switched(), []);
}

/// Who goes to a seat that is not there wants to open none.
#[test]
fn only_an_opening_is_told_which_roles_can_be_opened() {
    let (w, _) = project();

    let out = w.run(Some(&w.slayer), &["session", "switch", "herald@maykr"]);

    assert_eq!(out.code, 1, "{}", out.stdout);
    assert!(out.stdout.contains("\ncode: no_seat\n"), "{}", out.stdout);
    assert!(!out.stdout.contains("maykr open"), "{}", out.stdout);
}

#[test]
fn a_harness_that_may_not_run_is_refused_with_the_way_to_those_that_may() {
    let (w, _) = project();
    lets_open(&w, "uac", "alpha", &["alpha", "beta"], false);

    let out = w.run(Some(&w.slayer), &["open", "uac", "--harness", "gamma"]);

    assert_eq!(out.code, 1, "{}", out.stdout);
    assert!(
        out.stdout.contains("\ncode: no_harness\n"),
        "{}",
        out.stdout
    );
    let way = "\nhelp[1]: Run `maykr open` to see which harnesses may run each role\n";
    assert!(out.stdout.ends_with(way), "{}", out.stdout);
    assert_eq!(w.running(&uac()), None);
}

/// It opened the role that coordinates, and that one has a name now.
#[test]
fn seat_open_is_no_command_any_more() {
    assert!(command(&["seat", "open"]).is_none());
    for line in [
        &["seat", "open"][..],
        &["seat", "open", "--project", "maykr"],
        // The help of `seat` would say nothing of what took their place.
        &["seat", "open", "--help"],
        &["--help", "seat", "open"],
    ] {
        let said = wrong(line);
        assert!(
            said.starts_with("error: \"unknown command \\\"seat open\\\"\"\n"),
            "{said}"
        );
        let new = "\nhelp[1]: Run `maykr open uac`: it took the place of `maykr seat open`\n";
        assert!(said.ends_with(new), "{said}");
    }
    // Another word behind `seat` is met with those there are, as before.
    let said = wrong(&["seat", "close"]);
    assert!(said.contains("maykr seat take"), "{said}");
    assert!(!said.contains("maykr open"), "{said}");
    let help = maykr(&["--help"]).stdout;
    assert!(!help.contains("seat open"), "{help}");
    assert!(help.contains("\n  open,slayer,"), "{help}");
}

/// Yolo is a word of this program: its help says what it lets a session do.
#[test]
fn the_help_of_open_says_what_yolo_is() {
    let help = maykr(&["open", "--help"]).stdout;
    // The usage names it first.
    let yolo = help.lines().rfind(|line| line.contains("--yolo <on|off>"));
    let yolo = yolo.expect("the flag");
    for must in ["whatever", "while nobody looks", "its role file"] {
        assert!(yolo.contains(must), "{yolo}");
    }
}

#[test]
fn with_json_an_opening_is_one_line_without_a_token() {
    let (w, _) = project();
    w.projects.open_in_yolo(&w.project);

    let out = w.run(Some(&w.slayer), &["open", "uac", "--json"]);

    assert_eq!(out.code, 0, "{}", out.stdout);
    assert_eq!(out.stdout.lines().count(), 1);
    let opened = said(&out);
    assert_eq!(opened["type"], "seat_opened");
    assert_eq!(opened["seat"], "uac@maykr");
    assert_eq!(opened["arena"], "ganymede");
    let started = json!({ "harness": FakeProjects::HARNESS, "yolo": true, "interactive": true });
    assert_eq!(opened["started"], started);
    // Whether an app shows it is said there, too.
    assert_eq!(opened["shown"]["is"], "no");
    let id = w.running(&uac()).expect("a session").to_string();
    assert_eq!(text(&opened["summon"]), id);
    assert_eq!(opened.get("token"), None);
    assert!(!out.stdout.contains(&w.session(&uac())), "{}", out.stdout);
    // Asked again, the same session, and no word on how it runs.
    let again = said(&w.run(Some(&w.slayer), &["open", "uac", "--json"]));
    assert_eq!(text(&again["summon"]), id);
    assert_eq!(again.get("started"), None);
}

/// The mux asks the app of that terminal, where it knows one, to show the
/// session. Outside of a terminal nothing is said of one.
#[test]
fn the_terminal_of_the_caller_goes_along_and_is_no_error_when_there_is_none() {
    for terminal in [None, Some("terminal:1")] {
        let (w, _) = project();
        let mut env = Env::new(BIN).with(TOKEN_ENV, w.slayer.as_str());
        if let Some(name) = terminal {
            env = env.in_terminal(name);
        }

        for line in [&["open", "uac"][..], &["session", "switch", "uac@maykr"]] {
            let out = w.run_in(&env, line);
            assert_eq!(out.code, 0, "{}", out.stdout);
        }

        let id = w.running(&uac()).expect("a session");
        let asked = (ganymede(), id, terminal.map(str::to_owned));
        assert_eq!(w.projects.mux().switched(), [asked.clone(), asked]);
    }
}

#[test]
fn a_named_project_is_carried_on_to_the_command_that_ends_the_session() {
    let (w, _) = project();

    let out = w.run(Some(&w.slayer), &["open", "uac", "--project", "maykr"]);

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

/// Where no seat was taken there is none of this terminal: a leave without
/// a name is about the role that coordinates.
#[test]
fn a_leave_without_a_name_ends_the_session_of_the_role_that_coordinates() {
    let (w, _) = project();
    open(&w);

    let out = w.toon(&w.slayer, &["seat", "leave"]);

    assert!(out.starts_with("seat: uac@maykr\nleft: true\n"), "{out}");
    let help = maykr(&["seat", "leave", "--help"]).stdout;
    let does = help.lines().find(|line| line.starts_with("does: "));
    let does = does.expect("what it does");
    for must in ["of this terminal", "of the role that coordinates"] {
        assert!(does.contains(must), "{does}");
    }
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
fn every_brief_of_an_opened_session_ends_with_what_it_never_does() {
    let (w, _) = project();
    open(&w);
    let session = w.session(&uac());
    let reminder = "hint: this session never steers, pushes to no main line, lands only with \
                    `maykr land`, and changes a file in a repository only when its role says so\n";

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
