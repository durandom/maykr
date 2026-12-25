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

#![allow(dead_code)]

use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Output, Stdio};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use maykr_core::{ArenaExec, ArenaName, DialogKind, Mux, ProgramStatus, SessionState, SummonId};
use maykr_mux_rex::{RexMux, Server};
use maykr_testkit::mux_contract::{MuxBench, Shown};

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
            server,
            there: Some(there),
        }
    }

    /// Where the server is, for a mux.
    pub fn server(&self) -> Server {
        self.server.clone()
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

    /// The labels of all sessions on the server.
    pub fn labels(&self) -> Vec<String> {
        let listed = self.script(LABELS, &serde_json::json!({}));
        let labels = listed["labels"].as_array().cloned().unwrap_or_default();
        labels
            .iter()
            .map(|label| label.as_str().expect("a label").to_owned())
            .collect()
    }

    /// What the terminal of the session whose label starts with `prefix`
    /// shows.
    pub fn screen(&self, prefix: &str) -> String {
        let script = format!("{EACH_TERMINAL}{SCREEN}");
        let shown = self.script(&script, &serde_json::json!({ "prefix": prefix }));
        shown["text"].as_str().expect("a screen").to_owned()
    }

    /// Types an end of input into the terminal of every session whose label
    /// starts with `prefix`: a program that reads its input, as `cat` does,
    /// ends by itself.
    pub fn end_input(&self, prefix: &str) {
        let script = format!("{EACH_TERMINAL}{END_INPUT}");
        self.script(&script, &serde_json::json!({ "prefix": prefix }));
    }

    /// In how many sessions whose label starts with `prefix` the program is
    /// over.
    pub fn ended(&self, prefix: &str) -> u64 {
        let script = format!("{EACH_TERMINAL}{ENDED}");
        let count = self.script(&script, &serde_json::json!({ "prefix": prefix }));
        count.as_u64().expect("a number")
    }

    /// Types a line into the terminal of every session whose label starts
    /// with `prefix`, and enters it.
    pub fn type_line(&self, prefix: &str, line: &str) {
        let script = format!("{EACH_TERMINAL}{TYPE_LINE}");
        self.script(
            &script,
            &serde_json::json!({ "prefix": prefix, "line": line }),
        );
    }

    /// Destroys every session whose label starts with `prefix`, and no
    /// other.
    pub fn destroy(&self, prefix: &str) {
        assert!(!prefix.is_empty(), "an empty prefix is every session");
        self.script(DESTROY, &serde_json::json!({ "prefix": prefix }));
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
        Self::start_in(dir.0.clone(), config, &["--max-sessions", "0"], "keep")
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

/// Lua: calls `act` for the terminal of every session whose label starts
/// with `rex.args.prefix`. The label of the terminal starts with the
/// namespace, which is the prefix up to its slash.
const EACH_TERMINAL: &str = r#"
local function each_terminal(act)
  local marks = rex.args.prefix:match("^([^/]*)/") .. " "
  local list = assert(rex.call("session.list"))
  for _, s in ipairs(list.sessions or {}) do
    if s.label:sub(1, #rex.args.prefix) == rex.args.prefix then
      assert(rex.call("session.attach", { session_id = s.session_id }))
      local blocks = assert(rex.call("session.list_blocks", { session_id = s.session_id }))
      for _, b in ipairs(blocks.blocks or {}) do
        if b.label:sub(1, #marks) == marks then
          act({ session_id = s.session_id, block_id = b.block_id })
        end
      end
    end
  end
end
"#;

const LABELS: &str = r#"
local labels = {}
for _, s in ipairs(assert(rex.call("session.list")).sessions or {}) do
  table.insert(labels, s.label)
end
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

/// Opens two terminals that run `cat` beside each: one next to it in its
/// window, one in a window of its own. Their label says where they come
/// from, should a test leave them behind. Gives what the server calls them.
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
    assert(rex.call("session.new_window", { session_id = at.session_id, layout = layout })),
  }
  for _, new in ipairs(made) do
    for _, block_id in ipairs(new.block_ids) do table.insert(opened, block_id) end
  end
end)
return { opened = opened }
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

/// Lua: closes the terminals `rex.args.blocks`, and takes the session away
/// that has none left.
const CLOSE_BLOCKS: &str = r#"
local found = assert(rex.call("target.resolve", { kinds = { "block" }, queries = rex.args.blocks }))
for i, result in ipairs(found.results) do
  if result.status == "resolved" then
    local at = { session_id = result.target.session_id }
    assert(rex.call("session.attach", at))
    rex.call("block.close", { session_id = at.session_id, block_id = rex.args.blocks[i] })
    local left = rex.call("session.list_blocks", at)
    if left ~= nil and #(left.blocks or {}) == 0 then rex.call("session.destroy", at) end
  end
end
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

const DESTROY: &str = r#"
for _, s in ipairs(assert(rex.call("session.list")).sessions or {}) do
  if s.label:sub(1, #rex.args.prefix) == rex.args.prefix then
    assert(rex.call("session.attach", { session_id = s.session_id }))
    rex.call("session.destroy", { session_id = s.session_id })
  end
end
"#;

pub fn arena(name: &str) -> ArenaName {
    name.parse().expect("an arena name")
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
/// servers it shares, and clears away only its own.
pub struct Bench {
    pub mux: RexMux,
    pub namespace: String,
    arenas: [(ArenaName, Reached); 2],
    gone: Reached,
    /// The terminals a person opened beside a session, by what the server
    /// of the Arena calls them.
    beside: Vec<(ArenaName, String)>,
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
        for (name, server) in [
            ("ganymede", ganymede),
            ("triton", triton),
            ("nereid", &gone),
        ] {
            mux = server.known_to(mux, &arena(name));
        }
        Self {
            mux,
            namespace,
            arenas: [
                (arena("ganymede"), ganymede.clone()),
                (arena("triton"), triton.clone()),
            ],
            gone,
            beside: Vec::new(),
        }
    }

    /// A bench whose sessions run the stand-in for a harness: what the
    /// contract needs to make a session report a status and draw a screen.
    pub fn stand_in(ganymede: &Reached, triton: &Reached, gone: Reached) -> Self {
        Self::new(&["sh", "-c", STAND_IN], ganymede, triton, gone)
    }

    /// What the label of every session of this bench under `id` starts
    /// with.
    pub fn prefix(&self, id: &SummonId) -> String {
        format!("{}/{id} ", self.namespace)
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

    fn beside_is_open(&mut self) -> bool {
        let mut open = 0;
        for (arena, server) in &self.arenas {
            if let Some(blocks) = self.beside_in(arena) {
                open += server.script(STILL_OPEN, &blocks).as_u64().unwrap_or(0);
            }
        }
        open == self.beside.len() as u64
    }

    /// Only a server the daemon's host can listen to.
    fn follows(&self, arena: &ArenaName) -> bool {
        self.at(arena).there.is_none()
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        // Only what lies in this bench's namespace, and what it opened as
        // a person beside that. A server that is gone has nothing left to
        // clear.
        self.close_beside();
        let arguments = serde_json::json!({ "prefix": format!("{}/", self.namespace) });
        for (_, server) in &self.arenas {
            server.try_script(DESTROY, &arguments);
        }
    }
}
