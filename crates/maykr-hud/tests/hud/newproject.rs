//! A repository becomes a Project from the browser: `n` asks for a path,
//! the daemon looks at it, the box shows what it proposes, and `y` has the
//! onboarding session opened. Nothing else is asked there, and nothing is
//! kept before the yes. `x` among the sessions ends one.

use std::collections::BTreeMap;

use maykr_api::{ErrorCode, MayOpen, OnboardAsk, Projects};
use maykr_core::harness::Choice;
use maykr_core::onboarding::{Onboardings, summon};
use maykr_core::{Mux, SessionState};
use maykr_hud::{Ask, Daemon, Source};
use maykr_testkit::{Made, MadeOld};
use ratatui::crossterm::event::KeyCode;

use super::{Factory, Fault, Mission, boxed, flat, mission, parsed};

const ORIGIN: &str = "git@forge.example:acme/widget.git";
const FORK: &str = "https://forge.example/me/gadget.git";
const BOX: &str = "New Project";

fn may() -> MayOpen {
    MayOpen {
        interactive: true,
        harness: "agent".to_owned(),
        harnesses: vec!["agent".to_owned(), "other".to_owned()],
        yolo: true,
        refused: BTreeMap::new(),
    }
}

/// A clone of `acme/widget` with two remotes and an old store of twelve
/// beads whose ids begin with `wd`.
fn widget() -> Made {
    Made {
        dir: "work/widget".to_owned(),
        remotes: vec![
            ("fork".to_owned(), FORK.to_owned()),
            ("origin".to_owned(), ORIGIN.to_owned()),
        ],
        head: Some("trunk".to_owned()),
        signs: vec!["Cargo.toml".to_owned()],
        old: Some(MadeOld {
            prefix: Some("wd".to_owned()),
            beads: Some(12),
            ..MadeOld::default()
        }),
        ..Made::default()
    }
}

/// The Project `maykr`, and a daemon that opens onboarding sessions on
/// `ganymede`, where the widget lies in the home.
fn bench() -> Mission {
    let m = mission();
    let ganymede = parsed("ganymede");
    m.desk.factory.projects.onboards_in(&ganymede, may());
    m.desk
        .factory
        .projects
        .checkouts()
        .make(&ganymede, widget());
    m
}

fn asked(factory: &Factory, verb: &str) -> usize {
    let asked = factory.asked.borrow();
    asked.iter().filter(|name| **name == verb).count()
}

fn kept(factory: &Factory) -> Vec<String> {
    let kept = factory.projects.onboardings().list().expect("the records");
    kept.into_iter()
        .map(|record| record.key.to_string())
        .collect()
}

fn state(factory: &Factory, key: &str) -> SessionState {
    let mux = factory.projects.mux();
    mux.state(&parsed("ganymede"), &summon(&parsed(key)))
}

/// The line of the box that begins with this name.
fn line<'a>(lines: &'a [String], name: &str) -> &'a str {
    let found = lines
        .iter()
        .find(|line| line.starts_with(&format!("│ {name}")));
    found.unwrap_or_else(|| panic!("no line {name:?}:\n{}", lines.join("\n")))
}

/// The foot of the screen: what came of the last key.
fn foot(screen: &str) -> &str {
    let lines: Vec<&str> = screen.lines().collect();
    lines[lines.len() - 2].trim()
}

/// `n`, the path of the widget, Enter: the box with what the daemon found.
fn looked(m: &mut Mission) -> String {
    m.desk.press("n~/work/widget");
    m.desk.enter()
}

#[test]
fn n_asks_for_a_path_and_enter_has_the_daemon_look() {
    let mut m = bench();
    let factory = m.desk.factory.clone();

    let screen = m.desk.press("n");

    let (_, lines) = boxed(&screen, BOX);
    let says = flat(&lines);
    for part in ["path", "`~` is your home there", "enter look", "esc leave"] {
        assert!(says.contains(part), "no {part:?}:\n{screen}");
    }
    // Every key is a character of the path now: none of them acts.
    let screen = m.desk.press("~/work/yoqSn");
    assert!(line(&boxed(&screen, BOX).1, "path").contains("~/work/yoqSn▏"));
    assert_eq!(asked(&factory, "onboard_look"), 0);
    for _ in 0..5 {
        m.desk.key(KeyCode::Backspace);
    }
    m.desk.press("widget");

    let screen = m.desk.enter();

    assert_eq!(asked(&factory, "onboard_look"), 1);
    let (_, lines) = boxed(&screen, BOX);
    assert!(line(&lines, "path").contains("~/work/widget"), "{screen}");
    assert!(line(&lines, "key").contains(" wd "), "{screen}");
    assert!(line(&lines, "key").contains("what the ids of the old beads begin with"));
    assert!(line(&lines, "remote").contains("‹ origin ›"), "{screen}");
    assert!(line(&lines, "remote").contains(ORIGIN), "{screen}");
    assert!(line(&lines, "base").contains(" trunk "), "{screen}");
    assert!(line(&lines, "base").contains("as the checkout says"));
    assert!(line(&lines, "arena").contains(" ganymede "), "{screen}");
    assert!(line(&lines, "arena").contains("the only one"), "{screen}");
    assert!(line(&lines, "old beads").contains("‹ bring them ›"));
    assert!(line(&lines, "harness").contains("‹ agent ›"), "{screen}");
    assert!(line(&lines, "yolo").contains("‹ on ›"), "{screen}");
    let says = flat(&lines);
    for part in [
        "/home/tester/work/widget is a plain clone of acme/widget on forge.example",
        "12 beads in its last export",
        "the tab `onboard` in the session `wd` of the mux on ganymede",
        "It holds no seat",
        "nothing is kept",
        "Shall the onboarding session be opened?",
        "y open and go there",
    ] {
        assert!(says.contains(part), "no {part:?}:\n{screen}");
    }
    // The look opened nothing, and leaving the box leaves nothing behind.
    let left = m.desk.key(KeyCode::Esc);
    assert!(!left.contains(BOX), "{left}");
    m.desk.press("y");
    assert_eq!(asked(&factory, "onboard_open"), 0);
    assert_eq!(kept(&factory), Vec::<String>::new());
    assert_eq!(state(&factory, "wd"), SessionState::Absent);
}

/// A store of today keeps no file that names its ids: the daemon runs no
/// tool to look, so the key is the repository's name, and the box says that
/// the old ids may begin otherwise.
#[test]
fn an_old_store_that_does_not_say_what_its_ids_begin_with_is_said() {
    let mut m = bench();
    let ganymede = parsed("ganymede");
    let silent = Made {
        dir: "work/gadget".to_owned(),
        remotes: vec![("origin".to_owned(), FORK.to_owned())],
        old: Some(MadeOld::default()),
        ..Made::default()
    };
    m.desk.factory.projects.checkouts().make(&ganymede, silent);

    m.desk.press("n~/work/gadget");
    let screen = m.desk.enter();

    let (_, lines) = boxed(&screen, BOX);
    assert!(line(&lines, "key").contains(" gadget "), "{screen}");
    let says = "its name; the old ids may begin otherwise";
    assert!(line(&lines, "key").contains(says), "{screen}");
    let says = "An old bead store is in it. No file of it says what its ids begin with, and the \
                daemon runs no tool to look: the preview in the session names them.";
    assert!(flat(&lines).contains(says), "{screen}");
    assert!(line(&lines, "old beads").contains("‹ bring them ›"));
}

#[test]
fn the_path_is_edited_as_a_person_expects() {
    let mut m = bench();
    let path = |m: &mut Mission| {
        let screen = m.desk.screen();
        let (_, lines) = boxed(&screen, BOX);
        let line = line(&lines, "path").trim_matches(['│', ' ']);
        line.trim_start_matches("path").trim().to_owned()
    };
    m.desk.press("n");

    m.desk.press("~/wrk/widget");
    assert_eq!(path(&mut m), "~/wrk/widget▏");
    // Back to the middle of it, one letter in, one out.
    for _ in 0..9 {
        m.desk.key(KeyCode::Left);
    }
    m.desk.press("o");
    assert_eq!(path(&mut m), "~/wo▏rk/widget");
    m.desk.key(KeyCode::Right);
    m.desk.key(KeyCode::Backspace);
    m.desk.key(KeyCode::Delete);
    assert_eq!(path(&mut m), "~/wo▏/widget");
    m.desk.key(KeyCode::Home);
    m.desk.key(KeyCode::Delete);
    assert_eq!(path(&mut m), "▏/wo/widget");
    m.desk.key(KeyCode::Backspace);
    assert_eq!(path(&mut m), "▏/wo/widget");
    m.desk.key(KeyCode::End);
    m.desk.key(KeyCode::Delete);
    assert_eq!(path(&mut m), "/wo/widget▏");
    // What is pasted goes where the next letter would, without what a
    // terminal would obey.
    m.desk.key(KeyCode::Home);
    m.desk.hud.paste("~/a\tb\r\n\u{1b}[2J");
    assert_eq!(path(&mut m), "~/ab[2J▏/wo/widget");
    // With the control key: to the ends, a word back, and all of a side.
    m.desk.hud.chord(KeyCode::Char('e'));
    m.desk.hud.chord(KeyCode::Char('w'));
    assert_eq!(path(&mut m), "~/ab[2J/wo/▏");
    m.desk.hud.chord(KeyCode::Char('a'));
    m.desk.key(KeyCode::Right);
    m.desk.key(KeyCode::Right);
    m.desk.hud.chord(KeyCode::Char('k'));
    assert_eq!(path(&mut m), "~/▏");
    m.desk.press("x y");
    m.desk.hud.chord(KeyCode::Char('u'));
    assert_eq!(path(&mut m), "▏");
    // A chord that is none changes nothing, and no key leaves a mark in a
    // box that is not typed in.
    m.desk.hud.chord(KeyCode::Char('z'));
    assert_eq!(path(&mut m), "▏");
}

#[test]
fn what_is_wrong_with_the_path_is_said_in_the_box_and_nothing_opens() {
    let mut m = bench();
    let factory = m.desk.factory.clone();
    let ganymede = parsed("ganymede");
    let checkouts = factory.projects.checkouts();
    checkouts.make(
        &ganymede,
        Made {
            dir: "work/alone".to_owned(),
            ..Made::default()
        },
    );
    checkouts.dir(&ganymede, "work/notes");
    m.desk.press("n");

    // Nothing is typed: nobody is asked.
    let screen = m.desk.enter();
    assert!(flat(&boxed(&screen, BOX).1).contains("No path is typed yet."));
    assert_eq!(asked(&factory, "onboard_look"), 0);

    // A path of the device, not of the Arena.
    m.desk.press("work/widget");
    let screen = m.desk.enter();
    let says = flat(&boxed(&screen, BOX).1);
    assert!(says.contains("begin it with `/`, or with `~`"), "{screen}");
    assert!(!says.contains("harness"), "{screen}");

    // No repository.
    m.desk.hud.chord(KeyCode::Char('u'));
    m.desk.press("~/work/notes");
    let screen = m.desk.enter();
    let says = flat(&boxed(&screen, BOX).1);
    assert!(says.contains("/home/tester/work/notes"), "{screen}");
    assert!(says.contains("is no git checkout"), "{screen}");

    // A repository without a remote: found, and refused with the reason.
    m.desk.hud.chord(KeyCode::Char('u'));
    m.desk.press("~/work/alone");
    let screen = m.desk.enter();
    let says = flat(&boxed(&screen, BOX).1);
    assert!(says.contains("has no remote, and a Project needs one"));
    assert!(!says.contains("y open"), "{screen}");
    // The path is typed on: `y` is a letter, and nothing was opened.
    let screen = m.desk.press("y");
    assert!(line(&boxed(&screen, BOX).1, "path").contains("~/work/aloney▏"));
    assert_eq!(asked(&factory, "onboard_open"), 0);
    assert_eq!(kept(&factory), Vec::<String>::new());

    // The right path after all: the box goes on from there.
    m.desk.hud.chord(KeyCode::Char('u'));
    m.desk.press("~/work/widget");
    let screen = m.desk.enter();
    assert!(flat(&boxed(&screen, BOX).1).contains("Shall the onboarding session be opened?"));
}

#[test]
fn y_opens_the_session_with_what_the_box_shows() {
    let mut m = bench();
    let factory = m.desk.factory.clone();
    factory
        .projects
        .mux()
        .shows(&parsed("ganymede"), &["laptop"]);
    looked(&mut m);

    // The key: Enter, typed anew, Enter. The daemon looks at it.
    m.desk.enter();
    m.desk.key(KeyCode::Backspace);
    m.desk.key(KeyCode::Backspace);
    m.desk.press("gadget");
    let screen = m.desk.enter();
    assert_eq!(asked(&factory, "onboard_look"), 2);
    assert!(line(&boxed(&screen, BOX).1, "key").contains(" gadget "));
    // The remote, the base, the old beads, the harness and yolo.
    m.desk.key(KeyCode::Down);
    m.desk.key(KeyCode::Left);
    m.desk.key(KeyCode::Down);
    m.desk.enter();
    m.desk.hud.chord(KeyCode::Char('u'));
    m.desk.press("stable");
    m.desk.enter();
    m.desk.press("jj");
    m.desk.key(KeyCode::Right);
    m.desk.press("j");
    m.desk.key(KeyCode::Right);
    m.desk.press("j");
    let screen = m.desk.key(KeyCode::Right);
    let (_, lines) = boxed(&screen, BOX);
    assert!(line(&lines, "remote").contains("‹ fork ›"), "{screen}");
    assert!(line(&lines, "remote").contains(FORK), "{screen}");
    assert!(line(&lines, "base").contains(" stable "), "{screen}");
    assert!(line(&lines, "old beads").contains("‹ leave them ›"));
    assert!(line(&lines, "harness").contains("‹ other ›"), "{screen}");
    assert!(line(&lines, "yolo").contains("‹ off ›"), "{screen}");
    assert_eq!(asked(&factory, "onboard_open"), 0);

    let screen = m.desk.press("y");

    assert_eq!(asked(&factory, "onboard_open"), 1);
    // An app was asked: the box is gone, and the foot says it.
    assert!(!screen.contains(BOX), "{screen}");
    assert_eq!(
        foot(&screen),
        "the onboarding session of gadget is open (other, yolo off) · asked laptop to show it"
    );
    let mux = factory.projects.mux();
    let ganymede = parsed("ganymede");
    let launched = mux.launched(&ganymede, &summon(&parsed("gadget")));
    let run = launched.expect("the session").run;
    let chosen = Choice {
        interactive: true,
        harness: "other".to_owned(),
        yolo: false,
    };
    assert_eq!(run.opened, Some(chosen));
    assert_eq!(run.dir, Some("/home/tester/work/widget".into()));
    let first = run.first.expect("its first text");
    for part in ["gadget", FORK, "stable", "maykr guide onboard"] {
        assert!(first.contains(part), "no {part:?}:\n{first}");
    }
    assert!(!first.contains("--adopt-from"), "{first}");
    assert_eq!(kept(&factory), ["gadget"]);
    // No Project came of it.
    let projects = Projects::list(&factory.projects).expect("the Projects");
    assert_eq!(projects, [parsed("maykr")]);
}

#[test]
fn without_an_app_the_box_stays_and_says_where_the_session_is() {
    let mut m = bench();
    let factory = m.desk.factory.clone();
    looked(&mut m);

    let screen = m.desk.press("y");

    assert_eq!(asked(&factory, "onboard_open"), 1);
    let (_, lines) = boxed(&screen, BOX);
    let says = flat(&lines);
    for part in [
        "The onboarding session of wd is open.",
        "not shown",
        "the tab `onboard` in the session `wd` of the mux on ganymede",
        "/home/tester/work/widget",
        "started with yolo, on the harness agent",
        "maykr onboard close wd",
        "esc leave",
    ] {
        assert!(says.contains(part), "no {part:?}:\n{screen}");
    }
    assert!(!says.contains("y open"), "{screen}");
    // The old beads come along, as the box said.
    let mux = factory.projects.mux();
    let launched = mux.launched(&parsed("ganymede"), &summon(&parsed("wd")));
    let first = launched.expect("the session").run.first.expect("a text");
    assert!(
        first.contains("--adopt-from /home/tester/work/widget"),
        "{first}"
    );
    // No key but Esc does anything now.
    m.desk.press("yn");
    assert_eq!(asked(&factory, "onboard_open"), 1);
    let left = m.desk.key(KeyCode::Esc);
    assert!(!left.contains(BOX), "{left}");
}

#[test]
fn a_key_that_cannot_be_used_is_said_and_y_opens_nothing() {
    let mut m = bench();
    let factory = m.desk.factory.clone();
    looked(&mut m);

    // `maykr` is a Project already.
    m.desk.enter();
    m.desk.hud.chord(KeyCode::Char('u'));
    m.desk.press("maykr");
    let screen = m.desk.enter();

    let (_, lines) = boxed(&screen, BOX);
    assert!(line(&lines, "key").contains("cannot be used"), "{screen}");
    let says = flat(&lines);
    assert!(says.contains("there is a Project maykr already: choose another key"));
    assert!(!says.contains("Shall the onboarding session be opened?"));
    m.desk.press("y");
    assert_eq!(asked(&factory, "onboard_open"), 0);

    // No key at all: what is typed is none.
    m.desk.enter();
    m.desk.hud.chord(KeyCode::Char('u'));
    m.desk.press("No Key");
    let screen = m.desk.enter();
    assert!(flat(&boxed(&screen, BOX).1).contains("`No Key` is no key"));
    assert_eq!(asked(&factory, "onboard_look"), 2);
    // Esc takes the typing back, and the key that was there is there.
    let screen = m.desk.key(KeyCode::Esc);
    assert!(line(&boxed(&screen, BOX).1, "key").contains(" maykr "));

    // Another one: the box asks again, and `y` counts.
    m.desk.enter();
    m.desk.hud.chord(KeyCode::Char('u'));
    m.desk.press("widget");
    let screen = m.desk.enter();
    assert!(flat(&boxed(&screen, BOX).1).contains("Shall the onboarding session be opened?"));
    m.desk.press("y");
    assert_eq!(asked(&factory, "onboard_open"), 1);
    assert_eq!(kept(&factory), ["widget"]);
}

#[test]
fn a_no_of_the_daemon_and_a_lost_answer_are_said_in_the_box() {
    let mut m = bench();
    let factory = m.desk.factory.clone();
    looked(&mut m);

    factory.refuse(
        "onboard_open",
        ErrorCode::NoHarness,
        "agent may not run there.",
    );
    let screen = m.desk.press("y");

    let (_, lines) = boxed(&screen, BOX);
    let says = flat(&lines);
    assert!(
        says.contains("Not opened: agent may not run there."),
        "{screen}"
    );
    // What was chosen is still there, and can be sent again.
    assert!(line(&lines, "harness").contains("‹ agent ›"), "{screen}");
    assert!(says.contains("y open and go there"), "{screen}");
    assert_eq!(kept(&factory), Vec::<String>::new());

    // The answer is lost: nobody knows, and asking again costs nothing.
    factory.refuse_nothing();
    factory.fault.set(Some(Fault::AnswerLost));
    let screen = m.desk.press("y");
    assert!(
        screen.contains("Whether it was opened is not known"),
        "{screen}"
    );
    factory.fault.set(None);
    m.desk.pass(4);
    let screen = m.desk.press("y");
    let says = flat(&boxed(&screen, BOX).1);
    assert!(says.contains("was open already"), "{screen}");
    assert_eq!(kept(&factory), ["wd"]);
}

#[test]
fn a_checkout_that_is_being_onboarded_is_gone_to_and_not_opened_twice() {
    let mut m = bench();
    let factory = m.desk.factory.clone();
    looked(&mut m);
    m.desk.press("y");
    m.desk.key(KeyCode::Esc);
    factory
        .projects
        .mux()
        .shows(&parsed("ganymede"), &["laptop"]);

    let screen = looked(&mut m);

    let (_, lines) = boxed(&screen, BOX);
    let says = flat(&lines);
    assert!(says.contains("is being onboarded as wd"), "{screen}");
    assert!(says.contains("y go there"), "{screen}");
    assert!(!says.contains("harness"), "{screen}");

    let screen = m.desk.press("y");

    assert!(!screen.contains(BOX), "{screen}");
    assert_eq!(
        foot(&screen),
        "the onboarding session of wd was open already · asked laptop to show it"
    );
    assert_eq!(kept(&factory), ["wd"]);
    let sessions = factory.projects.mux().list(&parsed("ganymede")).unwrap();
    assert_eq!(sessions.len(), 1);
}

#[test]
fn another_arena_is_looked_at_when_it_is_chosen() {
    let mut m = bench();
    let factory = m.desk.factory.clone();
    let triton = parsed("triton");
    factory.projects.onboards_in(&triton, may());
    let screen = looked(&mut m);
    assert!(line(&boxed(&screen, BOX).1, "arena").contains("‹ ganymede ›"));

    // Down to the Arena, and to the other one: nothing lies there.
    m.desk.press("jjj");
    let screen = m.desk.key(KeyCode::Right);

    assert_eq!(asked(&factory, "onboard_look"), 2);
    let (_, lines) = boxed(&screen, BOX);
    assert!(line(&lines, "arena").contains("‹ triton ›"), "{screen}");
    let says = flat(&lines);
    assert!(says.contains("triton"), "{screen}");
    assert!(!says.contains("harness"), "{screen}");
    assert!(!says.contains("y open"), "{screen}");
    m.desk.press("y");
    assert_eq!(asked(&factory, "onboard_open"), 0);

    // And back: what is there is found again.
    let screen = m.desk.key(KeyCode::Left);
    assert_eq!(asked(&factory, "onboard_look"), 3);
    assert!(line(&boxed(&screen, BOX).1, "arena").contains("‹ ganymede ›"));
    assert!(flat(&boxed(&screen, BOX).1).contains("Shall the onboarding session be opened?"));
}

#[test]
fn the_sessions_list_it_enter_goes_there_and_x_ends_it() {
    let mut m = bench();
    let factory = m.desk.factory.clone();
    looked(&mut m);
    m.desk.press("y");
    m.desk.key(KeyCode::Esc);

    let screen = m.desk.press("S");

    let row = screen.lines().find(|line| line.contains("onboard"));
    let row = row.unwrap_or_else(|| panic!("no line of it:\n{screen}"));
    assert!(row.contains("wd"), "{screen}");
    assert!(row.contains("ganymede"), "{screen}");
    assert!(screen.contains("x end onboarding"), "{screen}");
    // Enter goes there, as to every session.
    factory
        .projects
        .mux()
        .shows(&parsed("ganymede"), &["laptop"]);
    let screen = m.desk.enter();
    assert_eq!(foot(&screen), "onboard of wd · asked laptop to show it");

    // `x` asks first, and Esc leaves it as it is.
    let screen = m.desk.press("x");
    let (_, lines) = boxed(&screen, "End the onboarding session of wd");
    let says = flat(&lines);
    for part in [
        "Its program is stopped and its tab closes",
        "A Project it has made stays",
        "Shall it be ended?",
        "y end it",
    ] {
        assert!(says.contains(part), "no {part:?}:\n{screen}");
    }
    m.desk.key(KeyCode::Esc);
    assert_eq!(asked(&factory, "onboard_close"), 0);
    assert_eq!(kept(&factory), ["wd"]);

    m.desk.press("x");
    let screen = m.desk.press("y");

    assert_eq!(asked(&factory, "onboard_close"), 1);
    assert!(!screen.contains("End the onboarding session"), "{screen}");
    assert!(screen.contains("The onboarding session of wd is ended"));
    assert_eq!(kept(&factory), Vec::<String>::new());
    assert_eq!(state(&factory, "wd"), SessionState::Absent);
    assert!(screen.contains("No session is open."), "{screen}");
}

#[test]
fn x_ends_no_session_of_a_seat() {
    let mut m = bench();
    let factory = m.desk.factory.clone();
    m.desk.press("o");
    m.desk.press("y");
    m.desk.key(KeyCode::Esc);

    m.desk.press("S");
    let screen = m.desk.press("x");

    assert!(!screen.contains("End the onboarding session"), "{screen}");
    let says = "`x` ends an onboarding session only. A session in a seat ends with `maykr seat leave \
                uac@maykr`";
    assert!(screen.contains(says), "{screen}");
    assert_eq!(asked(&factory, "onboard_close"), 0);
}

#[test]
fn the_box_on_80_columns() {
    let mut m = bench();
    m.desk.size = (80, 30);
    looked(&mut m);

    let screen = m.desk.screen();

    let (_, lines) = boxed(&screen, BOX);
    let expected = "\
┌ New Project ─────────────────────────────────────────────────────────────┐
│ path       ~/work/widget                                                 │
│ key        wd            what the ids of the old beads begin with        │
│ remote   ‹ origin ›      git@forge.example:acme/widget.git               │
│ base       trunk         as the checkout says                            │
│ arena      ganymede      the only one the daemon onboards in             │
│ old beads‹ bring them ›  as `maykr onboard --adopt-from` does            │
│ harness  ‹ agent ›                                                       │
│ yolo     ‹ on ›          its harness checks nothing                      │
│                                                                          │
│ /home/tester/work/widget is a plain clone of acme/widget on              │
│ forge.example. Found there: Cargo.toml. An old bead store is in it (its  │
│ ids begin with `wd`, 12 beads in its last export).                       │
│                                                                          │
│ The session gets the tab `onboard` in the session `wd` of the mux on     │
│ ganymede and works in the checkout itself, not in a worktree. It holds   │
│ no seat: every `maykr` command it runs is yours. The Project comes to be │
│ only by its `maykr onboard … --apply` on your yes: until then nothing is │
│ kept.                                                                    │
│                                                                          │
│ With yolo on it can do whatever the account it runs under can, also      │
│ while nobody looks.                                                      │
│                                                                          │
│ Shall the onboarding session be opened?                                  │
│ y open and go there  enter type  esc leave  ↑↓ line  ←→ change           │
└──────────────────────────────────────────────────────────────────────────┘";
    assert_eq!(lines.join("\n"), expected, "\n{}", lines.join("\n"));
}

/// As an opening of `o` does: the mux asks the app of the terminal the
/// browser runs in, where it knows one.
#[test]
fn an_onboarding_carries_the_terminal_the_browser_runs_in() {
    for terminal in [None, Some("terminal:1".to_owned())] {
        let m = bench();
        let factory = m.desk.factory.clone();
        let login = m.desk.login.borrow().clone();
        let mut source = Daemon::new(factory.clone(), move || Ok(login.clone()));
        source = source.asked_from(terminal.clone());
        let ask = OnboardAsk {
            path: "~/work/widget".to_owned(),
            ..OnboardAsk::default()
        };

        source.answer(Ask::Onboard(Box::new(ask)));

        let asked = (parsed("ganymede"), summon(&parsed("wd")), terminal);
        assert_eq!(factory.projects.mux().switched(), [asked]);
    }
}

/// A box that was left while the daemon looked, and asked anew for another
/// path: what comes back for the first path is not what the box waits for.
#[test]
fn an_answer_to_a_look_nobody_waits_for_counts_for_nothing() {
    let mut m = bench();
    let gadget = Made {
        dir: "work/gadget".to_owned(),
        remotes: vec![("origin".to_owned(), FORK.to_owned())],
        ..Made::default()
    };
    let ganymede = parsed("ganymede");
    m.desk.factory.projects.checkouts().make(&ganymede, gadget);
    m.desk.press("n~/work/widget");
    m.desk.hud.key(KeyCode::Enter);
    let first = m.desk.hud.write().expect("a look at the widget");
    m.desk.hud.key(KeyCode::Esc);
    m.desk.press("n~/work/gadget");
    m.desk.hud.key(KeyCode::Enter);
    let second = m.desk.hud.write().expect("a look at the gadget");

    let late = m.desk.source.answer(first);
    m.desk.hud.told(late);

    let screen = m.desk.screen();
    let (_, lines) = boxed(&screen, BOX);
    assert!(!flat(&lines).contains("acme/widget"), "{screen}");
    assert!(!screen.contains("y open"), "{screen}");
    let told = m.desk.source.answer(second);
    m.desk.hud.told(told);
    let screen = m.desk.settle();
    let (_, lines) = boxed(&screen, BOX);
    assert!(line(&lines, "path").contains("~/work/gadget"), "{screen}");
    assert!(line(&lines, "key").contains(" gadget "), "{screen}");
    assert!(flat(&lines).contains("me/gadget"), "{screen}");
}

#[test]
fn while_the_daemon_cannot_be_reached_y_opens_nothing_and_the_box_stays() {
    let mut m = bench();
    let factory = m.desk.factory.clone();
    m.desk.press("n~/work/widget");
    m.desk.enter();
    factory.fault.set(Some(Fault::Gone));
    m.desk.pass(5);

    let screen = m.desk.press("y");

    let (_, lines) = boxed(&screen, BOX);
    assert!(
        flat(&lines).contains("The daemon cannot be reached."),
        "{screen}"
    );
    assert!(!screen.contains("y open"), "{screen}");
    assert_eq!(m.desk.hud.write(), None);
    assert_eq!(factory.projects.mux().started(), []);
    // What was chosen is still there, and a yes sends it when the daemon
    // is back.
    factory.fault.set(None);
    m.desk.pass(5);
    let screen = m.desk.press("y");
    assert!(
        screen.contains("The onboarding session of wd is open"),
        "{screen}"
    );
    assert_eq!(factory.projects.mux().started().len(), 1);
}

/// The other drawings of the box on 80 columns, as `docs/build/newproject.md`
/// has them.
#[test]
fn the_other_drawings_on_80_columns() {
    let mut m = bench();
    m.desk.size = (80, 30);
    let picture = |screen: &str, title: &str| boxed(screen, title).1.join("\n");

    let screen = m.desk.press("n");
    let expected = "\
┌ New Project ─────────────────────────────────────────────────────────────┐
│ path       ▏                                                             │
│                                                                          │
│ The checkout of the repository that shall become a Project, on the Arena │
│ the daemon onboards in. `~` is your home there. The daemon looks at it   │
│ and changes nothing.                                                     │
│                                                                          │
│ Where is the checkout?                                                   │
│ enter look  esc leave                                                    │
└──────────────────────────────────────────────────────────────────────────┘";
    assert_eq!(
        picture(&screen, BOX),
        expected,
        "\n{}",
        picture(&screen, BOX)
    );
    m.desk.press("~/work/nothing");
    let screen = m.desk.enter();
    let expected = "\
┌ New Project ─────────────────────────────────────────────────────────────┐
│ path       ~/work/nothing▏                                               │
│                                                                          │
│ The checkout of the repository that shall become a Project, on the Arena │
│ the daemon onboards in. `~` is your home there. The daemon looks at it   │
│ and changes nothing.                                                     │
│                                                                          │
│ there is no /home/tester/work/nothing on the arena ganymede              │
│ enter look  esc leave                                                    │
└──────────────────────────────────────────────────────────────────────────┘";
    assert_eq!(
        picture(&screen, BOX),
        expected,
        "\n{}",
        picture(&screen, BOX)
    );
    m.desk.key(KeyCode::Esc);
    looked(&mut m);
    let screen = m.desk.press("y");
    let expected = "\
┌ New Project ─────────────────────────────────────────────────────────────┐
│ The onboarding session of wd is open.                                    │
│                                                                          │
│ not shown  no app is connected to the mux of ganymede                    │
│ where      the tab `onboard` in the session `wd` of the mux on ganymede  │
│ works in   /home/tester/work/widget                                      │
│ session    0:onboard:onboard@wd                                          │
│ mode       started with yolo, on the harness agent                       │
│ stays      until its last step, `maykr onboard close wd`. `x` among the  │
│            sessions (`S`) ends it, too.                                  │
│                                                                          │
│ esc leave                                                                │
└──────────────────────────────────────────────────────────────────────────┘";
    assert_eq!(
        picture(&screen, BOX),
        expected,
        "\n{}",
        picture(&screen, BOX)
    );
    m.desk.key(KeyCode::Esc);
    m.desk.press("S");
    let screen = m.desk.press("x");
    let title = "End the onboarding session of wd";
    let expected = "\
┌ End the onboarding session of wd ────────────────────────────────────────┐
│ Its program is stopped and its tab closes. Nothing of the session is     │
│ kept. A Project it has made stays; one it has not made yet is not made.  │
│                                                                          │
│                                                                          │
│                                                                          │
│                                                                          │
│ Shall it be ended?                                                       │
│ y end it  esc leave                                                      │
└──────────────────────────────────────────────────────────────────────────┘";
    assert_eq!(
        picture(&screen, title),
        expected,
        "\n{}",
        picture(&screen, title)
    );
}

#[test]
fn a_path_longer_than_its_line_shows_the_part_around_the_cursor() {
    let mut m = bench();
    m.desk.press("n");
    // Each of these letters is two columns wide.
    let wide = "漢".repeat(60);
    m.desk.hud.paste(&format!("~/{wide}/end"));

    let screen = m.desk.screen();
    let shown = line(&boxed(&screen, BOX).1, "path").to_owned();
    assert!(shown.contains("/end▏"), "{shown}");
    m.desk.key(KeyCode::Left);
    let screen = m.desk.screen();
    let shown = line(&boxed(&screen, BOX).1, "path").to_owned();
    assert!(shown.contains("/en▏d"), "{shown}");
    m.desk.key(KeyCode::Home);
    let screen = m.desk.screen();
    let shown = line(&boxed(&screen, BOX).1, "path").to_owned();
    assert!(shown.contains("▏~/漢"), "{shown}");
}

/// Where a line of the box is on the screen.
fn spot(screen: &str, name: &str) -> (u16, u16) {
    let ((x, y), lines) = boxed(screen, BOX);
    let at = lines
        .iter()
        .position(|line| line.starts_with(&format!("│ {name}")));
    let at = at.unwrap_or_else(|| panic!("no line {name:?}:\n{screen}"));
    (x + 4, y + u16::try_from(at).expect("a row"))
}

#[test]
fn a_click_goes_to_a_line_and_one_more_changes_it_and_none_opens() {
    let mut m = bench();
    let factory = m.desk.factory.clone();
    looked(&mut m);
    // The box is as high as what it says: each click looks for its line.
    let click = |m: &mut Mission, name: &str| {
        let (x, y) = spot(&m.desk.screen(), name);
        m.desk.hud.click(x, y);
        m.desk.settle();
        m.desk.screen()
    };

    let screen = click(&mut m, "yolo");
    assert!(line(&boxed(&screen, BOX).1, "yolo").contains("‹ on ›"));
    let screen = click(&mut m, "yolo");
    assert!(line(&boxed(&screen, BOX).1, "yolo").contains("‹ off ›"));
    // A line that is typed in is begun by the second click, and keeps the
    // keys and the clicks from then on.
    click(&mut m, "base");
    let screen = click(&mut m, "base");
    assert!(line(&boxed(&screen, BOX).1, "base").contains("trunk▏"));
    click(&mut m, "yolo");
    let screen = m.desk.press("s");
    assert!(line(&boxed(&screen, BOX).1, "base").contains("trunks▏"));

    assert_eq!(asked(&factory, "onboard_open"), 0);
    assert_eq!(asked(&factory, "onboard_look"), 1);
}

#[test]
fn an_address_with_a_secret_is_said_before_the_yes_and_y_opens_nothing() {
    let mut m = bench();
    let factory = m.desk.factory.clone();
    let secret = "https://me:s3cret@forge.example/acme/gadget.git";
    factory.projects.checkouts().make(
        &parsed("ganymede"),
        Made {
            dir: "work/gadget".to_owned(),
            remotes: vec![
                ("fork".to_owned(), FORK.to_owned()),
                ("origin".to_owned(), secret.to_owned()),
            ],
            ..widget()
        },
    );
    m.desk.press("n~/work/gadget");

    let screen = m.desk.enter();

    let says = flat(&boxed(&screen, BOX).1);
    assert!(says.contains("the address of the remote origin holds a secret"));
    assert!(!screen.contains("s3cret") && !says.contains("y open"));
    m.desk.press("y");
    assert_eq!(asked(&factory, "onboard_open"), 0);
    // Another remote is another address.
    m.desk.key(KeyCode::Down);
    let screen = m.desk.key(KeyCode::Right);
    let says = flat(&boxed(&screen, BOX).1);
    assert!(
        says.contains("Shall the onboarding session be opened?"),
        "{screen}"
    );
}
