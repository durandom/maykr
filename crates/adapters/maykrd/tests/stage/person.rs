//! A person at an app of the mux: the tabs they see, and a tab they close.
//! And the time that passes after it, by the only clock there is.

use std::fs;

use std::process::{Child, Command, Stdio};
use std::time::Duration;

use maykr_core::{Ledger, LedgerState, SummonId, Timestamp};
use maykr_daemon::FileLedger;
use maykr_mux_rex::Server;

use super::{MuxServer, Stage, must, run};

/// Lua: every tab that holds a terminal of the daemon's, as
/// `<session>/<tab>`, one in a line. A tab is a window of the mux.
const TABS: &str = r#"
local tabs = {}
local all = assert(rex.call("session.attach_all", { event_scope = "session" }))
for _, s in ipairs(all.sessions or {}) do
  local view = rex.call("session.view", { session_id = s.session_id }) or {}
  for _, w in ipairs(view.windows or {}) do
    local ours = false
    for _, layer in ipairs(w.layers or {}) do
      for _, b in ipairs(layer.blocks or {}) do
        ours = ours or (b.label or ""):sub(1, 6) == "maykr@"
      end
    end
    if ours then table.insert(tabs, (s.label or "") .. "/" .. (w.label or "")) end
  end
end
local note = assert(io.open(rex.args.note, "w"))
note:write(table.concat(tabs, "\n"))
note:close()
"#;

/// Lua: the screen of every terminal of a standing HUD, one after the
/// other, after `rex.args.keys` was typed into it.
const HUD_SCREENS: &str = r#"
local screens = {}
local all = assert(rex.call("session.attach_all", { event_scope = "session" }))
for _, s in ipairs(all.sessions or {}) do
  local there = rex.call("session.list_blocks", { session_id = s.session_id }) or {}
  for _, b in ipairs(there.blocks or {}) do
    if (b.label or ""):sub(1, 10) == "maykr-hud@" then
      local at = { session_id = s.session_id, block_id = b.block_id }
      assert(rex.call("session.attach", { session_id = s.session_id }))
      if rex.args.keys ~= "" then
        at.method = "write"
        at.args = { data = rex.args.keys }
        assert(rex.call("block.method", at))
      end
      at.method = "format"
      at.args = { format = "text", trim = true }
      table.insert(screens, s.label .. "\n" .. assert(rex.call("block.method", at)).content)
    end
  end
end
local note = assert(io.open(rex.args.note, "w"))
note:write(table.concat(screens, "\0"))
note:close()
"#;

/// Lua: closes the terminals whose label holds `rex.args.of` as an app
/// closes a tab, so that it can be undone, notes how many the server took,
/// and stays connected until it is ended. The server frees what a client
/// closed as soon as that client leaves. How long it may be undone has two
/// spellings, and a server takes the one it knows.
const CLOSES: &str = r#"
rex.on("client_perform_requested", function() end)
local closed = 0
local all = assert(rex.call("session.attach_all", { event_scope = "session" }))
for _, s in ipairs(all.sessions or {}) do
  local there = rex.call("session.list_blocks", { session_id = s.session_id }) or {}
  for _, b in ipairs(there.blocks or {}) do
    if (b.label or ""):find(rex.args.of, 1, true) then
      assert(rex.call("session.attach", { session_id = s.session_id }))
      local _, refused = rex.call("block.close", {
        session_id = s.session_id, block_id = b.block_id,
        undoable = true, undoable_for_secs = 600,
      })
      if refused == nil then closed = closed + 1 end
    end
  end
end
local note = assert(io.open(rex.args.note, "w"))
note:write(closed .. "\n")
note:close()
"#;

/// An app in which a person closed a tab. It stays connected, and the close
/// could be undone, until this is dropped.
pub struct App(Child);

impl Drop for App {
    fn drop(&mut self) {
        // It says goodbye. For one whose connection only drops the server
        // waits, and keeps what it closed.
        run(Command::new("/bin/kill").args(["-TERM", &self.0.id().to_string()]));
        let _ = self.0.wait();
    }
}

impl Stage {
    /// The tool of the mux with a script, against one of the private servers
    /// and no other.
    fn mux_script(&self, on: &MuxServer, script: &str, args: &serde_json::Value) -> Command {
        let server = Server::socket(&on.socket).unwrap();
        let mut rex = Command::new("rex");
        for (name, _) in std::env::vars_os() {
            if name.as_encoded_bytes().starts_with(b"REX_") {
                rex.env_remove(name);
            }
        }
        rex.env("REX_AUTOSTART", "0")
            .args(["-S", &server.address().unwrap()])
            .args(["--autostart=false", "--timeout", "10s", "do"])
            .arg(format!("--eval={script}"))
            .args(["--args", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let args = args.to_string();
        // The arguments go in as the adapter hands in its own.
        let file = on.dir.join("script.args");
        fs::write(&file, args).unwrap();
        rex.stdin(fs::File::open(&file).unwrap());
        rex
    }

    /// What the standing HUDs on the first Arena show, each below the name of
    /// its session of the mux. `keys` are typed into them first.
    pub fn standing_huds(&self, keys: &str) -> Vec<String> {
        let server = &self.servers[0].1;
        let note = server.dir.join("huds");
        let args = serde_json::json!({ "note": note, "keys": keys });
        must(&mut self.mux_script(server, HUD_SCREENS, &args));
        let found = fs::read_to_string(&note).unwrap();
        let screens = found.split('\0').filter(|screen| !screen.is_empty());
        screens.map(str::to_owned).collect()
    }

    /// The tabs of the daemon's sessions, as `<session of the mux>/<tab>`, on
    /// every Arena.
    pub fn tabs(&self) -> Vec<String> {
        let mut tabs = Vec::new();
        for (_, server) in &self.servers {
            let note = server.dir.join("tabs");
            let args = serde_json::json!({ "note": note });
            must(&mut self.mux_script(server, TABS, &args));
            let found = fs::read_to_string(&note).unwrap();
            tabs.extend(found.lines().map(str::to_owned));
        }
        tabs.sort();
        tabs
    }

    /// The PM of the play works in an Arena of its own on this host, with a
    /// server of its own. No other role is there, and no other Project.
    pub fn the_planner_has_its_own_arena(&mut self, name: &str) {
        let dir = self.path(&format!("a-{name}"));
        fs::create_dir_all(dir.join("home")).unwrap();
        fs::write(dir.join("home/.claude.json"), "{}\n").unwrap();
        let server = MuxServer::start(self.path(&format!("m-{name}")));
        let mut declared = fs::read_to_string(self.config.join("arenas.toml")).unwrap();
        declared.push_str(&format!(
            "[[arena]]\nname = \"{name}\"\nhome = \"{0}/home\"\nwork = \"{0}/work\"\nmux = \"socket:{1}\"\n",
            dir.display(),
            server.socket.display()
        ));
        fs::write(self.config.join("arenas.toml"), declared).unwrap();
        self.servers.push((name.to_owned(), server));
        let role = self.config.join("projects/widget/roles/pm.toml");
        let text = fs::read_to_string(&role).unwrap();
        fs::write(&role, format!("arena = \"{name}\"\n{text}")).unwrap();
    }

    /// A person closes the tab of a seat in an app.
    pub fn a_person_closes_the_tab_of(&self, seat: &str) -> App {
        let note = self.path("m-ganymede/closed");
        let args = serde_json::json!({ "of": format!(":{seat} "), "note": note });
        let app = App(self
            .mux_script(&self.servers[0].1, CLOSES, &args)
            .spawn()
            .expect("rex"));
        let closed = self.wait("the tab to be closed", Duration::from_secs(30), || {
            let closed = fs::read_to_string(&note).ok()?;
            closed.ends_with('\n').then_some(closed)
        });
        assert_eq!(closed, "1\n", "one tab was closed");
        app
    }

    fn ledger(&self) -> (FileLedger, LedgerState) {
        let ledger = FileLedger::new(self.state.join("projects/widget/ledger.json"));
        let state = ledger.load().unwrap();
        (ledger, state)
    }

    /// The daemon has seen that the session of a seat is gone: since then
    /// it counts the time.
    pub fn is_missed(&self, seat: &str) -> bool {
        let gone = |(id, since): (&SummonId, &Option<Timestamp>)| {
            id.seat().to_string() == seat && since.is_some()
        };
        self.ledger().1.ran.iter().any(gone)
    }

    /// So much time is gone since the daemon missed the session of a seat.
    /// The clock is the system's, so the ledger is told that it was earlier,
    /// while no daemon runs. The next one has seen no jump of a clock.
    pub fn is_missed_for(&mut self, seat: &str, time: Duration) {
        self.end_daemon();
        let (mut ledger, mut state) = self.ledger();
        let now = maykrd::run::clock().unix_millis();
        let time = u64::try_from(time.as_millis()).unwrap();
        let mut told = 0;
        for (id, since) in &mut state.ran {
            if id.seat().to_string() == seat {
                *since = Some(Timestamp::from_unix_millis(now - time));
                told += 1;
            }
        }
        assert_eq!(told, 1, "one session of {seat} is missed");
        ledger.save(&state).unwrap();
        self.start_daemon();
    }

    /// The clock of the host jumps ahead between two beats, as after a sleep.
    /// The process of the daemon rests meanwhile, and the daemon it would
    /// make is made here: the time it is handed is the test's. Beside it the
    /// daemon counts by a clock nobody sets, and that one goes on as ever.
    pub fn the_clock_jumps_ahead(&mut self, by: Duration) {
        self.end_daemon();
        let mut daemon = self.composed();
        let by = u64::try_from(by.as_millis()).unwrap();
        for ahead in [0, by, by + 1000] {
            let now = maykrd::run::clock().unix_millis() + ahead;
            let turn = daemon.turn(Timestamp::from_unix_millis(now));
            let turn = turn.expect("a beat is due");
            assert!(turn.beaten.is_ok(), "{:?}", turn.line());
        }
        drop(daemon);
        self.start_daemon();
    }

    /// The directories of the sessions of a Project, by name.
    pub fn session_directories(&self, project: &str) -> Vec<String> {
        let dir = self.state.join("projects").join(project).join("sessions");
        let names = fs::read_dir(dir).into_iter().flatten().flatten();
        names
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect()
    }
}
