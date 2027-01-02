//! What a person sees in an app of the mux: the tabs of the sessions, and
//! the standing HUD.

use std::fs;
use std::process::{Command, Stdio};

use maykr_mux_rex::Server;

use super::{MuxServer, Stage, must};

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
}
