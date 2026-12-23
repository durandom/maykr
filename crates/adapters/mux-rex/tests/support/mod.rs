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
//! On a server that is not private (the second host of `two_hosts`), a
//! bench starts sessions only in a namespace of its own and clears away
//! only what lies in it.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use vega_core::{ArenaName, Mux, SessionState, SummonId};
use vega_mux_rex::{RexMux, Server};
use vega_testkit::mux_contract::MuxBench;

/// Set to `skip`, the tests that need a rex server are not run.
pub const SWITCH: &str = "VEGA_TEST_REX";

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

/// A rex server a test acts on past the mux, always named by its address.
#[derive(Debug, Clone)]
pub struct Reached {
    server: Server,
    address: String,
}

impl Reached {
    /// Panics for the account's own server, which has no address: no test
    /// may act on that one.
    pub fn new(server: Server) -> Self {
        let address = server
            .address()
            .expect("a test never acts on the account's own server");
        Self { server, address }
    }

    /// Where the server is, for a mux.
    pub fn server(&self) -> Server {
        self.server.clone()
    }

    /// Runs `rex` against this server, and only this one.
    pub fn tool(&self, args: &[&str], stdin: Option<&str>) -> Output {
        let mut command = rex();
        command
            .args(["-S", &self.address, "--autostart=false", "--timeout", "10s"])
            .args(args)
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

    /// Destroys every session whose label starts with `prefix`, and no
    /// other.
    pub fn destroy(&self, prefix: &str) {
        assert!(!prefix.is_empty(), "an empty prefix is every session");
        self.script(DESTROY, &serde_json::json!({ "prefix": prefix }));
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
    std::env::temp_dir().join(format!("vega-mux-{}-{}-{name}", std::process::id(), next()))
}

/// A directory for a server that is started more than once. It goes when
/// this value does, also when the test fails: declare it before the
/// servers that live in it.
pub struct KeptDir(PathBuf);

impl KeptDir {
    pub fn new(name: &str) -> Self {
        Self(new_dir(name))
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
        Self::start_in(new_dir(name), &options, "remove")
    }

    /// Starts a server in `dir` that saves its sessions there when it ends,
    /// and restores the ones it finds: a server that is started again. The
    /// directory stays when the server ends.
    pub fn start_again_in(dir: &KeptDir) -> Self {
        Self::start_in(dir.0.clone(), &["--max-sessions", "0"], "keep")
    }

    fn start_in(dir: PathBuf, options: &[&str], after: &str) -> Self {
        for sub in ["home", "state"] {
            std::fs::create_dir_all(dir.join(sub)).expect("a directory for the server");
        }
        std::fs::write(dir.join("init.lua"), "").expect("an empty config");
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
    pub fn no_server(&self) -> Server {
        Server::socket(self.dir.join("nobody.sock")).expect("an absolute socket path")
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

/// A new line, then the end-of-input key.
const END_INPUT: &str = r#"
each_terminal(function(at)
  at.method = "write"
  at.args = { data = "\n\004" }
  assert(rex.call("block.method", at))
end)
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
}

impl Bench {
    /// A bench whose sessions run `command` on the two servers; `gone` is
    /// where no server is.
    pub fn new(command: &[&str], ganymede: &Reached, triton: &Reached, gone: Server) -> Self {
        let namespace = new_namespace();
        let mux = RexMux::new(command)
            .expect("a command")
            .with_namespace(&namespace)
            .expect("a namespace")
            .with_arena(arena("ganymede"), ganymede.server())
            .with_arena(arena("triton"), triton.server())
            .with_arena(arena("nereid"), gone);
        Self {
            mux,
            namespace,
            arenas: [
                (arena("ganymede"), ganymede.clone()),
                (arena("triton"), triton.clone()),
            ],
        }
    }

    /// The same bench, letting rex wait this long for a server.
    pub fn with_patience(mut self, patience: Duration) -> Self {
        self.mux = self.mux.clone().with_patience(patience);
        self
    }

    /// What the label of every session of this bench under `id` starts
    /// with.
    pub fn prefix(&self, id: &SummonId) -> String {
        format!("{}/{id} ", self.namespace)
    }

    fn at(&self, arena: &ArenaName) -> &Reached {
        let found = self.arenas.iter().find(|(name, _)| name == arena);
        &found.expect("an arena of the bench").1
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
}

impl Drop for Bench {
    fn drop(&mut self) {
        // Only what lies in this bench's namespace. A server that is gone
        // has nothing left to clear.
        let arguments = serde_json::json!({ "prefix": format!("{}/", self.namespace) });
        for (_, server) in &self.arenas {
            let _ = server.tool(
                &["do", "-", "--args", &arguments.to_string()],
                Some(DESTROY),
            );
        }
    }
}
