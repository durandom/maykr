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
