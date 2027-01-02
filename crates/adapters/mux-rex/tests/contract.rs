//! The rex adapter passes the contract of the Mux facade, on rex servers
//! that are private to this test process (see `support`), and fills what
//! rex lacks.
//!
//! `MAYKR_TEST_REX=skip` leaves these tests out, for a machine without rex.

mod support;

use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;

use maykr_core::SummonId;
use maykr_core::{ArenaName, BeadId, Ending, LaunchSpec, Mux, MuxError, SessionState, Started};
use maykr_core::{Attached, Dialog, InputBox, ProgramStatus, Sent, Source, Switched};
use maykr_mux_rex::RexMux;
use maykr_testkit::mux_contract::{MuxBench, Shown};
use support::{Answers, Bench, PrivateServer, arena, skipped, wait_until};

/// The two servers all tests of this process share. Each test has a
/// namespace of its own on them, and all share the session of rex of a
/// Project. They take any number of sessions and of windows.
fn servers() -> &'static (PrivateServer, PrivateServer) {
    static SERVERS: OnceLock<(PrivateServer, PrivateServer)> = OnceLock::new();
    SERVERS.get_or_init(|| {
        (
            PrivateServer::start("a", &support::UNLIMITED),
            PrivateServer::start("b", &support::UNLIMITED),
        )
    })
}

/// A bench whose sessions run `command`.
fn bench(command: &[&str]) -> Bench {
    let (ganymede, triton) = servers();
    Bench::new(command, ganymede, triton, ganymede.no_server())
}

/// A bench whose sessions run the stand-in for a harness. Like `cat` it
/// runs until its input ends; unlike `cat` it reports a status and draws a
/// screen when the bench tells it to.
fn harness_bench() -> Bench {
    let (ganymede, triton) = servers();
    Bench::stand_in(ganymede, triton, ganymede.no_server())
}

maykr_testkit::mux_contract!(#[ignore = "full check: needs the real rex"] || Box::new(harness_bench()), unless skipped);

fn id() -> SummonId {
    "42:r4-assign:sentinel@maykr/maykr-12"
        .parse()
        .expect("an id")
}

fn spec(id: &SummonId) -> LaunchSpec {
    let bead: BeadId = "maykr-12".parse().expect("a bead id");
    LaunchSpec::for_summon(id, &bead)
}

/// Starts a session under `id()` on ganymede.
fn started(bench: &mut Bench) -> (ArenaName, SummonId) {
    let (ganymede, id) = (arena("ganymede"), id());
    assert_eq!(
        bench.mux.start(&ganymede, &id, &spec(&id)),
        Ok(Started::New)
    );
    (ganymede, id)
}

/// Runs a session of `script` to its end and gives how it ended.
fn ended(script: &str) -> SessionState {
    let mut bench = bench(&["sh", "-c", script]);
    let (ganymede, id) = started(&mut bench);
    wait_until("the program to end", || {
        bench.mux.state(&ganymede, &id) != SessionState::Running
    });
    bench.mux.state(&ganymede, &id)
}

/// A Project no other test has: its session of rex is this test's alone,
/// also on the servers the tests share.
fn project() -> String {
    format!("p{}-{}", std::process::id(), support::next())
}

/// The summon of the UAC of a Project.
fn uac(project: &str) -> SummonId {
    let id = format!("7:r1-mail:uac@{project}");
    id.parse().expect("an id")
}

/// The summon of the sentinel of a Project for its bead `number`.
fn sentinel(project: &str, number: u32) -> SummonId {
    let id = format!("42:r4-assign:sentinel@{project}/{project}-{number}");
    id.parse().expect("an id")
}

/// Starts a session under `id` on ganymede.
fn start(bench: &mut Bench, id: &SummonId) {
    let started = bench.mux.start(&arena("ganymede"), id, &spec(id));
    assert_eq!(started, Ok(Started::New), "{id}");
}

/// How many sessions of rex on the server carry the name, sign for sign.
fn named(server: &PrivateServer, name: &str) -> usize {
    let labels = server.labels();
    labels.iter().filter(|label| *label == name).count()
}

/// What the server calls the one block of a session.
fn only_block(server: &PrivateServer, session_id: &str) -> String {
    const ONLY_BLOCK: &str = r#"
rex.call("session.attach_all", { event_scope = "session" })
local listed = assert(rex.call("session.list_blocks", { session_id = rex.args.session }))
assert(#listed.blocks == 1, "one block")
return listed.blocks[1].block_id
"#;
    let block = server.script(ONLY_BLOCK, &serde_json::json!({ "session": session_id }));
    block.as_str().expect("the id of a block").to_owned()
}

/// The mark the label of a terminal under `id` carries, and what follows
/// it. One terminal is under the id.
fn marked(bench: &Bench, server: &PrivateServer, id: &SummonId) -> (String, String) {
    let labels = server.terminals(&bench.prefix(id));
    assert_eq!(labels.len(), 1, "{labels:?}");
    let head = format!("{}@", bench.namespace);
    let rest = labels[0].strip_prefix(&head).expect("the namespace");
    let (mark, tail) = rest.split_once('/').expect("a slash");
    (mark.to_owned(), tail.to_owned())
}

// Whose a terminal is: the mark of the server.

#[test]
#[ignore = "full check: needs the real rex"]
fn the_mark_of_the_server_differs_after_its_restart() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    // A server that is started again brings every terminal back under its
    // label, with a shell in place of the program. All that tells such a
    // terminal from a session that runs is the mark of the instance in its
    // label: were it the same, the shell would be taken for the agent.
    let dir = support::KeptDir::new("mark");
    let server = PrivateServer::start_again_in(&dir);
    let mut bench = Bench::new(&["cat"], &server, &server, server.no_server());
    let ganymede = arena("ganymede");
    let before: SummonId = "1:r:uac@maykr".parse().unwrap();
    let after: SummonId = "2:r:uac@maykr".parse().unwrap();
    let first = server.instance();
    start(&mut bench, &before);
    let (old, tail) = marked(&bench, &server, &before);
    assert_eq!(tail, format!("{before} maykr-12"));
    // What the script wrote is what the adapter's own sum gives.
    assert_eq!(old, maykr_mux_rex::mark(&first));

    drop(server);
    let server = PrivateServer::start_again_in(&dir);

    let second = server.instance();
    assert_ne!(second, first);
    // The terminal is back, label and all, and is no session that runs.
    assert_eq!(marked(&bench, &server, &before).0, old);
    let gone = SessionState::Ended(Ending::Exited { code: None });
    assert_eq!(bench.mux.state(&ganymede, &before), gone);
    // A session this instance starts carries another mark.
    start(&mut bench, &after);
    let (new, _) = marked(&bench, &server, &after);
    assert_eq!(new, maykr_mux_rex::mark(&second));
    assert_ne!(new, old);
    assert_eq!(bench.mux.state(&ganymede, &after), SessionState::Running);
}

// Where a person finds a session: among the tabs of its Project.

#[test]
#[ignore = "full check: needs the real rex"]
fn two_agents_of_a_project_share_its_session_and_have_a_tab_each() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let (ganymede, project) = (arena("ganymede"), project());
    let (uac, sentinel) = (uac(&project), sentinel(&project, 12));
    let server = &servers().0;
    assert_eq!(named(server, &project), 0);

    start(&mut bench, &uac);
    start(&mut bench, &sentinel);

    // One session of rex with the name of the Project: the first start made
    // it, the second found it.
    assert_eq!(named(server, &project), 1);
    let tabs = server.tabs_of(&project);
    assert_eq!(tabs.len(), 2, "{tabs:?}");
    for (tab, id) in tabs.iter().zip([&uac, &sentinel]) {
        // One terminal in each: the session.
        assert_eq!(tab.panes, server.terminals(&bench.prefix(id)), "{id}");
        assert_eq!(tab.panes.len(), 1, "{id}");
    }
    let listed = bench.mux.list(&ganymede).unwrap();
    assert_eq!(listed.len(), 2);
    assert!(listed.iter().all(|session| session.running), "{listed:?}");
}

#[test]
#[ignore = "full check: needs the real rex"]
fn the_tab_has_the_short_name_and_the_pane_the_long_one() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let project = project();
    let (uac, sentinel) = (uac(&project), sentinel(&project, 12));
    let server = &servers().0;

    start(&mut bench, &uac);
    start(&mut bench, &sentinel);

    let tabs = server.tabs_of(&project);
    // What a person calls the seat inside its Project: the name of the
    // Project stands on the session already.
    let titles: Vec<&str> = tabs.iter().map(|tab| tab.title.as_str()).collect();
    assert_eq!(titles, ["uac", &format!("sentinel {project}-12")]);
    // What the mux reads back: namespace, the mark of the server, the
    // summon and its bead.
    let mark = maykr_mux_rex::mark(&server.instance());
    let pane = |id: &SummonId| vec![format!("{}@{mark}/{id} maykr-12", bench.namespace)];
    assert_eq!(tabs[0].panes, pane(&uac));
    assert_eq!(tabs[1].panes, pane(&sentinel));
}

#[test]
#[ignore = "full check: needs the real rex"]
fn the_tab_keeps_its_name_when_the_program_in_it_sets_a_title() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    // A harness gives its terminal a title as it likes, the way a shell
    // does.
    let titled = r"printf '\033]0;a title of the program\007'; cat";
    let mut bench = bench(&["sh", "-c", titled]);
    let project = project();
    let uac = uac(&project);
    let server = &servers().0;
    start(&mut bench, &uac);
    let prefix = bench.prefix(&uac);
    wait_until("the program to give its terminal a title", || {
        server.title_of(&prefix) == "a title of the program"
    });

    // rex keeps that title apart: the window is still called what the
    // adapter called it, and the label of the terminal still says whose it
    // is. Which of the three an app writes on the tab is for eyes to see.
    let tabs = server.tabs_of(&project);
    assert_eq!(tabs.len(), 1, "{tabs:?}");
    assert_eq!(tabs[0].title, "uac");
    assert_eq!(tabs[0].panes, server.terminals(&prefix));
    assert_eq!(tabs[0].panes.len(), 1);
    let listed = bench.mux.list(&arena("ganymede")).unwrap();
    assert_eq!(listed.len(), 1, "{listed:?}");
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_session_a_person_made_with_the_name_of_the_project_is_used() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let project = project();
    let server = &servers().0;
    let theirs = server.session_by_hand(&project, "their notes");

    start(&mut bench, &uac(&project));

    // No second session with the name: the tab went into theirs, behind
    // the one they have there.
    assert_eq!(named(server, &project), 1);
    let tabs = server.tabs_of(&project);
    assert_eq!(tabs.len(), 2, "{tabs:?}");
    assert!(tabs.iter().all(|tab| tab.session_id == theirs), "{tabs:?}");
    assert_eq!(tabs[0].panes, ["their notes"]);
    assert_eq!(tabs[1].title, "uac");
    drop(bench);
    server.take_away(&theirs);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn of_two_sessions_with_the_name_the_one_with_an_agent_is_used() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let (ganymede, project) = (arena("ganymede"), project());
    let (uac, sentinel) = (uac(&project), sentinel(&project, 12));
    let server = &servers().0;
    // Labels are not unique in rex: two sessions carry the name.
    let first = server.session_by_hand(&project, "first");
    let second = server.session_by_hand(&project, "second");
    assert_eq!(named(server, &project), 2);
    let in_session = |id: &str| -> Vec<String> {
        let tabs = server.tabs_of(&project).into_iter();
        let there = tabs.filter(|tab| tab.session_id == id);
        there.map(|tab| tab.title).collect()
    };

    // With no agent in either, the first the server lists.
    start(&mut bench, &uac);
    assert_eq!(in_session(&first), ["theirs", "uac"]);
    assert_eq!(in_session(&second), ["theirs"]);

    // A person moves the tab to the other one. The next agent of the
    // Project goes where the agent is, though the other is listed first.
    server.move_tabs(&bench.prefix(&uac), &second);
    assert_eq!(bench.mux.state(&ganymede, &uac), SessionState::Running);
    start(&mut bench, &sentinel);

    assert_eq!(in_session(&first), ["theirs"]);
    let title = format!("sentinel {project}-12");
    assert_eq!(in_session(&second), ["theirs", "uac", &title]);
    assert_eq!(named(server, &project), 2);
    drop(bench);
    server.take_away(&first);
    server.take_away(&second);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_session_whose_name_only_resembles_the_project_is_not_used() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let project = project();
    let server = &servers().0;
    // In other case, longer, with something before it, and as the name of a
    // session of an earlier maykr began.
    let near = [
        project.to_uppercase(),
        format!("{project}-2"),
        format!("x{project}"),
        format!("{project}/7:r1-mail:uac@{project}"),
    ];
    assert_ne!(near[0], project);
    let kept: Vec<String> = near
        .iter()
        .map(|label| server.session_by_hand(label, "theirs"))
        .collect();

    start(&mut bench, &uac(&project));

    // A session of its own, with the name sign for sign.
    assert_eq!(named(server, &project), 1);
    let tabs = server.tabs_of(&project);
    assert_eq!(tabs.len(), 1, "{tabs:?}");
    assert!(!kept.contains(&tabs[0].session_id), "{tabs:?}");
    for label in &near {
        let tabs = server.tabs_of(label);
        assert_eq!(tabs.len(), 1, "{label}: {tabs:?}");
        assert_eq!(tabs[0].panes, ["theirs"], "{label}");
    }
    drop(bench);
    for session in &kept {
        server.take_away(session);
    }
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_start_leaves_the_active_tab_as_it_was() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let (ganymede, project) = (arena("ganymede"), project());
    let (uac, sentinel) = (uac(&project), sentinel(&project, 12));
    let server = &servers().0;
    let theirs = server.session_by_hand(&project, "their notes");
    let in_front = || -> Vec<String> {
        let tabs = server.tabs_of(&project).into_iter();
        tabs.filter(|tab| tab.active).map(|tab| tab.title).collect()
    };
    assert_eq!(in_front(), ["theirs"]);

    // A person looks at their own tab, and goes on looking at it: a start
    // takes nobody anywhere.
    start(&mut bench, &uac);
    assert_eq!(in_front(), ["theirs"]);
    start(&mut bench, &sentinel);
    assert_eq!(in_front(), ["theirs"]);
    // Nor does one that makes room for itself first.
    bench.end(&ganymede, &uac);
    start(&mut bench, &uac);
    assert_eq!(in_front(), ["theirs"]);
    assert_eq!(server.tabs_of(&project).len(), 3);
    drop(bench);
    server.take_away(&theirs);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn stopping_the_last_agent_leaves_the_session_and_what_a_person_has_in_it() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let (ganymede, project) = (arena("ganymede"), project());
    let uac = uac(&project);
    let server = &servers().0;

    // A session of rex the mux made itself, with nothing of a person's in
    // it: it stays all the same, empty. maykr never takes one away.
    start(&mut bench, &uac);
    bench.mux.stop(&ganymede, &uac).unwrap();
    assert_eq!(bench.mux.state(&ganymede, &uac), SessionState::Absent);
    assert_eq!(named(server, &project), 1);
    assert_eq!(server.tabs_of(&project), []);

    // The next start finds it, and makes no second one.
    start(&mut bench, &uac);
    assert_eq!(named(server, &project), 1);
    let tabs = server.tabs_of(&project);
    assert_eq!(tabs.len(), 1, "{tabs:?}");
    // A person opens a tab of their own in it. It is still there when the
    // last agent is stopped, and forgotten, and so is the session.
    server.tab_by_hand(&tabs[0].session_id, "their notes");
    bench.mux.stop(&ganymede, &uac).unwrap();
    bench.mux.forget(&ganymede, &uac).unwrap();

    assert_eq!(bench.mux.list(&ganymede), Ok(Vec::new()));
    assert_eq!(named(server, &project), 1);
    let left = server.tabs_of(&project);
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!(left[0].panes, ["their notes"]);
    server.take_away(&left[0].session_id);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_pane_a_person_added_to_the_tab_of_an_agent_survives_its_stop() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let (ganymede, project) = (arena("ganymede"), project());
    let uac = uac(&project);
    let server = &servers().0;
    start(&mut bench, &uac);
    // They split a terminal off beside the agent, and open a tab.
    bench.open_beside(&ganymede, &uac);
    let panes = |title: &str| -> Vec<Vec<String>> {
        let tabs = server.tabs_of(&project).into_iter();
        let titled = tabs.filter(|tab| tab.title == title);
        titled.map(|tab| tab.panes).collect()
    };
    // The server takes the blank off the end of a label.
    let theirs = format!("beside {}", bench.prefix(&uac).trim_end());
    assert_eq!(panes("uac")[0].len(), 2, "{:?}", panes("uac"));

    bench.mux.stop(&ganymede, &uac).unwrap();

    // The terminal of the agent is closed, not its window: the tab is
    // still there, with their terminal in it.
    assert_eq!(bench.mux.state(&ganymede, &uac), SessionState::Absent);
    assert_eq!(server.terminals(&bench.prefix(&uac)), Vec::<String>::new());
    assert!(bench.beside_is_open());
    assert_eq!(panes("uac"), [vec![theirs.clone()]]);
    assert_eq!(panes("beside"), [vec![theirs]]);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_start_clears_what_an_ended_one_left_under_the_id() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let (ganymede, project) = (arena("ganymede"), project());
    let uac = uac(&project);
    let server = &servers().0;
    start(&mut bench, &uac);
    bench.end(&ganymede, &uac);
    // The terminal stays as the record of how its program ended.
    let ended = SessionState::Ended(Ending::Exited { code: Some(0) });
    assert_eq!(bench.mux.state(&ganymede, &uac), ended);
    let record = server.tabs_of(&project);
    assert_eq!(record.len(), 1, "{record:?}");

    start(&mut bench, &uac);

    // One terminal under the id, the one that runs, in a tab of its own:
    // the record went, and its tab with it.
    assert_eq!(bench.mux.state(&ganymede, &uac), SessionState::Running);
    assert_eq!(server.terminals(&bench.prefix(&uac)).len(), 1);
    let tabs = server.tabs_of(&project);
    assert_eq!(tabs.len(), 1, "{tabs:?}");
    assert_ne!(tabs[0].window_id, record[0].window_id);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn an_agent_whose_tab_was_moved_to_another_session_is_still_found() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let (ganymede, project) = (arena("ganymede"), project());
    let uac = uac(&project);
    let server = &servers().0;
    start(&mut bench, &uac);
    let elsewhere = format!("elsewhere-{project}");
    let theirs = server.session_by_hand(&elsewhere, "theirs");

    server.move_tabs(&bench.prefix(&uac), &theirs);

    assert_eq!(server.tabs_of(&project), []);
    assert_eq!(server.tabs_of(&elsewhere).len(), 2);
    // It is the session still, to every verb: no second one is started
    // beside it.
    assert_eq!(bench.mux.state(&ganymede, &uac), SessionState::Running);
    let listed = bench.mux.list(&ganymede).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, uac);
    let again = bench.mux.start(&ganymede, &uac, &spec(&uac));
    assert_eq!(again, Ok(Started::AlreadyExists));
    bench.mux.send(&ganymede, &uac, "found you").unwrap();
    wait_until("the text to arrive", || {
        let screen = bench.mux.screen(&ganymede, &uac).unwrap();
        screen.text.matches("found you").count() == 2
    });
    bench.mux.stop(&ganymede, &uac).unwrap();
    assert_eq!(bench.mux.state(&ganymede, &uac), SessionState::Absent);
    // Theirs is all that is left where it was moved to.
    let left = server.tabs_of(&elsewhere);
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!(left[0].panes, ["theirs"]);
    server.take_away(&theirs);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn an_agent_whose_terminal_was_taken_out_of_its_window_is_still_the_session() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let (ganymede, project) = (arena("ganymede"), project());
    let uac = uac(&project);
    let server = &servers().0;
    start(&mut bench, &uac);

    // rex lets a client take a terminal out of its window and keep it: an
    // app may do so with a tab a person closed, to bring it back when they
    // ask. The terminal is in no window then, and its program runs on.
    server.take_out_of_its_window(&bench.prefix(&uac));
    assert_eq!(server.tabs_of(&project), []);
    assert_eq!(server.terminals(&bench.prefix(&uac)).len(), 1);

    // The agent works on, so it is the session still: no second one is
    // started beside it.
    assert_eq!(bench.mux.state(&ganymede, &uac), SessionState::Running);
    let listed = bench.mux.list(&ganymede).unwrap();
    assert_eq!(listed.len(), 1);
    assert!(listed[0].running, "{listed:?}");
    let again = bench.mux.start(&ganymede, &uac, &spec(&uac));
    assert_eq!(again, Ok(Started::AlreadyExists));
    bench.mux.send(&ganymede, &uac, "still there").unwrap();
    wait_until("the text to arrive", || {
        let screen = bench.mux.screen(&ganymede, &uac).unwrap();
        screen.text.matches("still there").count() == 2
    });
    // Nobody can be taken to it, and the answer says why.
    let why = format!("the terminal of {uac} is in no window");
    assert_eq!(switched(&mut bench, &uac), Ok(Switched::No { why }));
    // A stop ends it all the same.
    bench.mux.stop(&ganymede, &uac).unwrap();
    assert_eq!(bench.mux.state(&ganymede, &uac), SessionState::Absent);
    assert_eq!(server.terminals(&bench.prefix(&uac)).len(), 0);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn two_namespaces_with_one_project_share_its_session_and_see_only_their_own() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (mut ours, mut theirs) = (bench(&["cat"]), bench(&["cat"]));
    let (ganymede, project) = (arena("ganymede"), project());
    let uac = uac(&project);
    let server = &servers().0;

    // The same seat of the same Project, for two muxes on one server.
    start(&mut ours, &uac);
    start(&mut theirs, &uac);

    assert_eq!(named(server, &project), 1);
    assert_eq!(server.tabs_of(&project).len(), 2);
    for mux in [&ours.mux, &theirs.mux] {
        assert_eq!(mux.list(&ganymede).map(|all| all.len()), Ok(1));
    }
    ours.mux.stop(&ganymede, &uac).unwrap();

    assert_eq!(ours.mux.list(&ganymede), Ok(Vec::new()));
    assert_eq!(theirs.mux.state(&ganymede, &uac), SessionState::Running);
    assert_eq!(server.tabs_of(&project).len(), 1);
    // A start of ours is a new session beside theirs, not theirs found.
    start(&mut ours, &uac);
    assert_eq!(server.tabs_of(&project).len(), 2);
}

// What is not a session of this mux, though it is close to one.

/// What a switch comes to when the mux answers in the time a switch has. On
/// a host with much to do a run of the tool can take longer: then the
/// switch says so, which is no error, and is asked again.
fn switched(bench: &mut Bench, id: &SummonId) -> Result<Switched, MuxError> {
    for _ in 0..20 {
        match bench.mux.switch_to(&arena("ganymede"), id, None) {
            Ok(Switched::No { why }) if why.contains("in time") => {}
            answer => return answer,
        }
    }
    panic!("the mux gave no answer in time, twenty times over")
}

/// The verbs that look, each asked once: what the mux says of the state of
/// `id`, and why every other verb failed. A verb that did not fail panics.
fn every_look_stops(bench: &mut Bench, id: &SummonId) -> Vec<String> {
    let ganymede = arena("ganymede");
    let other: SummonId = "99:r:uac@maykr".parse().unwrap();
    let seen = maykr_core::Seen::new(r#"{"from_bottom":2,"lines":["x"]}"#);
    let failed = [
        ("list", bench.mux.list(&ganymede).map(drop)),
        (
            "start",
            bench.mux.start(&ganymede, &other, &spec(&other)).map(drop),
        ),
        ("send", bench.mux.send(&ganymede, id, "Anyone?")),
        (
            "typing",
            bench
                .mux
                .send_if_unchanged(&ganymede, id, "Anyone?", &seen)
                .map(drop),
        ),
        ("screen", bench.mux.screen(&ganymede, id).map(drop)),
        ("stop", bench.mux.stop(&ganymede, id)),
        ("forget", bench.mux.forget(&ganymede, id)),
        // Nobody is taken to a session while one may run unseen beside it.
        ("switch", switched(bench, id).map(drop)),
    ];
    let mut reasons = Vec::new();
    for (verb, result) in failed {
        match result {
            Err(MuxError::Failed { reason, .. }) => reasons.push(reason),
            other => panic!("{verb}: {other:?}"),
        }
    }
    for state in [
        bench.mux.state(&ganymede, id),
        bench.mux.view(&ganymede, id).state,
    ] {
        match state {
            SessionState::Unknown { reason } => reasons.push(reason),
            other => panic!("state: {other:?}"),
        }
    }
    reasons
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_session_of_an_earlier_maykr_that_is_still_open_stops_every_look() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let (ganymede, id) = started(&mut bench);
    let server = &servers().0;
    // As an earlier maykr left it: a session of rex of its own, labelled
    // with the namespace and the summon, and in it a terminal that carries
    // the namespace, a blank and the instance of the server.
    let session = format!("{}/7:r1-mail:uac@maykr maykr-1", bench.namespace);
    let terminal = format!("{} {}", bench.namespace, server.instance());
    let old = server.session_by_hand(&session, &terminal);
    let block = only_block(server, &old);

    // Unseen, its agent would work on beside the one the daemon starts for
    // the same seat. So nothing is said or done until it is closed, and
    // every refusal names it: by its label and the label of its session,
    // which a person reads, and by what the server calls the two, which
    // names one terminal where two carry a label.
    for reason in every_look_stops(&mut bench, &id) {
        assert!(
            reason.contains("a session of an earlier maykr is still open, close it"),
            "{reason}"
        );
        assert!(
            reason.contains(&terminal) && reason.contains(&session),
            "{reason}"
        );
        assert!(reason.contains(&block) && reason.contains(&old), "{reason}");
    }
    // Nothing was started, typed or stopped meanwhile.
    server.take_away(&old);
    assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Running);
    assert_eq!(bench.mux.list(&ganymede).map(|all| all.len()), Ok(1));
    let received = servers().0.screen(&bench.prefix(&id));
    assert!(!received.contains("Anyone?"), "{received}");
}

#[test]
#[ignore = "full check: needs the real rex"]
fn any_label_of_the_old_form_stops_the_look_whatever_instance_wrote_it() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let server = &servers().0;
    // Of a server that ran before this one: the form is the namespace, a
    // blank and the id of an instance, and nothing after it. No label of
    // today is so.
    for instance in [
        "01a2aa07-231b-710d-a798-d2c572ee7520",
        "87468b27-10f1-4707-8aad-603cee0951a6",
    ] {
        let mut bench = bench(&["cat"]);
        let (ganymede, id) = started(&mut bench);
        let terminal = format!("{} {instance}", bench.namespace);
        // In a session of its own or in the one of the Project.
        let old = server.session_by_hand(&format!("kept-{}", bench.namespace), &terminal);

        for reason in every_look_stops(&mut bench, &id) {
            assert!(reason.contains("an earlier maykr"), "{reason}");
            assert!(reason.contains(&terminal), "{reason}");
        }
        server.take_away(&old);
        assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Running);
    }
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_label_that_only_begins_like_one_of_an_earlier_maykr_stops_nothing() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let (ganymede, id) = started(&mut bench);
    let server = &servers().0;
    let namespace = bench.namespace.clone();
    // What a person, or an agent, might call a terminal of their own: the
    // namespace is the name of the product, and a blank follows it in many
    // a title. An earlier maykr wrote the id of an instance there, as the
    // server spells it, and nothing else. Were every such label taken for
    // one of its sessions, one tab with notes would stop every look at
    // every Project on the server.
    let theirs = [
        format!("{namespace} notes"),
        format!("{namespace} whatever stands here"),
        format!("{namespace} 01a2aa07-231b-710d-a798-d2c572ee7520 and more"),
        format!("{namespace} 01A2AA07-231B-710D-A798-D2C572EE7520"),
        format!("{namespace} 01a2aa07231b710da798d2c572ee7520"),
        format!("{namespace}  01a2aa07-231b-710d-a798-d2c572ee7520"),
    ];
    let kept = format!("kept-{namespace}");
    let sessions: Vec<String> = theirs
        .iter()
        .map(|label| server.session_by_hand(&kept, label))
        .collect();

    // No look stops for them, none is listed, and none is closed.
    let listed = bench.mux.list(&ganymede).expect("a list");
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Running);
    bench.mux.send(&ganymede, &id, "Anyone?").expect("a text");
    bench.mux.stop(&ganymede, &id).expect("a stop");
    bench.mux.forget(&ganymede, &id).expect("a forgetting");
    assert_eq!(bench.mux.list(&ganymede), Ok(Vec::new()));

    let left: Vec<String> = server
        .tabs_of(&kept)
        .into_iter()
        .flat_map(|tab| tab.panes)
        .collect();
    assert_eq!(left, theirs);
    for session in sessions {
        server.take_away(&session);
    }
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_pane_a_person_named_is_none_of_ours() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let (ganymede, project) = (arena("ganymede"), project());
    let uac = uac(&project);
    let server = &servers().0;
    start(&mut bench, &uac);
    let home = server.tabs_of(&project)[0].session_id.clone();
    let namespace = bench.namespace.clone();
    // Names a person might give, in the session of the Project itself: the
    // namespace alone or as the start of a word, the label a session of an
    // earlier maykr carried, and labels of today from another namespace,
    // for the very same summon.
    let theirs = [
        "notes".to_owned(),
        namespace.clone(),
        format!("{namespace}-notes"),
        format!("{namespace}/{uac} maykr-12"),
        format!("x{namespace}@0a1b2c3d/{uac} maykr-12"),
        format!("{namespace}x@0a1b2c3d/{uac} maykr-12"),
    ];
    for label in &theirs {
        server.tab_by_hand(&home, label);
    }

    // None is listed, none is taken for the session, none is closed.
    let listed = bench.mux.list(&ganymede).unwrap();
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert_eq!(server.terminals(&bench.all()).len(), 1);
    bench.mux.stop(&ganymede, &uac).unwrap();
    bench.mux.forget(&ganymede, &uac).unwrap();
    assert_eq!(bench.mux.list(&ganymede), Ok(Vec::new()));

    let left: Vec<String> = server
        .tabs_of(&project)
        .into_iter()
        .flat_map(|tab| tab.panes)
        .collect();
    assert_eq!(left, theirs);
    server.take_away(&home);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn what_is_no_terminal_is_none_of_ours_whatever_its_label() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let (ganymede, project) = (arena("ganymede"), project());
    let uac = uac(&project);
    let server = &servers().0;
    start(&mut bench, &uac);
    let (mark, tail) = marked(&bench, server, &uac);
    let namespace = bench.namespace.clone();
    // A person keeps views of files, which are no terminals. One carries
    // the label a terminal of an earlier maykr carried, one the very label
    // of the session that runs, one a label of the namespace that nobody
    // can read. A session of maykr's is a terminal: none of them is one.
    let mut theirs = [
        format!("{namespace} 01a2aa07-231b-710d-a798-d2c572ee7520"),
        format!("{namespace}@{mark}/{tail}"),
        format!("{namespace}@files"),
    ];
    let kept = format!("kept-{namespace}");
    let sessions: Vec<String> = theirs
        .iter()
        .map(|label| server.other_by_hand(&kept, label))
        .collect();

    // No look stops for them, none is listed, and none is closed.
    let listed = bench.mux.list(&ganymede).expect("a list");
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert_eq!(bench.mux.state(&ganymede, &uac), SessionState::Running);
    bench.mux.stop(&ganymede, &uac).expect("a stop");
    assert_eq!(bench.mux.state(&ganymede, &uac), SessionState::Absent);
    bench.mux.forget(&ganymede, &uac).expect("a forgetting");
    assert_eq!(bench.mux.list(&ganymede), Ok(Vec::new()));

    let mut left: Vec<String> = server
        .tabs_of(&kept)
        .into_iter()
        .flat_map(|tab| tab.panes)
        .collect();
    left.sort();
    theirs.sort();
    assert_eq!(left, theirs);
    for session in sessions {
        server.take_away(&session);
    }
}

// What an app keeps for a person: a terminal that was closed and can be
// brought back.

#[test]
#[ignore = "full check: needs the real rex"]
fn a_terminal_closed_for_undoing_is_hidden_from_every_look_while_its_program_runs_on() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    // The program says who it is and then reads on, as an agent works on.
    let dir = support::KeptDir::new("hidden");
    let note = dir.path().join("pid");
    let says_who = format!("echo $$ > '{}'; exec cat", note.display());
    let mut bench = bench(&["sh", "-c", &says_who]);
    let (ganymede, id) = started(&mut bench);
    let server = &servers().0;
    let who = || std::fs::read_to_string(&note).unwrap_or_default();
    wait_until("the program to say who it is", || who().ends_with('\n'));
    let first = who().trim().to_owned();
    let runs = |pid: &str| {
        let asked = Command::new("/bin/ps").args(["-p", pid]).output();
        asked.expect("ps").status.success()
    };
    assert!(runs(&first));

    // A person closes its tab in an app, and the app asks for a close that
    // can be undone. The server then keeps the terminal out of every window
    // and out of every list, with its program running, until the person
    // undoes the close, the app leaves, or the time is over: a minute with
    // rex 1.0.1, up to ten as a later one is documented.
    let mut app = server.stand_in(Answers::Went);
    assert_eq!(server.close_for_undoing(&app, &bench.prefix(&id)), 1);

    // No request of the tool names such a terminal. So the mux says that
    // there is no session, while its agent works on, and a stop finds
    // nothing to stop. This is the truth about rex, and not what a daemon
    // wants: see "Open" in the note of the package. When this test fails
    // because the terminal is listed, the adapter can do better.
    assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Absent);
    assert_eq!(bench.mux.list(&ganymede), Ok(Vec::new()));
    bench.mux.stop(&ganymede, &id).expect("a stop");
    assert!(runs(&first), "the program went with its terminal");

    // A daemon that takes "absent" for "ended" starts the session again.
    // When the person then undoes the close, two agents run under one id.
    assert_eq!(
        bench.mux.start(&ganymede, &id, &spec(&id)),
        Ok(Started::New)
    );
    wait_until("the second program to say who it is", || {
        who().ends_with('\n') && who().trim() != first
    });
    let second = who().trim().to_owned();
    assert!(server.undo_close(&app), "nothing came back");
    assert_eq!(server.terminals(&bench.prefix(&id)).len(), 2);
    assert!(runs(&first) && runs(&second));

    // The mux speaks of one session then, and a stop ends both.
    assert_eq!(bench.mux.list(&ganymede).map(|all| all.len()), Ok(1));
    assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Running);
    bench.mux.stop(&ganymede, &id).expect("a stop");
    wait_until("both programs to end", || !runs(&first) && !runs(&second));
    assert_eq!(server.terminals(&bench.prefix(&id)).len(), 0);

    // The app that can undo a close goes: so does the program behind it,
    // and no second one is left that nobody sees.
    let started = bench.mux.start(&ganymede, &id, &spec(&id));
    assert_eq!(started, Ok(Started::New));
    wait_until("the third program to say who it is", || {
        who().ends_with('\n') && who().trim() != second
    });
    let third = who().trim().to_owned();
    assert_eq!(server.close_for_undoing(&app, &bench.prefix(&id)), 1);
    assert!(runs(&third));
    app.leaves();
    wait_until("the program to end with the app", || !runs(&third));
    assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Absent);
}

// The script, asked past the adapter: what it does for a caller that leaves
// something out. The adapter names a session in every verb about one, and
// the script does not rely on that.

/// Runs the script of the adapter on the server with `arguments`, and gives
/// how the tool ended.
fn asked_past_the_adapter(
    server: &PrivateServer,
    arguments: &serde_json::Value,
) -> std::process::Output {
    let arguments = arguments.to_string();
    server.tool(
        &["do", "-", "--args", &arguments],
        Some(support::MUX_SCRIPT),
    )
}

/// What a caller might hand in where the id of a session belongs, and is
/// none: nothing, the null of JSON, an empty text.
fn no_ids(arguments: &serde_json::Value) -> Vec<serde_json::Value> {
    let mut without = arguments.clone();
    without.as_object_mut().expect("arguments").remove("id");
    let mut null = arguments.clone();
    null["id"] = serde_json::Value::Null;
    let mut empty = arguments.clone();
    empty["id"] = serde_json::json!("");
    vec![without, null, empty]
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_stop_that_names_no_session_ends_none() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let (ganymede, project) = (arena("ganymede"), project());
    let (uac, sentinel) = (uac(&project), sentinel(&project, 1));
    let server = &servers().0;
    start(&mut bench, &uac);
    start(&mut bench, &sentinel);

    // Without an id the look is of every terminal in the namespace: a stop
    // that names no session would end every agent of every Project on the
    // server, and a text would be typed to whichever comes first.
    for op in ["stop", "send", "view"] {
        let arguments = serde_json::json!({
            "op": op, "namespace": bench.namespace, "text": "Anyone?",
        });
        for arguments in no_ids(&arguments) {
            let output = asked_past_the_adapter(server, &arguments);
            let said = String::from_utf8_lossy(&output.stderr);
            assert!(!output.status.success(), "{arguments}: it went through");
            assert!(said.contains("it names no session"), "{arguments}: {said}");
        }
    }

    for id in [&uac, &sentinel] {
        assert_eq!(bench.mux.state(&ganymede, id), SessionState::Running);
        let received = server.screen(&bench.prefix(id));
        assert!(!received.contains("Anyone?"), "{received}");
    }
    server.take_away(&server.tabs_of(&project)[0].session_id);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_forgetting_or_a_start_that_names_no_session_takes_no_record_away() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["sh", "-c", "exit 3"]);
    let (ganymede, project) = (arena("ganymede"), project());
    let (uac, sentinel) = (uac(&project), sentinel(&project, 1));
    let server = &servers().0;
    start(&mut bench, &uac);
    start(&mut bench, &sentinel);
    let over = |bench: &Bench| {
        let listed = bench.mux.list(&ganymede).expect("a list");
        listed.iter().filter(|session| !session.running).count()
    };
    wait_until("both programs to end", || over(&bench) == 2);

    // Each terminal is the record of how its program ended. Without an id
    // a forgetting would take every record in the namespace away, and so
    // would a start, which makes room under its id once it has started.
    let forget = serde_json::json!({ "op": "forget", "namespace": bench.namespace });
    let start = serde_json::json!({
        "op": "start", "namespace": bench.namespace,
        "tail": format!("{uac} {project}-9"), "project": project, "window": "uac",
        "command": ["cat"], "env": {},
    });
    for arguments in no_ids(&forget).iter().chain(&no_ids(&start)) {
        let output = asked_past_the_adapter(server, arguments);
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{arguments}: it went through");
        assert!(said.contains("it names no session"), "{arguments}: {said}");
    }

    // Both records stand, and nothing was started beside them.
    assert_eq!(over(&bench), 2);
    assert_eq!(server.terminals(&bench.all()).len(), 2);
    server.take_away(&server.tabs_of(&project)[0].session_id);
}

/// Lua, put in front of the script of the adapter: a person moves the tab of
/// a terminal to the session `rex.args.to` in the moment between the look of
/// a verb and its first close. The script below reaches the server through
/// this, and through nothing else.
const MOVED_IN_BETWEEN: &str = r#"
local server = rex
local moved = false
local rex = setmetatable({
  call = function(name, args)
    if name == "block.close" and not moved then
      moved = true
      local listed = assert(server.call("session.list_blocks", { session_id = args.session_id }))
      for _, b in ipairs(listed.blocks) do
        if b.block_id == args.block_id then
          assert(server.call("session.transfer_window", {
            session_id = args.session_id, window_id = b.window_id, to_session_id = server.args.to,
          }))
        end
      end
    end
    return server.call(name, args)
  end,
}, { __index = server })
"#;

#[test]
#[ignore = "full check: needs the real rex"]
fn a_stop_ends_a_terminal_that_is_moved_while_it_is_stopped() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let (ganymede, project) = (arena("ganymede"), project());
    let uac = uac(&project);
    let server = &servers().0;
    start(&mut bench, &uac);
    let home = server.tabs_of(&project)[0].session_id.clone();
    let kept = format!("kept-{}", bench.namespace);
    let other = server.session_by_hand(&kept, "theirs");

    // The look finds the terminal in the session of its Project. Before the
    // close reaches the server, a person moves its tab to another session.
    // The server then knows no such terminal in the first one, which is
    // what it also says of one that is closed already.
    let script = format!("{MOVED_IN_BETWEEN}{}", support::MUX_SCRIPT);
    let arguments = serde_json::json!({
        "op": "stop", "namespace": bench.namespace, "id": uac.to_string(), "to": other,
    });
    let output = server.tool(
        &["do", "-", "--args", &arguments.to_string()],
        Some(&script),
    );
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");

    // A stop that comes back has ended the agent, wherever its tab went:
    // it does not say "stopped" of one that runs on in another session.
    assert_eq!(bench.mux.state(&ganymede, &uac), SessionState::Absent);
    assert_eq!(server.terminals(&bench.prefix(&uac)).len(), 0);
    let answer: serde_json::Value = serde_json::from_slice(&output.stdout).expect("an answer");
    assert_eq!(answer["stopped"], 1, "{answer}");
    // What the person keeps in the other session is as it was.
    let theirs: Vec<String> = server
        .tabs_of(&kept)
        .into_iter()
        .flat_map(|tab| tab.panes)
        .collect();
    assert_eq!(theirs, ["theirs"]);
    server.take_away(&other);
    server.take_away(&home);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn nothing_is_typed_into_a_program_that_is_over() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    // A terminal whose program has ended takes what is written to it
    // without a word, and drops it. So the mux says that nothing runs.
    let mut bench = harness_bench();
    let (ganymede, id) = started(&mut bench);
    bench.show(&ganymede, &id, Shown::EmptyInput);
    let seen = bench.mux.view(&ganymede, &id).seen.expect("the screen");
    bench.end(&ganymede, &id);

    let none = MuxError::NotRunning { id: id.clone() };
    assert_eq!(bench.mux.send(&ganymede, &id, "Anyone?"), Err(none.clone()));
    let typed = bench
        .mux
        .send_if_unchanged(&ganymede, &id, "Anyone?", &seen);
    assert_eq!(typed, Err(none));
    // The same after a restart would be a shell: nothing goes there
    // either (`after_a_restart_of_the_server_the_shell_in_its_place_is_not_the_agent`).
    let last = bench.mux.screen(&ganymede, &id).expect("the last screen");
    assert!(!last.text.contains("Anyone?"), "{last:?}");
}

// How a session ended: rex keeps no such record, the terminal that stays is
// the record. A session that was stopped leaves none.

#[test]
#[ignore = "full check: needs the real rex"]
fn a_program_that_ends_leaves_its_exit_code() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let exited = |code| SessionState::Ended(Ending::Exited { code: Some(code) });

    assert_eq!(ended("exit 0"), exited(0));
    assert_eq!(ended("sleep 0.2; exit 7"), exited(7));
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_program_that_a_signal_ended_leaves_no_code() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    assert_eq!(
        ended("kill -9 $$"),
        SessionState::Ended(Ending::Exited { code: None })
    );
}

/// How many terminals the bench has under an id on ganymede.
fn records(bench: &Bench, id: &SummonId) -> usize {
    servers().0.terminals(&bench.prefix(id)).len()
}

/// How many terminals that the bench's mux made are on a server. One in
/// which a program still runs is among them, wherever it is.
fn terminals_of_the_mux(bench: &Bench, server: &PrivateServer) -> usize {
    server.terminals(&bench.all()).len()
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_stopped_session_leaves_no_terminal_behind_and_its_id_is_free() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let (ganymede, id) = started(&mut bench);
    assert_eq!(records(&bench, &id), 1);

    bench.mux.stop(&ganymede, &id).unwrap();

    assert_eq!(records(&bench, &id), 0);
    // The mux holds nothing: one that knows only the namespace and the
    // server, as a restarted daemon does, reads the same.
    let restarted = RexMux::new(&["cat"])
        .unwrap()
        .with_namespace(&bench.namespace)
        .unwrap()
        .with_arena(ganymede.clone(), servers().0.server());
    assert_eq!(restarted.state(&ganymede, &id), SessionState::Absent);
    assert_eq!(restarted.list(&ganymede), Ok(Vec::new()));

    // The id is free again.
    assert_eq!(
        bench.mux.start(&ganymede, &id, &spec(&id)),
        Ok(Started::New)
    );
    assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Running);
    assert_eq!(records(&bench, &id), 1);
}

/// Whether a process of this host runs.
fn runs(pid: &str) -> bool {
    let asked = Command::new("kill").args(["-0", pid]).output();
    asked.expect("kill").status.success()
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_stop_ends_a_program_that_ignores_the_hang_up_and_its_child() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    // Who is stopped is absent, and its seat is free: nothing of it may run
    // on. Not where a person has a terminal beside it, either.
    let stubborn = r#"trap '' HUP TERM INT
        (while :; do sleep 1; done) &
        echo "pids $$ $! there"
        while :; do sleep 1; done"#;
    let mut bench = bench(&["sh", "-c", stubborn]);
    for beside in [false, true] {
        let (ganymede, id) = started(&mut bench);
        if beside {
            bench.open_beside(&ganymede, &id);
        }
        let mut pids: Vec<String> = Vec::new();
        wait_until("the program to say who it is", || {
            let screen = bench.mux.screen(&ganymede, &id).expect("a screen").text;
            let told = |line: &str| -> Option<Vec<String>> {
                let pids = line.strip_prefix("pids ")?.strip_suffix(" there")?;
                Some(pids.split(' ').map(str::to_owned).collect())
            };
            pids = screen.lines().find_map(told).unwrap_or_default();
            !pids.is_empty()
        });
        assert_eq!(pids.len(), 2, "the program and its child: {pids:?}");
        assert!(pids.iter().all(|pid| runs(pid)), "{pids:?}");

        bench.mux.stop(&ganymede, &id).unwrap();

        assert!(!runs(&pids[0]), "{pids:?}");
        assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Absent);
        // The system clears a child away that has lost its parent.
        wait_until("the child to be gone", || !runs(&pids[1]));
    }
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_session_whose_terminal_someone_closed_is_absent_and_its_id_is_free() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let ganymede = arena("ganymede");
    let ids: Vec<SummonId> = ["1:r:uac@maykr", "2:r:uac@maykr", "3:r:uac@maykr"]
        .iter()
        .map(|id| id.parse().unwrap())
        .collect();
    for id in &ids {
        assert_eq!(bench.mux.start(&ganymede, id, &spec(id)), Ok(Started::New));
        // A person closes the tab, as the app lets them. A stop that is cut
        // off after the terminal is closed leaves the same: nothing.
        servers().0.close_terminals(&bench.prefix(id));
        assert_eq!(records(&bench, id), 0);
        assert_eq!(bench.mux.state(&ganymede, id), SessionState::Absent);
        assert_eq!(bench.mux.view(&ganymede, id).state, SessionState::Absent);
        let none = MuxError::NotRunning { id: id.clone() };
        assert_eq!(bench.mux.screen(&ganymede, id), Err(none.clone()));
        assert_eq!(bench.mux.send(&ganymede, id, "Anyone?"), Err(none));
    }
    assert_eq!(bench.mux.list(&ganymede), Ok(Vec::new()));

    // Whatever is asked for under the id next finds nothing in its way.
    bench.mux.stop(&ganymede, &ids[0]).unwrap();
    bench.mux.forget(&ganymede, &ids[1]).unwrap();
    assert_eq!(terminals_of_the_mux(&bench, &servers().0), 0);
    let third = bench.mux.start(&ganymede, &ids[2], &spec(&ids[2]));
    assert_eq!(third, Ok(Started::New));
    assert_eq!(records(&bench, &ids[2]), 1);
    assert_eq!(bench.mux.state(&ganymede, &ids[2]), SessionState::Running);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn what_a_person_has_beside_a_terminal_that_is_closed_stays_whatever_is_asked_for_next() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let (ganymede, id) = started(&mut bench);
    let next: [fn(&mut Bench, &ArenaName, &SummonId); 3] = [
        |bench, arena, id| bench.mux.stop(arena, id).unwrap(),
        |bench, arena, id| bench.mux.forget(arena, id).unwrap(),
        |bench, arena, id| {
            let again = bench.mux.start(arena, id, &spec(id));
            assert_eq!(again, Ok(Started::New));
        },
    ];
    for (at, (ask, left)) in next.iter().zip([0, 0, 1]).enumerate() {
        if at > 0 {
            started(&mut bench);
        }
        bench.open_beside(&ganymede, &id);
        // They close the terminal of the session and keep their own.
        servers().0.close_terminals(&bench.prefix(&id));
        assert_eq!(records(&bench, &id), 0);
        assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Absent);

        ask(&mut bench, &ganymede, &id);

        assert_eq!(records(&bench, &id), left, "verb {at}");
        assert!(bench.beside_is_open(), "verb {at}");
    }
}

#[test]
#[ignore = "full check: needs the real rex"]
fn after_a_restart_of_the_server_the_shell_in_its_place_is_not_the_agent() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    // rex restores its sessions when it starts again, each terminal with a
    // shell in place of the program it ran. That shell is not the session.
    let dir = support::KeptDir::new("again");
    let server = PrivateServer::start_again_in(&dir);
    let mut bench = Bench::new(&["cat"], &server, &server, server.no_server());
    let ganymede = arena("ganymede");
    let ids: Vec<SummonId> = ["1:r:uac@maykr", "2:r:uac@maykr", "3:r:uac@maykr"]
        .iter()
        .map(|id| id.parse().unwrap())
        .collect();
    let (ran, exited, stopped) = (&ids[0], &ids[1], &ids[2]);
    for id in &ids {
        assert_eq!(bench.mux.start(&ganymede, id, &spec(id)), Ok(Started::New));
    }
    bench.end(&ganymede, exited);
    bench.mux.stop(&ganymede, stopped).unwrap();
    let before = SessionState::Ended(Ending::Exited { code: Some(0) });
    assert_eq!(bench.mux.state(&ganymede, exited), before);

    drop(server);
    let server = PrivateServer::start_again_in(&dir);

    // The one that ran and the one that ended are there again, and neither
    // of them runs. The one that was stopped does not come back.
    assert_eq!(terminals_of_the_mux(&bench, &server), 2);
    assert_eq!(named(&server, "maykr"), 1, "{:?}", server.labels());
    let gone = SessionState::Ended(Ending::Exited { code: None });
    assert_eq!(bench.mux.state(&ganymede, ran), gone);
    // The exit code went with the old server.
    assert_eq!(bench.mux.state(&ganymede, exited), gone);
    assert_eq!(bench.mux.state(&ganymede, stopped), SessionState::Absent);
    let listed = bench.mux.list(&ganymede).unwrap();
    assert_eq!(listed.len(), 2);
    assert!(listed.iter().all(|session| !session.running), "{listed:?}");
    // Nothing is sent to the shell, and a stop leaves the answer as it is.
    assert_eq!(
        bench.mux.send(&ganymede, ran, "Anyone?"),
        Err(MuxError::NotRunning { id: ran.clone() })
    );
    bench.mux.stop(&ganymede, ran).unwrap();
    assert_eq!(bench.mux.state(&ganymede, ran), gone);

    // A new start clears the shell away, with the tab it sat in.
    assert_eq!(
        bench.mux.start(&ganymede, ran, &spec(ran)),
        Ok(Started::New)
    );
    assert_eq!(bench.mux.state(&ganymede, ran), SessionState::Running);
    assert_eq!(server.terminals(&bench.prefix(ran)).len(), 1);
    assert_eq!(terminals_of_the_mux(&bench, &server), 2);
    assert_eq!(server.tabs_of("maykr").len(), 2);
}

/// A stand-in for a harness that carries the hook `rex skill setup` writes:
/// it asks the server to bring it back after a restart (OSC 7577, signed
/// with the token the terminal hands it), when it is handed a token. Every
/// start is written to the file `{log}`.
const ASKS_TO_COME_BACK: &str = r#"#!/bin/sh
echo "$1 token=${OSC7577_TOKEN:+yes}" >> '{log}'
if [ -n "$OSC7577_TOKEN" ]; then
  args=$(for a in "$0" "$@"; do printf '%s' "$a" | base64 | tr -d '\n'; echo; done | paste -sd, -)
  body=$(printf 'pid=%s:time=%s:argv=%s' "$$" "$(date +%s)" "$args")
  mac=$(printf '%s:%s' "$body" "$OSC7577_TOKEN" | { sha256sum 2>/dev/null || shasum -a 256; } | cut -c1-64)
  printf '\033]7577;%s:mac=%s\033\\' "$body" "$mac" > /dev/tty
fi
while IFS= read -r line; do :; done
"#;

/// Lua: a session with one terminal that runs `rex.args.command`, as a
/// person starts one: not through the adapter.
const A_SESSION_OF_SOMEONE_ELSE: &str = r#"
return assert(rex.call("session.create", {
  label = rex.args.label,
  initial_windows = { {
    window_label = "w",
    layout = rex.layout.block{
      flavor = "com.superlogical.terminal.shell",
      label = "t",
      options = { shell = "none", login = false, command = rex.args.command },
    },
  } },
}))
"#;

#[test]
#[ignore = "full check: needs the real rex"]
fn a_program_that_asks_to_be_brought_back_after_a_restart_is_not_in_a_session_of_maykrs() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    // rex brings a program back by itself when the program asked for it
    // and a rule trusts its command. The daemon starts its sessions
    // itself and counts every start: the program of a session of maykr's
    // is not handed the token it needs to ask.
    let dir = support::KeptDir::new("resume");
    let (asks, log) = (dir.path().join("asks.sh"), dir.path().join("starts.log"));
    let script = ASKS_TO_COME_BACK.replace("{log}", log.to_str().unwrap());
    maykr_testkit::put_program(&asks, script);
    let asks = asks.to_str().unwrap();
    let trusted = format!(
        r#"rex.set("resume.trust.standin", {{ command = {{ "{asks}", {{ "own", "maykrs" }} }} }})"#
    );
    let starts = |tag: &str| {
        let log = std::fs::read_to_string(&log).unwrap_or_default();
        let of_tag = log.lines().filter(|line| line.starts_with(tag));
        of_tag.map(str::to_owned).collect::<Vec<_>>()
    };

    let server = PrivateServer::start_again_with(&dir, &trusted);
    let mut bench = Bench::new(&[asks, "maykrs"], &server, &server, server.no_server());
    let ganymede = arena("ganymede");
    let id: SummonId = "1:r:uac@maykr".parse().unwrap();
    assert_eq!(
        bench.mux.start(&ganymede, &id, &spec(&id)),
        Ok(Started::New)
    );
    // The same program in a session that is not maykr's, to show that this
    // server does bring it back.
    let own = serde_json::json!({ "label": "elsewhere", "command": [asks, "own"] });
    server.script(A_SESSION_OF_SOMEONE_ELSE, &own);
    wait_until("both programs have started", || {
        starts("own").len() == 1 && starts("maykrs").len() == 1
    });
    // The one was handed a token and asked; the other was handed none.
    assert_eq!(starts("own"), ["own token=yes"]);
    assert_eq!(starts("maykrs"), ["maykrs token="]);
    assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Running);
    // The server has taken the request of the one that asked.
    wait_until("the server knows who wants to come back", || {
        let known = server.script(RESUME_RECORDS, &serde_json::json!({}));
        known.as_u64() == Some(1)
    });

    drop(server);
    let server = PrivateServer::start_again_with(&dir, &trusted);

    wait_until("the program that asked is back", || {
        starts("own").len() == 2
    });
    // Both terminals were restored at once: had the other come back, it
    // would be there by now.
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(starts("maykrs"), ["maykrs token="]);
    assert_eq!(starts("own").len(), 2);
    // The session ended with the old server, as every session does, and
    // the daemon is the one to start it again.
    let gone = SessionState::Ended(Ending::Exited { code: None });
    assert_eq!(bench.mux.state(&ganymede, &id), gone);
    assert_eq!(
        bench.mux.start(&ganymede, &id, &spec(&id)),
        Ok(Started::New)
    );
    wait_until("the daemon's start has run", || starts("maykrs").len() == 2);
    assert_eq!(server.labels().len(), 2, "{:?}", server.labels());
}

/// Lua: how many terminals hold a request to be brought back that the
/// server trusts.
const RESUME_RECORDS: &str = r#"
local trusted = 0
for _, s in ipairs(assert(rex.call("session.list")).sessions or {}) do
  assert(rex.call("session.attach", { session_id = s.session_id }))
  local blocks = assert(rex.call("session.list_blocks", { session_id = s.session_id }))
  for _, b in ipairs(blocks.blocks or {}) do
    local at = { session_id = s.session_id, block_id = b.block_id }
    at.method, at.args = "program_resume_records", {}
    local answer = rex.call("block.method", at)
    for _, record in ipairs(answer and answer.records or {}) do
      if record.trusted then trusted = trusted + 1 end
    end
  end
end
return trusted
"#;

// One session under one id: also on the server, whatever a person does there.

#[test]
#[ignore = "full check: needs the real rex"]
fn what_is_left_to_a_person_lies_under_the_id_no_more() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let (ganymede, id) = started(&mut bench);
    bench.open_beside(&ganymede, &id);

    // Their terminals stay, the one in the tab of the session too, and with
    // it the tab. Nothing is found under the id that is not the session: the
    // terminal of the program is closed, it does not run on unseen.
    let here = &servers().0;
    bench.mux.stop(&ganymede, &id).unwrap();
    assert_eq!(records(&bench, &id), 0);
    assert_eq!(terminals_of_the_mux(&bench, here), 0);

    for _ in 0..2 {
        started(&mut bench);
        assert_eq!(records(&bench, &id), 1);
        assert_eq!(terminals_of_the_mux(&bench, here), 1);
        // Theirs does not stand before the session when that is looked at,
        // also not when its program has ended and the last screen is all it
        // has.
        bench.open_beside(&ganymede, &id);
        bench.mux.send(&ganymede, &id, "last words").unwrap();
        bench.end(&ganymede, &id);
        let last = bench.mux.screen(&ganymede, &id).expect("a screen");
        assert!(last.text.contains("last words"), "{last:?}");
        // The next start makes room for itself, and so does a forgetting.
    }
    bench.mux.forget(&ganymede, &id).unwrap();

    assert_eq!(records(&bench, &id), 0);
    assert_eq!(terminals_of_the_mux(&bench, here), 0);
    assert_eq!(bench.mux.list(&ganymede), Ok(Vec::new()));
    assert!(bench.beside_is_open());
}

/// A second terminal like the one the bench has under `id`: with its label,
/// in a window of its own in the same session of rex, running `command`.
fn the_same_once_more(bench: &Bench, id: &SummonId, command: &[&str]) {
    let server = &servers().0;
    let labels = server.terminals(&bench.prefix(id));
    let label = labels.first().expect("a terminal under the id");
    let tabs = server.tabs();
    let tab = tabs.iter().find(|tab| tab.panes.contains(label));
    let arguments = serde_json::json!({
        "session": tab.expect("its tab").session_id, "terminal": label, "command": command,
    });
    server.script(ONCE_MORE, &arguments);
}

/// Lua: a window in the session `rex.args.session` with a terminal labelled
/// `rex.args.terminal` that runs `rex.args.command` and stays when that is
/// over, as the adapter makes one.
const ONCE_MORE: &str = r#"
assert(rex.call("session.attach", { session_id = rex.args.session }))
return assert(rex.call("session.new_window", {
  session_id = rex.args.session,
  window_label = "w",
  focus = false,
  layout = rex.layout.block{
    flavor = "com.superlogical.terminal.shell",
    label = rex.args.terminal,
    options = {
      shell = "none", login = false, command = rex.args.command,
      exit = { on_completion = false },
    },
  },
}))
"#;

#[test]
#[ignore = "full check: needs the real rex"]
fn two_that_run_under_one_id_are_one_session_to_every_verb_and_a_stop_ends_both() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    // A daemon that is killed while a start is under way leaves that start
    // to the server, and makes it again when it is back. So the server can
    // come to hold two.
    let mut bench = harness_bench();
    let (ganymede, id) = started(&mut bench);
    the_same_once_more(&bench, &id, &["cat"]);
    assert_eq!(records(&bench, &id), 2);

    assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Running);
    assert_eq!(bench.mux.list(&ganymede).unwrap().len(), 1);
    let third = bench.mux.start(&ganymede, &id, &spec(&id));
    assert_eq!(third, Ok(Started::AlreadyExists));
    assert_eq!(records(&bench, &id), 2);
    // What is typed goes to the one that is looked at, and to no other.
    bench.show(&ganymede, &id, Shown::EmptyInput);
    let seen = bench.mux.view(&ganymede, &id).seen.expect("the screen");
    let typed = bench
        .mux
        .send_if_unchanged(&ganymede, &id, "You have mail.", &seen);
    assert_eq!(typed, Ok(Sent::Typed));
    bench.mux.send(&ganymede, &id, "And again.").unwrap();
    wait_until("the text to arrive", || {
        bench.received(&ganymede, &id, "And again.")
    });
    let shown = bench.mux.screen(&ganymede, &id).unwrap();
    assert!(shown.text.contains("received: And again."), "{shown:?}");
    // `cat` would say it twice, once as it is typed.
    let all = servers().0.screen(&bench.prefix(&id));
    assert_eq!(all.matches("And again.").count(), 1, "{all}");

    bench.mux.stop(&ganymede, &id).unwrap();

    assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Absent);
    assert_eq!(records(&bench, &id), 0);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn of_two_under_one_id_the_one_that_runs_is_the_session() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    // Once the later one ends by itself, once the earlier one: the stand-in
    // for a harness ends itself, and `cat` only shows that line.
    for (later, line) in [("true", None), ("cat", Some("%%bench run kill $PPID"))] {
        let mut bench = harness_bench();
        let (ganymede, id) = started(&mut bench);
        let (here, prefix) = (&servers().0, bench.prefix(&id));
        the_same_once_more(&bench, &id, &[later]);
        if let Some(line) = line {
            here.type_line(&prefix, line);
        }
        wait_until("one of the two to end", || here.ended(&prefix) == 1);

        assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Running);
        let listed = bench.mux.list(&ganymede).unwrap();
        assert_eq!(listed.len(), 1);
        assert!(listed[0].running && listed[0].ended.is_none(), "{listed:?}");
        let third = bench.mux.start(&ganymede, &id, &spec(&id));
        assert_eq!(third, Ok(Started::AlreadyExists));
        bench.mux.forget(&ganymede, &id).unwrap();
        assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Running);
    }
}

#[test]
#[ignore = "full check: needs the real rex"]
fn two_that_ended_under_one_id_go_with_one_forgetting_or_one_start() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let (ganymede, id) = (arena("ganymede"), id());
    let two_that_ended = |bench: &mut Bench| {
        started(bench);
        the_same_once_more(bench, &id, &["cat"]);
        bench.end(&ganymede, &id);
        assert_eq!(records(bench, &id), 2);
        assert_eq!(bench.mux.list(&ganymede).unwrap().len(), 1);
    };

    two_that_ended(&mut bench);
    bench.mux.forget(&ganymede, &id).unwrap();
    assert_eq!(records(&bench, &id), 0);
    assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Absent);

    two_that_ended(&mut bench);
    started(&mut bench);
    assert_eq!(records(&bench, &id), 1);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn what_a_restart_of_the_server_left_goes_without_what_a_person_had_beside_it() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    // After a restart a shell sits in every terminal, also in the one the
    // program had. That one goes. The ones beside it are somebody's still.
    let dir = support::KeptDir::new("beside");
    let server = PrivateServer::start_again_in(&dir);
    let mut bench = Bench::new(&["cat"], &server, &server, server.no_server());
    let ganymede = arena("ganymede");
    let ids: Vec<SummonId> = ["1:r:uac@maykr", "2:r:uac@maykr"]
        .iter()
        .map(|id| id.parse().unwrap())
        .collect();
    for id in &ids {
        assert_eq!(bench.mux.start(&ganymede, id, &spec(id)), Ok(Started::New));
        bench.open_beside(&ganymede, id);
    }

    drop(server);
    let server = PrivateServer::start_again_in(&dir);
    assert!(bench.beside_is_open());
    let gone = SessionState::Ended(Ending::Exited { code: None });
    assert_eq!(bench.mux.state(&ganymede, &ids[0]), gone);

    let again = bench.mux.start(&ganymede, &ids[0], &spec(&ids[0]));
    assert_eq!(again, Ok(Started::New));
    bench.mux.forget(&ganymede, &ids[1]).unwrap();

    assert!(bench.beside_is_open());
    let listed = bench.mux.list(&ganymede).unwrap();
    assert_eq!(listed.len(), 1);
    assert!(listed[0].running && listed[0].id == ids[0], "{listed:?}");
    // The session that runs, in a tab of its own, and the person's four:
    // two that kept the tab of a session, two in a tab of their own.
    assert_eq!(terminals_of_the_mux(&bench, &server), 1);
    let tabs = server.tabs_of("maykr");
    assert_eq!(tabs.len(), 5, "{tabs:?}");
    let panes = tabs.iter().map(|tab| tab.panes.len()).sum::<usize>();
    assert_eq!(panes, 5, "{tabs:?}");
}

// What a session is handed, and what it is sent.

#[test]
#[ignore = "full check: needs the real rex"]
fn a_session_is_handed_its_launch_spec_and_shows_its_seat() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let show = r#"echo "$MAYKR_ROLE|$MAYKR_SEAT|$MAYKR_BEAD"; echo "$MAYKR_BRIEF|${VEGA_SEAT:-none}"; exec cat"#;
    let mut bench = bench(&["sh", "-c", show]);
    let (_, id) = started(&mut bench);
    let server = &servers().0;
    let prefix = bench.prefix(&id);

    // Under the names of maykr, and under none of vega 1.0.
    // In two lines: one line of all five is wider than the screen.
    let handed = [
        "sentinel|sentinel@maykr/maykr-12|maykr-12",
        "42:r4-assign:sentinel@maykr/maykr-12|none",
    ];
    wait_until("the program to show what it was handed", || {
        let screen = server.screen(&prefix);
        handed.iter().all(|line| screen.contains(line))
    });
    // The label of the terminal is the whole record: namespace, the mark
    // of the server, id and bead.
    let mark = maykr_mux_rex::mark(&server.instance());
    let label = format!("{}@{mark}/{id} maykr-12", bench.namespace);
    assert_eq!(server.terminals(&prefix), [label]);
}

/// A launch spec whose program shows how it was run: its directory, a
/// variable of the run, the daemon's address, the token and its own
/// arguments, each on a line of its own.
fn shown(id: &SummonId, dir: &std::path::Path) -> LaunchSpec {
    let show = r#"printf '%s\n' "at=$(pwd -P)" "note=$NOTE" "daemon=$MAYKR_DAEMON" "token=$MAYKR_TOKEN" "seat=$MAYKR_SEAT" "0=$0" "1=$1" shown; exec cat"#;
    let mut spec = spec(id);
    spec.run = maykr_core::Run {
        command: ["sh", "-c", show, "first word", "a 'b' \"c\" $d"]
            .map(str::to_owned)
            .to_vec(),
        dir: Some(dir.to_owned()),
        env: std::collections::BTreeMap::from([("NOTE".to_owned(), "a b; $c".to_owned())]),
        token: Some(maykr_core::Secret::new(TOKEN)),
        daemon: Some("tcp:ganymede:7411".to_owned()),
        opened: None,
        model: None,
        first: None,
    };
    spec
}

/// No token of a daemon looks like it.
const TOKEN: &str = "handed-token-not-a-secret";

#[test]
#[ignore = "full check: needs the real rex"]
fn the_program_of_the_launch_spec_runs_in_its_directory_with_token_and_daemon_in_its_environment() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    // The mux's own program would end at once: the launch spec's runs.
    let mut bench = bench(&["false"]);
    let (ganymede, id) = (arena("ganymede"), id());
    let server = &servers().0;
    let dir = server.dir().join("a work dir");
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let spec = shown(&id, &dir);

    assert_eq!(bench.mux.start(&ganymede, &id, &spec), Ok(Started::New));

    let prefix = bench.prefix(&id);
    wait_until("the program to show how it was run", || {
        server.screen(&prefix).contains("\nshown")
    });
    let screen = server.screen(&prefix);
    // Every value arrives as it was given: blanks, quotes and signs of the
    // shell included.
    for line in [
        "note=a b; $c",
        "daemon=tcp:ganymede:7411",
        &format!("token={TOKEN}"),
        "seat=sentinel@maykr/maykr-12",
        "0=first word",
        "1=a 'b' \"c\" $d",
    ] {
        assert!(screen.contains(&format!("\n{line}\n")), "{line}: {screen}");
    }
    // The path is longer than the window is wide: the screen wraps it, at
    // any sign of it.
    let unwrapped = |text: &str| text.split_whitespace().collect::<String>();
    let at = unwrapped(&format!("at={}", dir.display()));
    assert!(unwrapped(&screen).contains(&at), "{screen}");
    assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Running);
    // The token is in no label, of a session, a window or a terminal, and
    // the list gives none back.
    assert!(server.labels().iter().all(|label| !label.contains(TOKEN)));
    for tab in server.tabs() {
        assert!(!tab.title.contains(TOKEN), "{tab:?}");
        assert!(
            tab.panes.iter().all(|pane| !pane.contains(TOKEN)),
            "{tab:?}"
        );
    }
    let listed = bench.mux.list(&ganymede).unwrap();
    assert_eq!(listed[0].spec, spec.who());
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_directory_that_is_not_there_fails_the_start_and_leaves_no_session() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let (ganymede, id) = (arena("ganymede"), id());
    let spec = shown(&id, std::path::Path::new("/no/such/directory/for/maykr"));

    assert_eq!(bench.mux.start(&ganymede, &id, &spec), Ok(Started::New));

    // The program is not run somewhere else instead: the session ends,
    // and says with what.
    wait_until("the session to be over", || {
        bench.mux.state(&ganymede, &id) != SessionState::Running
    });
    let ended = SessionState::Ended(Ending::Exited { code: Some(97) });
    assert_eq!(bench.mux.state(&ganymede, &id), ended);
    let screen = servers().0.screen(&bench.prefix(&id));
    assert!(!screen.contains(TOKEN), "{screen}");
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_server_that_saves_its_sessions_keeps_what_it_saves_from_other_users() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    use std::os::unix::fs::PermissionsExt;
    let dir = support::KeptDir::new("saved");
    let server = PrivateServer::start_again_in(&dir);
    let mut bench = Bench::new(&["cat"], &server, &server, server.no_server());
    let (ganymede, id) = (arena("ganymede"), id());
    let spec = shown(&id, std::path::Path::new("/"));
    assert_eq!(bench.mux.start(&ganymede, &id, &spec), Ok(Started::New));
    let home = server.dir().to_owned();

    // Ended, the server saves what it restores from.
    drop(bench);
    drop(server);

    let state = home.join("state");
    let (mut saved, mut open) = (0, vec![home]);
    while let Some(at) = open.pop() {
        for entry in std::fs::read_dir(&at).unwrap().flatten() {
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                open.push(path);
                continue;
            }
            if !meta.is_file() {
                continue;
            }
            if path.starts_with(&state) {
                // What the server keeps, in whatever form, only its own
                // user reads.
                let others = meta.permissions().mode() & 0o077;
                assert_eq!(others, 0, "{} is readable by others", path.display());
                saved += 1;
            } else {
                // Outside of it, its log for one, the token stands nowhere.
                let bytes = std::fs::read(&path).unwrap_or_default();
                let token = TOKEN.as_bytes();
                let found = bytes.windows(token.len()).any(|part| part == token);
                assert!(!found, "{} holds the token", path.display());
            }
        }
    }
    assert!(saved > 0, "the server saved nothing");
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_sent_text_arrives_as_it_is_and_is_entered() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let (ganymede, id) = started(&mut bench);
    let server = &servers().0;
    let prefix = bench.prefix(&id);
    // A text that a command line or a shell would read as something else.
    let text = r#"--help 'single' "double" $HOME; ü"#;

    bench.mux.send(&ganymede, &id, text).unwrap();

    // Typed once, and once more from `cat`, which gets a line only when it
    // is entered.
    wait_until("cat to repeat the line", || {
        server.screen(&prefix).matches(text).count() == 2
    });
}

// What a session says and shows.

#[test]
#[ignore = "full check: needs the real rex"]
fn a_program_that_reports_nothing_has_an_unknown_status_and_its_screen_is_read_all_the_same() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = harness_bench();
    let (ganymede, id) = started(&mut bench);
    bench.show(&ganymede, &id, Shown::EmptyInput);

    let view = bench.mux.view(&ganymede, &id);

    assert_eq!(view.state, SessionState::Running);
    // No hook, no report: nobody says what the program does.
    assert_eq!(view.status.what, ProgramStatus::Unknown);
    assert_eq!(view.status.source, Source::Nobody);
    // rex says who is attached: this adapter's own calls, and nobody else.
    assert_eq!(view.attached.what, Attached::No);
    assert_eq!(view.attached.source, Source::Tool);
    // The screen is read by the bridge, at the moment of the view.
    assert_eq!(view.input.what, InputBox::Empty);
    assert_eq!(view.input.source, Source::Bridge);
    assert_eq!(view.input.age, Some(Duration::ZERO));
    assert_eq!(view.dialog.what, Dialog::None);
    assert_eq!(view.dialog.source, Source::Bridge);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_script_that_is_attached_to_the_session_of_rex_is_nobody_who_looks() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let (ganymede, project) = (arena("ganymede"), project());
    let uac = uac(&project);
    let server = &servers().0;
    start(&mut bench, &uac);
    let home = server.tabs_of(&project)[0].session_id.clone();
    // A script attaches itself to the session of rex and stays, as the
    // tooling of a person may. rex lists it among the clients of the
    // session, and says that it is a script.
    let _script = server.stand_in_attached(Answers::Never, &home);

    let attached = bench.mux.view(&ganymede, &uac).attached;

    // No person looks through a script, and it is rex that says so. Had
    // rex not said what the client is, nobody could tell.
    assert_eq!(attached.what, Attached::No);
    assert_eq!(attached.source, Source::Tool);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn the_screen_is_read_with_its_styling_so_dim_text_is_told_from_typed_text() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = harness_bench();
    let (ganymede, id) = started(&mut bench);
    bench.show(&ganymede, &id, Shown::Suggestion);

    let screen = bench.mux.screen(&ganymede, &id).unwrap();

    assert!(screen.styled);
    // The suggestion stands between the marks for "dim" and "as before".
    let dim = "\u{1b}[2mTry \"fix lint errors\"\u{1b}[0m";
    assert!(screen.text.contains(dim), "{:?}", screen.text);
    // The screen is as tall as the terminal, and no more.
    assert!(screen.text.lines().count() <= 24, "{:?}", screen.text);
    assert!(
        screen.text.starts_with("stand-in screen"),
        "{:?}",
        screen.text
    );
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_gap_that_a_program_left_on_its_screen_is_still_a_gap_without_the_styling() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    // A tab, a column further to the right, and a step after a colour:
    // nothing is drawn in between.
    let script = r"printf 'a\tb\n'; printf 'left\033[20Gright\n'; printf '\033[31mred\033[0m\033[5Cgap\n'; exec cat";
    let mut bench = bench(&["sh", "-c", script]);
    let (ganymede, id) = started(&mut bench);
    let drawn = |bench: &Bench| {
        let screen = bench.mux.screen(&ganymede, &id);
        screen.is_ok_and(|screen| screen.text.contains("gap"))
    };
    wait_until("the screen to be drawn", || drawn(&bench));

    let screen = bench.mux.screen(&ganymede, &id).unwrap();

    // The terminal writes such a gap down as a step of the cursor, not as
    // blanks. Whoever takes the styling away keeps the words apart.
    assert!(screen.styled);
    let plain = screen.plain();
    let lines: Vec<&str> = plain.lines().collect();
    let wanted = ["a       b", "left               right", "red     gap"];
    assert_eq!(lines[..3], wanted, "{:?}", screen.text);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn only_the_end_of_a_long_output_is_read_and_the_input_box_is_found_in_it() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    // Far more than one answer of the server holds, then an input box.
    let rule = "─".repeat(40);
    let script = format!(
        r#"i=0; while [ $i -lt 30000 ]; do echo "line $i of a long output with ünïcödé in it ──────"; i=$((i+1)); done; printf '%s\n❯ \n%s\n  ? for shortcuts\n' '{rule}' '{rule}'; exec cat"#
    );
    let mut bench = bench(&["sh", "-c", &script]);
    let (ganymede, id) = started(&mut bench);

    wait_until("the input box to be read", || {
        bench.mux.view(&ganymede, &id).input.what == InputBox::Empty
    });

    let screen = bench.mux.screen(&ganymede, &id).unwrap();
    let lines: Vec<&str> = screen.text.lines().collect();
    assert!(lines.len() <= 24, "{}", lines.len());
    // Whole lines, the last of the output among them.
    assert!(screen.text.contains("line 29999 of a long output"));
    assert!(!screen.text.contains('\u{fffd}'), "{:?}", lines[0]);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_typing_looks_only_at_the_input_box_not_at_what_changes_around_it() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = harness_bench();
    let (ganymede, id) = started(&mut bench);
    bench.show(&ganymede, &id, Shown::EmptyInput);
    let seen = bench.mux.view(&ganymede, &id).seen.unwrap();

    // The harness draws on: the line above the box counts up, as a
    // spinner or a clock does. The box stands where it stood, empty.
    bench.show(&ganymede, &id, Shown::EmptyInput);
    let typed = bench
        .mux
        .send_if_unchanged(&ganymede, &id, "You have mail.", &seen);
    assert_eq!(typed, Ok(Sent::Typed));
    wait_until("the text to arrive", || {
        bench.received(&ganymede, &id, "You have mail.")
    });

    // What was typed moved the box: the same look types nothing more.
    let again = bench
        .mux
        .send_if_unchanged(&ganymede, &id, "Once more.", &seen);
    assert_eq!(again, Ok(Sent::Changed));
    // And a suggestion in the box is not what was seen either.
    bench.show(&ganymede, &id, Shown::Suggestion);
    let other = bench
        .mux
        .send_if_unchanged(&ganymede, &id, "Once more.", &seen);
    assert_eq!(other, Ok(Sent::Changed));
    assert!(!bench.received(&ganymede, &id, "Once more."));
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_session_that_a_restart_of_the_server_took_shows_nothing_and_is_forgotten() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let dir = support::KeptDir::new("lost");
    let server = PrivateServer::start_again_in(&dir);
    let mut bench = Bench::stand_in(&server, &server, server.no_server());
    let (ganymede, id) = started(&mut bench);
    bench.report(&ganymede, &id, ProgramStatus::Working);
    bench.show(&ganymede, &id, Shown::EmptyInput);

    drop(server);
    let server = PrivateServer::start_again_in(&dir);

    // A shell sits where the program ran. What it shows is not the
    // session's, and nothing is typed into it.
    let view = bench.mux.view(&ganymede, &id);
    let gone = SessionState::Ended(Ending::Exited { code: None });
    assert_eq!(view, maykr_core::SessionView::unknown(gone));
    assert_eq!(
        bench.mux.screen(&ganymede, &id),
        Err(MuxError::NotRunning { id: id.clone() })
    );
    assert_eq!(terminals_of_the_mux(&bench, &server), 1);

    bench.mux.forget(&ganymede, &id).unwrap();

    assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Absent);
    assert_eq!(terminals_of_the_mux(&bench, &server), 0);
    // The session of rex it sat in stays, empty: no verb takes one away.
    assert_eq!(server.labels(), ["maykr"]);
    assert_eq!(server.tabs(), []);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn forgetting_an_ended_session_makes_room_on_a_server_that_is_full() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    // Every session of a Project is a window of one session of rex.
    let small = PrivateServer::start("two windows", &["--max-windows", "2"]);
    let mut bench = Bench::new(&["cat"], &small, &small, small.no_server());
    let ganymede = arena("ganymede");
    let ids: Vec<SummonId> = ["1:r:uac@maykr", "2:r:uac@maykr", "3:r:uac@maykr"]
        .iter()
        .map(|id| id.parse().unwrap())
        .collect();
    for id in &ids[..2] {
        assert_eq!(bench.mux.start(&ganymede, id, &spec(id)), Ok(Started::New));
    }
    // An ended session takes a place as a running one does.
    bench.end(&ganymede, &ids[0]);
    let full = bench.mux.start(&ganymede, &ids[2], &spec(&ids[2]));
    assert!(matches!(full, Err(MuxError::Failed { .. })), "{full:?}");

    bench.mux.forget(&ganymede, &ids[0]).unwrap();

    let third = bench.mux.start(&ganymede, &ids[2], &spec(&ids[2]));
    assert_eq!(third, Ok(Started::New));
    assert_eq!(bench.mux.list(&ganymede).unwrap().len(), 2);

    // One that was stopped takes none: there is nothing to forget first.
    bench.mux.stop(&ganymede, &ids[2]).unwrap();
    let again = bench.mux.start(&ganymede, &ids[0], &spec(&ids[0]));
    assert_eq!(again, Ok(Started::New));
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_start_that_fails_leaves_the_record_of_how_the_one_before_ended() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    // A session of rex with room for one window: the record of a session
    // that ended takes it.
    let small = PrivateServer::start("one record", &["--max-windows", "1"]);
    let mut bench = Bench::new(&["sh", "-c", "exit 3"], &small, &small, small.no_server());
    let (ganymede, id) = started(&mut bench);
    let ended = SessionState::Ended(Ending::Exited { code: Some(3) });
    wait_until("the program to end", || {
        bench.mux.state(&ganymede, &id) == ended
    });

    // The new terminal is made first, and what the one before left is
    // cleared after it. So a start the server refuses has taken nothing
    // away.
    let refused = bench.mux.start(&ganymede, &id, &spec(&id));

    assert!(
        matches!(refused, Err(MuxError::Failed { .. })),
        "{refused:?}"
    );
    assert_eq!(bench.mux.state(&ganymede, &id), ended);
    assert_eq!(small.terminals(&bench.prefix(&id)).len(), 1);
    // Once it is forgotten there is room, and the start goes through.
    bench.mux.forget(&ganymede, &id).unwrap();
    assert_eq!(
        bench.mux.start(&ganymede, &id, &spec(&id)),
        Ok(Started::New)
    );
}

// What is not maykr's.

#[test]
#[ignore = "full check: needs the real rex"]
fn a_mux_sees_and_stops_only_the_sessions_of_its_namespace() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (mut ours, mut theirs) = (bench(&["cat"]), bench(&["cat"]));
    let (ganymede, id) = started(&mut ours);
    started(&mut theirs);
    let server = &servers().0;
    // A session someone keeps by hand, under a label of their own.
    let by_hand = format!("by-hand-{}", ours.namespace);
    let kept = server.session_by_hand(&by_hand, "theirs");

    assert_eq!(ours.mux.list(&ganymede).unwrap().len(), 1);
    ours.mux.stop(&ganymede, &id).unwrap();

    assert_eq!(theirs.mux.state(&ganymede, &id), SessionState::Running);
    assert_eq!(theirs.mux.list(&ganymede).unwrap().len(), 1);
    assert_eq!(server.tabs_of(&by_hand).len(), 1);
    server.take_away(&kept);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_terminal_in_the_namespace_that_the_mux_did_not_write_stops_the_list() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let server = &servers().0;
    // A label that begins like one of the namespace and is none: without
    // its mark, with a mark and no id, with an id that is none. It might be
    // a session of maykr's that someone relabelled.
    let strays = ["notes", "0a1b2c3d/notes", "0a1b2c3d/not-an-id maykr-12"];
    for stray in strays {
        let mut bench = bench(&["cat"]);
        let (ganymede, id) = started(&mut bench);
        let stray = format!("{}@{stray}", bench.namespace);
        let session = format!("kept-{}", bench.namespace);
        let kept = server.session_by_hand(&session, &stray);
        let block = only_block(server, &kept);

        match bench.mux.list(&ganymede) {
            Err(MuxError::Failed { reason, .. }) => {
                // It is named so that a person finds the one terminal: by
                // its label and its session, and by what the server calls
                // the two. And the refusal says what ends it.
                assert!(reason.contains(&stray), "{reason}");
                assert!(reason.contains(&session), "{reason}");
                assert!(
                    reason.contains(&block) && reason.contains(&kept),
                    "{reason}"
                );
                assert!(
                    reason.contains("close it or give it another label"),
                    "{reason}"
                );
            }
            other => panic!("{stray}: {other:?}"),
        }
        // One session can still be asked about.
        assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Running);
        server.take_away(&kept);
        assert_eq!(bench.mux.list(&ganymede).map(|all| all.len()), Ok(1));
    }
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_mark_in_capital_letters_is_none_this_mux_wrote() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let (ganymede, id) = started(&mut bench);
    let server = &servers().0;
    // The mux writes its mark in small letters, and so only such a mark is
    // one of its own. A terminal that carries the same eight signs in
    // capitals, under the very id of a session, is not what an earlier
    // server left of it: a start and a forgetting close what such a server
    // left, and this one they leave alone.
    let label = format!("{}@0A1B2C3D/{id} maykr-12", bench.namespace);
    let session = format!("kept-{}", bench.namespace);
    let kept = server.session_by_hand(&session, &label);

    bench.mux.stop(&ganymede, &id).expect("a stop");
    bench.mux.forget(&ganymede, &id).expect("a forgetting");
    assert_eq!(
        bench.mux.start(&ganymede, &id, &spec(&id)),
        Ok(Started::New)
    );
    let left: Vec<String> = server
        .tabs_of(&session)
        .into_iter()
        .flat_map(|tab| tab.panes)
        .collect();
    assert_eq!(left, std::slice::from_ref(&label));
    // In the namespace and not readable: the list stops for it.
    match bench.mux.list(&ganymede) {
        Err(MuxError::Failed { reason, .. }) => assert!(reason.contains(&label), "{reason}"),
        other => panic!("{other:?}"),
    }
    server.take_away(&kept);
    assert_eq!(bench.mux.list(&ganymede).map(|all| all.len()), Ok(1));
}

// A server that is there and does not do it.

#[test]
#[ignore = "full check: needs the real rex"]
fn a_server_that_refuses_a_session_fails_the_start_and_can_still_be_reached() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    // Its directory has a space in its name: the address of the socket
    // carries it escaped. It takes one window in a session, and so one
    // session of a Project.
    let small = PrivateServer::start("one window", &["--max-windows", "1"]);
    assert!(small.dir().to_string_lossy().contains(' '));
    let mut mux = RexMux::new(&["cat"])
        .unwrap()
        .with_namespace(&support::new_namespace())
        .unwrap()
        .with_patience(Duration::from_secs(5))
        .with_arena(arena("ganymede"), small.server());
    let (ganymede, first) = (arena("ganymede"), id());
    let second: SummonId = "43:r4-assign:sentinel@maykr/maykr-13".parse().unwrap();
    assert_eq!(
        mux.start(&ganymede, &first, &spec(&first)),
        Ok(Started::New)
    );

    let refused = mux.start(&ganymede, &second, &spec(&second));

    match refused {
        Err(MuxError::Failed { arena, reason }) => {
            assert_eq!(arena, ganymede);
            assert!(reason.contains("session.new_window"), "{reason}");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(mux.state(&ganymede, &second), SessionState::Absent);
    assert_eq!(mux.state(&ganymede, &first), SessionState::Running);
    assert_eq!(mux.list(&ganymede).unwrap().len(), 1);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_private_server_ends_when_its_test_lets_go_of_it() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let server = PrivateServer::start("short", &[]);
    let dir = server.dir().to_owned();
    assert!(dir.join("s.sock").exists());
    // The check that follows must not be passed by a bench that never ran.
    let mut bench = Bench::new(&["cat"], &server, &server, server.no_server());
    let (ganymede, id) = started(&mut bench);
    assert_eq!(bench.mux().state(&ganymede, &id), SessionState::Running);
    drop(bench);

    drop(server);

    assert!(!dir.exists(), "{} is still there", dir.display());
}
