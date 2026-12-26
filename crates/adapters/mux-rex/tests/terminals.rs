//! The rex adapter passes the contract of the Terminals facade, on a rex
//! server that is private to this test process (see `support`): it finds a
//! terminal a person opened, and types into none it was not shown.
//!
//! `MAYKR_TEST_REX=skip` leaves these tests out, for a machine without rex.

mod support;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use maykr_core::{ArenaName, DialogKind, Seen, Sent, SessionState, TerminalError, Terminals};
use maykr_mux_rex::RexMux;
use maykr_testkit::mux_contract::Shown;
use maykr_testkit::terminals_contract::{Opened, TerminalsBench};
use serde_json::json;
use support::{KeptDir, PrivateServer, Reached, STAND_IN, arena, next, skipped, wait_until};

/// The server all tests of this process share. Each bench labels what it
/// opens with a name of its own.
fn server() -> &'static PrivateServer {
    static SERVER: OnceLock<PrivateServer> = OnceLock::new();
    SERVER.get_or_init(|| PrivateServer::start("terminals", &["--max-sessions", "0"]))
}

/// Lua: a session as a person opens one, with one terminal that runs an
/// interactive shell. Nothing of it carries a label of maykr's. Where
/// `rex.args.stays` is set, the terminal stays open when its shell is over.
const OPEN: &str = r#"
local options = { shell = "none", login = false, command = { "/bin/sh", "-i" } }
if rex.args.stays then options.exit = { on_completion = false } end
return assert(rex.call("session.create", {
  label = rex.args.label,
  initial_windows = { {
    window_label = "w",
    layout = rex.layout.block{
      flavor = "com.superlogical.terminal.shell",
      label = rex.args.terminal,
      options = options,
    },
  } },
}))
"#;

/// Lua: the terminal `rex.args` names, attached to.
const AT: &str = r#"
local at = { session_id = rex.args.session, block_id = rex.args.block }
assert(rex.call("session.attach", { session_id = at.session_id }))
"#;

const WRITE: &str = r#"
at.method = "write"
at.args = { data = rex.args.data }
assert(rex.call("block.method", at))
"#;

const SCREEN: &str = r#"
at.method = "format"
at.args = { format = "text", trim = true }
return { text = assert(rex.call("block.method", at)).content }
"#;

const CLOSE: &str = r#"
assert(rex.call("block.close", at))
"#;

/// Which process the server says is in front, and which one it started.
const FRONT: &str = r#"
at.method = "process"
local p = assert(rex.call("block.method", at))
return { child = (p.child or {}).pid, front = (p.foreground or {}).pid }
"#;

/// Whether the program the terminal was opened with is over, and what the
/// server calls the one in front.
const PROCESS: &str = r#"
at.method = "process"
local p = assert(rex.call("block.method", at))
return { over = p.last_exit ~= nil, front = (p.foreground or {}).name }
"#;

/// The bench of the Terminals contract on a rex server: `ganymede` is a
/// server that can be reached, `nereid` one that cannot.
struct Bench {
    mux: RexMux,
    server: Reached,
    /// Where the bench keeps the stand-in and what it writes.
    dir: PathBuf,
    /// What the label of every session of this bench starts with.
    label: String,
    /// The session of each terminal, by the name of the terminal.
    opened: BTreeMap<String, String>,
    /// The label of each terminal, which no other one carries.
    labels: BTreeMap<String, String>,
}

impl Bench {
    fn on(server: &PrivateServer) -> Self {
        let mux = RexMux::new(&["cat"])
            .expect("a command")
            .with_arena(arena("ganymede"), server.server())
            .with_arena(arena("nereid"), server.no_server().server());
        Self {
            mux,
            server: (**server).clone(),
            dir: server.dir().to_owned(),
            label: format!("hand-{}-{}/", std::process::id(), next()),
            opened: BTreeMap::new(),
            labels: BTreeMap::new(),
        }
    }

    fn at(&self, name: &str, script: &str, more: serde_json::Value) -> serde_json::Value {
        let session = self.opened.get(name).expect("a terminal of the bench");
        let mut arguments = json!({ "session": session, "block": name });
        for (key, value) in more.as_object().into_iter().flatten() {
            arguments[key] = value.clone();
        }
        self.server.script(&format!("{AT}{script}"), &arguments)
    }

    fn write(&self, name: &str, data: &str) {
        self.at(name, WRITE, json!({ "data": data }));
    }

    fn screen(&self, name: &str) -> String {
        let shown = self.at(name, SCREEN, json!({}));
        shown["text"].as_str().expect("a screen").to_owned()
    }

    /// A person opens a terminal: nothing runs in it but its shell. Gives
    /// what the server calls it.
    fn shell(&mut self) -> String {
        self.shell_that(false)
    }

    /// The same, in a terminal that stays open or not when its shell is
    /// over.
    fn shell_that(&mut self, stays: bool) -> String {
        let n = next();
        let label = format!("{}{n}", self.label);
        let terminal = format!("by-hand-{}-{n}", std::process::id());
        let arguments = json!({ "label": label, "terminal": terminal, "stays": stays });
        let made = self.server.script(OPEN, &arguments);
        let session = made["session_id"].as_str().expect("a session");
        let name = made["initial_windows"][0]["block_ids"][0].as_str();
        let name = name.expect("a terminal").to_owned();
        self.opened.insert(name.clone(), session.to_owned());
        self.labels.insert(name.clone(), terminal);
        name
    }

    /// The shell a terminal was opened with, once the server sees it in
    /// front.
    fn shell_in_front(&self, name: &str) -> u32 {
        let mut shell = 0;
        wait_until("the server to see the shell in front", || {
            let (front, is_shell) = self.front(name);
            shell = u32::try_from(front).unwrap_or(0);
            is_shell && shell != 0
        });
        shell
    }

    /// The process in front of the terminal, and whether it is the shell
    /// the terminal was opened with.
    fn front(&self, name: &str) -> (u64, bool) {
        let said = self.at(name, FRONT, json!({}));
        let front = said["front"].as_u64().unwrap_or(0);
        (front, said["front"] == said["child"])
    }
}

impl TerminalsBench for Bench {
    fn terminals(&mut self) -> &mut dyn Terminals {
        &mut self.mux
    }

    fn arena(&self) -> ArenaName {
        arena("ganymede")
    }

    fn unreachable_arena(&self) -> ArenaName {
        arena("nereid")
    }

    fn open(&mut self) -> Opened {
        let n = next();
        let name = self.shell();

        // The person starts a harness in the shell. It says which process
        // it is, apart from what the server says of it.
        let (stand_in, pid) = (
            self.dir.join("stand-in.sh"),
            self.dir.join(format!("pid-{n}")),
        );
        std::fs::write(&stand_in, format!("echo $$ >\"$1\"\n{STAND_IN}")).expect("a stand-in");
        let line = format!("sh '{}' '{}'\n", stand_in.display(), pid.display());
        self.write(&name, &line);
        let mut program = 0;
        wait_until("the program to say which process it is", || {
            let said = std::fs::read_to_string(&pid).unwrap_or_default();
            program = said.trim().parse().unwrap_or(0);
            program != 0
        });
        self.show(&name, Shown::EmptyInput);
        wait_until("the server to see the program in front", || {
            self.front(&name) == (u64::from(program), false)
        });
        Opened { name, program }
    }

    fn close(&mut self, name: &str) {
        self.at(name, CLOSE, json!({}));
    }

    fn show(&mut self, name: &str, shown: Shown) {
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
        let number = next();
        self.write(name, &format!("%%bench show {number} {screen}\n"));
        let drawn = format!("stand-in screen {number}.");
        wait_until("the screen to be drawn", || {
            self.screen(name).contains(&drawn)
        });
    }

    fn quit(&mut self, name: &str) {
        // The end of its input ends the stand-in, and the shell that
        // started it reads again.
        self.write(name, "\u{4}");
        wait_until("the shell to be in front again", || self.front(name).1);
    }

    fn received(&mut self, name: &str, text: &str) -> bool {
        // The stand-in says what it was handed, and the shell shows what
        // is typed into it.
        self.screen(name).contains(text)
    }
}

/// Lua: destroys the sessions whose label starts with `rex.args.prefix`.
const DESTROY: &str = r#"
for _, s in ipairs(assert(rex.call("session.list")).sessions or {}) do
  if s.label:sub(1, #rex.args.prefix) == rex.args.prefix then
    assert(rex.call("session.attach", { session_id = s.session_id }))
    rex.call("session.destroy", { session_id = s.session_id })
  end
end
"#;

impl Drop for Bench {
    fn drop(&mut self) {
        // Only what this bench opened. A server that is gone has nothing
        // left to clear.
        let arguments = json!({ "prefix": self.label }).to_string();
        let _ = (self.server).tool(&["do", "-", "--args", &arguments], Some(DESTROY));
    }
}

maykr_testkit::terminals_contract!(#[ignore = "full check: needs the real rex"] || Box::new(Bench::on(server())), unless skipped);

const POINTER: &str = "A new summon waits for your seat.";

#[test]
#[ignore = "full check: needs the real rex"]
fn a_terminal_a_restarted_server_brought_back_is_another_one() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let dir = KeptDir::new("back");
    let server = PrivateServer::start_again_in(&dir);
    let mut bench = Bench::on(&server);
    let ganymede = arena("ganymede");
    let opened = bench.open();
    let found = bench.mux.find(&ganymede, &opened.name, &[opened.program]);
    let found = found.expect("the arena answers").expect("the terminal");
    let seen = bench.mux.view(&ganymede, &found).seen.expect("seen");

    drop(server);
    let server = PrivateServer::start_again_in(&dir);
    bench.server = (*server).clone();
    // The server brings the terminal back under its name, with a shell in
    // place of the program that ran in it.
    wait_until("the terminal to be back", || {
        bench.front(&opened.name).0 != 0
    });

    assert_eq!(bench.mux.state(&ganymede, &found), SessionState::Absent);
    assert_eq!(
        bench.mux.view(&ganymede, &found).state,
        SessionState::Absent
    );
    assert_eq!(
        bench
            .mux
            .send_if_unchanged(&ganymede, &found, POINTER, &seen),
        Err(TerminalError::Gone {
            name: opened.name.clone()
        })
    );
    assert!(!bench.received(&opened.name, POINTER));
    // Nor does the name of the program that ran there take it.
    assert_eq!(
        bench.mux.find(&ganymede, &opened.name, &[opened.program]),
        Ok(None)
    );
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_screen_that_stands_as_it_was_seen_takes_no_text_once_another_program_is_in_front() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = Bench::on(server());
    let ganymede = arena("ganymede");
    let opened = bench.open();
    let found = bench.mux.find(&ganymede, &opened.name, &[opened.program]);
    let found = found.expect("the arena answers").expect("the terminal");
    // What a look saw that every screen still shows: no line of it can
    // change. So nothing but the program in front decides here.
    let seen = Seen::new(r#"{"from_bottom":0,"lines":[]}"#);
    let first = "The harness reads this.";
    let sent = bench.mux.send_if_unchanged(&ganymede, &found, first, &seen);
    assert_eq!(sent, Ok(Sent::Typed));
    wait_until("the harness to have read it", || {
        bench.received(&opened.name, first)
    });

    bench.quit(&opened.name);

    let sent = bench
        .mux
        .send_if_unchanged(&ganymede, &found, POINTER, &seen);
    assert_eq!(sent, Ok(Sent::Changed));
    assert!(!bench.received(&opened.name, POINTER));
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_terminal_whose_program_is_over_is_absent() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = Bench::on(server());
    let ganymede = arena("ganymede");
    // Its shell is the program in front, and the terminal stays open
    // when that shell has ended.
    let name = bench.shell_that(true);
    let shell = bench.shell_in_front(&name);
    let found = bench.mux.find(&ganymede, &name, &[shell]);
    let found = found.expect("the arena answers").expect("the terminal");
    assert_eq!(bench.mux.state(&ganymede, &found), SessionState::Running);

    bench.write(&name, "exit\n");
    wait_until("the shell to be over", || {
        bench.at(&name, PROCESS, json!({}))["over"] == true
    });

    // Nothing reads there any more: it is no session of a seat.
    assert_eq!(bench.mux.state(&ganymede, &found), SessionState::Absent);
    assert_eq!(
        bench.mux.view(&ganymede, &found).state,
        SessionState::Absent
    );
    assert_eq!(bench.mux.find(&ganymede, &name, &[shell]), Ok(None));
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_program_that_became_another_one_is_not_the_one_the_terminal_was_found_with() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = Bench::on(server());
    let ganymede = arena("ganymede");
    let name = bench.shell();
    let shell = bench.shell_in_front(&name);
    let found = bench.mux.find(&ganymede, &name, &[shell]);
    let found = found.expect("the arena answers").expect("the terminal");
    let seen = Seen::new(r#"{"from_bottom":0,"lines":[]}"#);

    // The shell hands its process to another program: the number of the
    // process stays, and what runs under it is no longer what was found.
    bench.write(&name, "exec cat\n");
    wait_until("the other program to be in front", || {
        bench.at(&name, PROCESS, json!({}))["front"] == "cat"
    });
    assert_eq!(bench.front(&name).0, u64::from(shell));

    // The terminal is there, with nothing on its screen to type into.
    let view = bench.mux.view(&ganymede, &found);
    assert_eq!((view.state, view.seen), (SessionState::Running, None));
    let sent = bench
        .mux
        .send_if_unchanged(&ganymede, &found, POINTER, &seen);
    assert_eq!(sent, Ok(Sent::Changed));
    assert!(!bench.received(&name, POINTER));
}

#[test]
#[ignore = "full check: needs the real rex"]
fn the_name_a_program_finds_in_its_environment_is_the_one_its_terminal_is_found_by() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = Bench::on(server());
    let name = bench.shell();
    let said = bench.dir.join(format!("name-{}", next()));
    let line = format!(
        "printf %s \"${}\" >'{}'\n",
        maykr_terminal::NAME_ENV,
        said.display()
    );
    bench.write(&name, &line);
    let mut found = String::new();
    wait_until("the shell to say what its terminal is called", || {
        found = std::fs::read_to_string(&said).unwrap_or_default();
        !found.is_empty()
    });
    assert_eq!(found, name);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn a_name_that_is_no_name_of_a_terminal_is_not_asked_about() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut bench = Bench::on(server());
    let opened = bench.open();
    let ganymede = arena("ganymede");
    // The name comes from the environment of whoever asks: a label, be it
    // one that no other terminal carries, a name without its kind, a part
    // of a name and a query find nothing.
    let label = bench.labels[&opened.name].clone();
    let bare = opened.name.trim_start_matches("block:");
    let part = &opened.name[..opened.name.len() - 4];
    for name in [&label, bare, "", "*", part, "block:", "block:../x"] {
        let found = bench.mux.find(&ganymede, name, &[opened.program]);
        assert_eq!(found, Ok(None), "{name:?}");
    }
}

#[test]
#[ignore = "full check: needs the real rex"]
fn an_arena_that_is_away_says_so_when_a_terminal_is_looked_for() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let bench = Bench::on(server());
    let nereid = arena("nereid");
    // Whatever is looked for: a name the server could know, and one that is
    // no name and is never handed to it. "No such terminal" would let the
    // caller act as if the Arena had answered.
    let name = "block:01a2aa07-231b-710d-a798-d2c572ee7520";
    for name in [name, "by hand", ""] {
        match bench.mux.find(&nereid, name, &[1]) {
            Err(TerminalError::Unreachable { arena, reason }) => {
                assert_eq!(arena, nereid, "{name:?}");
                assert!(!reason.is_empty(), "{name:?}");
            }
            other => panic!("{name:?}: {other:?}"),
        }
    }
}
