//! Where the server keeps the environment of a session, and that the token
//! of a session is not in it.
//!
//! The server saves what it restores its terminals from in a database in
//! its state directory (`servers/<id>/snapshot/snapshot.db`, mode 0600).
//! The environment each terminal was made with is part of it. It is written
//! while the session runs, it outlives the server, and a session that is
//! destroyed leaves its row in the free pages of the file. So a token must
//! not be handed to the server at all: the launcher of the daemon hands it
//! the path of a file, which goes with the session.

mod support;

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use maykr_core::harness::{Ask, Plan};
use maykr_core::harness_config::{Applied, ConfigError, Drift, Host, Profile, Rendered, Trusted};
use maykr_core::{
    GuardCall, Harness, HarnessConfig, HarnessError, LaunchSpec, Mux, Secret, SessionState,
    Started, SummonId,
};
use maykr_daemon::{Launching, RoleSetup, Setup};
use maykr_testkit::FakeHarness;
use support::{Bench, KeptDir, PrivateServer, arena, skipped, wait_until};

/// No token of a daemon looks like it.
const TOKEN: &str = "kept-nowhere-not-a-secret";

/// Another variable of the session: it shows that the test looks where the
/// server keeps the environment.
const MARK: &str = "a-mark-in-the-environment";

/// A harness whose program says how it finds its token, and stays.
struct Shows;

const SHOWS: &str = r#"
printf 'file=%s\n' "$(cat "$MAYKR_TOKEN_FILE")"
printf 'variable=%s.\nshown\n' "$MAYKR_TOKEN"
stty -echo; exec cat"#;

impl Harness for Shows {
    fn plan(&self, ask: &Ask) -> Result<Plan, HarnessError> {
        let mut plan = FakeHarness::new().plan(ask)?;
        plan.command = ["sh", "-c", SHOWS].map(str::to_owned).to_vec();
        plan.env.insert("MARK".to_owned(), MARK.to_owned());
        Ok(plan)
    }
}

impl HarnessConfig for Shows {
    fn render(&self, ask: &Ask) -> Result<Rendered, ConfigError> {
        FakeHarness::new().render(ask)
    }

    fn drift(&self, profile: &Profile, host: &Host) -> Result<Vec<Drift>, ConfigError> {
        FakeHarness::new().drift(profile, host)
    }

    fn apply(&self, profile: &Profile, host: &Host) -> Result<Applied, ConfigError> {
        FakeHarness::new().apply(profile, host)
    }

    fn trust(&self, host: &Host, dir: &Path) -> Result<Trusted, ConfigError> {
        FakeHarness::new().trust(host, dir)
    }
}

/// The files below a directory that hold a text.
fn holding(dir: &Path, text: &str) -> Vec<PathBuf> {
    let (mut found, mut open) = (Vec::new(), vec![dir.to_owned()]);
    while let Some(at) = open.pop() {
        for entry in std::fs::read_dir(&at).into_iter().flatten().flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                open.push(path);
            } else if kind.is_file() {
                let bytes = std::fs::read(&path).unwrap_or_default();
                if bytes
                    .windows(text.len())
                    .any(|part| part == text.as_bytes())
                {
                    found.push(path);
                }
            }
        }
    }
    found
}

#[test]
#[ignore = "full check: needs the real rex"]
fn the_server_keeps_the_environment_of_a_session_for_good_and_never_its_token() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let dir = KeptDir::new("token");
    let sessions = dir.path().join("sessions");
    let kept = dir.path().join("state");
    let server = PrivateServer::start_again_in(&dir);
    let bench = Bench::new(&["false"], &server, &server, server.no_server());
    let setup = Setup {
        roles: BTreeMap::from([(
            "sentinel".parse().unwrap(),
            RoleSetup {
                prompt: "You are the test's sentinel.\n".to_owned(),
                harness: "fake".to_owned(),
                may: Vec::new(),
                asks: false,
                open: None,
                yolo_alone: Vec::new(),
                needs: Vec::new(),
                profiles: BTreeMap::from([("fake".to_owned(), Profile::default())]),
                harnesses: vec![Ok("fake".parse().unwrap())],
            },
        )]),
        sessions: sessions.clone(),
        work_dir: dir.path().to_owned(),
        host: Host {
            home: dir.path().join("home"),
        },
        guard: GuardCall {
            command: vec!["/bin/guard".to_owned()],
        },
        daemon: "unix:/no/such/daemon.sock".to_owned(),
        salt: Box::new(|| 7),
    };
    let mut launching = Launching::new(bench.mux.clone(), Shows, setup);
    let (ganymede, id) = (arena("ganymede"), "42:r4-assign:sentinel@maykr/maykr-12");
    let id: SummonId = id.parse().unwrap();
    let mut spec = LaunchSpec::for_summon(&id, &"maykr-12".parse().unwrap());
    spec.run.token = Some(Secret::new(TOKEN));

    assert_eq!(launching.start(&ganymede, &id, &spec), Ok(Started::New));

    // The program finds its token in the file, and only there.
    let prefix = bench.prefix(&id);
    wait_until("the program to show its token", || {
        server.screen(&prefix).contains("\nshown")
    });
    let screen = server.screen(&prefix);
    assert!(screen.contains(&format!("file={TOKEN}\n")), "{screen}");
    assert!(screen.contains("variable=.\n"), "{screen}");
    let files = holding(&sessions, TOKEN);
    assert_eq!(files.len(), 1, "{files:?}");
    let mode = std::fs::metadata(&files[0]).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);

    // The server saves the environment a moment later: the mark is on its
    // disk, and the token beside it is not.
    wait_until("the server to save the environment", || {
        !holding(&kept, MARK).is_empty()
    });
    assert_eq!(holding(&kept, TOKEN), Vec::<PathBuf>::new());

    // The session ends and is forgotten, and the server with it.
    server.end_input(&prefix);
    wait_until("the session to end", || {
        launching.state(&ganymede, &id) != SessionState::Running
    });
    launching.forget(&ganymede, &id).unwrap();
    assert_eq!(launching.state(&ganymede, &id), SessionState::Absent);
    drop(bench);
    drop(server);

    // The server still holds the environment, for its own user alone.
    let still = holding(&kept, MARK);
    assert!(!still.is_empty(), "the environment is kept somewhere else");
    for file in still {
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "{}", file.display());
    }
    // The token is in no file any more, the server's or the session's.
    assert_eq!(holding(dir.path(), TOKEN), Vec::<PathBuf>::new());
}
