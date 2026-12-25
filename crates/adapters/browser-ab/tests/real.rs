//! What the real `agent-browser` makes of the variables of a Session. It runs
//! only when asked: `MAYKR_TEST_AGENT_BROWSER=<absolute path>` names the
//! program itself, not a launcher that looks for more on the `PATH`.
//!
//! ```text
//! MAYKR_TEST_AGENT_BROWSER=/opt/maykr/bin/agent-browser \
//!     cargo test -p maykr-browser-ab --test real -- --include-ignored
//! ```
//!
//! Every case has a home of its own, so the tool neither sees nor touches a
//! browser or a login of whoever runs the tests. Of theirs it is lent the
//! browser the tool downloaded, to read; without one it takes a Chrome of the
//! system. What a case started it closes, also when it fails. One case opens
//! a window for some seconds.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use maykr_browser_ab::{IDLE_ENV, NAMESPACE_ENV, session_env};
use serde_json::Value;

const SWITCH: &str = "MAYKR_TEST_AGENT_BROWSER";

/// How long a case waits for what must happen by itself.
const PATIENCE: Duration = Duration::from_secs(60);

/// A user of an Arena with the tool and no other file.
struct User {
    tool: PathBuf,
    /// All of the case, removed at its end.
    root: PathBuf,
    home: PathBuf,
}

impl User {
    /// `None`: nobody asked for the real tool.
    fn new() -> Option<Self> {
        let Some(tool) = std::env::var_os(SWITCH).filter(|named| !named.is_empty()) else {
            maykr_testkit::not_run(&format!("{SWITCH} names no agent-browser"));
            return None;
        };
        // Not in the temporary directory: that of a Mac takes half of the
        // room a socket's path has.
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = PathBuf::from(format!("/tmp/mab-{}-{n}", std::process::id()));
        let user = Self {
            tool: tool.into(),
            home: root.clone(),
            root,
        };
        fs::create_dir_all(user.root.join("tmp")).expect("a directory");
        fs::create_dir_all(user.home.join(".agent-browser")).expect("a directory");
        let theirs = std::env::var_os("HOME").map(PathBuf::from);
        let theirs = theirs.map(|home| home.join(".agent-browser/browsers"));
        if let Some(browsers) = theirs.filter(|path| path.is_dir()) {
            let lent = user.home.join(".agent-browser/browsers");
            std::os::unix::fs::symlink(browsers, lent).expect("a link");
        }
        Some(user)
    }

    /// Who uses the tool as a Session of this summon.
    fn session(&self, summon: &str) -> Caller<'_> {
        let env = session_env(&summon.parse().expect("a summon id"));
        Caller {
            user: self,
            env: env.into(),
        }
    }

    /// Who uses it with nothing in the environment: in the tool's own
    /// directory, where everybody meets.
    fn nobody(&self) -> Caller<'_> {
        Caller {
            user: self,
            env: Vec::new(),
        }
    }
}

impl Drop for User {
    fn drop(&mut self) {
        // The lent browser is a link: the link goes, not what it names.
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Whoever calls the tool, always under the same session name and with
/// `--restore`: what is saved for that name comes back with it.
struct Caller<'u> {
    user: &'u User,
    env: Vec<(String, String)>,
}

impl Caller<'_> {
    fn run(&self, args: &[&str]) -> Output {
        let mut command = Command::new(&self.user.tool);
        command
            .env_clear()
            .env("HOME", &self.user.home)
            .env("PATH", "/usr/bin:/bin")
            .env("TMPDIR", self.user.root.join("tmp"))
            // Else it asks the makers of Chrome which one is out of date.
            .env("AGENT_BROWSER_NO_VERSION_CHECK", "1")
            .envs(self.env.iter().cloned())
            .args(["--session", "app"])
            .args(args);
        command.output().expect("the tool runs")
    }

    /// What it says to a command that must go well.
    fn ab(&self, args: &[&str]) -> String {
        let output = self.run(args);
        assert!(output.status.success(), "{args:?}: {output:?}");
        String::from_utf8(output.stdout).expect("text")
    }

    fn open(&self, page: &str) {
        self.ab(&["--restore", "open", page]);
    }

    fn sign_in(&self, who: &str) {
        self.ab(&["eval", &format!("localStorage.login = '{who}'")]);
    }

    /// Whose login the page finds.
    fn login(&self) -> String {
        let said = self.ab(&["eval", "localStorage.login ?? 'nobody'"]);
        said.trim().trim_matches('"').to_owned()
    }

    fn info(&self) -> Value {
        let said = self.ab(&["session", "info", "--json"]);
        let said: Value = serde_json::from_str(&said).expect("JSON");
        said["data"].clone()
    }

    /// Where the tool keeps the sockets of a name it changes nothing of.
    fn sockets(&self) -> PathBuf {
        let named = self.env.iter().find(|(name, _)| name == NAMESPACE_ENV);
        let names = self.user.home.join(".agent-browser/namespaces");
        names.join(&named.expect("a name").1).join("run")
    }

    /// The background program behind its browser, when one runs.
    fn program(&self) -> Option<u64> {
        self.info()["pid"].as_u64()
    }
}

impl Drop for Caller<'_> {
    fn drop(&mut self) {
        let _ = self.run(&["close", "--all"]);
    }
}

/// The address of a page on this host. A login belongs to an address.
fn page() -> String {
    let server = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = server.local_addr().expect("an address");
    thread::spawn(move || {
        for mut asked in server.incoming().flatten() {
            // A browser also opens connections it says nothing on.
            thread::spawn(move || {
                let _ = asked.read(&mut [0; 4096]);
                let _ = asked.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 4\r\n\
                      Connection: close\r\n\r\nshop",
                );
            });
        }
    });
    format!("http://{address}/")
}

/// The processes there are, each with the one that started it.
fn processes() -> Vec<(u64, u64)> {
    let listed = Command::new("ps").args(["-axo", "pid=,ppid="]).output();
    let listed = String::from_utf8(listed.expect("ps").stdout).expect("text");
    let line = |line: &str| {
        let mut numbers = line.split_whitespace().map(str::parse);
        Some((numbers.next()?.ok()?, numbers.next()?.ok()?))
    };
    listed.lines().filter_map(line).collect()
}

#[test]
#[ignore = "full check: needs the real agent-browser, and only when asked"]
fn two_sessions_with_one_session_name_share_no_browser_and_no_saved_login() {
    let Some(user) = User::new() else { return };
    let page = page();
    let one = user.session("1:r4:sentinel@shop/shop-1");
    let two = user.session("2:r4:sentinel@shop/shop-2");

    one.open(&page);
    one.sign_in("one");
    two.open(&page);
    assert_eq!(two.login(), "nobody");
    two.sign_in("two");
    assert_eq!(one.login(), "one");
    assert_ne!(one.program(), two.program());
    // The tool changed nothing of the name.
    for caller in [&one, &two] {
        let info = caller.info();
        let sockets = info["socketDir"].as_str().expect("a directory");
        assert_eq!(Path::new(sockets), caller.sockets());
    }

    // Closed, each has saved its login. To close all is to close one's own.
    two.ab(&["close", "--all"]);
    assert_eq!(two.program(), None);
    assert!(one.program().is_some());
    one.ab(&["close", "--all"]);
    two.open(&page);
    assert_eq!(two.login(), "two");
    // The same summon, started again.
    let one = user.session("1:r4:sentinel@shop/shop-1");
    one.open(&page);
    assert_eq!(one.login(), "one");
}

#[test]
#[ignore = "full check: needs the real agent-browser, and only when asked"]
fn a_session_sees_nothing_of_what_lies_where_everybody_meets() {
    let Some(user) = User::new() else { return };
    let page = page();
    let nobody = user.nobody();
    let session = user.session("1:r4:sentinel@shop/shop-1");

    nobody.open(&page);
    nobody.sign_in("everybody");
    assert_eq!(session.program(), None);
    let listed = session.ab(&["session", "list"]);
    assert!(!listed.contains("app"), "{listed}");
    session.ab(&["close", "--all"]);
    assert!(nobody.program().is_some(), "it closed another's browser");

    nobody.ab(&["close"]);
    session.open(&page);
    assert_eq!(session.login(), "nobody");
    nobody.open(&page);
    assert_eq!(nobody.login(), "everybody");
}

#[test]
#[ignore = "full check: needs the real agent-browser, and only when asked"]
fn a_browser_nobody_uses_is_gone_after_the_time_set_with_a_window_and_without() {
    let Some(user) = User::new() else { return };
    for (summon, window) in [("1:r4:uac@shop", false), ("2:r4:uac@shop", true)] {
        let mut session = user.session(summon);
        let idle = session.env.iter_mut().find(|(name, _)| name == IDLE_ENV);
        idle.expect("a time").1 = "5000".to_owned();
        let shown: &[&str] = if window { &["--headed"] } else { &[] };
        session.ab(&[shown, &["open", "about:blank"]].concat());
        let hidden = session.ab(&["eval", "navigator.userAgent.includes('Headless')"]);
        assert_eq!(hidden.trim() == "false", window, "{hidden}");
        let program = session.program().expect("it runs");
        let browsers = |all: &[(u64, u64)]| -> Vec<u64> {
            let its = all.iter().filter(|(_, by)| *by == program);
            its.map(|(pid, _)| *pid).collect()
        };
        let started = browsers(&processes());
        assert!(!started.is_empty(), "no browser runs");

        let since = Instant::now();
        let left = loop {
            let now = processes();
            let mut waited_for = started.iter().chain([&program]);
            if !waited_for.any(|pid| now.iter().any(|(held, _)| held == pid)) {
                break false;
            }
            if since.elapsed() > PATIENCE {
                break true;
            }
            thread::sleep(Duration::from_millis(250));
        };

        assert!(!left, "still there, with a window: {window}");
        assert_eq!(session.program(), None);
    }
}

#[test]
#[ignore = "full check: needs the real agent-browser, and only when asked"]
fn below_a_home_too_deep_for_a_socket_the_tool_refuses_and_cuts_nothing() {
    let Some(mut user) = User::new() else { return };
    user.home = user.root.join("d".repeat(60));
    fs::create_dir(&user.home).expect("a directory");
    let session = user.session("1:r4:sentinel@shop/shop-1");

    let refused = session.run(&["open", "about:blank"]);

    assert!(!refused.status.success(), "{refused:?}");
    let said = String::from_utf8_lossy(&refused.stderr);
    // The length is that of the whole path, the whole name in it.
    let long = session.sockets().join("app.sock").as_os_str().len();
    assert!(
        long > 103 && said.contains(&format!("{long} bytes (max 103)")),
        "{said}"
    );
    assert_eq!(session.program(), None);
    assert_eq!(
        user.nobody().program(),
        None,
        "it went where everybody meets"
    );
}
