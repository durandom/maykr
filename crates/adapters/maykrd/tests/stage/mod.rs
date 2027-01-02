//! The stage of the dress rehearsal: throwaway directories, the real
//! programs, and what is measured. `examples/demo.rs` plays on it too.

// Each of the two needs parts the other does not.
#![allow(dead_code)]

mod before;
#[path = "../guard/mod.rs"]
mod guard;
mod hooks;
mod hosted;
mod newcomer;
mod person;
mod phone;

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use maykr_core::Timestamp;
use maykr_daemon::Home;
use maykr_mux_rex::Server;
use maykrd::compose::{TheDaemon, compose};
use serde_json::Value;

use crate::forge::Forge;

/// The reason not to rehearse, when there is one.
pub fn skipped() -> Option<String> {
    if std::env::var("MAYKR_REHEARSAL").as_deref() != Ok("1") {
        return Some(
            "it runs only when asked: set MAYKR_REHEARSAL=1 (or run sh scripts/rehearsal.sh)"
                .to_owned(),
        );
    }
    if std::env::var("MAYKR_TEST_REX").as_deref() == Ok("skip") {
        return Some("MAYKR_TEST_REX=skip: no mux server to rehearse with".to_owned());
    }
    None
}

/// The worktree tool to rehearse with, when one is named.
fn named_worktree_tool() -> Option<PathBuf> {
    let named = PathBuf::from(std::env::var_os("MAYKR_TEST_WT")?);
    (named.is_absolute() && named.is_file()).then_some(named)
}

/// The reason to leave out what differs with the worktree tool, when none is
/// named.
pub fn no_worktree_tool() -> Option<String> {
    let why = "MAYKR_TEST_WT names no worktree tool: every scene has the worktrees of plain git";
    named_worktree_tool().is_none().then(|| why.to_owned())
}

pub fn text(value: &Value) -> String {
    value
        .as_str()
        .unwrap_or_else(|| panic!("no text: {value}"))
        .to_owned()
}

/// Puts a stand-in for the guard's tool there, with the real program behind
/// the shims to ask it. The real tool is what `tests/real.rs` of the guard's
/// adapter asks.
fn place_guard(path: &Path) {
    maykr_testkit::put_program(path, guard::TOOL);
}

/// Which part is played.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Play {
    One,
    Ten,
}

/// Runs the words of a guard with a question about a command. Gives the exit
/// code and what was said.
pub fn ask_guard(words: &[String], command: &str) -> (Option<i32>, String) {
    let question = serde_json::json!({
        "tool_name": "Bash", "tool_input": { "command": command }, "cwd": "/",
    });
    let mut guard = Command::new(&words[0])
        .args(&words[1..])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = guard.stdin.take().unwrap();
    stdin.write_all(question.to_string().as_bytes()).unwrap();
    drop(stdin);
    let out = guard.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    (out.status.code(), said)
}

fn run(command: &mut Command) -> Output {
    let shown = format!("{command:?}");
    command
        .output()
        .unwrap_or_else(|error| panic!("{shown} cannot be run: {error}"))
}

fn must(command: &mut Command) -> String {
    let shown = format!("{:?}", command.get_program());
    let out = run(command);
    assert!(
        out.status.success(),
        "{shown} failed: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// The directory of the build. A test lies in `deps` below it, an example
/// in `examples`.
pub fn build_dir() -> PathBuf {
    let own = std::env::current_exe().expect("the path of this program");
    let dir = own.parent().and_then(Path::parent);
    dir.expect("a directory of the build").to_owned()
}

/// A program of the build, beside `maykrd`.
fn built(name: &str) -> PathBuf {
    let path = build_dir().join(name);
    assert!(
        path.is_file(),
        "{} is not built: run `cargo build --workspace --bins --examples` first (scripts/rehearsal.sh does)",
        path.display()
    );
    path
}

/// A program by its name, found on the `PATH` of the test: as the tests
/// of the mux adapter find theirs.
fn on_path(name: &str) -> PathBuf {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
        .unwrap_or_else(|| panic!("{name} is not on the PATH"))
}

fn git_program() -> PathBuf {
    std::env::var_os("MAYKR_TEST_GIT").map_or_else(|| PathBuf::from("/usr/bin/git"), PathBuf::from)
}

fn alive(pid: u32) -> bool {
    let mut probe = Command::new("/bin/kill");
    probe.args(["-0", &pid.to_string()]).stderr(Stdio::null());
    run(&mut probe).status.success()
}

/// Whether a session the stand-in played runs under this number. That one
/// does is not enough: on a busy host every number is given out again
/// within two minutes. Asked with `pgrep`, for `ps` belongs to another user
/// and cannot be run where the rehearsal is held to this host.
fn is_a_standin(pid: u32) -> bool {
    let mut look = Command::new("/usr/bin/pgrep");
    let out = run(look.args(["-f", "examples/standin"]));
    // 1 is none. Anything else is no answer, and none is not taken for it.
    assert!(matches!(out.status.code(), Some(0 | 1)), "pgrep: {out:?}");
    let pids = String::from_utf8_lossy(&out.stdout);
    pids.lines().any(|line| line.trim() == pid.to_string())
}

/// Starts the mux server, waits until this process is gone, then ends the
/// server: the keeper of the mux adapter's own tests, which also notes the
/// number of the server's process.
const KEEPER: &str = r#"
dir=$1; listen=$2; shift 2
rex server run --listen "$listen" --state-dir "$dir/state" \
    --config "$dir/init.lua" "$@" >>"$dir/server.log" 2>&1 &
server=$!
echo "$server" >"$dir/server.pid"
cat >/dev/null
kill "$server" 2>/dev/null
wait "$server" 2>/dev/null
"#;

/// A mux server of this test alone: its own socket, state, home and
/// empty configuration.
struct MuxServer {
    dir: PathBuf,
    socket: PathBuf,
    keeper: Child,
    hold: Option<ChildStdin>,
}

impl MuxServer {
    fn start(dir: PathBuf) -> Self {
        for sub in ["home", "state"] {
            fs::create_dir_all(dir.join(sub)).unwrap();
        }
        fs::write(dir.join("init.lua"), "").unwrap();
        let socket = dir.join("s.sock");
        let listen = Server::socket(&socket).unwrap().address().unwrap();
        let mut keeper = Command::new("sh");
        keeper
            .args(["-c", KEEPER, "keeper"])
            .arg(&dir)
            .arg(&listen)
            .arg("--restore=false")
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", dir.join("home"))
            .env("REX_AUTOSTART", "0")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut keeper = keeper.spawn().expect("sh");
        let hold = keeper.stdin.take();
        let server = Self {
            dir,
            socket,
            keeper,
            hold,
        };
        let asked = Instant::now();
        loop {
            let mut status = Command::new("rex");
            for (name, _) in std::env::vars_os() {
                if name.as_encoded_bytes().starts_with(b"REX_") {
                    status.env_remove(name);
                }
            }
            status
                .env("REX_AUTOSTART", "0")
                .args(["-S", &listen, "--autostart=false", "--timeout", "10s"])
                .args(["server", "status", "--json"])
                .stdin(Stdio::null());
            if run(&mut status).status.success() {
                return server;
            }
            assert!(
                asked.elapsed() < Duration::from_secs(20),
                "the private mux server did not come up (set MAYKR_TEST_REX=skip to leave the rehearsal out): {}",
                fs::read_to_string(server.dir.join("server.log")).unwrap_or_default()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn pid(&self) -> Option<u32> {
        fs::read_to_string(self.dir.join("server.pid"))
            .ok()?
            .trim()
            .parse()
            .ok()
    }

    /// Ends the server and says whether its process is gone.
    fn stop(&mut self) -> bool {
        let pid = self.pid();
        drop(self.hold.take());
        let _ = self.keeper.wait();
        pid.is_none_or(|pid| !alive(pid))
    }
}

impl Drop for MuxServer {
    fn drop(&mut self) {
        self.stop();
    }
}

/// One line of what the stand-in sessions did.
#[derive(Debug, Clone)]
pub struct Line {
    pub seat: String,
    pub what: String,
}

impl Line {
    /// The process of a session, from the line it began with.
    fn pid(&self) -> Option<u32> {
        let pid = self.what.split("pid=").nth(1)?;
        pid.split(' ').next()?.parse().ok()
    }
}

/// The Slayer at a shell: `maykr` with a login in a home of the test.
#[derive(Debug, Clone)]
pub struct Slayer {
    maykr: PathBuf,
    home: PathBuf,
    daemon: String,
    project: String,
}

impl Slayer {
    /// The same Slayer, at work on another Project.
    pub fn on(&self, project: &str) -> Self {
        Self {
            project: project.to_owned(),
            ..self.clone()
        }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(&self.maykr);
        command
            .args(args)
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", "/usr/bin:/bin")
            .env("MAYKR_DAEMON", &self.daemon)
            .env("MAYKR_PROJECT", &self.project)
            .stdin(Stdio::null());
        command
    }

    /// One command; `None` when the daemon cannot be reached or refuses.
    pub fn ask(&self, args: &[&str]) -> Option<Value> {
        let mut line = args.to_vec();
        line.push("--json");
        let out = run(&mut self.command(&line));
        if !out.status.success() {
            return None;
        }
        serde_json::from_slice(&out.stdout).ok()
    }

    /// One command that must go well. A daemon that is being started
    /// again is waited for.
    pub fn ok(&self, args: &[&str]) -> Value {
        let asked = Instant::now();
        loop {
            let mut line = args.to_vec();
            line.push("--json");
            let out = run(&mut self.command(&line));
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                return serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}: {text}"));
            }
            let said = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            let away = said.contains("unreachable") || said.contains("cannot be reached");
            assert!(
                away && asked.elapsed() < Duration::from_secs(30),
                "maykr {}: {said}",
                args.join(" ")
            );
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// One command that must be refused: its exit code and all it said.
    pub fn refused(&self, args: &[&str]) -> (i32, String) {
        let out = run(&mut self.command(args));
        let said = [out.stdout, out.stderr].concat();
        let said = String::from_utf8_lossy(&said).into_owned();
        assert!(!out.status.success(), "maykr {}: {said}", args.join(" "));
        (out.status.code().unwrap_or(-1), said)
    }

    /// Previews a steering action and applies what the preview showed.
    pub fn steer(&self, how: &str, bead: &str) {
        let preview = self.ok(&[how, bead]);
        self.ok(&["apply", &text(&preview["token"])]);
    }

    /// The beads below one, in the order they were made.
    pub fn below(&self, parent: &str) -> Vec<String> {
        let list = self.ok(&["list", "--parent", parent]);
        let beads = list["beads"].as_array().cloned().unwrap_or_default();
        beads.iter().map(|bead| text(&bead["id"])).collect()
    }
}

static NEXT: AtomicU32 = AtomicU32::new(0);

pub struct Stage {
    play: Play,
    /// Where the daemon listens for another host, when it does.
    port: u16,
    root: PathBuf,
    config: PathBuf,
    state: PathBuf,
    remote: PathBuf,
    /// The stand-in for the hosted forge, where the remote is.
    pub forge: Forge,
    /// The tool that makes the worktrees, when there is one.
    worktree_tool: Option<PathBuf>,
    servers: Vec<(String, MuxServer)>,
    daemon: Option<Child>,
    /// What `maykrd check` and `maykrd init` printed.
    printed: String,
    began: Instant,
}

/// Every plain file below a directory.
fn below(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => files.extend(below(&entry.path())),
            Ok(kind) if kind.is_file() => files.push(entry.path()),
            _ => {}
        }
    }
    files
}

impl Stage {
    fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    pub fn arena_work(&self, arena: &str) -> PathBuf {
        self.root.join(format!("a-{arena}")).join("work")
    }

    /// The home of the mux server of an Arena.
    pub fn server_home(&self, arena: &str) -> PathBuf {
        self.root.join(format!("m-{arena}")).join("home")
    }

    fn maykrd(&self, args: &[&str]) -> Command {
        let mut command = Command::new(built("maykrd"));
        command
            .args(args)
            .env_clear()
            .env("HOME", self.path("daemon-home"))
            .env("PATH", "/usr/bin:/bin")
            .env("MAYKR_CONFIG_DIR", &self.config)
            .env("MAYKR_STATE_DIR", &self.state)
            .stdin(Stdio::null());
        command
    }

    fn git(&self, dir: &Path, args: &[&str]) -> String {
        let mut git = Command::new(git_program());
        git.current_dir(dir)
            .args([
                "-c",
                "user.name=The Slayer",
                "-c",
                "user.email=slayer@example.invalid",
            ])
            .args([
                "-c",
                "init.defaultBranch=main",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .env_clear()
            .env("HOME", self.path("git-home"))
            .env("PATH", "/usr/bin:/bin")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .stdin(Stdio::null());
        must(&mut git)
    }

    /// The first commit of a repository, with the hooks its Project has,
    /// on the main line of a bare one.
    fn seed(&self, name: &str, hooks: &str, bare: &str) {
        let seed = self.path("seed").join(name);
        fs::create_dir_all(seed.join(".config")).unwrap();
        self.git(&seed, &["init", "-q", "-b", "main"]);
        fs::write(seed.join("README.md"), format!("the {name}\n")).unwrap();
        fs::write(seed.join(".config/wt.toml"), hooks).unwrap();
        self.git(&seed, &["add", "README.md", ".config/wt.toml"]);
        self.git(&seed, &["commit", "-q", "-m", "Begin"]);
        self.git(&seed, &["push", "-q", bare, "main"]);
    }

    /// A stage in a new directory of its own.
    pub fn new(name: &str, play: Play) -> Self {
        Self::build(&Self::root_of(name), play, named_worktree_tool())
    }

    /// The same whose worktrees are plain git's, whatever tool is named.
    pub fn with_plain_git(name: &str, play: Play) -> Self {
        Self::build(&Self::root_of(name), play, None)
    }

    fn root_of(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "vr-{}-{}-{name}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
    }

    /// Builds the whole stage in a directory: the repository, the tools,
    /// the mux servers, the configuration. Nothing of the daemon runs yet.
    pub fn at(root: &Path, play: Play) -> Self {
        Self::build(root, play, named_worktree_tool())
    }

    fn build(root: &Path, play: Play, worktrees: Option<PathBuf>) -> Self {
        // Its links followed: a path is compared with what programs say.
        fs::create_dir_all(root).unwrap();
        let root = fs::canonicalize(root).unwrap();
        let forge = hosted::open(&root, play);
        let port = free_port();
        let mut stage = Self {
            play,
            port,
            config: root.join("config"),
            state: root.join("state"),
            remote: forge.on_disk("widget"),
            forge,
            worktree_tool: None,
            root,
            servers: Vec::new(),
            daemon: None,
            printed: String::new(),
            began: Instant::now(),
        };
        for dir in [
            "bin",
            "git-home",
            "daemon-home",
            "slayer-home",
            "seed",
            "config/slayer",
        ] {
            fs::create_dir_all(stage.path(dir)).unwrap();
        }

        // The Slayer's key, made here and now.
        let key = stage.path("slayer-home/key");
        let mut keygen = Command::new("/usr/bin/ssh-keygen");
        keygen
            .args(["-q", "-t", "ed25519", "-N", "", "-C", "rehearsal", "-f"])
            .arg(&key);
        must(&mut keygen);
        let public = fs::read_to_string(key.with_extension("pub")).unwrap();
        fs::write(
            stage.path("config/slayer/allowed_signers"),
            format!("slayer {public}"),
        )
        .unwrap();

        // The Project's repository: a bare remote with one commit.
        let remote = stage.remote.display().to_string();
        stage.seed("widget", &hooks::own_file(&stage.root), &remote);

        // The work store's tool behind a wrapper that notes every call.
        let tool = std::env::var_os("MAYKR_TEST_BD").map(PathBuf::from);
        let tool = tool.expect("MAYKR_TEST_BD names the work store tool to rehearse with");
        assert!(
            tool.is_file(),
            "MAYKR_TEST_BD is {}, which is no file",
            tool.display()
        );
        let wrapper = stage.path("bin/store-tool");
        maykr_testkit::copy_program(built("examples/storewrap"), &wrapper);
        let conf = format!(
            "{}\n{}\n",
            tool.display(),
            stage.path("store-calls.log").display()
        );
        fs::write(stage.path("bin/store-tool.conf"), conf).unwrap();

        // The stand-in in place of the harness's program.
        let harness = stage.path("bin/harness");
        let script = format!(
            "#!/bin/sh\n{}STANDIN_LOG='{}' STANDIN_TOKENS='{}' STANDIN_HOLD='{}' STANDIN_PLAY='{}' exec '{}' \"$@\"\n",
            stage.forge.every_way_out(),
            stage.path("standin.log").display(),
            stage.path("tokens-handed-out").display(),
            stage.path("hold").display(),
            if play == Play::Ten { "ten" } else { "one" },
            built("examples/standin").display()
        );
        maykr_testkit::put_program(&harness, script);

        // What stands for the way to another host.
        let far = stage.path("a-triton");
        let ssh = stage.path("bin/ssh");
        let wire = stage.path("m-triton");
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" >>'{0}/ssh-args.log'\nfor command in \"$@\"; do :; done\n\
             if [ -e '{0}/leave-when' ] && [ -e \"$(cat '{0}/leave-when')\" ]; then\n\
             mv '{0}/leave-when' '{0}/away'\nfi\n\
             if [ -e '{0}/away' ]; then echo hung >>'{0}/hung.log'; exec sleep 900; fi\n\
             tee -a '{0}/ssh-stdin.log' | env -i HOME='{1}/home' /bin/sh -c \"$command\"\n",
            wire.display(),
            far.display()
        );
        maykr_testkit::put_program(&ssh, script);

        // The Arenas, each with a mux server of its own.
        let arenas: &[(&str, &str)] = match play {
            Play::One => &[("ganymede", "\"daemon\", \"build\"")],
            Play::Ten => &[("ganymede", "\"daemon\""), ("triton", "\"build\"")],
        };
        let mut declared = String::new();
        for (arena, can) in arenas {
            let dir = stage.path(&format!("a-{arena}"));
            fs::create_dir_all(dir.join("home")).unwrap();
            // The state file of the harness, as a user who ran it has one.
            fs::write(dir.join("home/.claude.json"), "{}\n").unwrap();
            let server = MuxServer::start(stage.path(&format!("m-{arena}")));
            stage.the_user_has_a_login(&stage.path(&format!("m-{arena}/home")));
            declared.push_str(&format!(
                "[[arena]]\nname = \"{arena}\"\ncapabilities = [{can}]\nhome = \"{}\"\nwork = \"{}\"\nmux = \"socket:{}\"\n",
                dir.join("home").display(),
                dir.join("work").display(),
                server.socket.display()
            ));
            if *arena == "triton" {
                // Every command goes there, those of its mux too.
                declared.push_str(&format!(
                    "reach = \"ssh:agent@triton.invalid\"\ndaemon = \"tcp:127.0.0.1:{port}\"\n"
                ));
            }
            declared.push('\n');
            stage.servers.push(((*arena).to_owned(), server));
        }
        fs::write(stage.config.join("arenas.toml"), declared).unwrap();
        // The first install: a daemon that trusts its host, and listens for
        // the sessions of the other one.
        let listen = match play {
            Play::One => String::new(),
            Play::Ten => format!("trust = \"none\"\nlisten = \"127.0.0.1:{port}\"\n"),
        };
        // A directory that plays the mount of another host.
        let mount = stage.path("backup-mount");
        fs::create_dir_all(&mount).unwrap();
        fs::write(mount.join(maykr_daemon::TARGET_MARK), "").unwrap();
        let daemon = format!(
            "{listen}rhythm = 1\nlog_calls = true\nhud = false\n\n[backup]\nevery = 3600\nkeep = 3\nto = \"dir:{}\"\n",
            mount.display()
        );
        fs::write(stage.config.join("daemon.toml"), daemon).unwrap();

        let git = stage.daemon_git();
        let own = stage.path("session-bin");
        stage.session_programs(&own);
        match &worktrees {
            Some(wt) => println!("rehearsal: the worktrees are made by {}", wt.display()),
            None => println!("rehearsal: the worktrees are plain git's, made by the forge adapter"),
        }
        let guard = stage.path("bin/guard");
        place_guard(&guard);
        let mut programs = format!(
            "ssh = \"{}\"\nstore = \"{}\"\nmux = \"{}\"\ngit = \"{}\"\nmaykr = \"{}\"\nshim = \"{}\"\nguard = \"{}\"\npath = [\"{}\", \"/usr/bin\", \"/bin\"]\n\n[harness]\nclaude = \"{}\"\n",
            ssh.display(),
            wrapper.display(),
            on_path("rex").display(),
            git.display(),
            own.join("maykr").display(),
            built("maykr-shim").display(),
            guard.display(),
            git_program().parent().unwrap().display(),
            harness.display()
        );
        if let Some(wt) = &worktrees {
            programs.push_str(&format!(
                "\n[worktrees]\nprogram = \"{}\"\nhook_patience = {}\n",
                wt.display(),
                hooks::PATIENCE
            ));
        }
        stage.worktree_tool.clone_from(&worktrees);
        // The other host has its own programs, under paths of its own.
        if play == Play::Ten {
            let bin = far.join("bin");
            fs::create_dir_all(&bin).unwrap();
            // Not beside the shim: it takes a tool in its own directory for
            // a shim, and would find another git.
            let tools = far.join("tools");
            stage.session_programs(&tools);
            maykr_testkit::copy_program(built("maykr-shim"), bin.join("maykr-shim"));
            place_guard(&bin.join("guard"));
            maykr_testkit::copy_program(&harness, bin.join("harness"));
            std::os::unix::fs::symlink(on_path("rex"), bin.join("rex")).unwrap();
            programs.push_str(&format!(
                "\n[arena.triton]\nmux = \"{0}/rex\"\ngit = \"{1}/git\"\nmaykr = \"{1}/maykr\"\nshim = \"{0}/maykr-shim\"\nguard = \"{0}/guard\"\npath = [\"/usr/bin\", \"/bin\"]\n\n[arena.triton.harness]\nclaude = \"{0}/harness\"\n",
                bin.display(),
                tools.display()
            ));
            if let Some(wt) = &worktrees {
                std::os::unix::fs::symlink(wt, bin.join("wt")).unwrap();
                programs.push_str(&format!(
                    "\n[arena.triton.worktrees]\nprogram = \"{}/wt\"\n",
                    bin.display()
                ));
            }
        }
        fs::write(stage.config.join("tools.toml"), programs).unwrap();

        // The Project: the shipped roles, and what only the Slayer writes.
        stage
            .printed
            .push_str(&must(&mut stage.maykrd(&["init", "--project", "widget"])));
        let project = stage.config.join("projects/widget");
        fs::write(
            project.join("limits.toml"),
            "cap = 3\nreceipt_deadline = 60\nlease = 600\nmax_starts = 3\n",
        )
        .unwrap();
        fs::write(
            project.join("gate.toml"),
            "command = [\"/bin/sh\", \"-c\", \"test -f README.md\"]\ntime_limit = 60\n",
        )
        .unwrap();
        fs::write(
            project.join("forge.toml"),
            format!(
                "remote = \"{}\"\nbase = \"main\"\nrepository = \"{}\"\n\n[author]\nname = \"Stand-in Sentinel\"\nemail = \"sentinel@example.invalid\"\n",
                stage.forge.address("widget"),
                stage.forge.repository("widget")
            ),
        )
        .unwrap();
        stage.mint_file();
        hooks::approve_own(&stage.root, &project);

        // The check reads all of it, finds nothing wrong and writes nothing.
        let before = listing(&stage.root);
        let check = run(&mut stage.maykrd(&["check"]));
        let said = String::from_utf8_lossy(&check.stdout).into_owned();
        assert!(check.status.success(), "maykrd check:\n{said}");
        assert_eq!(before, listing(&stage.root), "maykrd check wrote something");
        stage.printed.push_str(&said);
        stage
    }

    /// What the running daemon has shipped of a Project, and what
    /// `maykrd check` says of its backups.
    pub fn backup_of(&self, project: &str) -> (usize, String) {
        let copies = fs::read_dir(self.path("backup-mount").join(project));
        let copies = copies.into_iter().flatten().flatten();
        let whole = copies.filter(|copy| !copy.file_name().to_string_lossy().starts_with('.'));
        let check = run(&mut self.maykrd(&["check"]));
        let said = String::from_utf8_lossy(&check.stdout).into_owned();
        let line = said
            .lines()
            .find(|line| line.contains(&format!("backup {project}")))
            .unwrap_or_default();
        (whole.count(), line.to_owned())
    }

    /// The processes the stage has started and still holds.
    pub fn pids(&self) -> Vec<u32> {
        let servers = self.servers.iter().filter_map(|(_, server)| server.pid());
        self.daemon.iter().map(Child::id).chain(servers).collect()
    }

    fn socket(&self) -> PathBuf {
        self.state.join("maykrd.sock")
    }

    /// Starts `maykrd` and waits until it answers.
    pub fn start_daemon(&mut self) {
        assert!(self.daemon.is_none(), "the daemon runs already");
        let log = fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(self.path("maykrd.log"));
        let mut command = self.maykrd(&[]);
        command.stderr(log.unwrap()).stdout(Stdio::null());
        self.daemon = Some(command.spawn().expect("maykrd"));
        let probe = self.slayer();
        let asked = Instant::now();
        while probe.ask(&["health"]).is_none() {
            let gone = self.daemon.as_mut().unwrap().try_wait().unwrap();
            assert!(
                gone.is_none() && asked.elapsed() < Duration::from_secs(60),
                "maykrd did not come up:\n{}",
                self.tail("maykrd.log", 30)
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// The daemon keeps a HUD on this host from its next start on: the real
    /// one, in the place `at`, so that another can be installed there.
    pub fn a_hud_stands(&self) -> PathBuf {
        let at = self.path("bin/maykr-hud");
        self.install_hud(&at);
        let file = self.config.join("daemon.toml");
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("hud = false\n"));
        fs::write(&file, text.replace("hud = false\n", "")).unwrap();
        let file = self.config.join("tools.toml");
        let text = fs::read_to_string(&file).unwrap();
        fs::write(&file, format!("hud = \"{}\"\n{text}", at.display())).unwrap();
        at
    }

    /// The Slayer switches it off, and starts the daemon again.
    pub fn no_hud_stands(&mut self) {
        let file = self.config.join("daemon.toml");
        let text = fs::read_to_string(&file).unwrap();
        fs::write(&file, format!("hud = false\n{text}")).unwrap();
        self.halt_daemon();
        self.start_daemon();
    }

    /// Puts the HUD of the build there, as an installation does: in one step
    /// in the place of the one that was there.
    pub fn install_hud(&self, at: &Path) {
        let new = at.with_extension("new");
        maykr_testkit::copy_program(built("maykr-hud"), &new);
        fs::rename(&new, at).unwrap();
    }

    /// `maykrd` with these words: its exit code, and all it said.
    pub fn daemon_says(&self, args: &[&str]) -> (Option<i32>, String) {
        let out = run(&mut self.maykrd(args));
        let said = [out.stdout, out.stderr].concat();
        let said = String::from_utf8_lossy(&said).into_owned();
        (out.status.code(), said)
    }

    /// `kill -9`: the daemon gets no chance to do anything.
    pub fn kill_daemon(&mut self) {
        let mut daemon = self.daemon.take().expect("a daemon to kill");
        let pid = daemon.id();
        daemon.kill().unwrap();
        daemon.wait().unwrap();
        assert!(!alive(pid));
        let mut log = fs::OpenOptions::new()
            .append(true)
            .open(self.path("maykrd.log"))
            .unwrap();
        writeln!(
            log,
            "0 rehearsal: maykrd (process {pid}) was killed with kill -9"
        )
        .unwrap();
    }

    /// Tells the daemon to stop and checks that it went in order.
    fn halt_daemon(&mut self) -> u32 {
        let mut daemon = self.daemon.take().expect("a daemon to stop");
        let pid = daemon.id();
        must(Command::new("/bin/kill").args(["-TERM", &pid.to_string()]));
        let status = daemon.wait().unwrap();
        assert!(
            status.success(),
            "maykrd ended with {status}:\n{}",
            self.tail("maykrd.log", 20)
        );
        assert!(!alive(pid));
        assert!(!self.socket().exists(), "the socket stayed behind");
        assert!(self.tail("maykrd.log", 3).contains("maykrd stops"));
        pid
    }

    /// The daemon the process would make over this home, made here.
    fn composed(&self) -> TheDaemon {
        let home = Home::from_env(|name| match name {
            "MAYKR_CONFIG_DIR" => Some(self.config.display().to_string()),
            "MAYKR_STATE_DIR" => Some(self.state.display().to_string()),
            _ => None,
        });
        compose(&home.unwrap()).unwrap().daemon
    }

    /// How many commands one beat sends to the second Arena. The process
    /// of the daemon rests meanwhile, so that nobody else asks for a beat,
    /// and the daemon it would make is made here. It beats twice: the
    /// first time takes up what waited, the second one is counted.
    pub fn commands_of_a_beat(&mut self) -> usize {
        self.halt_daemon();
        let mut daemon = self.composed();
        let mut sent = Vec::new();
        for rhythm in [0, 1000] {
            let now = maykrd::run::clock().unix_millis() + rhythm;
            let turn = daemon.turn(Timestamp::from_unix_millis(now));
            let turn = turn.expect("a beat is due");
            assert!(turn.beaten.is_ok(), "{:?}", turn.line());
            sent.push(self.sent());
        }
        drop(daemon);
        self.start_daemon();
        sent[1] - sent[0]
    }

    /// Tells the daemon to stop; then ends the mux servers and checks that
    /// every process is gone.
    pub fn stop_daemon(&mut self) {
        let pid = self.halt_daemon();
        for (arena, server) in &mut self.servers {
            assert!(server.stop(), "the mux server of {arena} still runs");
        }
        // Every session the stand-in played has ended.
        let pids: Vec<u32> = self.standin().iter().filter_map(Line::pid).collect();
        let asked = Instant::now();
        while pids.iter().any(|pid| is_a_standin(*pid)) && asked.elapsed() < Duration::from_secs(10)
        {
            std::thread::sleep(Duration::from_millis(100));
        }
        let left: Vec<&u32> = pids.iter().filter(|pid| is_a_standin(**pid)).collect();
        assert!(left.is_empty(), "sessions outlived the rehearsal: {left:?}");
        println!(
            "rehearsal: stopped and gone: maykrd ({pid}), {} mux servers, {} stand-in sessions",
            self.servers.len(),
            pids.len()
        );
    }

    /// The Slayer, who proved nothing: enough for the socket of a daemon
    /// that trusts its host.
    pub fn slayer(&self) -> Slayer {
        Slayer {
            maykr: built("maykr"),
            home: self.path("slayer-home"),
            daemon: format!("unix:{}", self.socket().display()),
            project: "widget".to_owned(),
        }
    }

    /// Who comes over the network without a token reaches the daemon and is
    /// nobody there, though the same daemon trusts its host.
    pub fn a_stranger_on_the_network_is_nobody(&self) {
        let slayer = self.slayer();
        assert!(slayer.ask(&["inbox"]).is_some());
        let stranger = Slayer {
            daemon: format!("tcp:127.0.0.1:{}", self.port),
            ..slayer
        };
        assert!(stranger.ask(&["health"]).is_some());
        assert_eq!(stranger.ask(&["inbox"]), None);
    }

    /// While the daemon runs, `maykrd check` has the `maykr` of the second
    /// Arena ask whether it answers at the address of the sessions there.
    pub fn the_check_reaches_the_daemon_from_there(&self) {
        let check = run(&mut self.maykrd(&["check"]));
        let said = String::from_utf8_lossy(&check.stdout);
        assert!(check.status.success(), "maykrd check:\n{said}");
        assert!(
            said.contains("the forge and the daemon from there"),
            "{said}"
        );
    }

    /// Writes a program that runs a command as the Slayer of this stage:
    /// their login, the daemon, and nothing else of who calls it.
    pub fn slayers_shell(&self, path: &Path) {
        let slayer = self.slayer();
        let script = format!(
            "#!/bin/sh\nexec /usr/bin/env -i HOME='{}' PATH='{}:/usr/bin:/bin' TERM=\"${{TERM:-dumb}}\" \\\n    \
             COLORTERM=\"${{COLORTERM:-}}\" LANG=\"${{LANG:-en_US.UTF-8}}\" MAYKR_DAEMON='{}' \\\n    \
             MAYKR_PROJECT='{}' MAYKR_DEMO='{}' \"$@\"\n",
            slayer.home.display(),
            build_dir().display(),
            slayer.daemon,
            slayer.project,
            self.root.display()
        );
        maykr_testkit::put_program(path, script);
    }

    /// What a client program finds around it on the Slayer's device.
    pub fn client_env(&self) -> maykr_client::Env {
        let slayer = self.slayer();
        let home = slayer.home.display().to_string();
        let login = maykr_client::login::path(|name| (name == "HOME").then(|| home.clone()));
        maykr_client::Env::new("maykr-hud")
            .with("MAYKR_DAEMON", slayer.daemon)
            .with_login_file(login.unwrap())
    }

    /// The Slayer proves who they are, in the two steps of the CLI, with
    /// the key in the home of the test. The token stays in that home.
    pub fn login(&self) -> Slayer {
        assert_eq!(self.play, Play::One, "that daemon trusts its host");
        let slayer = self.slayer();
        let challenge = text(&slayer.ok(&["login"])["challenge"]);
        let mut sign = Command::new("/usr/bin/ssh-keygen");
        sign.args(["-Y", "sign", "-n", "maykr-login", "-f"])
            .arg(self.path("slayer-home/key"))
            .env_clear()
            .env("HOME", self.path("slayer-home"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut sign = sign.spawn().unwrap();
        sign.stdin
            .take()
            .unwrap()
            .write_all(challenge.as_bytes())
            .unwrap();
        let signed = sign.wait_with_output().unwrap();
        assert!(signed.status.success());
        let proof = String::from_utf8(signed.stdout).unwrap();
        slayer.ok(&["login", "--challenge", &challenge, "--proof", &proof]);
        slayer
    }

    fn tail(&self, file: &str, lines: usize) -> String {
        let text = fs::read_to_string(self.path(file)).unwrap_or_default();
        let all: Vec<&str> = text.lines().collect();
        all[all.len().saturating_sub(lines)..].join("\n")
    }

    /// Asks again and again until `done` gives something.
    pub fn wait<T>(&self, what: &str, limit: Duration, mut done: impl FnMut() -> Option<T>) -> T {
        let asked = Instant::now();
        loop {
            if let Some(found) = done() {
                println!(
                    "rehearsal: +{:>3} s  {what}",
                    self.began.elapsed().as_secs()
                );
                return found;
            }
            assert!(
                asked.elapsed() < limit,
                "never came: {what}\n-- maykrd.log\n{}\n-- standin.log\n{}",
                self.tail("maykrd.log", 60),
                self.tail("standin.log", 60)
            );
            std::thread::sleep(Duration::from_millis(400));
        }
    }

    /// What the stand-in sessions did, in order.
    pub fn standin(&self) -> Vec<Line> {
        let text = fs::read_to_string(self.path("standin.log")).unwrap_or_default();
        let line = |line: &str| {
            let mut parts = line.splitn(3, '\t');
            let (_, seat, what) = (parts.next()?, parts.next()?, parts.next()?);
            Some(Line {
                seat: seat.to_owned(),
                what: what.to_owned(),
            })
        };
        text.lines().filter_map(line).collect()
    }

    /// Whether a program the stand-in played for a seat still runs.
    pub fn plays(&self, seat: &str) -> bool {
        let log = self.standin();
        let mut pids = log.iter().filter(|line| line.seat == seat);
        pids.any(|line| line.pid().is_some_and(is_a_standin))
    }

    /// From now on a session of the daemon's own that has done its work
    /// holds its report back, until `sessions_report`.
    pub fn sessions_hold_their_report(&self) {
        fs::write(self.path("hold"), "").unwrap();
    }

    pub fn sessions_report(&self) {
        fs::remove_file(self.path("hold")).unwrap();
    }

    /// How many sessions of a seat reported.
    pub fn sessions_reported(&self, seat: &str) -> usize {
        let reported = |line: &&Line| line.seat == seat && line.what.starts_with("reports ");
        self.standin().iter().filter(reported).count()
    }

    /// Checks that every session that started found the guard in its settings,
    /// and that it said no to what destroys and nothing to the other.
    pub fn every_session_has_its_guard(&self) {
        let log = self.standin();
        let count = |what: &str| log.iter().filter(|l| l.what.starts_with(what)).count();
        let started = count("started in ");
        assert!(started > 0, "no session started");
        let no = "the guard about `git reset --hard HEAD~1`: 2 maykr: refused: ";
        assert_eq!(count(no), started, "{log:#?}");
        assert_eq!(count("the guard about `git status`: 0 "), started);
    }

    /// The words the harness of the one session of a Project runs before a
    /// command, as its settings say them.
    pub fn guard_words(&self, project: &str) -> Vec<String> {
        let sessions = self.session_directories(project);
        assert_eq!(sessions.len(), 1, "{sessions:?}");
        let dir = self.state.join("projects").join(project).join("sessions");
        let settings = dir.join(&sessions[0]).join("settings.json");
        let settings = fs::read_to_string(settings).unwrap();
        let settings: Value = serde_json::from_str(&settings).unwrap();
        let hook = &settings["hooks"]["PreToolUse"][0]["hooks"][0];
        let args = hook["args"].as_array().unwrap().iter();
        std::iter::once(&hook["command"])
            .chain(args)
            .map(text)
            .collect()
    }

    /// Takes the guard's tool off the daemon's own host.
    pub fn takes_the_guard_away(&self) {
        fs::remove_file(self.path("bin/guard")).unwrap();
    }

    /// Checks that every session saw the answer to its report, but at most
    /// `cut_off` that a daemon killed in the middle could not answer, and
    /// that the daemon stopped every program after that.
    pub fn every_report_was_answered(&self, cut_off: usize) {
        let count = |what: &str| {
            let log = self.standin();
            log.iter().filter(|l| l.what.starts_with(what)).count()
        };
        let (reports, seen) = self.wait(
            "the answers to the reports",
            Duration::from_secs(10),
            || {
                let (reports, seen) = (count("reports "), count("saw the answer to its report"));
                (seen + cut_off >= reports).then_some((reports, seen))
            },
        );
        println!("rehearsal: {seen} of {reports} sessions saw the answer to their report");
        assert_eq!(count("was not stopped after its report"), 0);
    }

    /// The subjects of the commits on the remote's main line, newest first.
    pub fn main_line(&self) -> Vec<String> {
        let log = self.git(&self.remote, &["log", "--format=%s", "main"]);
        log.lines().map(str::to_owned).collect()
    }

    /// How often the journal says that the head of a bead landed.
    pub fn landings(&self, slayer: &Slayer, bead: &str) -> usize {
        let (mut since, mut landed) = (0u64, 0);
        loop {
            let page = slayer.ok(&["changes", "--since", &since.to_string()]);
            let changes = page["changes"].as_array().cloned().unwrap_or_default();
            let Some(last) = changes.last() else {
                return landed;
            };
            since = last["seq"].as_u64().expect("a number");
            for change in &changes {
                let what = change["what"].to_string();
                if change["bead"] == bead
                    && what.contains("landing_result")
                    && what.contains("landed")
                {
                    landed += 1;
                }
            }
        }
    }

    /// How many lines of the daemon's log hold this text.
    pub fn logged(&self, text: &str) -> usize {
        let log = fs::read_to_string(self.path("maykrd.log")).unwrap_or_default();
        log.lines().filter(|line| line.contains(text)).count()
    }

    /// How many requests of a verb the daemon answered.
    pub fn calls(&self, verb: &str) -> usize {
        let log = fs::read_to_string(self.path("maykrd.log")).unwrap_or_default();
        log.lines()
            .filter(|line| line.contains(&format!("call verb={verb} ")))
            .count()
    }

    /// No token and no proof is in anything the rehearsal's programs
    /// printed or logged, nor in the daemon's own token store, nor in what
    /// a mux server keeps. The one way a token takes to another host is the
    /// standard input of the command that writes its file there: there it
    /// is once for each session of that host, and no other secret is.
    pub fn no_secret_in_any_output(&self) {
        // What the sessions found in the files they were named, and the login
        // the Slayer's CLI keeps.
        let login = self.path("slayer-home/.config/maykr-cli/slayer-token");
        let login = (self.play == Play::One).then_some(login);
        let mut secrets = Vec::new();
        for file in std::iter::once(self.path("tokens-handed-out")).chain(login) {
            let text = fs::read_to_string(&file).unwrap_or_else(|e| panic!("{file:?}: {e}"));
            secrets.extend(text.lines().map(str::to_owned));
        }
        secrets.sort();
        secrets.dedup();
        assert!(
            secrets.len() >= 3 && secrets.iter().all(|token| token.len() >= 64),
            "the tokens of the sessions and of the login: {}",
            secrets.len()
        );
        assert!(self.state.join("tokens.json").is_file());
        let key = fs::read_to_string(self.path("slayer-home/key")).unwrap();
        secrets.extend(
            key.lines()
                .filter(|line| !line.starts_with("-----"))
                .map(str::to_owned),
        );
        let mut outputs = vec![("maykrd check and init".to_owned(), self.printed.clone())];
        let mut logs = vec![
            self.path("maykrd.log"),
            self.path("standin.log"),
            self.path("store-calls.log"),
            self.state.join("tokens.json"),
        ];
        for (_, server) in &self.servers {
            logs.push(server.dir.join("server.log"));
            // What went to the other host, where there was one.
            let args = server.dir.join("ssh-args.log");
            logs.extend(Some(args).filter(|log| log.is_file()));
        }
        let handed = fs::read_to_string(self.path("tokens-handed-out")).unwrap();
        let wire = fs::read_to_string(self.path("m-triton").join("ssh-stdin.log"));
        let wire = wire.unwrap_or_default();
        // A stopped session leaves no directory to count: the stand-in says
        // where it began.
        let there = format!("started in {}", self.arena_work("triton").display());
        let sessions = self.standin();
        let sessions = sessions.iter().filter(|line| line.what.starts_with(&there));
        let sessions = sessions.count();
        let mut sent = 0;
        for secret in &secrets {
            let times = wire.matches(secret.as_str()).count();
            assert!(times <= 1, "a secret went to the other host {times} times");
            assert!(times == 0 || handed.contains(secret.as_str()));
            sent += times;
        }
        assert_eq!(sent, sessions, "one token for each session there");
        for (_, server) in &self.servers {
            let files = below(&server.dir);
            assert!(!files.is_empty());
            for file in files.iter().filter(|file| !file.ends_with("ssh-stdin.log")) {
                let bytes = fs::read(file).unwrap_or_default();
                for secret in &secrets {
                    let found = bytes
                        .windows(secret.len())
                        .any(|at| at == secret.as_bytes());
                    assert!(!found, "a secret is in {}", file.display());
                }
            }
        }
        for log in logs {
            let text = fs::read_to_string(&log).unwrap_or_default();
            outputs.push((log.display().to_string(), text));
        }
        for (name, text) in &outputs {
            for secret in &secrets {
                assert!(!text.contains(secret.as_str()), "a secret is in {name}");
            }
        }
        println!(
            "rehearsal: {} tokens and the Slayer's key looked for in {} outputs: in none",
            secrets.len(),
            outputs.len()
        );
    }

    /// How many Sentinels have a directory of their session here, in the
    /// daemon's own tree, and there, in the second Arena.
    fn sentinels(&self) -> (usize, usize) {
        let count = |dir: PathBuf| {
            let entries = fs::read_dir(&dir).unwrap_or_else(|e| panic!("{dir:?}: {e}"));
            let names = entries.map(|entry| entry.unwrap().file_name());
            names
                .filter(|name| name.to_string_lossy().contains("sentinel"))
                .count()
        };
        (
            count(self.state.join("projects/widget/sessions")),
            count(self.arena_work("triton").join("widget/sessions")),
        )
    }

    /// While a Sentinel runs in the second Arena: what was made for its
    /// session is there, and nothing of it is in the daemon's own tree.
    /// Asked then, for a stopped session leaves no directory.
    pub fn the_sentinel_lives_on_the_second_arena(&self) {
        assert_eq!(self.sentinels(), (0, 1));
    }

    /// The second Arena was reached as another host: what was made for its
    /// sessions was there and went with them, and nothing that was sent
    /// there names a path of the daemon's host.
    pub fn second_arena_is_apart(&self) {
        self.wait(
            "the directory of the Sentinel's session to go",
            Duration::from_secs(30),
            || (self.sentinels() == (0, 0)).then_some(()),
        );
        let state = |arena: &str| {
            let file = self
                .root
                .join(format!("a-{arena}"))
                .join("home/.claude.json");
            fs::read_to_string(file).unwrap()
        };
        let work = |arena: &str| self.arena_work(arena).display().to_string();
        assert!(state("triton").contains(&work("triton")));
        assert!(!state("ganymede").contains(&work("triton")));

        let sent = |name: &str| fs::read_to_string(self.path("m-triton").join(name)).unwrap();
        let (args, stdin) = (sent("ssh-args.log"), sent("ssh-stdin.log"));
        let own = [
            "state",
            "config",
            "bin",
            "daemon-bin",
            "session-bin",
            "daemon-home",
            "a-ganymede",
            "forge",
        ];
        let mut own: Vec<String> = (own.iter())
            .map(|name| self.path(name).display().to_string())
            .collect();
        own.push(build_dir().display().to_string());
        for path in own {
            assert!(!args.contains(&path), "{path} was sent there");
            assert!(!stdin.contains(&path), "{path} was sent there");
        }
        assert!(
            !args.contains(&work("triton")),
            "a call stood on the command line"
        );
        println!(
            "rehearsal: {} commands went to the second arena",
            self.sent()
        );
    }

    /// How many commands went to the second Arena.
    fn sent(&self) -> usize {
        let args = fs::read_to_string(self.path("m-triton/ssh-args.log")).unwrap_or_default();
        args.lines().filter(|line| *line == "agent").count()
    }

    /// The second Arena stops answering once this is there: from then on
    /// every command there hangs, and nothing of it is done. Its mux is
    /// asked at every beat, so no number of commands says how far a start
    /// has come.
    pub fn triton_leaves_when(&self, there: &Path) {
        let leave = self.path("m-triton/leave-when");
        fs::write(leave, there.display().to_string()).unwrap();
    }

    /// How many commands hung there.
    pub fn hung(&self) -> usize {
        let hung = fs::read_to_string(self.path("m-triton/hung.log")).unwrap_or_default();
        hung.lines().count()
    }

    pub fn triton_is_away(&self) -> bool {
        self.path("m-triton/away").exists()
    }

    pub fn triton_returns(&self) {
        fs::remove_file(self.path("m-triton/away")).unwrap();
    }

    /// The files below the second Arena's work directory whose name says
    /// that they hold a token.
    pub fn tokens_on_triton(&self) -> Vec<String> {
        let files = below(&self.arena_work("triton")).into_iter();
        let names = files.filter_map(|path| Some(path.file_name()?.to_str()?.to_owned()));
        names.filter(|name| name.starts_with("token")).collect()
    }

    /// Prints what the Slayer asked for: is the store the bottleneck.
    pub fn report(&self, title: &str) {
        let calls = fs::read_to_string(self.path("store-calls.log")).unwrap_or_default();
        // When each call began and ended, in microseconds, and its verb.
        let noted: Vec<(u128, u128, &str)> = calls
            .lines()
            .filter_map(|line| {
                let mut parts = line.split(' ');
                let (began, ended) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
                Some((began, ended, parts.nth(1).unwrap_or("?")))
            })
            .collect();
        let mut spans: Vec<(u128, u128)> = noted.iter().map(|(b, e, _)| (*b, *e)).collect();
        spans.sort_unstable();
        let mut took: Vec<u128> = spans.iter().map(|(began, ended)| ended - began).collect();
        took.sort_unstable();
        let median = took.get(took.len() / 2).copied().unwrap_or(0);
        let worst = noted.iter().max_by_key(|(began, ended, _)| ended - began);
        let (worst, worst_verb) = worst.map_or((0, "?"), |(b, e, verb)| (e - b, *verb));
        // The making of a store happens once per Project: the worst of
        // the calls a running factory makes is the worst of the others.
        let daily = noted.iter().filter(|(_, _, verb)| *verb != "init");
        let daily = daily
            .map(|(began, ended, _)| ended - began)
            .max()
            .unwrap_or(0);
        let peak = peak(&spans);

        let log = fs::read_to_string(self.path("maykrd.log")).unwrap_or_default();
        let field = |line: &str, name: &str| -> Option<u64> {
            let rest = line.split(&format!("{name}=")).nth(1)?;
            rest.split(' ').next()?.parse().ok()
        };
        let answered: Vec<(u64, u64, &str, &str)> = log
            .lines()
            .filter(|line| line.contains(" call verb="))
            .filter_map(|line| {
                let verb = line.split("verb=").nth(1)?.split(' ').next()?;
                let behind = line.split("behind=\"").nth(1);
                let behind = behind.and_then(|rest| rest.split('"').next());
                Some((
                    field(line, "waited_ms")?,
                    field(line, "took_ms")?,
                    verb,
                    behind.unwrap_or("nothing"),
                ))
            })
            .collect();
        let waited = answered.iter().max_by_key(|(waited, ..)| *waited);
        let slowest = answered.iter().max_by_key(|(_, took, ..)| *took);
        let beat = log
            .lines()
            .filter(|line| line.contains(" beat "))
            .filter_map(|line| field(line, "took_ms"))
            .max();
        println!();
        println!("== {title}");
        println!(
            "   wall clock                        {} s",
            self.began.elapsed().as_secs()
        );
        println!("   store-tool calls                  {}", spans.len());
        println!(
            "   store-tool call, median           {:.1} ms",
            median as f64 / 1000.0
        );
        println!(
            "   store-tool call, worst            {:.1} ms ({worst_verb}); {:.1} ms without the making of a store",
            worst as f64 / 1000.0,
            daily as f64 / 1000.0
        );
        println!("   store-tool processes at once      {peak} at most");
        println!("   API calls answered                {}", answered.len());
        if let Some((ms, _, verb, behind)) = waited {
            println!("   longest an API call waited        {ms} ms ({verb}, behind: {behind})");
        }
        // The longest wait behind each kind of job.
        let mut kinds: std::collections::BTreeMap<&str, u64> = std::collections::BTreeMap::new();
        for (ms, _, _, behind) in &answered {
            let longest = kinds.entry(behind).or_default();
            *longest = (*longest).max(*ms);
        }
        for (behind, ms) in kinds.iter().filter(|(_, ms)| **ms >= 500) {
            println!("     behind {behind:<27} {ms} ms");
        }
        let kept = log.lines().filter(|line| line.contains(" backup "));
        if let Some(ms) = kept.filter_map(|line| field(line, "took_ms")).max() {
            println!("   longest piece of a backup         {ms} ms");
        }
        if let Some((_, ms, verb, _)) = slowest {
            println!("   longest an API call took          {ms} ms ({verb})");
        }
        if let Some(ms) = beat {
            println!("   longest beat that did something   {ms} ms");
        }
        println!();
        assert!(!spans.is_empty(), "no call of the store tool was noted");
        assert_eq!(peak, 1, "two calls of the store tool ran at once");
    }
}

/// The most spans that lie over one another at any moment.
pub fn peak(spans: &[(u128, u128)]) -> usize {
    let mut edges: Vec<(u128, i32)> = Vec::new();
    for (began, ended) in spans {
        edges.push((*began, 1));
        edges.push((*ended, -1));
    }
    // An end before a beginning at the same instant: they did not overlap.
    edges.sort_unstable();
    let (mut now, mut most) = (0i32, 0i32);
    for (_, step) in edges {
        now += step;
        most = most.max(now);
    }
    usize::try_from(most).unwrap_or(0)
}

/// A port of the loopback that is free now.
fn free_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

/// Every file below a directory with its size and the time it was last
/// changed: what a program that wrote something would have changed.
fn listing(dir: &Path) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
    let mut found = Vec::new();
    let mut open = vec![dir.to_owned()];
    while let Some(dir) = open.pop() {
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                open.push(path.clone());
            }
            // The mux servers write their own logs meanwhile.
            if !path
                .components()
                .any(|part| part.as_os_str().to_string_lossy().starts_with("m-"))
            {
                found.push((path, meta.len(), meta.modified().unwrap()));
            }
        }
    }
    found.sort();
    found
}

impl Drop for Stage {
    fn drop(&mut self) {
        if let Some(mut daemon) = self.daemon.take() {
            let _ = daemon.kill();
            let _ = daemon.wait();
        }
        for (_, server) in &mut self.servers {
            server.stop();
        }
        if std::env::var_os("MAYKR_REHEARSAL_KEEP").is_some() || std::thread::panicking() {
            println!("rehearsal: the stage is kept in {}", self.root.display());
        } else {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
}
