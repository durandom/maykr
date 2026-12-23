//! The binary `vega`, run as a process against a listener of this test on
//! a socket in a throwaway directory. Its environment is emptied first:
//! nothing of the real home is read, and nothing is written anywhere.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::thread;

use vega_daemon::{Endpoint, Listener};
use vega_testkit::transport_contract::echo;

/// A throwaway directory, removed when the value is dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(what: &str) -> Self {
        let name = format!("v2-cli-{what}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("a scratch directory");
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Runs the binary with nothing in its environment but `vars`.
fn vega(args: &[&str], vars: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_vega"));
    command.args(args).env_clear();
    for (name, value) in vars {
        command.env(name, value);
    }
    command.output().expect("the binary runs")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// A listener on a socket that answers `calls` clients with the echo of
/// the transport contract: health says back the token it was sent.
fn serve(socket: &Path, calls: usize) -> thread::JoinHandle<()> {
    let listener = Listener::bind(&Endpoint::Unix(socket.to_owned())).expect("bind");
    thread::spawn(move || {
        for _ in 0..calls {
            listener.serve_next(echo).expect("serve");
        }
    })
}

#[test]
fn the_version_is_answered_without_a_daemon_and_without_an_environment() {
    for flag in ["-v", "-V", "--version"] {
        let out = vega(&[flag], &[]);
        assert!(out.status.success());
        assert_eq!(stdout(&out), format!("{}\n", vega_cli::VERSION));
    }
    // Help needs neither.
    let out = vega(&["--help"], &[]);
    assert!(out.status.success());
    assert!(stdout(&out).starts_with("usage: vega <command>"));
}

#[test]
fn the_token_of_the_environment_goes_to_the_daemon_the_environment_names() {
    let scratch = Scratch::new("named");
    let socket = scratch.0.join("d.sock");
    let endpoint = format!("unix:{}", socket.display());
    let server = serve(&socket, 2);
    let vars = [
        ("VEGA2_DAEMON", endpoint.as_str()),
        ("VEGA2_TOKEN", "session-token-0042"),
    ];
    let out = vega(&["health"], &vars);
    assert!(out.status.success(), "{}", stdout(&out));
    assert_eq!(stdout(&out), "daemon: ok\nversion: session-token-0042\n");
    // Without a token the daemon is sent none.
    let out = vega(
        &["health", "--json"],
        &[("VEGA2_DAEMON", endpoint.as_str())],
    );
    assert_eq!(
        stdout(&out),
        "{\"type\":\"health\",\"version\":\"nobody\"}\n"
    );
    server.join().unwrap();
}

#[test]
fn the_login_of_the_device_is_sent_from_its_file_and_never_from_inside_a_session() {
    use std::os::unix::fs::PermissionsExt;

    let scratch = Scratch::new("login");
    let socket = scratch.0.join("d.sock");
    let endpoint = format!("unix:{}", socket.display());
    let home = scratch.0.join("home");
    // The file a login leaves in the user's configuration directory.
    let dir = home.join(".config/vega2-cli");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("slayer-token");
    fs::write(&file, "slayer-token-0007\n").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    let server = serve(&socket, 3);
    let home = home.to_str().unwrap();

    // The Slayer's shell: no token in the environment, the file is used.
    let shell = [("VEGA2_DAEMON", endpoint.as_str()), ("HOME", home)];
    let out = vega(&["health"], &shell);
    assert_eq!(stdout(&out), "daemon: ok\nversion: slayer-token-0007\n");

    // A session of the same user, with the same home: its own token.
    let session = [
        ("VEGA2_DAEMON", endpoint.as_str()),
        ("HOME", home),
        ("VEGA2_TOKEN", "session-token-0042"),
    ];
    let out = vega(&["health"], &session);
    assert_eq!(stdout(&out), "daemon: ok\nversion: session-token-0042\n");

    // A session whose token is set to nothing is nobody, not the Slayer.
    let emptied = [
        ("VEGA2_DAEMON", endpoint.as_str()),
        ("HOME", home),
        ("VEGA2_TOKEN", ""),
    ];
    let out = vega(&["health"], &emptied);
    assert_eq!(stdout(&out), "daemon: ok\nversion: nobody\n");
    server.join().unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "slayer-token-0007\n");
}

#[test]
fn without_a_named_daemon_the_socket_of_the_daemons_home_is_asked() {
    let scratch = Scratch::new("home");
    let state = scratch.0.join("state");
    fs::create_dir_all(&state).unwrap();
    let server = serve(&state.join("vegad.sock"), 1);
    let config = scratch.0.join("config");
    let vars = [
        ("VEGA2_STATE_DIR", state.to_str().unwrap()),
        ("VEGA2_CONFIG_DIR", config.to_str().unwrap()),
    ];
    let out = vega(&["health"], &vars);
    assert_eq!(stdout(&out), "daemon: ok\nversion: nobody\n");
    server.join().unwrap();
    // The CLI made nothing: no configuration tree, no file beside the socket.
    assert!(!config.exists());
}

#[test]
fn a_daemon_that_is_not_there_is_exit_code_1_and_a_wrong_command_line_2() {
    let scratch = Scratch::new("gone");
    let endpoint = format!("unix:{}", scratch.0.join("none.sock").display());
    let out = vega(&["health"], &[("VEGA2_DAEMON", endpoint.as_str())]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stdout(&out).contains("\ncode: unreachable\n"),
        "{}",
        stdout(&out)
    );
    assert_eq!(out.stderr, b"");
    // An endpoint that is none, and no home at all.
    let out = vega(&["health"], &[("VEGA2_DAEMON", "ganymede")]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stdout(&out).contains("VEGA2_DAEMON"), "{}", stdout(&out));
    let out = vega(&["health"], &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stdout(&out).contains("\ncode: unreachable\n"),
        "{}",
        stdout(&out)
    );
    // A home of vega 1.0 is never asked.
    let old = scratch.0.join(".local/state/vega");
    let vars = [
        ("HOME", scratch.0.to_str().unwrap()),
        ("VEGA2_STATE_DIR", old.to_str().unwrap()),
    ];
    let out = vega(&["health"], &vars);
    assert_eq!(out.status.code(), Some(1));
    assert!(stdout(&out).contains("vega 1.0"), "{}", stdout(&out));

    let out = vega(&["list", "--stat", "open"], &[]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stdout(&out).contains("unknown flag --stat"),
        "{}",
        stdout(&out)
    );
}

// The hand-over of a forge token: git, the binary, the socket, the daemon.

mod forge_token {
    use std::collections::BTreeMap;
    use std::io::Write;
    use std::path::Path;
    use std::process::{Command, Output, Stdio};
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use vega_api::{Api, Credentials, Projects, Request, Settings, Tokens};
    use vega_core::rule::SeatScope;
    use vega_core::{ProjectKey, Repository, SeatAddress, SummonId, Timestamp};
    use vega_daemon::{Endpoint, Listener};
    use vega_engine::{Config, DEFAULT_HOLD_DEADLINE, DEFAULT_MAX_HOPS, RoleConfig};
    use vega_git_lab::{clean_env, git_program};
    use vega_shims::{Session, materialise, session_env};
    use vega_testkit::{FakeForgeTokens, FakeProjects, FakeProof, FakeTokens};

    use super::{Scratch, stdout};

    /// The time of the host: git drops a credential whose time is up.
    fn now() -> Timestamp {
        let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let millis = since.expect("a clock after 1970").as_millis();
        Timestamp::from_unix_millis(u64::try_from(millis).expect("a time that fits"))
    }

    fn config() -> Config {
        let role = RoleConfig {
            arena: "triton".parse().unwrap(),
            scope: SeatScope::Bead,
            claims: true,
        };
        let coordinator = RoleConfig {
            arena: "ganymede".parse().unwrap(),
            scope: SeatScope::Project,
            claims: false,
        };
        Config {
            project: "vega".parse().unwrap(),
            roles: BTreeMap::from([
                ("pm".parse().unwrap(), coordinator.clone()),
                ("uac".parse().unwrap(), coordinator),
                ("sentinel".parse().unwrap(), role),
            ]),
            cap: 3,
            receipt_deadline: Duration::from_secs(60),
            lease: Duration::from_secs(3600),
            max_starts: 3,
            max_hops: DEFAULT_MAX_HOPS,
            hold_deadline: DEFAULT_HOLD_DEADLINE,
        }
    }

    /// What the mint of the daemon gave out: secrets and repositories.
    type Minted = Vec<(String, Repository)>;

    /// A daemon on a socket with a session of a Sentinel and a mint that
    /// knows the repository of the Project. It answers `calls` clients and
    /// then says what its mint gave out. Gives the token of the session.
    fn daemon(socket: &Path, calls: usize) -> (String, mpsc::Receiver<Minted>) {
        let (tell, told) = mpsc::channel();
        let (report, reported) = mpsc::channel();
        let socket = socket.to_owned();
        thread::spawn(move || {
            // The fakes are built in the daemon's thread and never leave it.
            let mut projects = FakeProjects::new(config());
            let mut tokens = FakeTokens::new();
            let project: ProjectKey = "vega".parse().unwrap();
            projects.add(&project).unwrap();
            let seat: SeatAddress = "sentinel@vega/vega-1".parse().unwrap();
            let summon: SummonId = "1:r4-assign:sentinel@vega/vega-1".parse().unwrap();
            let session = tokens.mint_session(&seat, &summon).unwrap().token;
            let mint = FakeForgeTokens::new();
            mint.allow(&project, &"forge.example/slayer/vega".parse().unwrap());
            let proof = FakeProof::new("the Slayer's key");
            let api = Api::new(projects, tokens, proof, Settings::default());
            let mut api = api.with_forge_tokens(Box::new(mint.clone()));
            let listener = Listener::bind(&Endpoint::Unix(socket)).unwrap();
            tell.send(session).unwrap();
            for _ in 0..calls {
                let _ = listener.serve_next(|request: &Request, who: &Credentials| {
                    api.handle(request, who, now())
                });
            }
            let minted = mint.minted().into_iter();
            let minted = minted.map(|(secret, repository, _)| (secret, repository));
            report.send(minted.collect()).unwrap();
        });
        (told.recv().unwrap(), reported)
    }

    /// `git credential fill` in the environment of a Session whose `vega`
    /// is the binary of this crate.
    fn fill(scratch: &Scratch, socket: &Path, token: &str, path: &str) -> Output {
        let home = scratch.0.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let shims = scratch.0.join("shims");
        materialise(&shims).unwrap();
        let git = git_program();
        let session = Session {
            shims,
            path: format!("{}:/usr/bin:/bin", git.parent().unwrap().display()).into(),
            worktree: scratch.0.clone(),
            vega: env!("CARGO_BIN_EXE_vega").into(),
        };
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "git credential fill"]);
        command.env_clear().envs(clean_env(&home));
        command.env("VEGA2_TOKEN", token);
        command.env("VEGA2_DAEMON", format!("unix:{}", socket.display()));
        command.envs(session_env(&session));
        command.current_dir(&scratch.0);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().expect("git runs");
        let asked = format!("protocol=https\nhost=forge.example\npath={path}\n\n");
        child
            .stdin
            .take()
            .unwrap()
            .write_all(asked.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    #[test]
    fn the_git_of_a_session_gets_its_token_from_the_daemon_and_only_for_its_repository() {
        let scratch = Scratch::new("forge-token");
        let socket = scratch.0.join("d.sock");
        let (session, minted) = daemon(&socket, 2);

        let own = fill(&scratch, &socket, &session, "slayer/vega.git");
        let other = fill(&scratch, &socket, &session, "slayer/other.git");

        let minted = minted.recv().unwrap();
        // One token was minted, for the repository of the Project, and git
        // has it as the password of an https remote.
        let [(secret, repository)] = &minted[..] else {
            panic!("one token, got {}", minted.len());
        };
        assert_eq!(repository.to_string(), "forge.example/slayer/vega");
        assert!(
            own.status.success(),
            "{}",
            String::from_utf8_lossy(&own.stderr)
        );
        let said = stdout(&own);
        assert!(said.contains(&format!("password={secret}\n")), "{said}");
        assert!(said.contains("password_expiry_utc="), "{said}");
        // For another repository git gets nothing and gives up.
        assert!(!other.status.success());
        assert!(!stdout(&other).contains("password="), "{}", stdout(&other));
        let why = String::from_utf8_lossy(&other.stderr);
        assert!(
            why.contains("is not the repository of project vega"),
            "{why}"
        );
        // Nothing was written: no credential store, no configuration.
        let home = scratch.0.join("home");
        assert_eq!(std::fs::read_dir(home).unwrap().count(), 0);
    }

    #[test]
    fn without_a_daemon_git_gets_nothing() {
        let scratch = Scratch::new("forge-token-gone");
        let socket = scratch.0.join("none.sock");

        let none = fill(&scratch, &socket, "a-token", "slayer/vega.git");

        assert!(!none.status.success());
        assert!(!stdout(&none).contains("password="), "{}", stdout(&none));
    }
}
