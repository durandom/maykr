//! rex servers for the tests, and the bench of the Mux contract on them.
//!
//! A test acts only on a server it names by address (`Reached`): no test
//! names a server through the environment or leaves it to `rex` to find
//! one, so the server of the account that runs the tests is never asked,
//! let alone changed.
//!
//! A `PrivateServer` belongs to the test process alone: its own socket,
//! state directory, home and empty config, all in a new temporary
//! directory. It ends with the test process, however that ends, and takes
//! its directory with it.
//!
//! A server may be asked on its own host (`Reached::there`), by whoever
//! runs commands there. That is how the mux is asked about an Arena on
//! another host, and the only way to a server that is not private (the
//! second host of `two_hosts`). On that one a bench starts sessions only in
//! a namespace of its own and clears away only what lies in it.
//!
//! What a bench leaves behind it closes terminal by terminal, by what the
//! server calls each: the sessions of a Project share one session of rex,
//! on a server the tests share with every other bench of the process.
//!
//! On a server that is someone else's (`Reached::of_someone_else`, and
//! always the server of an account) a person has sessions of rex with the
//! names of their Projects, and apps that are connected. There a bench
//!
//! - makes a session of rex of its own, labelled with its namespace, which
//!   no Project is called, and has every start go into it (`Apart`): the
//!   cases of the contract name a Project a person may well have;
//! - takes that session away when it is done, by what the server called it
//!   when it was made, and only when nothing is in it any more;
//! - asks no app to show anything: its mux names none.
//!
//! No app is connected to a private server, and nothing here can connect as
//! one. A `StandIn` is a script that stays connected in the place of an app:
//! the server asks it to perform an action as it asks an app, and it answers
//! as the test says. It is a client of the sort `cli`, so the adapter, which
//! asks apps only, never asks it by itself. A test hands its name to the
//! script of the adapter. Or it has the adapter run the tool through
//! `as_apps`, a program in front of the tool that lists every client which
//! carries a label as an app: then a stand-in with a label is asked by the
//! adapter itself, on a server that holds no other.

#![allow(dead_code)]

use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Output, Stdio};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use maykr_core::{
    ArenaExec, ArenaName, DialogKind, Mux, ProgramStatus, ProjectKey, SessionState, SummonId,
};
use maykr_daemon::tools::LocalExec;
use maykr_mux_rex::{RexMux, Server};
use maykr_testkit::FarArena;
use maykr_testkit::mux_contract::{MuxBench, Shown};

/// The script behind every verb of the adapter, for a test that runs one of
/// its verbs itself.
pub const MUX_SCRIPT: &str = include_str!("../../src/mux.lua");

/// A program in front of the tool, for `RexMux::with_program`: the tool
/// itself, with every client that carries a label listed as an app to the
/// script of the adapter. Nothing else is changed.
pub fn as_apps() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/labelled-as-apps")
}

/// Set to `skip`, the tests that need a rex server are not run.
pub const SWITCH: &str = "MAYKR_TEST_REX";

/// The reason not to run a test that needs a rex server, when there is one.
pub fn skipped() -> Option<String> {
    let wanted = std::env::var(SWITCH).unwrap_or_default();
    (wanted == "skip").then(|| format!("{SWITCH}=skip"))
}

/// `rex`, told nothing by the environment it is run in.
fn rex() -> Command {
    let mut command = Command::new("rex");
    for (name, _) in std::env::vars_os() {
        if name.as_encoded_bytes().starts_with(b"REX_") {
            command.env_remove(name);
        }
    }
    command.env("REX_AUTOSTART", "0");
    command
}

static NEXT: AtomicU32 = AtomicU32::new(0);

/// A number no other caller in this process gets.
pub fn next() -> u32 {
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// A rex server a test acts on past the mux.
#[derive(Clone)]
pub struct Reached {
    server: Server,
    there: Option<There>,
    /// A person works on it: it is not the tests' own.
    theirs: bool,
}

/// Who runs commands on the host of a server, and the rex there.
#[derive(Clone)]
struct There {
    /// Makes one: the tests of a process share a server, not a way to it.
    exec: Arc<dyn Fn() -> Rc<dyn ArenaExec> + Send + Sync>,
    arena: ArenaName,
    program: PathBuf,
}

impl Reached {
    /// A server of this host, by its address. Panics for the account's own
    /// server, which has none: no test may act on that one.
    pub fn new(server: Server) -> Self {
        assert!(
            server.address().is_some(),
            "a test never acts on the account's own server"
        );
        Self {
            server,
            there: None,
            theirs: false,
        }
    }

    /// A server that is asked on its own host, the host of `arena`, by
    /// whoever runs commands there. `program` is the rex there.
    pub fn there(
        server: Server,
        arena: &ArenaName,
        exec: impl Fn() -> Rc<dyn ArenaExec> + Send + Sync + 'static,
        program: impl Into<PathBuf>,
    ) -> Self {
        let there = There {
            exec: Arc::new(exec),
            arena: arena.clone(),
            program: program.into(),
        };
        Self {
            // The server of an account is never the tests' own.
            theirs: server.address().is_none(),
            server,
            there: Some(there),
        }
    }

    /// The same server, as one a person works on: a bench keeps apart from
    /// what is theirs there (`Bench`).
    pub fn of_someone_else(mut self) -> Self {
        self.theirs = true;
        self
    }

    /// A person works on it.
    pub fn is_someone_elses(&self) -> bool {
        self.theirs
    }

    /// Where the server is, for a mux.
    pub fn server(&self) -> Server {
        self.server.clone()
    }

    /// The mux, told that this is the server of `arena`, and kept apart on
    /// it: whatever it starts there goes into the session of rex labelled
    /// `own`, and no app is asked (`Apart`). For a server that is someone
    /// else's, which is asked on its own host.
    pub fn known_apart(&self, mux: RexMux, arena: &ArenaName, own: &str) -> RexMux {
        let there = self.there.as_ref();
        let there = there.expect("a server that is someone else's is asked on its own host");
        assert_eq!(there.arena, *arena, "its host is another arena");
        let exec = Rc::new(Apart {
            inner: (there.exec)(),
            own: own.to_owned(),
        });
        mux.with_arena_over(arena.clone(), self.server(), exec, &there.program)
    }

    /// The mux, told that this is the server of `arena`.
    pub fn known_to(&self, mux: RexMux, arena: &ArenaName) -> RexMux {
        match &self.there {
            None => mux.with_arena(arena.clone(), self.server()),
            Some(there) => {
                assert_eq!(there.arena, *arena, "its host is another arena");
                let exec = (there.exec)();
                mux.with_arena_over(arena.clone(), self.server(), exec, &there.program)
            }
        }
    }

    /// Runs `rex` against this server, and only this one.
    pub fn tool(&self, args: &[&str], stdin: Option<&str>) -> Output {
        let mut named: Vec<String> = Vec::new();
        if let Some(address) = self.server.address() {
            named.extend(["-S".to_owned(), address]);
        }
        named.extend(["--autostart=false", "--timeout", "10s"].map(str::to_owned));
        named.extend(args.iter().map(|arg| (*arg).to_owned()));
        if let Some(there) = &self.there {
            return there.tool(&self.server, &named, stdin);
        }
        let mut command = rex();
        command
            .args(&named)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .stdin(if stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            });
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                panic!("rex cannot be run ({error}); set {SWITCH}=skip to leave these tests out")
            }
        };
        if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
            use std::io::Write;
            pipe.write_all(text.as_bytes()).expect("the script is read");
        }
        child.wait_with_output().expect("rex ends")
    }

    /// Runs a Lua script against this server and gives what it returned.
    pub fn script(&self, script: &str, arguments: &serde_json::Value) -> serde_json::Value {
        let arguments = arguments.to_string();
        let output = self.tool(&["do", "-", "--args", &arguments], Some(script));
        assert!(
            output.status.success(),
            "the script failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8_lossy(&output.stdout);
        if text.trim().is_empty() {
            return serde_json::Value::Null;
        }
        serde_json::from_str(&text).expect("the script returns JSON")
    }

    /// Runs a script for what it does, on a server that may be gone.
    fn try_script(&self, script: &str, arguments: &serde_json::Value) {
        let arguments = arguments.to_string();
        let _ = self.tool(&["do", "-", "--args", &arguments], Some(script));
    }

    /// The id of this instance of the server.
    pub fn instance(&self) -> String {
        let status = self.script(INSTANCE, &serde_json::json!({}));
        status.as_str().expect("an instance id").to_owned()
    }

    /// The labels of all sessions on the server.
    pub fn labels(&self) -> Vec<String> {
        let listed = self.script(LABELS, &serde_json::json!({}));
        texts(&listed["labels"])
    }

    /// Every window on the server, which is a tab in the app, with the
    /// terminals in it.
    pub fn tabs(&self) -> Vec<Tab> {
        let listed = self.script(TABS, &serde_json::json!({}));
        let tab = |tab: &serde_json::Value| Tab {
            session: text(&tab["session"]),
            session_id: text(&tab["session_id"]),
            window_id: text(&tab["window_id"]),
            title: text(&tab["title"]),
            active: tab["active"].as_bool().unwrap_or(false),
            panes: texts(&tab["panes"]),
        };
        list(&listed["tabs"]).iter().map(tab).collect()
    }

    /// The tabs of the sessions labelled `session`, sign for sign.
    pub fn tabs_of(&self, session: &str) -> Vec<Tab> {
        let all = self.tabs().into_iter();
        all.filter(|tab| tab.session == session).collect()
    }

    /// The labels of the terminals `prefix` names (`Bench::prefix`), in
    /// whatever session and window they are.
    pub fn terminals(&self, prefix: &str) -> Vec<String> {
        let script = format!("{EACH_TERMINAL}{TERMINALS}");
        let found = self.script(&script, &serde_json::json!({ "prefix": prefix }));
        texts(&found["labels"])
    }

    /// What the terminals `prefix` names show.
    pub fn screen(&self, prefix: &str) -> String {
        let script = format!("{EACH_TERMINAL}{SCREEN}");
        let shown = self.script(&script, &serde_json::json!({ "prefix": prefix }));
        shown["text"].as_str().expect("a screen").to_owned()
    }

    /// The title that the program in the terminal `prefix` names gave it,
    /// which rex keeps apart from the labels. Empty when it gave none.
    pub fn title_of(&self, prefix: &str) -> String {
        let script = format!("{EACH_TERMINAL}{TITLE}");
        let said = self.script(&script, &serde_json::json!({ "prefix": prefix }));
        text(&said["title"])
    }

    /// Types an end of input into every terminal `prefix` names: a program
    /// that reads its input, as `cat` does, ends by itself.
    pub fn end_input(&self, prefix: &str) {
        let script = format!("{EACH_TERMINAL}{END_INPUT}");
        self.script(&script, &serde_json::json!({ "prefix": prefix }));
    }

    /// In how many of the terminals `prefix` names the program is over.
    pub fn ended(&self, prefix: &str) -> u64 {
        let script = format!("{EACH_TERMINAL}{ENDED}");
        let count = self.script(&script, &serde_json::json!({ "prefix": prefix }));
        count.as_u64().expect("a number")
    }

    /// Types a line into every terminal `prefix` names, and enters it.
    pub fn type_line(&self, prefix: &str, line: &str) {
        let script = format!("{EACH_TERMINAL}{TYPE_LINE}");
        self.script(
            &script,
            &serde_json::json!({ "prefix": prefix, "line": line }),
        );
    }

    /// Closes every terminal `prefix` names, each by what the server calls
    /// it, as a person at a rex client can: its window goes when nothing
    /// else is in it, its session stays.
    pub fn close_terminals(&self, prefix: &str) {
        let script = format!("{EACH_TERMINAL}{CLOSE}");
        self.script(&script, &serde_json::json!({ "prefix": prefix }));
    }

    /// A person makes a session of rex labelled `label`, with one window
    /// and in it a terminal labelled `terminal` that runs `cat`: not through
    /// the adapter. Gives the id of the session.
    pub fn session_by_hand(&self, label: &str, terminal: &str) -> String {
        let arguments = serde_json::json!({ "label": label, "terminal": terminal });
        let made = self.script(SESSION_BY_HAND, &arguments);
        text(&made["session_id"])
    }

    /// A person makes a session of rex labelled `label`, with one window
    /// and in it something that is no terminal, labelled `block`: a view of
    /// files. Gives the id of the session.
    pub fn other_by_hand(&self, label: &str, block: &str) -> String {
        let arguments = serde_json::json!({ "label": label, "block": block });
        let made = self.script(OTHER_BY_HAND, &arguments);
        text(&made["session_id"])
    }

    /// A person opens a window of their own in the session `session_id`,
    /// with a terminal labelled `terminal` that runs `cat`. It does not come
    /// to the front.
    pub fn tab_by_hand(&self, session_id: &str, terminal: &str) {
        let arguments = serde_json::json!({ "session": session_id, "terminal": terminal });
        self.script(TAB_BY_HAND, &arguments);
    }

    /// A person moves the window of every terminal `prefix` names to the
    /// session `to`, as the app lets them.
    pub fn move_tabs(&self, prefix: &str, to: &str) {
        let script = format!("{EACH_TERMINAL}{MOVE_TABS}");
        self.script(&script, &serde_json::json!({ "prefix": prefix, "to": to }));
    }

    /// A person's app takes every terminal `prefix` names out of its window
    /// and keeps it, as rex lets a client do: the terminal is in no window
    /// then, and its program runs on.
    pub fn take_out_of_its_window(&self, prefix: &str) {
        let script = format!("{EACH_TERMINAL}{OUT_OF_ITS_WINDOW}");
        self.script(&script, &serde_json::json!({ "prefix": prefix }));
    }

    /// Takes away a session of rex that the test made itself, by its id. No
    /// session is ever found by its label to be taken away: labels are not
    /// unique, and the session of a Project is shared.
    pub fn take_away(&self, session_id: &str) {
        // Only on a server the tests started. On one a person works on, an
        // id may be of a session of theirs: a test looks sessions up by
        // their labels, which are not unique, and a session goes with every
        // tab in it.
        assert!(
            !self.theirs,
            "a test takes no session away on a server that is someone else's"
        );
        assert!(
            session_id.starts_with("session:"),
            "{session_id:?} is no id"
        );
        let session = serde_json::json!({ "session": session_id });
        self.try_script(TAKE_AWAY, &session);
    }
}

/// A window of a session of rex, which is a tab in the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    /// The label of its session.
    pub session: String,
    pub session_id: String,
    pub window_id: String,
    /// Its own label.
    pub title: String,
    /// It is the window of its session a person would see.
    pub active: bool,
    /// The labels of the terminals in it.
    pub panes: Vec<String>,
}

/// A list as a Lua script returns it: an empty table has no kind, and comes
/// as `{}`.
fn list(value: &serde_json::Value) -> Vec<serde_json::Value> {
    value.as_array().cloned().unwrap_or_default()
}

fn text(value: &serde_json::Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn texts(value: &serde_json::Value) -> Vec<String> {
    list(value).iter().map(text).collect()
}

/// Whoever runs commands on the host of a server that is someone else's, for
/// the mux of a bench. What the adapter tells its script goes through here,
/// and is changed in one point: a start names the session of rex of the
/// bench, not the one that has the name of the Project, which may be a
/// person's. The label of the terminal stays as the adapter wrote it, so
/// the mux lists what was started.
///
/// A request to ask apps is never handed on: an app there is a person's.
struct Apart {
    inner: Rc<dyn ArenaExec>,
    /// The label of the session of rex the bench made for itself.
    own: String,
}

impl ArenaExec for Apart {
    fn run(
        &self,
        arena: &ArenaName,
        call: &maykr_core::Call,
    ) -> Result<maykr_core::Ran, maykr_core::ExecError> {
        // The adapter hands its script its arguments as one JSON text.
        let told = call.stdin.as_deref().map(serde_json::from_str);
        let Some(Ok(serde_json::Value::Object(mut told))) = told else {
            return self.inner.run(arena, call);
        };
        let op = told
            .get("op")
            .and_then(|op| op.as_str())
            .unwrap_or_default();
        assert_ne!(
            op, "show",
            "a bench asks no app of a server it does not own"
        );
        if op != "start" {
            return self.inner.run(arena, call);
        }
        told.insert("project".to_owned(), serde_json::json!(self.own));
        let mut apart = call.clone();
        apart.stdin = Some(serde_json::Value::Object(told).to_string());
        self.inner.run(arena, &apart)
    }
}

impl There {
    fn tool(&self, server: &Server, args: &[String], stdin: Option<&str>) -> Output {
        let mut call = server.command(&self.program.display().to_string(), args);
        call.stdin = stdin.map(str::to_owned);
        let ran = (self.exec)().run(&self.arena, &call);
        let ran = ran.unwrap_or_else(|error| panic!("rex cannot be run there: {error}"));
        Output {
            // A command there always leaves a code: the shell gives one
            // for a signal.
            status: ExitStatus::from_raw(ran.code.unwrap_or(1) << 8),
            stdout: ran.stdout.into_bytes(),
            stderr: ran.stderr.into_bytes(),
        }
    }
}

/// A rex server of this test process alone.
pub struct PrivateServer {
    dir: PathBuf,
    reached: Reached,
    /// The shell that started the server and ends it when its standard
    /// input closes: when this is dropped, or when the test process is gone.
    keeper: Child,
    alive: Option<ChildStdin>,
}

/// Starts the server, waits until this process is gone, then ends the
/// server and, unless told to keep it, removes its directory. `$1` is the
/// directory, `$2` the address to listen on, `$3` is `keep` or `remove`;
/// what follows goes to the server.
const KEEPER: &str = r#"
dir=$1; listen=$2; after=$3; shift 3
rex server run --listen "$listen" --state-dir "$dir/state" \
    --config "$dir/init.lua" "$@" >>"$dir/server.log" 2>&1 &
server=$!
cat >/dev/null
kill "$server" 2>/dev/null
wait "$server" 2>/dev/null
[ "$after" = keep ] || rm -rf "$dir"
"#;

/// The options of a server that takes any number of sessions, and any number
/// of windows in each: the benches of a process put their sessions into the
/// one session of rex that has the name of their Project.
pub const UNLIMITED: [&str; 6] = [
    "--max-sessions",
    "0",
    "--max-windows",
    "0",
    "--max-blocks",
    "0",
];

/// A new directory for a private server, under the system's temporary
/// directory. `name` becomes part of its name.
fn new_dir(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "maykr-mux-{}-{}-{name}",
        std::process::id(),
        next()
    ))
}

/// A directory for a server that is started more than once. It goes when
/// this value does, also when the test fails: declare it before the
/// servers that live in it.
pub struct KeptDir(PathBuf);

impl KeptDir {
    pub fn new(name: &str) -> Self {
        Self(new_dir(name))
    }

    /// The directory, which is there from now on.
    pub fn path(&self) -> &Path {
        std::fs::create_dir_all(&self.0).expect("a directory for the server");
        &self.0
    }
}

impl Drop for KeptDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl PrivateServer {
    /// Starts a server in a new directory that goes when the server does.
    /// The server saves no sessions. `name` becomes part of the directory's
    /// name; `options` go to `rex server run`.
    pub fn start(name: &str, options: &[&str]) -> Self {
        let options = [&["--restore=false"], options].concat();
        Self::start_in(new_dir(name), "", &options, "remove")
    }

    /// Starts a server in `dir` that saves its sessions there when it ends,
    /// and restores the ones it finds: a server that is started again. The
    /// directory stays when the server ends.
    pub fn start_again_in(dir: &KeptDir) -> Self {
        Self::start_again_with(dir, "")
    }

    /// As `start_again_in`, with `config` as the server's `init.lua`.
    pub fn start_again_with(dir: &KeptDir, config: &str) -> Self {
        Self::start_in(dir.0.clone(), config, &UNLIMITED, "keep")
    }

    fn start_in(dir: PathBuf, config: &str, options: &[&str], after: &str) -> Self {
        for sub in ["home", "state"] {
            std::fs::create_dir_all(dir.join(sub)).expect("a directory for the server");
        }
        std::fs::write(dir.join("init.lua"), config).expect("a config");
        let server = Server::socket(dir.join("s.sock")).expect("an absolute socket path");
        let listen = server.address().expect("a socket has an address");

        let mut keeper = Command::new("sh");
        keeper
            .args(["-c", KEEPER, "keeper"])
            .arg(&dir)
            .arg(&listen)
            .arg(after)
            .args(options)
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
            reached: Reached::new(server),
            keeper,
            alive,
        };
        started.wait_until_ready();
        started
    }

    fn wait_until_ready(&self) {
        let asked = Instant::now();
        loop {
            let status = self.tool(&["server", "status", "--json"], None);
            if status.status.success() {
                return;
            }
            if asked.elapsed() > Duration::from_secs(20) {
                let log = std::fs::read_to_string(self.dir.join("server.log")).unwrap_or_default();
                panic!(
                    "the private rex server did not come up (is rex installed? set {SWITCH}=skip \
                     to leave these tests out): {}\n{log}",
                    String::from_utf8_lossy(&status.stderr)
                );
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// The directory the server lives in.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Where no server is: a socket next to this server's that nobody
    /// listens on.
    pub fn no_server(&self) -> Reached {
        let nobody = Server::socket(self.dir.join("nobody.sock"));
        Reached::new(nobody.expect("an absolute socket path"))
    }
}

/// How a stand-in for an app answers when it is asked to perform an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answers {
    /// It says it did.
    Went,
    /// It declines, and says why.
    Refuses,
    /// It gives no answer.
    Never,
}

/// A script that stays connected to a private server in the place of an
/// app. It ends with this value.
pub struct StandIn {
    child: Child,
    /// What the server calls it.
    pub id: String,
    /// Where it notes what it was asked.
    heard: PathBuf,
}

/// Lua: notes every request to perform an action in the file
/// `rex.args.heard`, and answers as `rex.args.how` says. It listens until it
/// is ended. `stand-in.ready` is answered always and not noted: a test asks
/// it until the script listens. With `rex.args.label` it carries that label,
/// as an app carries the name a person gave it.
///
/// Two more are answered always and not noted, for what a person does at an
/// app: `stand-in.close` closes the terminals it is given so that the close
/// can be undone, as an app does for a tab a person closes, and
/// `stand-in.undo` undoes its last close. Only the client that closed can
/// undo, and only while it stays: so it is this script that does both. A
/// server may spell "can be undone" in one of two ways, and takes the one
/// it knows.
const IN_PLACE_OF_AN_APP: &str = r#"
local how = rex.args.how
local function as_a_person(ev)
  if ev.action == "stand-in.close" then
    local closed = 0
    for _, at in ipairs(ev.args.places or {}) do
      assert(rex.call("session.attach", { session_id = at.session_id }))
      local _, refused = rex.call("block.close", {
        session_id = at.session_id, block_id = at.block_id,
        undoable = true, undoable_for_secs = 600,
      })
      if refused == nil then closed = closed + 1 end
    end
    return { closed = closed }
  end
  if ev.action == "stand-in.undo" then
    local back = rex.call("client.undo_close", {})
    return { back = back ~= nil }
  end
end
if rex.args.attach ~= nil then
  assert(rex.call("session.attach", { session_id = rex.args.attach }))
end
if rex.args.label ~= nil then
  local _, refused = rex.call("client.set_label", { label = rex.args.label })
  assert(refused == nil, refused)
end
rex.on("client_perform_requested", function(ctx, ev)
  if ev.action == "stand-in.ready" then
    rex.call("client.reply", { call_id = ev.call_id, result = true })
    return
  end
  local done = as_a_person(ev)
  if done ~= nil then
    rex.call("client.reply", { call_id = ev.call_id, result = done })
    return
  end
  local note = assert(io.open(rex.args.heard, "a"))
  note:write(rex.json.encode({ action = ev.action, args = ev.args }) .. "\n")
  note:close()
  if how == "went" then
    rex.call("client.reply", { call_id = ev.call_id, result = { shown = true } })
  elseif how == "refuses" then
    rex.call("client.reply", { call_id = ev.call_id,
      error = { code = "refused", message = "not while a dialog is open" } })
  end
end)
"#;

/// Lua: the client that the process `rex.args.pid` is, when it is connected.
const CLIENT_OF: &str = r#"
for _, c in ipairs(assert(rex.call("client.list")).clients or {}) do
  if (c.principal or {}).pid == rex.args.pid then return { id = c.client_id } end
end
return {}
"#;

/// Lua: whether the client `rex.args.client` answers that it listens.
const IS_READY: &str = r#"
local answered = rex.call("client.perform",
  { client_id = rex.args.client, action = "stand-in.ready", timeout_ms = 300 })
return { ready = answered ~= nil }
"#;

/// Lua: asks the client `rex.args.client` to perform `rex.args.action` with
/// `rex.args.args`, and gives what it answered: the server hands that on
/// as `result`, beside who performed it.
const ASK_A_STAND_IN: &str = r#"
local answered, refused = rex.call("client.perform", {
  client_id = rex.args.client, action = rex.args.action, args = rex.args.args, timeout_ms = 5000,
})
assert(refused == nil, refused)
return answered.result
"#;

impl PrivateServer {
    /// A person closes the terminals `prefix` names at the app `app` stands
    /// in for: so that the close can be undone. Gives how many the server
    /// took the close of.
    pub fn close_for_undoing(&self, app: &StandIn, prefix: &str) -> u64 {
        let script = format!("{EACH_TERMINAL}{PLACES}");
        let places = self.script(&script, &serde_json::json!({ "prefix": prefix }));
        let arguments = serde_json::json!({
            "client": app.id, "action": "stand-in.close", "args": { "places": places["places"] },
        });
        let done = self.script(ASK_A_STAND_IN, &arguments);
        done["closed"].as_u64().expect("a number")
    }

    /// The person undoes the last close at that app. False when the server
    /// had nothing to bring back.
    pub fn undo_close(&self, app: &StandIn) -> bool {
        let arguments = serde_json::json!({ "client": app.id, "action": "stand-in.undo" });
        self.script(ASK_A_STAND_IN, &arguments)["back"] == true
    }

    /// Connects a stand-in for an app to this server.
    pub fn stand_in(&self, answers: Answers) -> StandIn {
        self.stand_in_at(answers, None, None)
    }

    /// Connects a stand-in that is attached to the session `session_id`, as
    /// an app is to every session: the server waits for such a client when
    /// its connection drops.
    pub fn stand_in_attached(&self, answers: Answers, session_id: &str) -> StandIn {
        self.stand_in_at(answers, Some(session_id), None)
    }

    /// Connects a stand-in that carries `label`, as an app carries the name
    /// a person gave it.
    pub fn stand_in_called(&self, label: &str, answers: Answers) -> StandIn {
        self.stand_in_at(answers, None, Some(label))
    }

    fn stand_in_at(&self, answers: Answers, attach: Option<&str>, label: Option<&str>) -> StandIn {
        let heard = self.dir.join(format!("stand-in-{}.heard", next()));
        let how = match answers {
            Answers::Went => "went",
            Answers::Refuses => "refuses",
            Answers::Never => "never",
        };
        let arguments = serde_json::json!({
            "how": how, "heard": heard, "attach": attach, "label": label,
        });
        let address = self.server().address().expect("a private server");
        let mut command = rex();
        command
            .args(["-S", &address, "--autostart=false", "--timeout", "10s"])
            .args(["do", "-", "--args", &arguments.to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut child = command.spawn().expect("rex");
        {
            use std::io::Write;
            let mut script = child.stdin.take().expect("its input");
            let text = IN_PLACE_OF_AN_APP.as_bytes();
            script.write_all(text).expect("the script");
        }
        let mut stand_in = StandIn {
            child,
            id: String::new(),
            heard,
        };
        // The server knows a client by the process at the other end.
        let pid = serde_json::json!({ "pid": stand_in.child.id() });
        let asked = Instant::now();
        loop {
            if stand_in.id.is_empty() {
                stand_in.id = text(&self.script(CLIENT_OF, &pid)["id"]);
            } else {
                let client = serde_json::json!({ "client": stand_in.id });
                if self.script(IS_READY, &client)["ready"] == true {
                    return stand_in;
                }
            }
            assert!(
                asked.elapsed() < Duration::from_secs(30),
                "the stand-in did not come to listen"
            );
            // Every look is a run of the tool: not too many at once.
            thread::sleep(Duration::from_millis(100));
        }
    }
}

impl StandIn {
    /// What it was asked to perform until now: the action and its
    /// arguments, each as it came.
    pub fn heard(&self) -> Vec<serde_json::Value> {
        let noted = std::fs::read_to_string(&self.heard).unwrap_or_default();
        let request = |line: &str| serde_json::from_str(line).expect("a request");
        noted.lines().map(request).collect()
    }

    /// It leaves and says so, as an app that is quit. What it closed can be
    /// undone no more then, and the server ends it. For one whose connection
    /// only drops the server waits.
    pub fn leaves(&mut self) {
        let pid = self.child.id().to_string();
        let told = Command::new("/bin/kill").args(["-TERM", &pid]).status();
        assert!(told.expect("kill").success());
        let _ = self.child.wait();
    }

    /// Its connection drops without a goodbye.
    pub fn drop_off(&mut self) {
        // The process this value started itself, by its handle.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        self.drop_off();
        let _ = std::fs::remove_file(&self.heard);
    }
}

impl std::ops::Deref for PrivateServer {
    type Target = Reached;

    fn deref(&self) -> &Reached {
        &self.reached
    }
}

impl Drop for PrivateServer {
    fn drop(&mut self) {
        // Closing its input tells the keeper to end the server.
        drop(self.alive.take());
        let _ = self.keeper.wait();
    }
}

/// Lua: calls `act` for every terminal `rex.args.prefix` names, with where
/// it is and what the server says of it. The prefix is the label of a
/// terminal as the adapter writes it, up to where the id ends, without the
/// mark of the server: `<namespace>@/<summon id> `, or `<namespace>@/` for
/// every terminal of the namespace. A session that goes while this looks is
/// passed over.
const EACH_TERMINAL: &str = r#"
local function each_terminal(act)
  local namespace, under = rex.args.prefix:match("^([^@]*)@/(.*)$")
  local head = namespace .. "@"
  local all = assert(rex.call("session.attach_all", { event_scope = "session" }))
  for _, s in ipairs(all.sessions or {}) do
    local there = rex.call("session.list_blocks", { session_id = s.session_id }) or {}
    for _, b in ipairs(there.blocks or {}) do
      local label = b.label or ""
      if label:sub(1, #head) == head and label:sub(#head + 9, #head + 9) == "/"
          and label:sub(#head + 10, #head + 9 + #under) == under then
        act({ session_id = s.session_id, block_id = b.block_id }, b, s)
      end
    end
  end
end
"#;

/// Lua: where each terminal is that `rex.args.prefix` names.
const PLACES: &str = r#"
local places = {}
each_terminal(function(at) table.insert(places, at) end)
return { places = places }
"#;

const INSTANCE: &str = r#"return assert(rex.call("server.status")).instance_id"#;

const LABELS: &str = r#"
local labels = {}
for _, s in ipairs(assert(rex.call("session.list")).sessions or {}) do
  table.insert(labels, s.label)
end
return { labels = labels }
"#;

const TABS: &str = r#"
local tabs = {}
local all = assert(rex.call("session.attach_all", { event_scope = "session" }))
for _, s in ipairs(all.sessions or {}) do
  local view = rex.call("session.view", { session_id = s.session_id }) or {}
  for _, w in ipairs(view.windows or {}) do
    local panes = {}
    for _, layer in ipairs(w.layers or {}) do
      for _, b in ipairs(layer.blocks or {}) do table.insert(panes, b.label or "") end
    end
    table.insert(tabs, {
      session = s.label, session_id = s.session_id, window_id = w.window_id,
      title = w.label or "", active = view.active_window_id == w.window_id, panes = panes,
    })
  end
end
return { tabs = tabs }
"#;

const TERMINALS: &str = r#"
local labels = {}
each_terminal(function(_, b) table.insert(labels, b.label) end)
return { labels = labels }
"#;

const SCREEN: &str = r#"
local text = ""
each_terminal(function(at)
  at.method = "format"
  at.args = { format = "text", trim = true }
  text = text .. assert(rex.call("block.method", at)).content
end)
return { text = text }
"#;

const TITLE: &str = r#"
local title = nil
each_terminal(function(at)
  at.method = "title"
  title = assert(rex.call("block.method", at)).title
end)
return { title = title }
"#;

const ENDED: &str = r#"
local ended = 0
each_terminal(function(at)
  at.method = "process"
  if assert(rex.call("block.method", at)).last_exit ~= nil then ended = ended + 1 end
end)
return ended
"#;

/// A new line, then the end-of-input key.
const END_INPUT: &str = r#"
each_terminal(function(at)
  at.method = "write"
  at.args = { data = "\n\004" }
  assert(rex.call("block.method", at))
end)
"#;

const TYPE_LINE: &str = r#"
each_terminal(function(at)
  at.method = "write"
  at.args = { data = rex.args.line .. "\n" }
  assert(rex.call("block.method", at))
end)
"#;

/// One that is gone already is closed.
const CLOSE: &str = r#"
each_terminal(function(at) rex.call("block.close", at) end)
"#;

/// Opens two terminals that run `cat` beside each: one split off next to it
/// in its window, one in a window of its own in the same session, which
/// does not come to the front. Their label says where they come from, should
/// a test leave them behind. Gives what the server calls them.
const OPEN_BESIDE: &str = r#"
local opened = {}
each_terminal(function(at)
  local layout = rex.layout.block{
    flavor = "com.superlogical.terminal.shell",
    label = "beside " .. rex.args.prefix,
    options = { shell = "none", command = { "cat" } },
  }
  local made = {
    assert(rex.call("session.new_split", {
      session_id = at.session_id,
      anchor_id = at.block_id,
      direction = "horizontal",
      side = "after",
      layout = layout,
    })),
    assert(rex.call("session.new_window", {
      session_id = at.session_id, window_label = "beside", focus = false, layout = layout,
    })),
  }
  for _, new in ipairs(made) do
    for _, block_id in ipairs(new.block_ids) do table.insert(opened, block_id) end
  end
end)
return { opened = opened }
"#;

/// Lua: a person makes a session of rex with this label and a terminal in it.
const OPEN_BY_HAND: &str = r#"
local made = assert(rex.call("session.create", {
  label = rex.args.label,
  initial_windows = { { window_label = "by hand", layout = rex.layout.block{
    flavor = "com.superlogical.terminal.shell",
    label = "by hand",
    options = { shell = "none", command = { "cat" } },
  } } },
}))
assert(rex.call("session.attach", { session_id = made.session_id }))
local there = assert(rex.call("session.list_blocks", { session_id = made.session_id }))
return { session = made.session_id, block = there.blocks[1].block_id }
"#;

/// Lua: how many of the terminals `rex.args.blocks` are open, in whatever
/// session they are.
const STILL_OPEN: &str = r#"
local open = 0
local found = assert(rex.call("target.resolve", { kinds = { "block" }, queries = rex.args.blocks }))
for _, result in ipairs(found.results) do
  if result.status == "resolved" then open = open + 1 end
end
return open
"#;

/// Lua: closes the terminals `rex.args.blocks`, each by what the server
/// calls it. The session they were in stays.
const CLOSE_BLOCKS: &str = r#"
local found = assert(rex.call("target.resolve", { kinds = { "block" }, queries = rex.args.blocks }))
for i, result in ipairs(found.results) do
  if result.status == "resolved" then
    local at = { session_id = result.target.session_id }
    assert(rex.call("session.attach", at))
    rex.call("block.close", { session_id = at.session_id, block_id = rex.args.blocks[i] })
  end
end
"#;

const SESSION_BY_HAND: &str = r#"
return assert(rex.call("session.create", {
  label = rex.args.label,
  initial_windows = { {
    window_label = "theirs",
    layout = rex.layout.block{
      flavor = "com.superlogical.terminal.shell",
      label = rex.args.terminal,
      options = { shell = "none", login = false, command = { "cat" } },
    },
  } },
}))
"#;

/// What is no terminal: the sort of block that shows files.
const OTHER_BY_HAND: &str = r#"
return assert(rex.call("session.create", {
  label = rex.args.label,
  initial_windows = { {
    window_label = "theirs",
    layout = rex.layout.block{ flavor = "com.superlogical.fs.fs", label = rex.args.block },
  } },
}))
"#;

const TAB_BY_HAND: &str = r#"
assert(rex.call("session.attach", { session_id = rex.args.session }))
return assert(rex.call("session.new_window", {
  session_id = rex.args.session,
  window_label = "theirs",
  focus = false,
  layout = rex.layout.block{
    flavor = "com.superlogical.terminal.shell",
    label = rex.args.terminal,
    options = { shell = "none", login = false, command = { "cat" } },
  },
}))
"#;

/// First all are found, then they are moved: one that was moved is found
/// again where it went.
const MOVE_TABS: &str = r#"
local found = {}
each_terminal(function(at, b)
  if at.session_id ~= rex.args.to then
    table.insert(found, { session_id = at.session_id, window_id = b.window_id })
  end
end)
for _, tab in ipairs(found) do
  tab.to_session_id = rex.args.to
  assert(rex.call("session.transfer_window", tab))
end
"#;

/// First all are found, then they are taken out: the list of a session
/// changes while this goes.
const OUT_OF_ITS_WINDOW: &str = r#"
local found = {}
each_terminal(function(at) table.insert(found, at) end)
for _, at in ipairs(found) do
  assert(rex.call("session.detach_block", at))
end
"#;

/// Lua: takes the session `rex.args.session` away, which the test made.
const TAKE_AWAY: &str = r#"
rex.call("session.attach", { session_id = rex.args.session })
rex.call("session.destroy", { session_id = rex.args.session })
"#;

/// Lua: makes a session of rex labelled `rex.args.label` with nothing in it,
/// and gives what the server calls it.
const OWN_SESSION: &str = r#"
return assert(rex.call("session.create", { label = rex.args.label }))
"#;

/// Lua: takes the session `rex.args.session` away, which a bench made for
/// itself on a server that is someone else's, unless something is in it: a
/// person may have put a tab of theirs there. What cannot be asked is left.
const TAKE_AWAY_IF_EMPTY: &str = r#"
local own = { session_id = rex.args.session }
local _, err = rex.call("session.attach", own)
if err ~= nil then return { taken = false } end
local blocks = rex.call("session.list_blocks", own)
local view = rex.call("session.view", own)
if blocks == nil or view == nil then return { taken = false } end
if #(blocks.blocks or {}) > 0 or #(view.windows or {}) > 0 then return { taken = false } end
rex.call("session.destroy", own)
return { taken = true }
"#;

/// A stand-in for a harness, as the program of a session: a shell script
/// that is told what to do through its input, as everything else is typed
/// through rex, so it works the same on another host.
///
/// ```text
/// %%bench run <command>      runs the command as a child whose output goes
///                            nowhere, as a harness runs a hook
/// %%bench show <n> <screen>  clears the terminal and draws a screen, with
///                            "stand-in screen <n>." as its first line
/// any other line             "received: <line>"
/// ```
///
/// It shows nothing of what is typed (a harness draws its input box
/// itself), and ends when its input ends. The screens are the ones the
/// readers of vega 1.0 were tested with.
pub const STAND_IN: &str = r#"
stty -echo 2>/dev/null
set -f
rule='────────────────────────────────────────'
box() { printf 'An answer.\n\n%s\n❯ %b\n%s\n  ? for shortcuts\n' "$rule" "$1" "$rule"; }
draw() {
  printf '\033[H\033[2J\033[3J'
  printf 'stand-in screen %s.\n\n' "$1"
  case "$2" in
    empty) box '' ;;
    suggestion) box '\033[2mTry "fix lint errors"\033[0m' ;;
    draft) box 'half a sentence' ;;
    trust) printf '%s\n' 'Quick safety check: Is this a project you' 'created or one you trust?' '❯ No, exit' ' Yes, I trust this folder' 'Enter to confirm · Esc to cancel' ;;
    hooks) printf '%s\n' 'Hooks need review' '› 1. Review hooks' '2. Trust all and continue' ;;
    update) printf '%s\n' '  Update available · 0.162.0 → 0.162.1' '› 1. Update now' '  2. Skip' '  3. Skip until next version' '  enter continue · esc skip' ;;
    permission) printf '%s\n' 'Bash command' 'curl -sI https://example.com' 'Do you want to proceed?' '❯ 1. Yes' '2. No' 'Esc to cancel · Tab to amend' ;;
    question) printf '%s\n' '←  ☐ Colour  ☐ Pets  ✔ Submit  →' 'Which colour do you prefer?' '❯ 1. Red' '2. Blue' 'Enter to select · Tab/Arrow keys to navigate · Esc to cancel' ;;
    *) printf '%s\n' 'some output' 'more output' ;;
  esac
}
while IFS= read -r line; do
  case "$line" in
    '%%bench run '*) sh -c "${line#%%bench run }" >/dev/null 2>&1 </dev/null ;;
    '%%bench show '*) set -- $line; draw "$3" "$4" ;;
    *) printf 'received: %s\n' "$line" ;;
  esac
done
"#;

pub fn arena(name: &str) -> ArenaName {
    name.parse().expect("an arena name")
}

/// The rex of this host, which plays the one of another host.
pub fn tool_of_this_host() -> PathBuf {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut found = std::env::split_paths(&path).map(|dir| dir.join("rex"));
    found.find(|rex| rex.is_file()).unwrap_or_else(|| {
        panic!("rex is not installed; set {SWITCH}=skip to leave these tests out")
    })
}

/// The host of `name`, played by a directory: its root is known to the
/// daemon as `/on-<name>`, and its rex is `/on-<name>/bin/rex`.
pub fn far_host(name: &str, root: &Path) -> FarArena {
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).expect("a directory for the tool");
    let linked = std::os::unix::fs::symlink(tool_of_this_host(), bin.join("rex"));
    linked
        .or_else(|error| match error.kind() {
            std::io::ErrorKind::AlreadyExists => Ok(()),
            _ => Err(error),
        })
        .expect("the tool there");
    let exec = LocalExec::new(arena(name), root.join("home"));
    FarArena::new(Rc::new(exec), root, &format!("/on-{name}"))
}

/// The server that listens on `name` in `root`, the root of the host of
/// `of`, asked over there.
pub fn over_there(of: &'static str, root: &Path, name: &str) -> Reached {
    let (far, root) = (far_host(of, root), root.to_owned());
    let way = move || Rc::new(far_host(of, &root)) as Rc<dyn ArenaExec>;
    let server = Server::socket(far.path(name)).expect("an absolute socket path");
    Reached::there(server, &arena(of), way, far.path("bin/rex"))
}

/// A namespace no other bench has, in this process or, as good as surely,
/// in another one that uses the same server.
pub fn new_namespace() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let salt = now.map_or(0, |since| since.subsec_micros());
    format!("t{}-{salt}-{}", std::process::id(), next())
}

/// Waits until `done` holds; panics with `what` when it does not within
/// ten seconds.
pub fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let asked = Instant::now();
    while !done() {
        assert!(
            asked.elapsed() < Duration::from_secs(10),
            "waited ten seconds for: {what}"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

/// The bench of the Mux contract on rex servers. `ganymede` and `triton`
/// are two servers that can be reached, `nereid` is one that cannot. Every
/// bench has a namespace of its own, so it starts without sessions on
/// servers it shares, and clears away only its own. The sessions of rex on
/// those servers it shares with every other bench: one for each Project.
///
/// Not so on a server that is someone else's (`Reached::of_someone_else`):
/// there the bench has a session of rex of its own, labelled with its
/// namespace, and its mux asks no app.
pub struct Bench {
    pub mux: RexMux,
    pub namespace: String,
    arenas: [(ArenaName, Reached); 2],
    gone: Reached,
    /// The terminals a person opened beside a session, by what the server
    /// of the Arena calls them.
    beside: Vec<(ArenaName, String)>,
    /// The sessions of rex this bench made for itself on servers that are
    /// someone else's, by what the server of the Arena called each when it
    /// was made.
    own: Vec<(ArenaName, String)>,
}

impl Bench {
    /// A bench whose sessions run `command` on the two servers; `gone` is
    /// where no server is.
    pub fn new(command: &[&str], ganymede: &Reached, triton: &Reached, gone: Reached) -> Self {
        let namespace = new_namespace();
        let mut mux = RexMux::new(command)
            .expect("a command")
            .with_namespace(&namespace)
            .expect("a namespace");
        let mut own = Vec::new();
        for (name, server) in [("ganymede", ganymede), ("triton", triton)] {
            let arena = arena(name);
            if !server.is_someone_elses() {
                mux = server.known_to(mux, &arena);
                continue;
            }
            // A person works there: nothing of this bench goes into a
            // session of theirs, and no app of theirs is asked.
            let made = server.script(OWN_SESSION, &serde_json::json!({ "label": namespace }));
            let session = text(&made["session_id"]);
            assert!(session.starts_with("session:"), "{made}");
            own.push((arena.clone(), session));
            mux = server.known_apart(mux, &arena, &namespace);
            mux = mux.with_apps::<&str>(&[]).expect("no label at all");
        }
        mux = gone.known_to(mux, &arena("nereid"));
        Self {
            mux,
            namespace,
            arenas: [
                (arena("ganymede"), ganymede.clone()),
                (arena("triton"), triton.clone()),
            ],
            gone,
            beside: Vec::new(),
            own,
        }
    }

    /// A bench whose sessions run the stand-in for a harness: what the
    /// contract needs to make a session report a status and draw a screen.
    pub fn stand_in(ganymede: &Reached, triton: &Reached, gone: Reached) -> Self {
        Self::new(&["sh", "-c", STAND_IN], ganymede, triton, gone)
    }

    /// What names the terminals of this bench under `id` to the helpers of
    /// `Reached`: their label up to where the id ends, without the mark of
    /// the server.
    pub fn prefix(&self, id: &SummonId) -> String {
        format!("{}@/{id} ", self.namespace)
    }

    /// What names every terminal of this bench.
    pub fn all(&self) -> String {
        format!("{}@/", self.namespace)
    }

    fn at(&self, arena: &ArenaName) -> &Reached {
        let found = self.arenas.iter().find(|(name, _)| name == arena);
        found.map_or(&self.gone, |(_, server)| server)
    }

    /// The terminals a person opened in an Arena, as an argument of a
    /// script. Nothing when there is none.
    fn beside_in(&self, arena: &ArenaName) -> Option<serde_json::Value> {
        let here = self.beside.iter().filter(|(at, _)| at == arena);
        let blocks: Vec<&str> = here.map(|(_, block)| block.as_str()).collect();
        (!blocks.is_empty()).then(|| serde_json::json!({ "blocks": blocks }))
    }

    /// The person closes what they opened. A server that is gone has
    /// nothing left to close.
    pub fn close_beside(&mut self) {
        for (arena, server) in &self.arenas {
            if let Some(blocks) = self.beside_in(arena) {
                server.try_script(CLOSE_BLOCKS, &blocks);
            }
        }
        self.beside.clear();
    }
}

impl MuxBench for Bench {
    fn mux(&mut self) -> &mut dyn Mux {
        &mut self.mux
    }

    fn arena(&self) -> ArenaName {
        arena("ganymede")
    }

    fn other_arena(&self) -> ArenaName {
        arena("triton")
    }

    fn unreachable_arena(&self) -> ArenaName {
        arena("nereid")
    }

    fn end(&mut self, arena: &ArenaName, id: &SummonId) {
        self.at(arena).end_input(&self.prefix(id));
        wait_until("the session to end by itself", || {
            self.mux.state(arena, id) != SessionState::Running
        });
    }

    fn report(&mut self, arena: &ArenaName, id: &SummonId, status: ProgramStatus) {
        // The very line a hook of a harness is given.
        let command = self.mux.report_command(status).expect("a command");
        let line = format!("%%bench run {command}");
        self.at(arena).type_line(&self.prefix(id), &line);
        wait_until("the report to reach the terminal", || {
            self.mux.view(arena, id).status.what == status
        });
    }

    fn show(&mut self, arena: &ArenaName, id: &SummonId, shown: Shown) {
        let screen = match shown {
            Shown::EmptyInput => "empty",
            Shown::Suggestion => "suggestion",
            Shown::Draft => "draft",
            Shown::Dialog(DialogKind::Trust) => "trust",
            Shown::Dialog(DialogKind::HookReview) => "hooks",
            Shown::Dialog(DialogKind::Update) => "update",
            Shown::Dialog(DialogKind::Permission) => "permission",
            Shown::Dialog(DialogKind::Question) => "question",
            Shown::Dialog(DialogKind::Unrecognized) | Shown::Output => "output",
        };
        let (number, prefix) = (next(), self.prefix(id));
        let line = format!("%%bench show {number} {screen}");
        self.at(arena).type_line(&prefix, &line);
        let drawn = format!("stand-in screen {number}.");
        wait_until("the screen to be drawn", || {
            self.at(arena).screen(&prefix).contains(&drawn)
        });
    }

    fn received(&mut self, arena: &ArenaName, id: &SummonId, text: &str) -> bool {
        let line = format!("received: {text}");
        self.at(arena).screen(&self.prefix(id)).contains(&line)
    }

    fn open_beside(&mut self, arena: &ArenaName, id: &SummonId) {
        let script = format!("{EACH_TERMINAL}{OPEN_BESIDE}");
        let prefix = serde_json::json!({ "prefix": self.prefix(id) });
        let made = self.at(arena).script(&script, &prefix);
        let opened: Vec<String> =
            serde_json::from_value(made["opened"].clone()).expect("what was opened");
        assert_eq!(opened.len(), 2, "beside one terminal of {id}");
        let opened = opened.into_iter().map(|block| (arena.clone(), block));
        self.beside.extend(opened);
    }

    fn open_by_hand(&mut self, arena: &ArenaName, project: &ProjectKey) {
        let label = serde_json::json!({ "label": project });
        let made = self.at(arena).script(OPEN_BY_HAND, &label);
        self.beside.push((arena.clone(), text(&made["block"])));
        // The session of rex goes with the bench, when it is empty.
        self.own.push((arena.clone(), text(&made["session"])));
    }

    fn beside_is_open(&mut self) -> bool {
        let mut open = 0;
        for (arena, server) in &self.arenas {
            if let Some(blocks) = self.beside_in(arena) {
                open += server.script(STILL_OPEN, &blocks).as_u64().unwrap_or(0);
            }
        }
        open == self.beside.len() as u64
    }

    /// No Arena is followed: the daemon asks.
    fn follows(&self, _arena: &ArenaName) -> bool {
        false
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        // Only the terminals in this bench's namespace, and what it opened
        // as a person beside them: each by what the server calls it. The
        // sessions of rex they were in stay, as they do when the mux stops
        // its last session. A server that is gone has nothing left to
        // clear.
        self.close_beside();
        let script = format!("{EACH_TERMINAL}{CLOSE}");
        let arguments = serde_json::json!({ "prefix": self.all() });
        for (_, server) in &self.arenas {
            server.try_script(&script, &arguments);
        }
        // On a server that is someone else's, the session of rex this bench
        // made for itself goes too, by what the server called it, unless a
        // person keeps something in it.
        for (arena, session) in &self.own {
            let session = serde_json::json!({ "session": session });
            self.at(arena).try_script(TAKE_AWAY_IF_EMPTY, &session);
        }
    }
}
