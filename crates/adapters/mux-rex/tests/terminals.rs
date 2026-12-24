//! The rex adapter passes the contract of the Terminals facade, on a rex
//! server that is private to this test process (see `support`): it finds a
//! terminal a person opened, and types into none it was not shown.
//!
//! `MAYKR_TEST_REX=skip` leaves these tests out, for a machine without rex.

mod support;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use maykr_core::{ArenaName, DialogKind, SessionState, TerminalError, Terminals};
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
/// interactive shell. Nothing of it carries a label of maykr's.
const OPEN: &str = r#"
return assert(rex.call("session.create", {
  label = rex.args.label,
  initial_windows = { {
    window_label = "w",
    layout = rex.layout.block{
      flavor = "com.superlogical.terminal.shell",
      label = "by hand",
      options = { shell = "none", login = false, command = { "/bin/sh", "-i" } },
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
}

impl Bench {
    fn on(server: &PrivateServer) -> Self {
        let mux = RexMux::new(&["cat"])
            .expect("a command")
            .with_arena(arena("ganymede"), server.server())
            .with_arena(arena("nereid"), server.no_server());
        Self {
            mux,
            server: (**server).clone(),
            dir: server.dir().to_owned(),
            label: format!("hand-{}-{}/", std::process::id(), next()),
            opened: BTreeMap::new(),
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
        let label = format!("{}{}", self.label, next());
        let made = self.server.script(OPEN, &json!({ "label": label }));
        let session = made["session_id"].as_str().expect("a session");
        let name = made["initial_windows"][0]["block_ids"][0].as_str();
        let name = name.expect("a terminal").to_owned();
        self.opened.insert(name.clone(), session.to_owned());
        name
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

maykr_testkit::terminals_contract!(|| Box::new(Bench::on(server())), unless skipped);

const POINTER: &str = "A new summon waits for your seat.";

#[test]
fn a_terminal_a_restarted_server_brought_back_is_another_one() {
    if skipped().is_some() {
        return;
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
fn the_name_a_program_finds_in_its_environment_is_the_one_its_terminal_is_found_by() {
    if skipped().is_some() {
        return;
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
fn a_name_that_is_no_name_of_a_terminal_is_not_asked_about() {
    if skipped().is_some() {
        return;
    }
    let mut bench = Bench::on(server());
    let opened = bench.open();
    let ganymede = arena("ganymede");
    // The name comes from the environment of whoever asks: a label, a
    // part of a name and a query find nothing.
    let part = &opened.name[..opened.name.len() - 4];
    for name in ["by hand", "", "*", part, "block:", "block:../x"] {
        let found = bench.mux.find(&ganymede, name, &[opened.program]);
        assert_eq!(found, Ok(None), "{name:?}");
    }
}
