//! The binary `maykr`, run as a process against a listener of this test on
//! a socket in a throwaway directory. Its environment is emptied first:
//! nothing of the real home is read, and nothing is written anywhere.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::thread;

use maykr_daemon::{Endpoint, Listener};
use maykr_testkit::transport_contract::echo;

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
fn maykr(args: &[&str], vars: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_maykr"));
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
    // What the build was given, or that of the workspace.
    let built_as = option_env!("MAYKR_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"));
    for flag in ["-v", "-V", "--version"] {
        let out = maykr(&[flag], &[]);
        assert!(out.status.success());
        assert_eq!(stdout(&out), format!("{built_as}\n"));
    }
    // Help needs neither.
    let out = maykr(&["--help"], &[]);
    assert!(out.status.success());
    assert!(stdout(&out).starts_with("usage: maykr <command>"));
    // Nor does a guide.
    let out = maykr(&["guide", "onboard"], &[]);
    assert!(out.status.success(), "{}", stdout(&out));
    assert!(stdout(&out).starts_with("# "), "{}", stdout(&out));
}

#[test]
fn the_token_of_the_environment_goes_to_the_daemon_the_environment_names() {
    let scratch = Scratch::new("named");
    let socket = scratch.0.join("d.sock");
    let endpoint = format!("unix:{}", socket.display());
    let server = serve(&socket, 3);
    let vars = [
        ("MAYKR_DAEMON", endpoint.as_str()),
        ("MAYKR_TOKEN", "session-token-0042"),
    ];
    let out = maykr(&["health"], &vars);
    assert!(out.status.success(), "{}", stdout(&out));
    assert_eq!(stdout(&out), "daemon: ok\nversion: session-token-0042\n");
    // A session is named the file its token is in.
    let file = scratch.0.join("token");
    fs::write(&file, "session-token-0043\n").unwrap();
    fs::set_permissions(&file, PermissionsExt::from_mode(0o600)).unwrap();
    let vars = [
        ("MAYKR_DAEMON", endpoint.as_str()),
        ("MAYKR_TOKEN_FILE", file.to_str().unwrap()),
    ];
    let out = maykr(&["health"], &vars);
    assert_eq!(stdout(&out), "daemon: ok\nversion: session-token-0043\n");
    // Without a token the daemon is sent none.
    let out = maykr(
        &["health", "--json"],
        &[("MAYKR_DAEMON", endpoint.as_str())],
    );
    assert_eq!(
        stdout(&out),
        "{\"type\":\"health\",\"version\":\"nobody\"}\n"
    );
    server.join().unwrap();
}

#[test]
fn the_hints_of_the_daemon_go_to_stderr_and_stdout_is_what_it_was() {
    let scratch = Scratch::new("hints");
    let socket = scratch.0.join("d.sock");
    let endpoint = format!("unix:{}", socket.display());
    let server = serve(&socket, 2);
    let vars = [
        ("MAYKR_DAEMON", endpoint.as_str()),
        ("MAYKR_TOKEN", "session-token-0042"),
    ];

    // The echo of the contract adds two hints to its answer to may-work.
    let out = maykr(&["may-work"], &vars);

    assert!(out.status.success(), "{}", stdout(&out));
    assert_eq!(stdout(&out), "work: allowed\n");
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    let lines: Vec<&str> = said.lines().collect();
    assert_eq!(lines.len(), 2, "{said}");
    // One line each, whatever the reason of the daemon holds.
    assert_eq!(
        lines[0],
        "hint: stop working and end the turn: a hold on \"maykr-1\" is in effect; the daemon wakes the seat when the hold is gone"
    );
    assert_eq!(lines[1], "hint: 2 mails wait: run `maykr inbox`");
    // With --json too: one line of JSON on stdout, the hints beside it.
    let out = maykr(&["may-work", "--json"], &vars);
    assert_eq!(
        stdout(&out),
        "{\"type\":\"work\",\"allowed\":true,\"why\":null}\n"
    );
    assert_eq!(String::from_utf8_lossy(&out.stderr), said);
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
    let dir = home.join(".config/maykr-cli");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("slayer-token");
    fs::write(&file, "slayer-token-0007\n").unwrap();
    fs::set_permissions(&file, PermissionsExt::from_mode(0o600)).unwrap();
    let server = serve(&socket, 3);
    let home = home.to_str().unwrap();

    // The Slayer's shell: no token in the environment, the file is used.
    let shell = [("MAYKR_DAEMON", endpoint.as_str()), ("HOME", home)];
    let out = maykr(&["health"], &shell);
    assert_eq!(stdout(&out), "daemon: ok\nversion: slayer-token-0007\n");

    // A session of the same user, with the same home: its own token.
    let session = [
        ("MAYKR_DAEMON", endpoint.as_str()),
        ("HOME", home),
        ("MAYKR_TOKEN", "session-token-0042"),
    ];
    let out = maykr(&["health"], &session);
    assert_eq!(stdout(&out), "daemon: ok\nversion: session-token-0042\n");

    // A session whose token is set to nothing is nobody, not the Slayer.
    let emptied = [
        ("MAYKR_DAEMON", endpoint.as_str()),
        ("HOME", home),
        ("MAYKR_TOKEN", ""),
    ];
    let out = maykr(&["health"], &emptied);
    assert_eq!(stdout(&out), "daemon: ok\nversion: nobody\n");
    server.join().unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "slayer-token-0007\n");
}

#[test]
fn in_a_terminal_a_seat_was_taken_in_the_token_of_the_seat_goes_before_the_login() {
    use std::os::unix::fs::PermissionsExt;

    let scratch = Scratch::new("seat");
    let socket = scratch.0.join("d.sock");
    let endpoint = format!("unix:{}", socket.display());
    let home = scratch.0.join("home");
    let dir = home.join(".config/maykr-cli");
    // The login of the device, and the token of the seat that was taken
    // by hand in the terminal `terminal:1`.
    fs::create_dir_all(dir.join("seats")).unwrap();
    let files = [
        (dir.join("slayer-token"), "slayer-token-0007\n"),
        (dir.join("seats/terminal:1"), "session-token-0077\n"),
    ];
    for (file, token) in &files {
        fs::write(file, token).unwrap();
        fs::set_permissions(file, PermissionsExt::from_mode(0o600)).unwrap();
    }
    let server = serve(&socket, 4);
    let home = home.to_str().unwrap();
    let shell = [("MAYKR_DAEMON", endpoint.as_str()), ("HOME", home)];
    let said = |more: &[(&str, &str)]| {
        let vars = [&shell[..], more].concat();
        stdout(&maykr(&["health"], &vars))
    };
    let terminal = maykr_terminal::NAME_ENV;

    // What the environment says of the terminal picks the file.
    let seat = "daemon: ok\nversion: session-token-0077\n";
    assert_eq!(said(&[(terminal, "terminal:1")]), seat);
    // Another terminal, and a shell in none, are the Slayer's.
    let slayer = "daemon: ok\nversion: slayer-token-0007\n";
    assert_eq!(said(&[(terminal, "terminal:2")]), slayer);
    assert_eq!(said(&[]), slayer);
    // A session of the daemon in that terminal has its own token.
    let session = [
        (terminal, "terminal:1"),
        ("MAYKR_TOKEN", "session-token-0042"),
    ];
    assert_eq!(said(&session), "daemon: ok\nversion: session-token-0042\n");
    server.join().unwrap();
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_take_tells_the_daemon_its_terminal_the_processes_above_it_and_the_project_of_its_checkout() {
    use maykr_api::{ApiError, Credentials, ErrorCode, Request, Response, Verb};
    use maykr_git_lab::{clean_env, git_program};

    let scratch = Scratch::new("take");
    let socket = scratch.0.join("d.sock");
    let home = scratch.0.join("home");
    // A checkout of the repository `acme/widget`.
    let checkout = scratch.0.join("checkout");
    fs::create_dir_all(&checkout).unwrap();
    let address = "git@forge.example:acme/widget.git";
    for args in [&["init", "-q"][..], &["remote", "add", "origin", address]] {
        let mut git = Command::new(git_program());
        git.args(args).env_clear().envs(clean_env(&home));
        assert!(git.current_dir(&checkout).status().unwrap().success());
    }
    // A daemon that keeps what it is asked and takes no seat.
    let listener = Listener::bind(&Endpoint::Unix(socket.clone())).expect("bind");
    let (tell, told) = std::sync::mpsc::channel();
    let server = thread::spawn(move || {
        let keep = |request: &Request, _: &Credentials| {
            tell.send(request.clone()).unwrap();
            Response::Refused(ApiError::new(ErrorCode::NoTerminal, "only asked"))
        };
        listener.serve_next(keep).expect("serve");
    });

    let mut command = Command::new(env!("CARGO_BIN_EXE_maykr"));
    command.args(["seat", "take"]).env_clear();
    command.envs(clean_env(&home));
    command.env("MAYKR_DAEMON", format!("unix:{}", socket.display()));
    command.env(maykr_terminal::NAME_ENV, "terminal:1");
    let out = command.current_dir(&checkout).output().expect("it runs");

    server.join().unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", stdout(&out));
    let asked = told.recv().unwrap();
    assert_eq!(asked.project, Some("widget".parse().unwrap()));
    let Verb::SeatTake {
        terminal: Some(claim),
    } = asked.verb
    else {
        panic!("no terminal was named: {:?}", asked.verb);
    };
    assert_eq!(claim.name, "terminal:1");
    // This test started the command: it is the process right above it.
    assert_eq!(claim.under.first(), Some(&std::process::id()));
    assert!(!home.exists(), "something was written");
}

/// The look `maykr onboard` takes is the one the daemon takes at a path
/// named in the HUD: the layout, the remotes and the old store.
#[test]
#[ignore = "full check: needs the real git"]
fn onboard_looks_at_the_checkout_it_is_run_in_and_writes_nothing() {
    use maykr_git_lab::{clean_env, git_program};

    let scratch = Scratch::new("look");
    let home = scratch.0.join("home");
    let checkout = scratch.0.join("checkout");
    fs::create_dir_all(checkout.join("src")).unwrap();
    let checkout = checkout.canonicalize().unwrap();
    let address = "git@forge.example:acme/widget.git";
    for args in [&["init", "-q"][..], &["remote", "add", "origin", address]] {
        let mut git = Command::new(git_program());
        git.args(args).env_clear().envs(clean_env(&home));
        assert!(git.current_dir(&checkout).status().unwrap().success());
    }
    // An old store that says its prefix in the id of a bead.
    fs::create_dir_all(checkout.join(".beads")).unwrap();
    fs::write(checkout.join(".beads/last-touched"), "shop-u8f\n").unwrap();

    let mut command = Command::new(env!("CARGO_BIN_EXE_maykr"));
    command.args(["onboard", "--json"]).env_clear();
    command.envs(clean_env(&home));
    let out = command
        .current_dir(checkout.join("src"))
        .output()
        .expect("it runs");

    assert_eq!(out.status.code(), Some(0), "{}", stdout(&out));
    let said: serde_json::Value = serde_json::from_str(&stdout(&out)).expect("JSON");
    // The prefix of the old store is the key, not the name of the repository.
    assert_eq!(said["project"], "shop");
    assert_eq!(said["remote"], address);
    assert_eq!(said["old_store"]["dir"], checkout.to_str().unwrap());
    let flag = format!("`--adopt-from {}`", checkout.display());
    assert!(stdout(&out).contains(&flag), "{}", stdout(&out));
    assert!(!home.exists(), "something was written");
}

/// The mux knows by that name which app the Slayer looks at.
#[test]
fn an_opening_and_a_switch_tell_the_daemon_their_terminal() {
    use maykr_api::{ApiError, Credentials, ErrorCode, Request, Response, Verb};

    let lines: [&[&str]; 2] = [&["open", "uac"], &["session", "switch", "uac@widget"]];
    for (n, line) in lines.into_iter().enumerate() {
        for terminal in [None, Some("terminal:1")] {
            // Each has a directory of its own: a listener that goes takes
            // its socket with it, and nobody waits for that.
            let scratch = Scratch::new(&format!("from-{n}-{}", terminal.is_some()));
            let socket = scratch.0.join("maykrd.sock");
            let listener = Listener::bind(&Endpoint::Unix(socket.clone())).expect("bind");
            let (tell, told) = std::sync::mpsc::channel();
            thread::spawn(move || {
                let keep = |request: &Request, _: &Credentials| {
                    tell.send(request.clone()).unwrap();
                    Response::Refused(ApiError::new(ErrorCode::NoSeat, "only asked"))
                };
                listener.serve_next(keep).expect("serve");
            });

            // Nothing here comes from git, so there is none.
            let mut command = Command::new(env!("CARGO_BIN_EXE_maykr"));
            command.args(line).current_dir(&scratch.0).env_clear();
            command.env("PATH", "/nowhere");
            command.env("HOME", scratch.0.join("home"));
            command.env("MAYKR_DAEMON", format!("unix:{}", socket.display()));
            if let Some(name) = terminal {
                command.env(maykr_terminal::NAME_ENV, name);
            }
            let out = command.output().expect("it runs");

            // It has its answer, so what it asked is there. A command that
            // asks nothing fails this test and does not hold it.
            assert!(stdout(&out).contains("only asked"), "{}", stdout(&out));
            assert_eq!(out.status.code(), Some(1), "{}", stdout(&out));
            let asked = told.try_recv().expect("a request").verb;
            let (Verb::SeatOpen { asked_from, .. } | Verb::SessionSwitch { asked_from, .. }) =
                asked
            else {
                panic!("another verb was sent for {line:?}");
            };
            assert_eq!(asked_from.as_deref(), terminal, "{line:?}");
        }
    }
}

#[test]
fn without_a_named_daemon_the_socket_of_the_daemons_home_is_asked() {
    let scratch = Scratch::new("home");
    let state = scratch.0.join("state");
    fs::create_dir_all(&state).unwrap();
    let server = serve(&state.join("maykrd.sock"), 1);
    let config = scratch.0.join("config");
    let vars = [
        ("MAYKR_STATE_DIR", state.to_str().unwrap()),
        ("MAYKR_CONFIG_DIR", config.to_str().unwrap()),
    ];
    let out = maykr(&["health"], &vars);
    assert_eq!(stdout(&out), "daemon: ok\nversion: nobody\n");
    server.join().unwrap();
    // The CLI made nothing: no configuration tree, no file beside the socket.
    assert!(!config.exists());
}

#[test]
fn a_daemon_that_is_not_there_is_exit_code_1_and_a_wrong_command_line_2() {
    let scratch = Scratch::new("gone");
    let endpoint = format!("unix:{}", scratch.0.join("none.sock").display());
    let out = maykr(&["health"], &[("MAYKR_DAEMON", endpoint.as_str())]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stdout(&out).contains("\ncode: unreachable\n"),
        "{}",
        stdout(&out)
    );
    assert_eq!(out.stderr, b"");
    // An endpoint that is none, and no home at all.
    let out = maykr(&["health"], &[("MAYKR_DAEMON", "ganymede")]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stdout(&out).contains("MAYKR_DAEMON"), "{}", stdout(&out));
    let out = maykr(&["health"], &[]);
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
        ("MAYKR_STATE_DIR", old.to_str().unwrap()),
    ];
    let out = maykr(&["health"], &vars);
    assert_eq!(out.status.code(), Some(1));
    assert!(stdout(&out).contains("vega 1.0"), "{}", stdout(&out));

    let out = maykr(&["list", "--stat", "open"], &[]);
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
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output, Stdio};
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use maykr_api::{Api, Credentials, Projects, Request, Settings, Tokens};
    use maykr_core::rule::SeatScope;
    use maykr_core::{ProjectKey, Repository, SeatAddress, SummonId, Timestamp};
    use maykr_daemon::{Endpoint, Listener};
    use maykr_engine::{Config, DEFAULT_HOLD_DEADLINE, DEFAULT_MAX_HOPS, RoleConfig};
    use maykr_git_lab::{clean_env, git_program};
    use maykr_shims::{Commits, Session, materialise, session_env};
    use maykr_testkit::{FakeForgeTokens, FakeProjects, FakeProof, FakeTokens};

    use super::{Scratch, stdout};

    /// The time of the host: git drops a credential whose time is up.
    pub(super) fn now() -> Timestamp {
        let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let millis = since.expect("a clock after 1970").as_millis();
        Timestamp::from_unix_millis(u64::try_from(millis).expect("a time that fits"))
    }

    pub(super) fn config() -> Config {
        let role = RoleConfig {
            arena: "triton".parse().unwrap(),
            scope: SeatScope::Bead,
            claims: true,
            model: Default::default(),
            tiers: None,
        };
        let coordinator = RoleConfig {
            arena: "ganymede".parse().unwrap(),
            scope: SeatScope::Project,
            claims: false,
            model: Default::default(),
            tiers: None,
        };
        Config {
            project: "maykr".parse().unwrap(),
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
            silent_after: Duration::ZERO,
            not_arrived: maykr_engine::DEFAULT_NOT_ARRIVED.to_owned(),
            new_summon: maykr_engine::DEFAULT_NEW_SUMMON.to_owned(),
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
            let project: ProjectKey = "maykr".parse().unwrap();
            projects.add(&project).unwrap();
            let seat: SeatAddress = "sentinel@maykr/maykr-1".parse().unwrap();
            let summon: SummonId = "1:r4-assign:sentinel@maykr/maykr-1".parse().unwrap();
            let session = tokens.mint_session(&seat, &summon).unwrap().token;
            let mint = FakeForgeTokens::new();
            mint.allow(&project, &"forge.example/slayer/maykr".parse().unwrap());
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

    /// The shim program. It is built beside `maykr` when the workspace is
    /// built, which is what the one check does.
    fn shim_program() -> PathBuf {
        let shim = Path::new(env!("CARGO_BIN_EXE_maykr")).with_file_name("maykr-shim");
        assert!(
            shim.is_file(),
            "{} is not there: build the whole workspace (`sh scripts/check.sh`)",
            shim.display()
        );
        shim
    }

    /// A shell command in the environment of a Session whose `maykr` is the
    /// binary of this crate and whose shims are the shim program: `git` is
    /// the shim, as an agent finds it.
    fn in_session(scratch: &Scratch, socket: &Path, token: &str, worktree: &Path) -> Command {
        let home = scratch.0.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let shims = scratch.0.join("shims");
        materialise(&shims, &shim_program()).unwrap();
        let git = git_program();
        let session = Session {
            shims,
            path: format!("{}:/usr/bin:/bin", git.parent().unwrap().display()).into(),
            worktree: worktree.to_owned(),
            maykr: env!("CARGO_BIN_EXE_maykr").into(),
            commits: Commits::By {
                name: "Widget Factory".to_owned(),
                email: "factory@example.invalid".to_owned(),
            },
        };
        let mut command = Command::new("/bin/sh");
        command.env_clear().envs(clean_env(&home));
        command.env("MAYKR_TOKEN", token);
        command.env("MAYKR_DAEMON", format!("unix:{}", socket.display()));
        command.envs(session_env(&session));
        command.current_dir(worktree);
        command
    }

    /// `git credential fill` in the environment of a Session.
    fn fill(scratch: &Scratch, socket: &Path, token: &str, path: &str) -> Output {
        let mut command = in_session(scratch, socket, token, &scratch.0);
        command.args(["-c", "git credential fill"]);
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
    #[ignore = "full check: needs the real git"]
    fn the_git_of_a_session_gets_its_token_from_the_daemon_and_only_for_its_repository() {
        let scratch = Scratch::new("forge-token");
        let socket = scratch.0.join("d.sock");
        let (session, minted) = daemon(&socket, 2);

        let own = fill(&scratch, &socket, &session, "slayer/maykr.git");
        let other = fill(&scratch, &socket, &session, "slayer/other.git");

        // A git that fails asks nobody, and the daemon goes on waiting.
        let minted = minted.recv_timeout(Duration::from_secs(30)).unwrap();
        // One token was minted, for the repository of the Project, and git
        // has it as the password of an https remote.
        let [(secret, repository)] = &minted[..] else {
            panic!("one token, got {}", minted.len());
        };
        assert_eq!(repository.to_string(), "forge.example/slayer/maykr");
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
            why.contains("is not the repository of project maykr"),
            "{why}"
        );
        // Nothing was written: no credential store, no configuration.
        let home = scratch.0.join("home");
        assert_eq!(std::fs::read_dir(home).unwrap().count(), 0);
    }

    /// A clone with a commit and a worktree of a seat in it, with a
    /// change staged there. Gives the worktree.
    fn seat_worktree(scratch: &Scratch) -> PathBuf {
        let home = scratch.0.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let main = scratch.0.join("main");
        let seat = scratch.0.join("seat");
        std::fs::create_dir_all(&main).unwrap();
        let git = |cwd: &Path, args: &[&str]| {
            let mut command = Command::new(git_program());
            command.args(args).env_clear().envs(clean_env(&home));
            let output = command.current_dir(cwd).output().expect("git runs");
            assert!(
                output.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8_lossy(&output.stdout).trim().to_owned()
        };
        git(&main, &["init", "-q", "-b", "main"]);
        std::fs::write(main.join("a.txt"), "one\n").unwrap();
        git(&main, &["add", "a.txt"]);
        git(&main, &["commit", "-q", "-m", "Begin"]);
        let there = seat.to_str().unwrap();
        git(
            &main,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "maykr/sentinel/maykr-1",
                there,
            ],
        );
        std::fs::write(seat.join("a.txt"), "the work of the seat\n").unwrap();
        git(&seat, &["add", "a.txt"]);
        seat
    }

    fn commits(scratch: &Scratch, seat: &Path) -> String {
        let home = scratch.0.join("home");
        let mut command = Command::new(git_program());
        command.args(["rev-list", "--count", "HEAD"]);
        command.env_clear().envs(clean_env(&home));
        let output = command.current_dir(seat).output().expect("git runs");
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    #[test]
    #[ignore = "full check: needs the real git"]
    fn the_git_of_a_session_without_a_brief_does_not_commit() {
        // The shim, the binary and the daemon together: the line the shim
        // reads is the line this CLI prints.
        let scratch = Scratch::new("shim-no-brief");
        let socket = scratch.0.join("d.sock");
        let seat = seat_worktree(&scratch);
        let (session, _minted) = daemon(&socket, 1);

        let mut command = in_session(&scratch, &socket, &session, &seat);
        command.args(["-c", "git commit -q -m Work"]);
        let refused = command.stdin(Stdio::null()).output().unwrap();

        assert_eq!(refused.status.code(), Some(126));
        assert_eq!(stdout(&refused), "");
        let said = String::from_utf8_lossy(&refused.stderr).into_owned();
        assert!(said.starts_with("maykr: refused: git commit: "), "{said}");
        assert!(said.contains("has no brief to work on"), "{said}");
        assert!(said.ends_with("\n  maykr brief\n"), "{said}");
        assert_eq!(commits(&scratch, &seat), "1");
    }

    #[test]
    #[ignore = "full check: needs the real git"]
    fn without_a_daemon_the_git_of_a_session_commits_and_says_so_in_one_line() {
        let scratch = Scratch::new("shim-no-daemon");
        let socket = scratch.0.join("none.sock");
        let seat = seat_worktree(&scratch);

        let mut command = in_session(&scratch, &socket, "a-token", &seat);
        command.args(["-c", "git commit -q -m Work"]);
        let made = command.stdin(Stdio::null()).output().unwrap();

        let said = String::from_utf8_lossy(&made.stderr).into_owned();
        assert_eq!(made.status.code(), Some(0), "{said}");
        assert_eq!(stdout(&made), "");
        assert_eq!(said.lines().count(), 1, "{said}");
        assert!(
            said.starts_with("maykr: the daemon was not asked ("),
            "{said}"
        );
        assert!(said.ends_with("; git runs unchecked\n"), "{said}");
        assert_eq!(commits(&scratch, &seat), "2");
    }

    #[test]
    #[ignore = "full check: needs the real git"]
    fn without_a_daemon_git_gets_nothing() {
        let scratch = Scratch::new("forge-token-gone");
        let socket = scratch.0.join("none.sock");

        let none = fill(&scratch, &socket, "a-token", "slayer/maykr.git");

        assert!(!none.status.success());
        assert!(!stdout(&none).contains("password="), "{}", stdout(&none));
    }
}

// The secrets: a pipe, the binary, the socket, the daemon, and the command
// the process becomes.

mod secrets {
    use std::fs;
    use std::io::Write;
    use std::path::Path;
    use std::process::{Child, Command, Output, Stdio};
    use std::sync::mpsc;
    use std::thread;

    use maykr_api::{Api, Credentials, Projects, Request, Settings, Tokens, Trust};
    use maykr_core::{Declared, SeatAddress, SummonId};
    use maykr_daemon::{Endpoint, Listener};
    use maykr_testkit::{FakeProjects, FakeProof, FakeSecrets, FakeTokens};

    use super::forge_token::{config, now};
    use super::{Scratch, stdout};

    /// A daemon on a socket that trusts its host, with a session of a
    /// Sentinel and two secrets for `catalog`: `books` in its Arena and
    /// `rare` in another. Neither has a value. It answers `calls` clients
    /// and then says what `books` holds. Gives the token of the session.
    fn daemon(socket: &Path, calls: usize) -> (String, thread::JoinHandle<Option<String>>) {
        let (tell, told) = mpsc::channel();
        let socket = socket.to_owned();
        let served = thread::spawn(move || {
            // The fakes are built in the daemon's thread and never leave it.
            let mut projects = FakeProjects::new(config());
            let mut tokens = FakeTokens::new();
            projects.add(&"maykr".parse().unwrap()).unwrap();
            let seat: SeatAddress = "sentinel@maykr/maykr-1".parse().unwrap();
            let summon: SummonId = "1:r4-assign:sentinel@maykr/maykr-1".parse().unwrap();
            let session = tokens.mint_session(&seat, &summon).unwrap().token;
            let secrets = FakeSecrets::new();
            for (name, role) in [("books", "sentinel"), ("rare", "uac")] {
                let arena = config().roles[&role.parse().unwrap()].arena.clone();
                secrets.declare(Declared {
                    name: name.parse().unwrap(),
                    variable: name.to_ascii_uppercase().parse().unwrap(),
                    purposes: ["catalog".parse().unwrap()].into(),
                    arenas: [arena].into(),
                });
            }
            let settings = Settings {
                trust: Trust::None,
                ..Settings::default()
            };
            let proof = FakeProof::new("the Slayer's key");
            let api = Api::new(projects, tokens, proof, settings);
            let mut api = api.with_secrets(Box::new(secrets.clone()));
            let listener = Listener::bind(&Endpoint::Unix(socket)).unwrap();
            tell.send(session).unwrap();
            for _ in 0..calls {
                let _ = listener.serve_next(|request: &Request, who: &Credentials| {
                    api.handle(request, who, now())
                });
            }
            secrets.value(&"books".parse().unwrap())
        });
        (told.recv().unwrap(), served)
    }

    /// The binary with the environment of a session, or of the Slayer's
    /// shell on the daemon's host, which needs no token. What it is to
    /// read is piped into it.
    fn maykr(socket: &Path, token: Option<&str>, args: &[&str], piped: &str) -> (u32, Output) {
        let mut command = Command::new(env!("CARGO_BIN_EXE_maykr"));
        command.args(args).env_clear();
        command.env("MAYKR_DAEMON", format!("unix:{}", socket.display()));
        command.env("PATH", "/usr/bin:/bin");
        command.env("OTHER", "of the caller");
        if let Some(token) = token {
            command.env("MAYKR_TOKEN", token);
        }
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child: Child = command.spawn().expect("the binary runs");
        let mut stdin = child.stdin.take().unwrap();
        // One that reads nothing has gone, and that is no fault here.
        let _ = stdin.write_all(piped.as_bytes());
        drop(stdin);
        (child.id(), child.wait_with_output().unwrap())
    }

    fn stderr(output: &Output) -> String {
        String::from_utf8_lossy(&output.stderr).into_owned()
    }

    const FOR: [&str; 5] = ["secret", "run", "--for", "catalog", "--"];

    #[test]
    fn a_value_goes_from_a_pipe_to_the_daemon_and_from_there_into_one_command() {
        let scratch = Scratch::new("secrets");
        let socket = scratch.0.join("d.sock");
        let (session, served) = daemon(&socket, 2);

        let (_, set) = maykr(&socket, None, &["secret", "set", "books"], "two words\n");
        let script = "printf '%s|%s|%s|' \"$BOOKS\" \"$OTHER\" $$; cat; echo said >&2; exit 7";
        let line = [&FOR[..], &["sh", "-c", script]].concat();
        let (process, ran) = maykr(&socket, Some(&session), &line, "what is piped in");

        assert!(set.status.success(), "{}", stdout(&set));
        assert!(!stdout(&set).contains("two words"), "{}", stdout(&set));
        assert_eq!(stderr(&set), "");
        // The process is the command: its input, its output, its exit code
        // and the number of the process are one.
        assert_eq!(
            stdout(&ran),
            format!("two words|of the caller|{process}|what is piped in")
        );
        assert_eq!(
            stderr(&ran),
            "maykr secret run: not for this Arena, and left out: rare\nsaid\n"
        );
        assert_eq!(ran.status.code(), Some(7));
        assert_eq!(served.join().unwrap().as_deref(), Some("two words"));
    }

    #[test]
    fn a_refusal_starts_nothing_and_leaves_stdout_empty() {
        let scratch = Scratch::new("secrets-refused");
        let socket = scratch.0.join("d.sock");
        let made = scratch.0.join("made");
        let (session, served) = daemon(&socket, 1);
        let refused = |code: &str| {
            let line = [&FOR[..], &["touch", made.to_str().unwrap()]].concat();
            let (_, refused) = maykr(&socket, Some(&session), &line, "");
            assert_eq!(refused.status.code(), Some(1));
            assert_eq!(stdout(&refused), "");
            let said = stderr(&refused);
            assert!(said.contains(&format!("\ncode: {code}\n")), "{said}");
            assert!(!made.exists());
        };
        // The secret has no value.
        refused("no_secret");
        // The daemon is gone.
        assert_eq!(served.join().unwrap(), None);
        refused("unreachable");
    }

    #[test]
    fn a_command_that_cannot_be_started_ends_as_it_does_in_a_shell() {
        let scratch = Scratch::new("secrets-start");
        let socket = scratch.0.join("d.sock");
        let plain = scratch.0.join("plain");
        fs::write(&plain, "no program\n").unwrap();
        let (session, served) = daemon(&socket, 3);
        let (_, set) = maykr(&socket, None, &["secret", "set", "books"], "v-1");
        assert!(set.status.success(), "{}", stdout(&set));

        for (program, code) in [("no-such-program", 127), (plain.to_str().unwrap(), 126)] {
            let line = [&FOR[..], &[program]].concat();
            let (_, ended) = maykr(&socket, Some(&session), &line, "");
            assert_eq!(ended.status.code(), Some(code));
            assert_eq!(stdout(&ended), "");
            let said = stderr(&ended);
            assert!(
                said.contains(&format!("maykr secret run: {program}: ")),
                "{said}"
            );
            assert!(!said.contains("v-1"), "{said}");
        }
        assert_eq!(served.join().unwrap().as_deref(), Some("v-1"));
    }

    #[test]
    fn a_value_that_did_not_come_from_a_pipe_is_not_taken() {
        let scratch = Scratch::new("secrets-pipe");
        // Nothing is asked of a daemon.
        let socket = scratch.0.join("none.sock");
        for (line, piped) in [
            (&["secret", "set", "books", "V-ON-THE-LINE"][..], "v-1"),
            (&["secret", "set", "books"], ""),
        ] {
            let (_, refused) = maykr(&socket, None, line, piped);
            assert_eq!(refused.status.code(), Some(2));
            let said = stdout(&refused);
            assert!(said.contains("comes from a pipe"), "{said}");
            assert!(!said.contains("V-ON-THE-LINE"), "{said}");
        }
    }
}

/// What the file looks like is the business of its reader. Here only that
/// the binary has the reader, and looks for an old store where it onboards.
#[test]
fn the_binary_reads_old_beads_and_knows_how_their_file_is_made() {
    let scratch = Scratch::new("adopt");
    let file = scratch.0.join("old.jsonl");
    let bead = r#"{"_type":"issue","id":"shop-1","title":"Say hello","issue_type":"task",
        "status":"open","created_at":"2026-01-02T08:00:00Z","updated_at":"2026-01-02T08:00:00Z"}"#;
    fs::write(&file, bead.replace('\n', "")).unwrap();

    let out = maykr(&["project", "adopt", "shop", file.to_str().unwrap()], &[]);
    assert!(out.status.success(), "{}", stdout(&out));
    let row = "open[1]{bead,kind,title}:\n  shop-1,task,Say hello\n";
    assert!(stdout(&out).contains(row), "{}", stdout(&out));
    let out = maykr(&["project", "adopt", "shop"], &[]);
    assert_eq!(out.status.code(), Some(2));
    let how = maykr_old_store::HOW;
    assert!(stdout(&out).contains(how), "{}", stdout(&out));

    // The answer does not come from git, so there is none.
    let onboard = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_maykr"));
        command.arg("onboard").current_dir(&scratch.0);
        command.env_clear().env("PATH", "/nowhere");
        stdout(&command.output().expect("the binary runs"))
    };
    // The top of a checkout: above it nobody looks.
    fs::create_dir(scratch.0.join(".git")).unwrap();
    let said = onboard();
    assert!(!said.contains(how), "{said}");
    fs::create_dir(scratch.0.join(".beads")).unwrap();
    let said = onboard();
    assert!(said.contains(how), "{said}");
}

/// An old store whose tool is a script of this test.
struct OldShop {
    scratch: Scratch,
}

impl OldShop {
    fn new(what: &str, does: &str) -> Self {
        let scratch = Scratch::new(what);
        for dir in ["bin", "shop", "tmp"] {
            fs::create_dir(scratch.0.join(dir)).unwrap();
        }
        let shop = Self { scratch };
        let script = format!(
            "#!/bin/sh\necho \"$*\" >> '{}'\nout=$5\n{does}\n",
            shop.at("calls").display()
        );
        // The name of the tool is the reader's to know.
        let name = maykr_old_store::HOW.split('`').nth(1).unwrap();
        let tool = shop.at("bin").join(name.split(' ').next().unwrap());
        fs::write(&tool, script).unwrap();
        fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
        shop
    }

    fn at(&self, name: &str) -> PathBuf {
        self.scratch.0.join(name)
    }

    /// The adoption from this store, as a person types it.
    fn command(&self, more: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_maykr"));
        command.args(["project", "adopt", "shop", "--from-store"]);
        command.arg(self.at("shop")).args(more).env_clear();
        command.env(
            "PATH",
            format!("{}:/usr/bin:/bin", self.at("bin").display()),
        );
        command.env("TMPDIR", self.at("tmp"));
        command
    }

    /// Whether anything is left where the file lay.
    fn is_clean(&self) -> bool {
        fs::read_dir(self.at("tmp")).unwrap().next().is_none()
    }
}

#[test]
fn the_binary_has_the_tool_on_the_path_make_the_file_and_removes_it() {
    let bead = r#"{"_type":"issue","id":"shop-1","title":"Say hello","issue_type":"task","status":"open","created_at":"2026-01-02T08:00:00Z","updated_at":"2026-01-02T08:00:00Z"}"#;
    let shop = OldShop::new("from", &format!("echo '{bead}' > \"$out\""));
    let out = shop.command(&[]).output().unwrap();
    assert!(out.status.success(), "{}", stdout(&out));
    assert!(stdout(&out).contains("shop-1,task,Say hello"));
    assert!(shop.is_clean());

    let shop = OldShop::new(
        "from-fails",
        "echo half > \"$out\"; echo 'Error: locked'; exit 1",
    );
    let out = shop.command(&["--apply"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(stdout(&out).contains("Error: locked"), "{}", stdout(&out));
    assert!(shop.is_clean());

    // In a session the tool is not even started.
    let shop = OldShop::new("from-session", "");
    let mut command = shop.command(&["--apply"]);
    let out = command.env("MAYKR_TOKEN", "of a session").output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(stdout(&out).contains("not_slayer"), "{}", stdout(&out));
    assert!(!shop.at("calls").exists());
}

/// The directory on the command line is the one that counts. The tool takes
/// a store from variables of its own, and in a worktree it asks git where the
/// main checkout is. The reader's tests know every variable.
#[test]
fn no_variable_leads_the_tool_to_another_store() {
    let names = "env | cut -d= -f1 | grep -E '^(BEADS|GIT)_' | sort | tr '\\n' ' '";
    let shop = OldShop::new("from-elsewhere", names);
    let mut command = shop.command(&[]);
    for name in ["BEADS_DIR", "BEADS_DB", "GIT_COMMON_DIR", "GIT_PAGER"] {
        command.env(name, "1");
    }
    let out = command.output().unwrap();
    let said = "the export is empty (GIT_PAGER)";
    assert!(stdout(&out).contains(said), "{}", stdout(&out));
}

/// When the watcher is ended together with the command nobody is left to
/// clean up. The next run does.
#[test]
fn what_an_ended_run_left_behind_goes_with_the_next_run() {
    let shop = OldShop::new("left-behind", "exit 1");
    let mut ended = Command::new("/usr/bin/true").spawn().unwrap();
    ended.wait().unwrap();
    let (ended, here) = (ended.id(), std::process::id());
    let tmp = shop.at("tmp");
    let left = tmp.join(format!("maykr-old-{ended}-0"));
    // Somebody is at it, it is no name of ours, and it is only a link.
    let running = tmp.join(format!("maykr-old-{here}-0"));
    let other = tmp.join("maykr-old-beads");
    for dir in [&left, &running, &other] {
        fs::create_dir(dir).unwrap();
        fs::write(dir.join("old.jsonl"), "old beads").unwrap();
    }
    let link = tmp.join(format!("maykr-old-{ended}-1"));
    std::os::unix::fs::symlink(&other, &link).unwrap();

    shop.command(&[]).output().unwrap();

    assert!(shop.at("calls").exists(), "the tool ran");
    assert!(!left.exists());
    for kept in [&running, &other, &link] {
        assert!(kept.join("old.jsonl").exists(), "{}", kept.display());
    }
    assert_eq!(fs::read_dir(&tmp).unwrap().count(), 3);
}

/// Whoever is interrupted cleans up nothing. The file goes all the same, and
/// so does the tool: also when nobody could have heard the signal.
#[test]
fn an_interrupt_while_the_tool_runs_leaves_neither_the_file_nor_the_tool() {
    for signal in ["INT", "TERM", "HUP", "KILL"] {
        // A shell has what it starts in the background ignore an interrupt,
        // and whatever that starts ignores it too.
        let line = format!("kill -s {signal} $$; echo ignored");
        let asked = Command::new("/bin/sh").args(["-c", &line]).output();
        if !asked.unwrap().stdout.is_empty() {
            maykr_testkit::not_run(&format!("SIG{signal} is ignored where this runs"));
            continue;
        }
        let does = "echo half > \"$out\"\necho $$ > \"$0.pid\"\nexec sleep 600";
        let shop = OldShop::new(&format!("interrupted-{signal}"), does);
        let mut child = shop.command(&["--apply"]).spawn().unwrap();
        let pid_file = || {
            let mut files = fs::read_dir(shop.at("bin")).unwrap().flatten();
            let file = files.find(|file| file.path().extension().is_some())?;
            let pid = fs::read_to_string(file.path()).ok()?;
            pid.trim().parse::<u32>().ok()
        };
        let mut pid = None;
        wait_until(|| {
            pid = pid_file();
            pid.is_some()
        });
        let pid = pid.expect("the tool runs").to_string();
        assert!(!shop.is_clean());

        let kill = |args: &[&str]| Command::new("/bin/kill").args(args).output().unwrap();
        kill(&["-s", signal, &child.id().to_string()]);
        assert!(!child.wait().unwrap().success());

        wait_until(|| shop.is_clean() && !kill(&["-0", &pid]).status.success());
    }
}

fn wait_until(mut holds: impl FnMut() -> bool) {
    let begun = std::time::Instant::now();
    while !holds() {
        assert!(begun.elapsed().as_secs() < 20, "it never came to hold");
        thread::sleep(std::time::Duration::from_millis(10));
    }
}
