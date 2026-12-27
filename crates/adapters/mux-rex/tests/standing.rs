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
        let (mux, at) = (hud_mux(server), arena("ganymede"));
        Standing::new(&self.home, mux, at, self.program.clone(), true)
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

fn stands(server: &PrivateServer) -> Stands {
    standing::stands(&hud_mux(server), &arena("ganymede"))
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
    assert_eq!(stands(&server), Stands::Ended);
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
    server.session_by_hand("hud", "the old loop");
    let mut daemon = desk.daemon(&server);

    let said = desk.look(&mut daemon).expect("it says so");
    assert!(said.contains("the old loop"), "{said}");
    assert_eq!(desk.look(&mut daemon), None);

    assert!(matches!(stands(&server), Stands::InTheWay(others) if others.len() == 1));
    assert_eq!(server.terminals(&prefix()), Vec::<String>::new());
    assert_eq!(server.tabs_of("hud").len(), 1);
}
