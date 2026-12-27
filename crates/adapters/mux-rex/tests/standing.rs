//! The standing HUD on a real rex server, private to this test process
//! (see `support`): the server goes and comes back, the program quits and is
//! replaced, and a person has the place already.
//!
//! `MAYKR_TEST_REX=skip` leaves these tests out, for a machine without rex.

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use maykr_core::{Mux, Timestamp};
use maykr_daemon::standing::{self, Standing, Stands};
use maykr_daemon::{Chore, Home};
use maykr_mux_rex::RexMux;
use support::{KeptDir, PrivateServer, arena, skipped, wait_until};

/// Lua: a person opens a tab in the session `hud` with a shell that runs
/// `rex.args.loop`.
const LOOP_BY_HAND: &str = r#"
local all = assert(rex.call("session.attach_all", { event_scope = "session" }))
for _, s in ipairs(all.sessions) do
  if s.label == "hud" then
    assert(rex.call("session.new_window", { session_id = s.session_id, layout = rex.layout.block{
      flavor = "com.superlogical.terminal.shell",
      label = "the old loop",
      options = {
        shell = "none",
        command = { "/bin/sh", "-c", rex.args.loop },
        exit = { on_completion = false },
      },
    } }))
  end
end
"#;

/// Lua: a person gives the terminal whose label begins with `rex.args.from`
/// the label `rex.args.to`.
const LABEL: &str = r#"
local all = assert(rex.call("session.attach_all", { event_scope = "session" }))
for _, s in ipairs(all.sessions) do
  for _, b in ipairs(assert(rex.call("session.list_blocks", { session_id = s.session_id })).blocks) do
    if b.label:sub(1, #rex.args.from) == rex.args.from then
      assert(rex.call("session.set_block_label",
        { session_id = s.session_id, block_id = b.block_id, label = rex.args.to }))
    end
  end
end
"#;

/// What a terminal is called that is a person's from now on.
const YOURS: &str = "yours now";

/// A HUD in the place of the real one: it says who it is and what it was
/// given, and goes when `q` is typed.
fn install(at: &Path, name: &str) {
    let text = format!(
        "#!/bin/sh\necho \"HUD {name}: token=${{MAYKR_TOKEN_FILE-none}} role=${{MAYKR_ROLE-none}}\"\n\
         while read -r key; do [ \"$key\" = q ] && exit 0; done\nexit 1\n"
    );
    let new = at.with_extension("new");
    fs::write(&new, text).unwrap();
    fs::set_permissions(&new, fs::Permissions::from_mode(0o755)).unwrap();
    fs::rename(&new, at).unwrap();
}

struct Desk {
    home: Home,
    program: PathBuf,
    now: u64,
}

impl Desk {
    fn new(dir: &KeptDir) -> Self {
        let at = dir.path().join("daemon");
        let var = |name: &str| match name {
            "MAYKR_CONFIG_DIR" => Some(at.join("c").display().to_string()),
            "MAYKR_STATE_DIR" => Some(at.join("s").display().to_string()),
            _ => None,
        };
        let home = Home::from_env(var).unwrap();
        fs::create_dir_all(home.state()).unwrap();
        let program = at.join("maykr-hud");
        install(&program, "one");
        Self {
            home,
            program,
            now: 0,
        }
    }

    /// A daemon that is started now, over this server.
    fn daemon(&self, server: &PrivateServer) -> Standing<RexMux> {
        self.daemon_that(server, true)
    }

    /// The same, keeping a HUD or none.
    fn daemon_that(&self, server: &PrivateServer, on: bool) -> Standing<RexMux> {
        let (mux, at) = (hud_mux(server).giving_up(YOURS), arena("ganymede"));
        Standing::new(&self.home, mux, at, self.program.clone(), on)
    }

    /// The next look of a daemon.
    fn look(&mut self, daemon: &mut Standing<RexMux>) -> Option<String> {
        self.now += 60_000;
        daemon.turn(Timestamp::from_unix_millis(self.now))
    }
}

fn mux(server: &PrivateServer, namespace: &str) -> RexMux {
    let mux = RexMux::new(&["false"]).unwrap();
    let mux = mux.with_namespace(namespace).unwrap();
    server.known_to(mux, &arena("ganymede"))
}

fn hud_mux(server: &PrivateServer) -> RexMux {
    mux(server, "maykr-hud")
}

fn prefix() -> String {
    format!("maykr-hud@/{} ", standing::id())
}

fn stands(desk: &Desk, server: &PrivateServer) -> Stands {
    standing::stands(&hud_mux(server), &arena("ganymede"), &desk.program)
}

fn shows(server: &PrivateServer, text: &str) {
    wait_until(text, || server.screen(&prefix()).contains(text));
}

#[test]
#[ignore = "full check: needs the real rex"]
fn it_is_there_again_after_a_quit_a_new_daemon_and_a_new_server_and_never_twice() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let dir = KeptDir::new("standing");
    let mut desk = Desk::new(&dir);
    let server = PrivateServer::start_again_in(&dir);
    let mut daemon = desk.daemon(&server);

    let said = desk.look(&mut daemon).expect("a start");
    assert!(said.contains("is started"), "{said}");
    shows(&server, "HUD one: token=none role=none");
    assert_eq!(server.tabs_of("hud").len(), 1);

    // `q`, and what is installed by then comes up in the same terminal.
    let first = server.terminals(&prefix());
    install(&desk.program, "two");
    let asked = Instant::now();
    server.type_line(&prefix(), "q");
    shows(&server, "HUD two: token=none role=none");
    assert!(asked.elapsed() < Duration::from_secs(2), "{asked:?}");
    assert_eq!(server.terminals(&prefix()), first);

    // The daemon's other mux does not know of it, and so clears nothing.
    let projects = mux(&server, "maykr");
    assert_eq!(projects.list(&arena("ganymede")), Ok(Vec::new()));

    // The daemon is started again.
    let mut daemon = desk.daemon(&server);
    assert_eq!(desk.look(&mut daemon), None);
    assert_eq!(server.terminals(&prefix()), first);

    // The server goes. The daemon waits, and starts none.
    drop(server);
    let said = desk.look(&mut daemon).expect("it says so");
    assert!(said.contains("is not looked after"), "{said}");
    assert_eq!(desk.look(&mut daemon), None);

    // It comes back with a shell where the HUD was.
    let server = PrivateServer::start_again_in(&dir);
    assert_eq!(stands(&desk, &server), Stands::Ended);
    let said = desk.look(&mut daemon).expect("a start");
    assert!(said.contains("is started"), "{said}");
    shows(&server, "HUD two: token=none role=none");
    assert_eq!(server.terminals(&prefix()).len(), 1);
    assert_eq!(server.tabs_of("hud").len(), 1);
    assert_eq!(desk.look(&mut daemon), None);
    assert_eq!(server.terminals(&prefix()).len(), 1);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_session_of_that_name_a_person_made_is_left_as_it_is() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let dir = KeptDir::new("standing");
    let mut desk = Desk::new(&dir);
    let server = PrivateServer::start_again_in(&dir);
    server.session_by_hand("hud", "a tab of theirs");
    let loops = format!("while :; do '{}'; sleep 1; done", desk.program.display());
    server.script(LOOP_BY_HAND, &serde_json::json!({ "loop": loops }));
    let mut daemon = desk.daemon(&server);

    let said = desk.look(&mut daemon).expect("it says so");
    assert!(said.contains("the old loop"), "{said}");
    assert_eq!(desk.look(&mut daemon), None);

    // Only the loop is in the way, not the other tab.
    let taken = stands(&desk, &server);
    assert!(
        matches!(&taken, Stands::InTheWay(others) if others.len() == 1),
        "{taken:?}"
    );
    assert_eq!(server.terminals(&prefix()), Vec::<String>::new());
    assert_eq!(server.tabs_of("hud").len(), 2);
}

/// A person gives the terminal of the HUD another name, which takes it out
/// of the daemon's sight, and closes it in the end. A tab of theirs stays.
#[test]
#[ignore = "full check: needs the real rex"]
fn one_under_another_name_is_not_doubled_and_a_tab_beside_it_keeps_none_away() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let dir = KeptDir::new("standing");
    let mut desk = Desk::new(&dir);
    let server = PrivateServer::start_again_in(&dir);
    let session = server.session_by_hand("hud", "a tab of theirs");
    // What was once a loop is none any more: its program is over.
    server.script(LOOP_BY_HAND, &serde_json::json!({ "loop": "exit 0" }));
    let mut daemon = desk.daemon(&server);
    // Each look counts as ten seconds of the ninety.
    let wait = |desk: &mut Desk, daemon: &mut Standing<RexMux>| {
        (0..12)
            .filter_map(|_| desk.look(daemon))
            .collect::<Vec<_>>()
    };
    let said = wait(&mut desk, &mut daemon);
    assert!(said.last().unwrap().contains("is started"), "{said:?}");
    shows(&server, "HUD one");
    let tabs = server.tabs_of("hud");
    assert_eq!(tabs.len(), 3);
    assert!(tabs.iter().all(|tab| tab.session_id == session));
    let front: Vec<_> = tabs.iter().filter(|tab| tab.active).collect();
    // The tab they opened last stays in front.
    assert_eq!(front[0].panes, ["the old loop"], "nobody is taken away");

    let label = serde_json::json!({ "from": "maykr-hud@", "to": "my hud" });
    server.script(LABEL, &label);
    let said = wait(&mut desk, &mut daemon);
    assert!(said.len() == 1 && said[0].contains("my hud"), "{said:?}");
    assert_eq!(server.tabs_of("hud").len(), 3);
}

/// A restart of the server leaves a shell where the HUD was. Unused it makes
/// room; with a program of a person's in it, it is theirs.
#[test]
#[ignore = "full check: needs the real rex"]
fn what_a_person_started_in_the_shell_a_restart_left_is_not_ended() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    for switched_off in [false, true] {
        let dir = KeptDir::new("standing");
        let mut desk = Desk::new(&dir);
        let server = PrivateServer::start_again_in(&dir);
        let mut daemon = desk.daemon(&server);
        desk.look(&mut daemon).expect("a start");
        drop(server);

        let server = PrivateServer::start_again_in(&dir);
        wait_until("a prompt", || !server.screen(&prefix()).trim().is_empty());
        server.type_line(&prefix(), "echo work; cat");
        wait_until("their program", || {
            server.screen(&prefix()).lines().any(|line| line == "work")
        });
        if switched_off {
            daemon = desk.daemon_that(&server, false);
        }
        desk.look(&mut daemon).expect("it says so");

        let tabs = server.tabs_of("hud");
        let theirs = tabs.iter().filter(|tab| tab.panes == [YOURS]).count();
        assert_eq!(theirs, 1, "{tabs:?}");
        let ours = server.terminals(&prefix()).len();
        assert_eq!(ours, usize::from(!switched_off));
        assert_eq!(tabs.len(), 1 + ours);
    }
}
