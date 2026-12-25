//! One test against the real `claude` program. It is not part of the
//! check: it runs only when `MAYKR_TEST_CLAUDE` says so, because it starts
//! a model session and spends a little of the Arena user's subscription
//! (one short first message, the smallest model, one tool call). Only the
//! part that tries the trust writer runs in the check too, on a made-up
//! state file.
//!
//! ```text
//! MAYKR_TEST_CLAUDE=1 cargo test -p maykr-harness-claude --test real -- --include-ignored --nocapture
//! ```
//!
//! What it shows that no fake can: that the installed program, started
//! as the plan says in a terminal of the mux, stops at no question, acts
//! on its first message, has the settings of the session's file in force
//! (a variable of its `env` and the rule that lets it run `maykr`), tells
//! the mux its status by itself, and writes its transcript where it always
//! does.
//!
//! The mux is the real adapter on a server of this test alone: its own
//! socket and state in a throwaway directory. The shared server of the
//! account is never named.
//!
//! The home is the real one with `=1`, and the test writes nothing there
//! itself: it runs only in a directory the program trusts already, and
//! tries the trust writer on a copy of the state file. What is written
//! under the real home is what the program writes for itself: the
//! transcript and its bookkeeping. With `=home` the program gets a home
//! of the test's own with a copy of the state file, so that the trust the
//! adapter writes is what lets it start; that works only where the
//! program finds its login without the real home.
//!
//! `MAYKR_TEST_CLAUDE_BIN` names the program when it is not the `claude`
//! on the `PATH`.

mod support;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::{Duration, Instant};

use maykr_core::harness::{Ask, Conversation, Plan};
use maykr_core::harness_config::{Host, Layers, Profile, Trusted};
use maykr_core::{
    ArenaName, BlockedOn, Harness, HarnessConfig, LaunchSpec, Mux, ProgramStatus, SessionState,
    Source, Started, SummonId,
};
use maykr_harness_claude::trust::{is_trusted, state_file};
use maykr_harness_claude::{ClaudeHarness, PROFILE};
use maykr_mux_rex::{RexMux, Server};
use serde_json::{Value as Json, json};
use support::{STATE, Scratch, object, one_project_more, settings_of};

/// The variable that switches the test on: `1` or `home`.
const SWITCH: &str = "MAYKR_TEST_CLAUDE";

/// The variable that names the program.
const PROGRAM: &str = "MAYKR_TEST_CLAUDE_BIN";

/// The variable of the session's settings the test looks for.
const PROBE: &str = "MAYKR_REAL_TEST";

/// Words of the questions the program asks at a start, as its windows
/// show them: about the directory, the login, and the first setup.
const QUESTIONS: &[&str] = &[
    "trust this folder",
    "Do you trust",
    "Select login method",
    "Choose the text style",
    "Press Enter to continue",
];

/// The list of keychains of a user of a Mac, as the system keeps it in
/// the preferences of the home, with one keychain in it.
const SEARCH_LIST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>DLDBSearchList</key>
	<array>
		<dict>
			<key>DbName</key>
			<string>KEYCHAIN</string>
			<key>GUID</key>
			<string>{87191ca0-0fc9-11d4-849a-000502b52122}</string>
			<key>SubserviceType</key>
			<integer>6</integer>
		</dict>
	</array>
</dict>
</plist>
"#;

/// The `claude` the test runs: the one named, or the first on the `PATH`.
fn program() -> PathBuf {
    if let Some(named) = std::env::var_os(PROGRAM) {
        return PathBuf::from(named);
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let found = std::env::split_paths(&path)
        .map(|dir| dir.join("claude"))
        .find(|candidate| candidate.is_file());
    found.unwrap_or_else(|| panic!("no claude on the PATH: set {PROGRAM}"))
}

/// A mux server of this test alone, as the tests of the mux adapter start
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

/// Lua: the text on the terminal of every session in the namespace.
const SCREEN: &str = r#"
local marks = rex.args.namespace .. " "
local prefix = rex.args.namespace .. "/"
local text = ""
for _, s in ipairs(assert(rex.call("session.list")).sessions or {}) do
  if s.label:sub(1, #prefix) == prefix then
    assert(rex.call("session.attach", { session_id = s.session_id }))
    local blocks = assert(rex.call("session.list_blocks", { session_id = s.session_id }))
    for _, b in ipairs(blocks.blocks or {}) do
      if b.label:sub(1, #marks) == marks then
        local shown = assert(rex.call("block.method", {
          session_id = s.session_id, block_id = b.block_id,
          method = "format", args = { format = "text", trim = true },
        }))
        text = text .. shown.content
      end
    end
  end
end
return { text = text }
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
        while !started.tool(&["server", "status", "--json"], None).0 {
            let log = std::fs::read_to_string(started.dir.join("server.log")).unwrap_or_default();
            assert!(
                asked.elapsed() < Duration::from_secs(20),
                "no mux server: {log}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        started
    }

    /// Runs the mux tool against this server, and only this one.
    fn tool(&self, args: &[&str], stdin: Option<&str>) -> (bool, String) {
        let mut command = Command::new("rex");
        for (name, _) in std::env::vars_os() {
            if name.as_encoded_bytes().starts_with(b"REX_") {
                command.env_remove(name);
            }
        }
        command
            .env("REX_AUTOSTART", "0")
            .args(["-S", &self.address, "--autostart=false", "--timeout", "10s"])
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .stdin(Stdio::piped());
        let mut child = command.spawn().expect("the mux tool is installed");
        let mut pipe = child.stdin.take().expect("a pipe");
        if let Some(text) = stdin {
            use std::io::Write;
            pipe.write_all(text.as_bytes()).expect("the script is read");
        }
        drop(pipe);
        let output = child.wait_with_output().expect("the tool ends");
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        (output.status.success(), text)
    }

    /// What the terminals of the namespace show.
    fn screen(&self, namespace: &str) -> String {
        let arguments = json!({ "namespace": namespace }).to_string();
        let (ok, text) = self.tool(&["do", "-", "--args", &arguments], Some(SCREEN));
        if !ok {
            return "(the screen could not be read)".to_owned();
        }
        let shown: Json = serde_json::from_str(&text).unwrap_or_default();
        shown["text"].as_str().unwrap_or_default().to_owned()
    }
}

impl Drop for PrivateServer {
    fn drop(&mut self) {
        // Closing its input tells the keeper to end the server.
        drop(self.alive.take());
        let _ = self.keeper.wait();
    }
}

/// Removes a directory when the test is over, however it ends.
struct Removed(PathBuf);

impl Drop for Removed {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The lines of a transcript.
fn lines(file: &Path) -> Vec<Json> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let parsed = text
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok());
    parsed.collect()
}

/// The transcript of a conversation below a home, wherever the program
/// put it among its projects.
fn transcript(home: &Path, conversation: &str) -> Option<PathBuf> {
    let projects = std::fs::read_dir(home.join(".claude/projects")).ok()?;
    let name = format!("{conversation}.jsonl");
    let mut files = projects.flatten().map(|project| project.path().join(&name));
    files.find(|file| file.is_file())
}

/// The trust writer, on a copy of a state file: one entry more, and
/// every other byte as it was.
fn try_the_writer_on_a_copy(harness: &ClaudeHarness, real: &Host, scratch: &Scratch) -> Host {
    let copy = Host {
        home: scratch.dir("home"),
    };
    std::fs::create_dir_all(copy.home.join(".claude")).expect("the harness's directory");
    let file = state_file(&copy);
    std::fs::copy(state_file(real), &file).expect("a copy of the state file");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).expect("private");
    let before = std::fs::read_to_string(&file).expect("the state in text");
    let dir = scratch.dir("work");

    assert_eq!(harness.trust(&copy, &dir), Ok(Trusted::New));

    let after = std::fs::read_to_string(&file).expect("the state in text");
    // Neither text is shown: the file is private.
    assert!(
        one_project_more(&before, &after, &dir),
        "the writer changed more than one entry of the state"
    );
    assert_eq!(harness.trust(&copy, &dir), Ok(Trusted::Already));
    eprintln!(
        "the trust writer: one entry added to a copy of the state file ({} keys, {} projects), \
         every other byte unchanged",
        object(&file).len(),
        (object(&file)["projects"])
            .as_object()
            .map_or(0, |projects| projects.len() - 1)
    );
    copy
}

/// The part of the test that needs no program, on a made-up state file:
/// so what it says of the writer is tried in every check.
#[test]
fn the_writer_is_compared_byte_for_byte() {
    let scratch = Scratch::new("copy");
    let real = scratch.host("made-up");
    std::fs::write(state_file(&real), STATE.replace('@', "")).expect("a state file");
    try_the_writer_on_a_copy(&support::harness(), &real, &scratch);
}

#[test]
#[ignore = "full check: needs the real claude, and only when asked"]
fn the_real_program_starts_without_a_question_and_acts_on_its_first_message() {
    let own_home = match std::env::var(SWITCH).as_deref() {
        Ok("1") => false,
        Ok("home") => true,
        _ => {
            let why = format!("set {SWITCH}=1 to start one real model session");
            return maykr_testkit::not_run(&why);
        }
    };
    let real = Host {
        home: PathBuf::from(std::env::var_os("HOME").expect("a home")),
    };
    let scratch = Scratch::new("real");
    let bin = scratch.dir("bin");
    let harness = ClaudeHarness {
        program: program(),
        path: vec![
            bin.clone(),
            PathBuf::from("/usr/bin"),
            PathBuf::from("/bin"),
        ],
    };
    let copy = try_the_writer_on_a_copy(&harness, &real, &scratch);

    // Where the session works, and whose home it has.
    let (host, work, _cleared) = if own_home {
        // The login of the account lies in the keychain of the user, and
        // the system finds that through the home: the test's home names
        // the keychain where it is. Nothing of it is copied or read by
        // the test. (A link to the directory of the keychains was tried
        // first: the keychain is then found, and counts as locked.)
        let keychain = real.home.join("Library/Keychains/login.keychain-db");
        if keychain.is_file() {
            let preferences = copy.home.join("Library/Preferences");
            std::fs::create_dir_all(&preferences).expect("a directory");
            let list = SEARCH_LIST.replace("KEYCHAIN", keychain.to_str().expect("text"));
            std::fs::write(preferences.join("com.apple.security.plist"), list).expect("a list");
        }
        // The adapter's own trust is what lets the program start.
        (copy, scratch.dir("work"), None)
    } else {
        // The copy has done its work, and holds what is private.
        std::fs::remove_dir_all(&copy.home).expect("the copy goes");
        // A directory of this checkout: the program trusts it already,
        // or the test stops here. It never writes the real state file.
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let root = root.canonicalize().expect("the checkout");
        let work = root.join(format!("target/maykr-real-test-{}", std::process::id()));
        std::fs::create_dir_all(&work).expect("a work directory");
        let cleared = Removed(work.clone());
        let trusted = is_trusted(&state_file(&real), &work, &real.home);
        assert_eq!(
            trusted,
            Ok(true),
            "the test cannot be run safely: {} is not trusted by the program of this user, and \
             the test does not write the real state file",
            root.display()
        );
        (real.clone(), work, Some(cleared))
    };
    assert!(is_trusted(&state_file(&host), &work, &host.home).expect("a state file"));

    // A stand-in for the CLI: what the session is told to run first.
    let maykr = bin.join("maykr");
    let script = format!("#!/bin/sh\necho \"brief: probe=${PROBE}\"\n");
    std::fs::write(&maykr, script).expect("a script");
    std::fs::set_permissions(&maykr, std::fs::Permissions::from_mode(0o755)).expect("a program");

    // The configuration: the global layer maykr ships, and a role layer
    // with the one setting the test looks for.
    let salt = maykr_daemon::launch::random().expect("random bytes");
    let nonce = format!("probe-{:016x}", salt as u64);
    // And one that shows without the model: a line at the foot of the
    // window, which the program fills with what a command prints.
    let foot = format!("foot-{:016x}", (salt >> 64) as u64);
    let role = format!(
        "[managed]\n\"env.{PROBE}\" = \"{nonce}\"\n\
         statusLine = {{ type = \"command\", command = \"echo {foot}\" }}\n"
    );
    let layers = Layers {
        global: Profile::parse(PROFILE).expect("the shipped profile"),
        project: Profile::default(),
        role: Profile::parse(&role).expect("a layer"),
    };
    let summon: SummonId = "42:r4-assign:sentinel@maykr/maykr-12"
        .parse()
        .expect("a summon id");
    let ask = Ask {
        role: summon.seat().role.clone(),
        seat: summon.seat().clone(),
        bead: "maykr-12".parse().expect("a bead id"),
        brief: summon.clone(),
        prompt: "This is a test of a start. Do exactly what you are asked, once.".to_owned(),
        opening: "Run `maykr brief` now, alone on its line. Then answer with the line it printed \
                  and the word over."
            .to_owned(),
        // Nothing but the CLI: every other tool is denied without a
        // question.
        may: Vec::new(),
        asks: false,
        yolo: false,
        model: Some("haiku".to_owned()),
        conversation: Conversation::Fresh,
        profile: layers.effective().expect("layers"),
        session_dir: scratch.dir("session"),
        work_dir: work.clone(),
        salt,
    };
    let plan: Plan = harness.plan(&ask).expect("a plan");
    for file in &plan.files {
        std::fs::write(&file.path, &file.text).expect("a file of the plan");
    }
    let conversation = plan.conversation.clone().expect("a conversation").0;

    // The mux: the real adapter, on a server of this test alone.
    let server = PrivateServer::start(scratch.dir("mux"));
    let arena: ArenaName = "triton".parse().expect("an arena name");
    let namespace = format!("real{}", std::process::id());
    let mut mux = RexMux::new(&["/usr/bin/true"])
        .expect("a command")
        .with_namespace(&namespace)
        .expect("a namespace")
        .with_arena(arena.clone(), server.server.clone());
    let mut spec = LaunchSpec::for_summon(&summon, &ask.bead);
    spec.run.command = plan.command.clone();
    spec.run.env = plan.env.clone();
    spec.run.dir = Some(work.clone());
    // What a login shell of the Arena user gives every program.
    let home = host.home.to_str().expect("text").to_owned();
    let given = [
        ("HOME", home.as_str()),
        ("LANG", "en_US.UTF-8"),
        ("TERM", "xterm-256color"),
    ];
    for (name, value) in given {
        spec.run.env.insert(name.to_owned(), value.to_owned());
    }
    for name in ["USER", "LOGNAME", "SHELL"] {
        if let Ok(value) = std::env::var(name) {
            spec.run.env.insert(name.to_owned(), value);
        }
    }
    assert_eq!(mux.start(&arena, &summon, &spec), Ok(Started::New));

    // Nobody types anything. The transcript says when the first message
    // was acted on; the screen says what stands in the way when it is not.
    let asked = Instant::now();
    let (mut found, mut answered) = (None, false);
    while asked.elapsed() < Duration::from_secs(150) && !answered {
        std::thread::sleep(Duration::from_millis(500));
        found = found.or_else(|| transcript(&host.home, &conversation));
        let all = found.as_deref().map(lines).unwrap_or_default();
        let ran = all.iter().position(|line| {
            line["type"] == "user" && line["message"]["content"].to_string().contains(&nonce)
        });
        answered = ran.is_some_and(|ran| {
            all[ran..].iter().any(|line| {
                line["type"] == "assistant" && line["message"]["stop_reason"] == "end_turn"
            })
        });
        if mux.state(&arena, &summon) != SessionState::Running {
            break;
        }
        // A question on the screen is not waited out, nor a login that
        // is not there.
        let shown = server.screen(&namespace);
        let stuck = |words: &&str| shown.contains(*words);
        if QUESTIONS.iter().any(stuck) || shown.contains("Not logged in") {
            break;
        }
    }
    // The status the program has told its terminal by now: nothing told it
    // to, and the session has no hook.
    let mut status = mux.view(&arena, &summon).status;
    for _ in 0..50 {
        if status.source == Source::Tool && status.what != ProgramStatus::Working {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
        status = mux.view(&arena, &summon).status;
    }
    eprintln!("the status: {status:?}");
    let screen = server.screen(&namespace);
    let state = mux.state(&arena, &summon);
    eprintln!(
        "--- the screen after {:?} ---\n{screen}\n---",
        asked.elapsed()
    );
    let all = found.as_deref().map(lines).unwrap_or_default();

    // What it cost: the tokens of each answer of the model, once.
    let mut usage = std::collections::BTreeMap::new();
    for line in all.iter().filter(|line| line["type"] == "assistant") {
        let message = &line["message"];
        usage.insert(message["id"].to_string(), message["usage"].clone());
    }
    let sum = |name: &str| -> u64 { usage.values().filter_map(|u| u[name].as_u64()).sum() };
    eprintln!(
        "cost: {} answers of the model; tokens in {} (cache written {}, cache read {}), out {}",
        usage.len(),
        sum("input_tokens"),
        sum("cache_creation_input_tokens"),
        sum("cache_read_input_tokens"),
        sum("output_tokens")
    );

    // The program is still there, waiting for the next message: it is
    // the terminal program, and a person may attach and type.
    assert_eq!(state, SessionState::Running, "the program did not stay");
    mux.stop(&arena, &summon).expect("the session is stopped");
    // No question stood on the screen.
    for question in QUESTIONS {
        assert!(!screen.contains(question), "{question}");
    }
    // The settings of the session's file were in force: its status line
    // is on the screen, and the mode that denies without a question.
    assert!(screen.contains(&foot), "the status line is not shown");
    assert!(
        screen.contains("don't ask on"),
        "the permission mode is not shown"
    );
    let file = found.unwrap_or_else(|| panic!("no transcript of {conversation}"));
    eprintln!("transcript: {}", file.display());

    // The transcript is where the program always writes it: below its
    // own directory in the home, under the directory it worked in.
    assert!(file.starts_with(host.home.join(".claude/projects")));
    let project = file.parent().and_then(Path::file_name).expect("a project");
    let leaf = work
        .file_name()
        .expect("a name")
        .to_string_lossy()
        .replace('.', "-");
    assert!(project.to_string_lossy().ends_with(&leaf), "{project:?}");
    // Its first line of the user is the first message.
    let first = all.iter().find(|line| line["type"] == "user");
    let first = first.expect("a message")["message"]["content"].to_string();
    assert!(first.contains("This is a test of a start."), "{first}");
    assert!(first.contains("Run `maykr brief` now"), "{first}");

    // The daemon knows what the program does, from the program itself.
    assert_eq!(settings_of(&plan.files)["hooks"], json!({}));
    assert_eq!(status.source, Source::Tool, "{status:?}");
    if screen.contains("Not logged in") {
        let login = ProgramStatus::Blocked(BlockedOn::Login);
        assert_eq!(status.what, login);
    }

    // So far no model was needed. From here on it is.
    assert!(
        !screen.contains("Not logged in"),
        "the program has no login in this home: the first message was sent and not answered"
    );
    assert!(
        answered,
        "the first message was not acted on within the time"
    );
    // The variable of the settings' `env` reached the tool, and the rule
    // for the CLI let it run.
    let said = format!("brief: probe={nonce}");
    let printed = all.iter().any(|line| line.to_string().contains(&said));
    assert!(printed, "the stand-in CLI did not print {said}");
}
