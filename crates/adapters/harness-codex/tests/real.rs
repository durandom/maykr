//! Two tests against the real `codex` program. They are not part of the
//! check: they run only when `MAYKR_TEST_CODEX=1` says so, because each
//! starts a model session and spends a little of the user's subscription
//! (one short first message, the model of the lowest tier, one command).
//! Only the part that plays the daemon runs in the check too.
//!
//! ```text
//! MAYKR_TEST_CODEX=1 cargo test -p maykr-harness-codex --test real -- --nocapture --test-threads=1
//! ```
//!
//! What they show that no fake can: that the installed program, started as
//! the plan says in a terminal of the mux, stops at no question, acts on
//! its first message, finds `maykr` on its path, hands it the variables of the
//! session, lets it reach a socket out of the sandbox, keeps a role that only
//! reads from writing, and tells the mux its status by itself.
//!
//! The mux is the real adapter on a server of each test alone: its own
//! socket and state in a throwaway directory. The shared server of the
//! account is never named.
//!
//! The home is the real one, since the login is there. The tests read
//! nothing of it and write nothing there: what is written is what the
//! program writes for itself, its transcript and its bookkeeping. They work
//! in a throwaway directory outside every repository, and about such a one
//! the program asks no question. So it is not shown here that the entry the
//! daemon writes is what keeps it from asking about a repository.
//!
//! `MAYKR_TEST_CODEX_BIN` names the program when it is not the `codex` on
//! the `PATH`.

mod support;

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use maykr_core::guard::GuardCall;
use maykr_core::harness::{Ask, Conversation, May};
use maykr_core::harness_config::Profile;
use maykr_core::{
    ArenaName, Harness, LaunchSpec, Mux, ProgramStatus, SessionState, SessionView, Source, Started,
    SummonId, env,
};
use maykr_harness_codex::{CodexHarness, PROFILE};
use maykr_mux_rex::{RexMux, Server};
use support::Scratch;

/// The variable that switches the tests on.
const SWITCH: &str = "MAYKR_TEST_CODEX";

/// The variable that names the program.
const PROGRAM: &str = "MAYKR_TEST_CODEX_BIN";

/// What the program shows, for as long as it runs, when nothing checks it.
const SIGN: &str = "YOLO mode";

/// Words of the questions the program can ask before the first message: about
/// the directory, the hooks, a new version, a newer model, the login, and a
/// session that nothing checks.
const QUESTIONS: &[&str] = &[
    "Trust this folder?",
    "Hooks need review",
    "Skip until next version",
    "Use existing model",
    "Sign in with",
    "Enable full access?",
];

/// How it begins a warning. Whoever runs the tests is shown each one: it may
/// be about something else, a limit of the account for one.
const WARNING: &str = "⚠";

/// The `codex` the tests run: the one named, or the first on the `PATH`.
fn program() -> PathBuf {
    if let Some(named) = std::env::var_os(PROGRAM) {
        return PathBuf::from(named);
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let found = std::env::split_paths(&path)
        .map(|dir| dir.join("codex"))
        .find(|candidate| candidate.is_file());
    found.unwrap_or_else(|| panic!("no codex on the PATH: set {PROGRAM}"))
}

/// Plays the daemon: it writes down what the CLI asks.
struct Daemon {
    socket: PathBuf,
    asked: Arc<Mutex<Vec<String>>>,
}

/// Where the token of the session would lie. The name of the variable has a
/// word in it that a user may have told the program to keep back.
const TOKEN: &str = "/no/such/token";

/// These calls of the CLI, as the daemon hears them from a session that has
/// its variables.
fn said_by(calls: &[&str]) -> Vec<String> {
    calls.iter().map(|call| format!("{call} {TOKEN}")).collect()
}

/// What the stand-in for the CLI talks with. Every Mac has it.
const TALKS: &str = "/usr/bin/nc";

impl Daemon {
    fn listen(dir: &Path) -> Self {
        let socket = dir.join("d.sock");
        let listener = UnixListener::bind(&socket).expect("a socket");
        let asked: Arc<Mutex<Vec<String>>> = Arc::default();
        let heard = asked.clone();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut line = String::new();
                if BufReader::new(&stream).read_line(&mut line).is_ok() {
                    heard.lock().unwrap().push(line.trim_end().to_owned());
                    let _ = stream.write_all(b"noted\n");
                }
            }
        });
        Self { socket, asked }
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }

    /// Puts a `maykr` there that asks this daemon. It says as well where the
    /// token of its session lies: the real one has to know.
    fn cli(&self, bin: &Path) -> PathBuf {
        let maykr = bin.join("maykr");
        let socket = self.socket.display();
        let token = env::TOKEN_FILE;
        let words = format!("printf '%s\\n' \"$* ${token}\"");
        let script = format!("#!/bin/sh\n{words} | {TALKS} -U '{socket}'\n");
        std::fs::write(&maykr, script).expect("a script");
        std::fs::set_permissions(&maykr, PermissionsExt::from_mode(0o755)).expect("a mode");
        maykr
    }
}

/// The part that needs no program: so that it works is tried in every check.
#[test]
fn the_stand_in_for_the_cli_reaches_the_one_for_the_daemon() {
    if !Path::new(TALKS).exists() {
        return;
    }
    let scratch = Scratch::new("cli");
    let daemon = Daemon::listen(&scratch.0);
    let maykr = daemon.cli(&scratch.dir("bin"));

    let mut maykr = Command::new(maykr);
    let said = maykr.args(["wrote", "0"]).env(env::TOKEN_FILE, TOKEN);
    let said = said.output().unwrap();

    assert_eq!(String::from_utf8_lossy(&said.stdout), "noted\n");
    assert_eq!(daemon.asked(), said_by(&["wrote 0"]));
}

/// A mux server of one test alone, as the tests of the mux adapter start
/// theirs: a shell keeps it and ends it when this process is gone.
struct PrivateServer {
    dir: PathBuf,
    address: String,
    server: Server,
    keeper: Child,
    alive: Option<ChildStdin>,
}

const KEEPER: &str = r#"
dir=$1; listen=$2; shift 2
rex server run --listen "$listen" --state-dir "$dir/state" \
    --config "$dir/init.lua" --restore=false >>"$dir/server.log" 2>&1 &
server=$!
cat >/dev/null
kill "$server" 2>/dev/null
wait "$server" 2>/dev/null
"#;

impl PrivateServer {
    fn start(dir: PathBuf) -> Self {
        for sub in ["home", "state"] {
            std::fs::create_dir_all(dir.join(sub)).expect("a directory for the server");
        }
        std::fs::write(dir.join("init.lua"), "").expect("an empty config");
        let server = Server::socket(dir.join("s.sock")).expect("an absolute socket path");
        let address = server.address().expect("a socket has an address");
        let mut keeper = Command::new("sh");
        keeper
            .args(["-c", KEEPER, "keeper"])
            .arg(&dir)
            .arg(&address)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", dir.join("home"))
            .env("REX_AUTOSTART", "0")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut keeper = keeper.spawn().expect("sh");
        let alive = keeper.stdin.take();
        let started = Self {
            dir,
            address,
            server,
            keeper,
            alive,
        };
        let asked = Instant::now();
        while !started.is_up() {
            let log = std::fs::read_to_string(started.dir.join("server.log")).unwrap_or_default();
            assert!(
                asked.elapsed() < Duration::from_secs(20),
                "no mux server: {log}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        started
    }

    /// Asks this server, and only this one.
    fn is_up(&self) -> bool {
        let mut command = Command::new("rex");
        for (name, _) in std::env::vars_os() {
            if name.as_encoded_bytes().starts_with(b"REX_") {
                command.env_remove(name);
            }
        }
        command
            .env("REX_AUTOSTART", "0")
            .args(["-S", &self.address, "--autostart=false", "--timeout", "10s"])
            .args(["server", "status", "--json"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
            .status()
            .expect("the mux tool is installed")
            .success()
    }
}

impl Drop for PrivateServer {
    fn drop(&mut self) {
        // Closing its input tells the keeper to end the server.
        drop(self.alive.take());
        let _ = self.keeper.wait();
    }
}

/// What became of one session.
struct Done {
    /// What its CLI asked the daemon, in order.
    asked: Vec<String>,
    /// Every screen it had, one after the other: what stands at the top at
    /// first moves out of sight.
    screens: String,
    /// What the mux knew in the end.
    view: SessionView,
    /// Whether it wrote a file into the directory it worked in.
    wrote: bool,
}

/// Runs the one command of the test in a session of the real program, as a
/// role that may do this. `None`: the tests are not switched on.
fn session(may: &[May], yolo: bool) -> Option<Done> {
    if std::env::var(SWITCH).as_deref() != Ok("1") {
        eprintln!("not run: set {SWITCH}=1 to start a real model session");
        return None;
    }
    let scratch = Scratch::new("real");
    let daemon = Daemon::listen(&scratch.0);
    let (bin, work) = (scratch.dir("bin"), scratch.dir("work"));
    daemon.cli(&bin);
    let harness = CodexHarness {
        program: program(),
        path: vec![bin, "/usr/bin".into(), "/bin".into()],
    };
    let profile = Profile::parse(PROFILE).expect("the shipped profile");
    let models = profile.models().expect("every tier").expect("models");
    let summon: SummonId = "42:r4-assign:sentinel@maykr/maykr-12"
        .parse()
        .expect("a summon id");
    let ask = Ask {
        role: summon.seat().role.clone(),
        seat: summon.seat().clone(),
        bead: "maykr-12".parse().expect("a bead id"),
        brief: summon.clone(),
        prompt: "This is a test of a start. Do exactly what you are asked, once.".to_owned(),
        // One command, so that the second call says what became of the
        // write, whether the model tells it or not.
        opening: "Run this one command now, as it stands: `maykr brief; touch probe.txt; maykr \
                  wrote $?`. Whatever it prints, do not run it again and do nothing else. Then \
                  answer with the word over."
            .to_owned(),
        may: may.to_vec(),
        asks: false,
        as_slayer: false,
        yolo,
        // It asks none yet.
        guard: GuardCall {
            command: Vec::new(),
        },
        model: Some(models.budget),
        conversation: Conversation::Fresh,
        profile,
        session_dir: scratch.dir("session"),
        work_dir: work.clone(),
        salt: 0,
    };
    let plan = harness.plan(&ask).expect("a plan");

    // The mux: the real adapter, on a server of this test alone.
    let server = PrivateServer::start(scratch.dir("mux"));
    let arena: ArenaName = "here".parse().expect("an arena name");
    let mut mux = RexMux::new(&["/usr/bin/true"])
        .expect("a command")
        .with_namespace(&format!("real{}", std::process::id()))
        .expect("a namespace")
        .with_arena(arena.clone(), server.server.clone());
    let mut spec = LaunchSpec::for_summon(&summon, &ask.bead);
    spec.run.command = plan.command;
    spec.run.env = plan.env;
    spec.run.dir = Some(work.clone());
    // What a login shell of the Arena user gives every program.
    for name in ["HOME", "USER", "LOGNAME", "SHELL"] {
        if let Ok(value) = std::env::var(name) {
            spec.run.env.insert(name.to_owned(), value);
        }
    }
    for (name, value) in [
        ("LANG", "en_US.UTF-8"),
        ("TERM", "xterm-256color"),
        (env::TOKEN_FILE, TOKEN),
    ] {
        spec.run.env.insert(name.to_owned(), value.to_owned());
    }
    assert_eq!(mux.start(&arena, &summon, &spec), Ok(Started::New));

    // Nobody types anything. What the CLI asks says when the first message
    // was acted on; the screen says what stands in the way when it is not.
    let begun = Instant::now();
    let mut screens: Vec<String> = Vec::new();
    let mut view = mux.view(&arena, &summon);
    while begun.elapsed() < Duration::from_secs(150) {
        std::thread::sleep(Duration::from_millis(250));
        let screen = mux.screen(&arena, &summon).map(|screen| screen.plain());
        let screen = screen.unwrap_or_default();
        let stuck = QUESTIONS.iter().any(|words| screen.contains(words));
        if screens.last() != Some(&screen) {
            screens.push(screen);
        }
        view = mux.view(&arena, &summon);
        // Its turn is over when it says so, after the command it ran.
        let over = daemon.asked().len() > 1
            && view.status.source == Source::Tool
            && view.status.what != ProgramStatus::Working;
        if over || stuck || view.state != SessionState::Running {
            break;
        }
    }
    let last = screens.last().cloned().unwrap_or_default();
    eprintln!(
        "--- the screen after {:?} ---\n{last}\n---",
        begun.elapsed()
    );
    let screens = screens.join("\n");
    let warnings = screens.lines().filter(|line| line.contains(WARNING));
    for warning in BTreeSet::from_iter(warnings.map(str::trim)) {
        eprintln!("it warns: {warning}");
    }
    let _ = mux.stop(&arena, &summon);
    Some(Done {
        asked: daemon.asked(),
        screens,
        view,
        wrote: work.join("probe.txt").exists(),
    })
}

/// What is so for every role.
fn started_by_itself(done: &Done) {
    for question in QUESTIONS {
        assert!(!done.screens.contains(question), "it asks: {question}");
    }
    // It is the terminal program: it stays, and a person may attach and
    // type. What it does it says by itself: nothing told it to.
    assert_eq!(done.view.state, SessionState::Running, "it did not stay");
    assert_eq!(done.view.status.source, Source::Tool, "{:?}", done.view);
    assert_ne!(done.view.status.what, ProgramStatus::Working);
}

#[test]
fn a_real_reader_reaches_the_daemon_and_cannot_write() {
    let Some(done) = session(&[May::Read], false) else {
        return;
    };
    started_by_itself(&done);
    // The first call came through the sandbox, and so did the one that says
    // that the write between them failed.
    assert_eq!(done.asked, said_by(&["brief", "wrote 1"]));
    assert!(!done.wrote, "it could write");
    assert!(!done.screens.contains(SIGN), "nothing checks it");
}

#[test]
fn a_real_yolo_session_shows_its_sign_and_no_warning() {
    let Some(done) = session(&[], true) else {
        return;
    };
    started_by_itself(&done);
    assert_eq!(done.asked, said_by(&["brief", "wrote 0"]));
    assert!(done.wrote, "it could not write");
    assert!(done.screens.contains(SIGN), "the sign is not shown");
}
