//! The Slayer logs in once per device: the token of the login is kept in
//! a file of the device, for the user alone, until `maykr logout`. A
//! session never comes near that file.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use maykr_api::{Envelope, Response, Transport, TransportError};
use maykr_cli::{Env, Output, TOKEN_ENV, TOKEN_FILE_ENV, login};
use serde_json::Value;

use super::{BIN, World, busy, mission, text};

/// A directory that plays the configuration directory of a user, and
/// goes when it is dropped.
struct Device(PathBuf);

impl Device {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("maykr-cli-login-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("a directory");
        Self(dir)
    }

    /// Where the login is kept, as the CLI works it out for this user.
    fn file(&self) -> PathBuf {
        let config = self.0.to_str().expect("a path in text").to_owned();
        let found = login::path(|name| (name == "XDG_CONFIG_HOME").then(|| config.clone()));
        found.expect("a place for the login")
    }

    /// The environment of the Slayer's shell on this device: no token.
    fn shell(&self) -> Env {
        Env::new(BIN).with_login_file(self.file())
    }

    /// The environment of a session on this device.
    fn session(&self, token: &str) -> Env {
        self.shell().with(TOKEN_ENV, token)
    }

    fn kept(&self) -> Option<String> {
        fs::read_to_string(self.file()).ok()
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path)
        .expect("it is there")
        .permissions()
        .mode()
        & 0o777
}

fn json(out: &Output) -> Value {
    serde_json::from_str(&out.stdout).unwrap_or_else(|e| panic!("{e}: {}", out.stdout))
}

fn code(out: &Output) -> String {
    text(&json(out)["error"]["code"]).to_owned()
}

/// The two steps of the proof, in an environment. Gives what the second
/// step printed.
fn log_in(w: &World, env: &Env) -> Output {
    let asked = json(&w.run_in(env, &["login", "--json"]));
    let challenge = text(&asked["challenge"]).to_owned();
    let proof = w.proof.sign(&challenge);
    w.run_in(
        env,
        &["login", "--challenge", &challenge, "--proof", &proof],
    )
}

#[test]
fn the_login_is_kept_in_a_file_of_the_device_for_the_user_alone_and_is_not_shown() {
    let m = mission();
    let device = Device::new();
    let shell = device.shell();
    // Before the login the Slayer is nobody.
    assert_eq!(code(&m.w.run_in(&shell, &["--json"])), "no_token");

    let out = log_in(&m.w, &shell);

    assert_eq!((out.code, out.stderr.as_str()), (0, ""));
    let token = device.kept().expect("the login is kept");
    let token = token.trim();
    assert_eq!(mode(&device.file()), 0o600);
    assert_eq!(mode(device.file().parent().unwrap()), 0o700);
    // What was printed names the file and does not show the token.
    assert!(!out.stdout.contains(token), "{}", out.stdout);
    let place = device.file().display().to_string();
    let expected = format!(
        "login: done, until you log out on this device\nkept_in: {place}\nhelp[1]: Run `maykr logout` to end it\n"
    );
    assert_eq!(out.stdout, expected);

    // From now on the Slayer is known on this device, with no variable set.
    let home = json(&m.w.run_in(&shell, &["--json"]));
    assert_eq!(home["actor"]["type"], "slayer", "{home}");
    // Hours and months later too.
    m.w.pass(3601);
    assert_eq!(m.w.run_in(&shell, &["list"]).code, 0);
    m.w.pass(200 * 24 * 3600);
    assert_eq!(m.w.run_in(&shell, &["list"]).code, 0);

    // With --json a login says the same: where it is kept, and no token.
    let asked = json(&m.w.run_in(&shell, &["login", "--json"]));
    let challenge = text(&asked["challenge"]).to_owned();
    let proof = m.w.proof.sign(&challenge);
    let again = [
        "login",
        "--challenge",
        &challenge,
        "--proof",
        &proof,
        "--json",
    ];
    let out = m.w.run_in(&shell, &again);
    let said = json(&out);
    assert_eq!(said["type"], "logged_in", "{said}");
    assert_eq!(said["kept_in"], place.as_str());
    let token = device.kept().expect("the login is kept");
    assert!(!out.stdout.contains(token.trim()), "{}", out.stdout);
}

#[test]
fn logout_removes_the_file_and_tells_the_daemon() {
    let m = mission();
    let device = Device::new();
    let shell = device.shell();
    log_in(&m.w, &shell);
    let token = device.kept().expect("the login is kept").trim().to_owned();

    let out = m.w.run_in(&shell, &["logout"]);

    assert_eq!(out.code, 0, "{}", out.stdout);
    assert_eq!(device.kept(), None);
    // The daemon was told: the token is dead for whoever still holds it.
    let (exit, said) = m.w.fails(Some(&token), &["list"]);
    assert_eq!((exit, said.as_str()), (1, "dead_token"));
    // And the device is nobody again.
    assert_eq!(code(&m.w.run_in(&shell, &["list", "--json"])), "no_token");
}

#[test]
fn a_second_login_on_a_device_gives_the_first_one_back() {
    let m = mission();
    let device = Device::new();
    let shell = device.shell();
    log_in(&m.w, &shell);
    let first = device.kept().expect("the login is kept").trim().to_owned();

    assert_eq!(log_in(&m.w, &shell).code, 0);

    let second = device.kept().expect("the login is kept").trim().to_owned();
    assert_ne!(second, first);
    let (_, said) = m.w.fails(Some(&first), &["list"]);
    assert_eq!(said, "dead_token");
    assert_eq!(m.w.run_in(&shell, &["list"]).code, 0);
    // Another device has a login of its own, which stays.
    let other = Device::new();
    log_in(&m.w, &other.shell());
    m.w.run_in(&shell, &["logout"]);
    assert_eq!(m.w.run_in(&other.shell(), &["list"]).code, 0);
}

#[test]
fn a_session_finds_its_token_in_the_file_it_is_named_and_nowhere_else() {
    let b = busy();
    let w = &b.m.w;
    let device = Device::new();
    log_in(w, &device.shell());
    let file = device.0.join("token");
    let write = |mode: u32| {
        fs::write(&file, format!("{}\n", b.session)).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(mode)).unwrap();
    };
    write(0o600);
    let named = file.to_str().expect("a path in text");
    let session = device.shell().with(TOKEN_FILE_ENV, named);
    let actor = |env: &Env| json(&w.run_in(env, &["--json"]))["actor"]["type"].clone();

    assert_eq!(actor(&session), "seat");
    // A token the Arena happens to have set is not the session's.
    let both = session.clone().with(TOKEN_ENV, "session-token-9999");
    assert_eq!(actor(&both), "seat");

    // A file others can read, none, or none named: the session is nobody,
    // and never the Slayer who is logged in on this device.
    write(0o644);
    assert_eq!(code(&w.run_in(&session, &["list", "--json"])), "token_file");
    fs::remove_file(&file).unwrap();
    assert_eq!(code(&w.run_in(&session, &["list", "--json"])), "token_file");
    let unnamed = device.shell().with(TOKEN_FILE_ENV, "");
    assert_eq!(code(&w.run_in(&unnamed, &["list", "--json"])), "no_token");
}

#[test]
fn in_a_session_the_cli_uses_the_token_of_the_session_and_never_the_login_of_the_device() {
    let b = busy();
    let w = &b.m.w;
    let device = Device::new();
    log_in(w, &device.shell());
    let kept = device.kept().expect("the login is kept");
    // What only the Slayer may do, and what would show who the CLI is
    // taken for.
    let slayers_own = ["project", "add", "other", "--json"];

    // With the token of the session, the session is a session.
    let out = w.run_in(&device.session(&b.session), &slayers_own);
    assert_eq!(code(&out), "not_slayer");
    let home = json(&w.run_in(&device.session(&b.session), &["--json"]));
    assert_eq!(home["actor"]["type"], "seat", "{home}");

    // With a token the daemon refuses, it is nobody: not the Slayer.
    w.ok(&b.session, &["report", "done"]);
    for (token, refusal) in [
        (b.session.as_str(), "dead_token"),
        ("session-token-9999", "unknown_token"),
        // Set to nothing: still the environment of a session.
        ("", "no_token"),
    ] {
        let env = device.session(token);
        for line in [&slayers_own[..], &["--json"], &["list", "--json"]] {
            let out = w.run_in(&env, line);
            assert_eq!(out.code, 1, "{token:?} {line:?}: {}", out.stdout);
            assert_eq!(code(&out), refusal, "{token:?} {line:?}");
        }
    }
    let projects = maykr_api::Projects::list(&w.projects).expect("the projects");
    assert_eq!(projects, std::slice::from_ref(&w.project));

    // A session's logout gives its own token back and leaves the file;
    // a login made in a session's environment is not kept on the device.
    w.run_in(&device.session("session-token-9999"), &["logout"]);
    assert_eq!(device.kept().as_deref(), Some(kept.as_str()));
    let out = log_in(w, &device.session("session-token-9999"));
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert!(out.stdout.starts_with("token: "), "{}", out.stdout);
    assert_eq!(device.kept().as_deref(), Some(kept.as_str()));
    // The Slayer's login is as it was.
    assert_eq!(w.run_in(&device.shell(), &["list"]).code, 0);
}

#[test]
fn a_login_file_that_others_can_read_is_not_used() {
    let m = mission();
    let device = Device::new();
    let shell = device.shell();
    log_in(&m.w, &shell);
    fs::set_permissions(device.file(), fs::Permissions::from_mode(0o644)).unwrap();

    let out = m.w.run_in(&shell, &["list", "--json"]);

    assert_eq!(out.code, 1);
    assert_eq!(code(&out), "login_file");
    let message = text(&json(&out)["error"]["message"]).to_owned();
    assert!(message.contains("can be read by others"), "{message}");
    assert!(out.stdout.contains("maykr logout"), "{}", out.stdout);
    // A logout takes it away, though the daemon is told by nobody.
    let out = m.w.run_in(&shell, &["logout", "--json"]);
    assert_eq!(code(&out), "no_token");
    assert_eq!(device.kept(), None);
    assert_eq!(log_in(&m.w, &shell).code, 0);
    assert_eq!(m.w.run_in(&shell, &["list"]).code, 0);
}

/// A daemon that cannot be reached.
struct Down;

impl Transport for Down {
    fn call(&mut self, _: &Envelope) -> Result<Response, TransportError> {
        Err(TransportError::Unreachable {
            reason: "nobody listens".to_owned(),
        })
    }
}

#[test]
fn logout_takes_the_login_off_the_device_even_when_the_daemon_cannot_be_told() {
    let m = mission();
    let device = Device::new();
    log_in(&m.w, &device.shell());

    let args = ["logout".to_owned()];
    let out = maykr_cli::run(&args, &device.shell(), &mut Down);

    assert_eq!(out.code, 1, "{}", out.stdout);
    assert_eq!(device.kept(), None);
    assert!(
        out.stdout.contains("the daemon was not told"),
        "{}",
        out.stdout
    );
}

#[test]
fn the_login_lies_in_the_users_configuration_directory_and_not_in_the_daemons() {
    let from = |vars: &[(&str, &str)]| {
        login::path(|name| {
            let found = vars.iter().find(|(var, _)| *var == name);
            found.map(|(_, value)| (*value).to_owned())
        })
    };
    assert_eq!(
        from(&[("HOME", "/home/slayer")]),
        Some(PathBuf::from("/home/slayer/.config/maykr-cli/slayer-token"))
    );
    let both = [
        ("HOME", "/home/slayer"),
        ("XDG_CONFIG_HOME", "/home/slayer/cfg"),
    ];
    assert_eq!(
        from(&both),
        Some(PathBuf::from("/home/slayer/cfg/maykr-cli/slayer-token"))
    );
    // A relative path is no place; without a home there is none.
    let relative = [("HOME", "/home/slayer"), ("XDG_CONFIG_HOME", "cfg")];
    assert_eq!(
        from(&relative),
        Some(PathBuf::from("/home/slayer/.config/maykr-cli/slayer-token"))
    );
    assert_eq!(from(&[]), None);
    assert_eq!(from(&[("HOME", "")]), None);
    // Not in the daemon's tree, which is kept under version control, and
    // not in a tree of vega 1.0.
    let path = from(&[("HOME", "/home/slayer")]).unwrap();
    for other in ["/home/slayer/.config/maykr", "/home/slayer/.config/vega"] {
        assert!(!path.starts_with(other), "{path:?} lies in {other}");
    }
}

#[test]
fn logout_everywhere_ends_the_logins_of_every_device_and_of_no_session() {
    let b = busy();
    let w = &b.m.w;
    let (desk, phone) = (Device::new(), Device::new());
    log_in(w, &desk.shell());
    log_in(w, &phone.shell());

    let out = w.run_in(&desk.shell(), &["logout", "--everywhere"]);

    assert_eq!(out.code, 0, "{}", out.stdout);
    assert!(out.stdout.contains("logins ended on every device"));
    assert_eq!(desk.kept(), None, "nothing is left of it here");
    let out = w.run_in(&phone.shell(), &["list", "--json"]);
    assert_eq!(code(&out), "dead_token");
    // The session works on, and could not have done it.
    w.ok(&b.session, &["list"]);
    let (_, said) = w.fails(Some(&b.session), &["logout", "--everywhere"]);
    assert_eq!(said, "not_slayer");
    let (_, said) = w.fails(Some(&b.session), &["login", "list"]);
    assert_eq!(said, "not_slayer");
}

#[test]
fn a_logout_everywhere_the_daemon_did_not_hear_keeps_the_login_to_ask_again_with() {
    let m = mission();
    let device = Device::new();
    log_in(&m.w, &device.shell());
    let kept = device.kept();
    let args = ["logout".to_owned(), "--everywhere".to_owned()];
    let out = maykr_cli::run(&args, &device.shell(), &mut Down);
    assert_eq!(out.code, 1, "{}", out.stdout);
    assert_eq!(device.kept(), kept);
    let out = m.w.run_in(&device.shell(), &["logout", "--everywhere"]);
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert_eq!(device.kept(), None);
}

#[test]
fn the_logins_are_listed_by_the_name_of_the_device_and_show_no_token() {
    let m = mission();
    let (desk, phone) = (Device::new(), Device::new());
    log_in(&m.w, &desk.shell().on_device("desk"));
    log_in(&m.w, &phone.shell().on_device("phone"));
    let out = m.w.run_in(&desk.shell(), &["login", "list"]);
    assert_eq!(out.code, 0, "{}", out.stdout);
    let row = |device: &str, this: bool| {
        out.stdout
            .lines()
            .any(|line| line.trim().starts_with(device) && line.ends_with(&format!(",{this}")))
    };
    assert!(row("desk", true) && row("phone", false), "{}", out.stdout);
    for device in [&desk, &phone] {
        let token = device.kept().expect("the login is kept");
        assert!(!out.stdout.contains(token.trim()), "{}", out.stdout);
    }
}
