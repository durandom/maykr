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
use maykr_core::{Attached, Changed, Dialog, InputBox, ProgramStatus, Sent, Source};
use maykr_mux_rex::RexMux;
use maykr_testkit::mux_contract::{MuxBench, Shown};
use support::{Bench, PrivateServer, arena, skipped, wait_until};

/// The two servers all tests of this process share. Each test has a
/// namespace of its own on them. They take any number of sessions.
fn servers() -> &'static (PrivateServer, PrivateServer) {
    static SERVERS: OnceLock<(PrivateServer, PrivateServer)> = OnceLock::new();
    SERVERS.get_or_init(|| {
        let unlimited = ["--max-sessions", "0"];
        (
            PrivateServer::start("a", &unlimited),
            PrivateServer::start("b", &unlimited),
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

/// How many sessions of the server the bench has under an id.
fn records(bench: &Bench, id: &SummonId) -> usize {
    let prefix = bench.prefix(id);
    let labels = servers().0.labels();
    labels
        .iter()
        .filter(|label| label.starts_with(&prefix))
        .count()
}

/// Lua: how many terminals that the mux made are on the server, in whatever
/// session and under whatever label of it. Their own label starts with
/// `rex.args.marks`.
const TERMINALS_OF_THE_MUX: &str = r#"
local count = 0
for _, s in ipairs(assert(rex.call("session.list")).sessions or {}) do
  -- One of another test can go while this looks.
  rex.call("session.attach", { session_id = s.session_id })
  local there = rex.call("session.list_blocks", { session_id = s.session_id }) or {}
  for _, b in ipairs(there.blocks or {}) do
    if b.label:sub(1, #rex.args.marks) == rex.args.marks then count = count + 1 end
  end
end
return count
"#;

/// How many terminals that the bench's mux made are on a server. One in
/// which a program still runs is among them, wherever it is.
fn terminals_of_the_mux(bench: &Bench, server: &PrivateServer) -> u64 {
    let marks = serde_json::json!({ "marks": format!("{} ", bench.namespace) });
    let count = server.script(TERMINALS_OF_THE_MUX, &marks);
    count.as_u64().expect("a number")
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_stopped_session_leaves_nothing_on_the_server() {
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

/// Lua: closes the terminal the mux made in every session whose label starts
/// with `rex.args.prefix`, as a person at a rex client can. The session of
/// rex stays, empty.
const CLOSE_THE_TERMINAL: &str = r#"
local marks = rex.args.prefix:match("^([^/]*)/") .. " "
for _, s in ipairs(assert(rex.call("session.list")).sessions or {}) do
  if s.label:sub(1, #rex.args.prefix) == rex.args.prefix then
    assert(rex.call("session.attach", { session_id = s.session_id }))
    local blocks = assert(rex.call("session.list_blocks", { session_id = s.session_id }))
    for _, b in ipairs(blocks.blocks or {}) do
      if b.label:sub(1, #marks) == marks then
        assert(rex.call("block.close", { session_id = s.session_id, block_id = b.block_id }))
      end
    end
  end
end
"#;

#[test]
#[ignore = "full check: needs the real rex"]
fn a_session_whose_terminal_someone_closed_is_absent_and_what_is_left_of_it_goes() {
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
        let prefix = serde_json::json!({ "prefix": bench.prefix(id) });
        servers().0.script(CLOSE_THE_TERMINAL, &prefix);
        // rex still has the session the terminal was in. A stop that is cut
        // off after the terminal is closed leaves the same.
        assert_eq!(records(&bench, id), 1);
        assert_eq!(bench.mux.state(&ganymede, id), SessionState::Absent);
        assert_eq!(bench.mux.view(&ganymede, id).state, SessionState::Absent);
        let none = MuxError::NotRunning { id: id.clone() };
        assert_eq!(bench.mux.screen(&ganymede, id), Err(none.clone()));
        assert_eq!(bench.mux.send(&ganymede, id, "Anyone?"), Err(none));
    }
    assert_eq!(bench.mux.list(&ganymede), Ok(Vec::new()));

    // Whatever is asked for under the id next takes it away.
    bench.mux.stop(&ganymede, &ids[0]).unwrap();
    assert_eq!(records(&bench, &ids[0]), 0);
    bench.mux.forget(&ganymede, &ids[1]).unwrap();
    assert_eq!(records(&bench, &ids[1]), 0);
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
    let prefix = serde_json::json!({ "prefix": bench.prefix(&id) });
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
        // As a stop leaves it that is cut off after its first step.
        servers().0.script(CLOSE_THE_TERMINAL, &prefix);
        assert_eq!(records(&bench, &id), 1);
        assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Absent);

        ask(&mut bench, &ganymede, &id);

        assert_eq!(records(&bench, &id), left, "verb {at}");
        assert!(bench.beside_is_open(), "verb {at}");
    }
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_session_that_a_restart_of_the_server_took_has_ended_though_a_shell_runs_in_its_place() {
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
    assert_eq!(server.labels().len(), 2, "{:?}", server.labels());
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

    // A new start clears the shell away with the session it sat in.
    assert_eq!(
        bench.mux.start(&ganymede, ran, &spec(ran)),
        Ok(Started::New)
    );
    assert_eq!(bench.mux.state(&ganymede, ran), SessionState::Running);
    assert_eq!(server.labels().len(), 2);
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
    std::fs::write(&asks, script).unwrap();
    let mut executable = std::fs::metadata(&asks).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut executable, 0o755);
    std::fs::set_permissions(&asks, executable).unwrap();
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

    // The session of rex stays, for the terminals in it. It loses the label:
    // nothing is found under the id that is not the session. The terminal of
    // the program is closed all the same: it does not run on unseen.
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

/// Lua: makes another session like the one whose label starts with
/// `rex.args.prefix`: with its label, and with a terminal that has the label
/// of its terminal and runs `rex.args.command`, or `cat`.
const THE_SAME_ONCE_MORE: &str = r#"
local marks = rex.args.prefix:match("^([^/]*)/") .. " "
for _, s in ipairs(assert(rex.call("session.list")).sessions or {}) do
  if s.label:sub(1, #rex.args.prefix) == rex.args.prefix then
    return assert(rex.call("session.create", {
      label = s.label,
      initial_windows = { {
        window_label = "w",
        layout = rex.layout.block{
          flavor = "com.superlogical.terminal.shell",
          label = marks .. assert(rex.call("server.status")).instance_id,
          options = {
            shell = "none", login = false, command = rex.args.command or { "cat" },
            exit = { on_completion = false },
          },
        },
      } },
    }))
  end
end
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
    let prefix = serde_json::json!({ "prefix": bench.prefix(&id) });
    servers().0.script(THE_SAME_ONCE_MORE, &prefix);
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
        let like = serde_json::json!({ "prefix": prefix, "command": [later] });
        here.script(THE_SAME_ONCE_MORE, &like);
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
    let prefix = serde_json::json!({ "prefix": bench.prefix(&id) });
    let two_that_ended = |bench: &mut Bench| {
        started(bench);
        servers().0.script(THE_SAME_ONCE_MORE, &prefix);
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
    // The session that runs and two of the person's.
    let theirs = |label: &&String| !label.starts_with(&bench.namespace);
    let labels = server.labels();
    assert_eq!(labels.len(), 3, "{labels:?}");
    assert_eq!(labels.iter().filter(theirs).count(), 2, "{labels:?}");
    assert_eq!(terminals_of_the_mux(&bench, &server), 1);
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
    // The label is the whole record: namespace, id and bead.
    let label = format!("{prefix}maykr-12");
    assert!(server.labels().contains(&label), "{:?}", server.labels());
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
        opened: false,
        model: None,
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
    // The token is in no label, and the list gives none back.
    assert!(server.labels().iter().all(|label| !label.contains(TOKEN)));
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
    assert_eq!(server.labels().len(), 1);

    bench.mux.forget(&ganymede, &id).unwrap();

    assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Absent);
    assert!(server.labels().is_empty(), "{:?}", server.labels());
}

#[test]
#[ignore = "full check: needs the real rex"]
fn forgetting_an_ended_session_makes_room_on_a_server_that_is_full() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let small = PrivateServer::start("two sessions", &["--max-sessions", "2"]);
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
fn a_following_tells_nothing_of_what_a_stopped_session_left_to_a_person() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let server = PrivateServer::start("beside", &[]);
    let mut bench = Bench::new(&["cat"], &server, &server, server.no_server());
    let (ganymede, id) = started(&mut bench);
    bench.open_beside(&ganymede, &id);
    let mut following = bench.mux.follow(&ganymede).unwrap();
    // What is told up to `last`, or for ten seconds when that never comes.
    let mut told_until = |last: Changed| {
        let mut told = Vec::new();
        while told.last() != Some(&last) {
            let Some(change) = following.next(Duration::from_secs(10)).unwrap() else {
                break;
            };
            assert_eq!(change.id, id);
            told.push(change.what);
        }
        told
    };

    let of_a_stop = [Changed::Ended, Changed::Forgotten];

    bench.mux.stop(&ganymede, &id).unwrap();
    assert_eq!(told_until(Changed::Forgotten), of_a_stop);
    started(&mut bench);
    assert_eq!(told_until(Changed::Started), [Changed::Started]);
    // They close their terminals while the new session runs. What is told
    // next is what becomes of that one, and nothing before it.
    bench.close_beside();
    assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Running);
    bench.mux.stop(&ganymede, &id).unwrap();
    assert_eq!(told_until(Changed::Forgotten), of_a_stop);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_following_ends_when_its_server_goes_away() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let server = PrivateServer::start("followed", &[]);
    let mut bench = Bench::stand_in(&server, &server, server.no_server());
    let (ganymede, id) = started(&mut bench);
    let mut following = bench.mux.follow(&ganymede).unwrap();
    bench.report(&ganymede, &id, ProgramStatus::Idle);
    let mut told = Vec::new();
    wait_until("the report to be told", || {
        let next = following.next(Duration::from_millis(200));
        told.extend(next.unwrap());
        told.iter().any(|change| change.what == Changed::Status)
    });
    // The bench looked at the session many times to see the report
    // arrive. None of those looks was somebody looking.
    assert!(
        told.iter().all(|change| change.what != Changed::Clients),
        "{told:?}"
    );
    drop(bench);

    drop(server);

    let asked = std::time::Instant::now();
    let over = loop {
        match following.next(Duration::from_millis(200)) {
            Ok(_) if asked.elapsed() < Duration::from_secs(10) => {}
            other => break other,
        }
    };
    assert!(
        matches!(over, Err(MuxError::Unreachable { .. })),
        "{over:?}"
    );
    // Over stays over.
    let again = following.next(Duration::from_millis(10));
    assert!(matches!(again, Err(MuxError::Unreachable { .. })));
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
    let made = server.tool(&["new", &by_hand, "--shell=none", "--", "cat"], None);
    assert!(made.status.success());

    assert_eq!(ours.mux.list(&ganymede).unwrap().len(), 1);
    ours.mux.stop(&ganymede, &id).unwrap();

    assert_eq!(theirs.mux.state(&ganymede, &id), SessionState::Running);
    assert_eq!(theirs.mux.list(&ganymede).unwrap().len(), 1);
    assert!(server.labels().contains(&by_hand));
    server.destroy(&by_hand);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_session_in_the_namespace_that_the_mux_did_not_write_stops_the_list() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = bench(&["cat"]);
    let (ganymede, id) = started(&mut bench);
    let server = &servers().0;
    let stray = format!("{}/notes", bench.namespace);
    let made = server.tool(&["new", &stray, "--shell=none", "--", "cat"], None);
    assert!(made.status.success());

    match bench.mux.list(&ganymede) {
        Err(MuxError::Failed { reason, .. }) => assert!(reason.contains(&stray), "{reason}"),
        other => panic!("{other:?}"),
    }
    // One session can still be asked about.
    assert_eq!(bench.mux.state(&ganymede, &id), SessionState::Running);
}

// A server that is there and does not do it.

#[test]
#[ignore = "full check: needs the real rex"]
fn a_server_that_refuses_a_session_fails_the_start_and_can_still_be_reached() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    // Its directory has a space in its name: the address of the socket
    // carries it escaped.
    let small = PrivateServer::start("one session", &["--max-sessions", "1"]);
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
            assert!(reason.contains("session.create"), "{reason}");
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
