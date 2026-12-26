//! What the tests of this crate share: throwaway directories, a home the
//! harness seems to have run in, and the bench of the two contracts.
//!
//! No test touches the home of the account that runs it: every host of a
//! bench is a directory below the temporary directory of the system.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use maykr_core::guard::GuardCall;
use maykr_core::harness::{Plan, PlanFile};
use maykr_core::harness_config::{Host, Key, Rendered, Value};
use maykr_core::{Harness, HarnessConfig};
use maykr_harness_claude::config::{self, at, from_json, to_json};
use maykr_harness_claude::trust::{state_file, trusts};
use maykr_harness_claude::{ClaudeHarness, SETTINGS};
use maykr_testkit::harness_config_contract::{ConfigBench, Keys};
use maykr_testkit::harness_contract::{GuardBench, HarnessBench};
use serde_json::{Map, Value as Json, json};

/// A throwaway directory, removed when the value is dropped.
pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new(what: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let nth = NEXT.fetch_add(1, Ordering::Relaxed);
        // Short: a socket path has little room.
        let name = format!("v2h-{}-{nth}-{what}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a scratch directory");
        Self(path.canonicalize().expect("a real path"))
    }

    /// A directory in it, made on the way.
    pub fn dir(&self, name: &str) -> PathBuf {
        let dir = self.0.join(name);
        std::fs::create_dir_all(&dir).expect("a directory");
        dir
    }

    /// A home in it that the harness seems to have run in: its directory
    /// and its state file are there, and nothing is configured.
    pub fn host(&self, name: &str) -> Host {
        let host = Host {
            home: self.dir(name),
        };
        std::fs::create_dir_all(host.home.join(config::DIR)).expect("the harness's directory");
        std::fs::write(state_file(&host), "{}\n").expect("a state file");
        host
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn harness() -> ClaudeHarness {
    ClaudeHarness {
        program: PathBuf::from("/opt/arena/bin/claude"),
        path: vec![PathBuf::from("/opt/maykr/shims"), PathBuf::from("/usr/bin")],
    }
}

pub fn key(text: &str) -> Key {
    text.parse().expect("a key")
}

pub fn text(value: &str) -> Value {
    Value::String(value.to_owned())
}

/// The JSON object of a file. Panics when the file is not one.
pub fn object(file: &Path) -> Map<String, Json> {
    let text = std::fs::read_to_string(file).unwrap_or_else(|e| panic!("{file:?}: {e}"));
    let value: Json = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{file:?}: {e}"));
    value.as_object().expect("an object").clone()
}

/// The settings file among the files of a plan or of a rendering.
pub fn settings_of(files: &[PlanFile]) -> Map<String, Json> {
    let file = files.iter().find(|file| file.path.ends_with(SETTINGS));
    let value: Json = serde_json::from_str(&file.expect("a settings file").text).expect("JSON");
    value.as_object().expect("an object").clone()
}

/// The bench of both contracts on the adapter.
pub struct Bench {
    pub harness: ClaudeHarness,
    pub scratch: Scratch,
    next: u32,
}

impl Bench {
    pub fn new() -> Self {
        Self {
            harness: harness(),
            scratch: Scratch::new("bench"),
            next: 0,
        }
    }

    fn fresh(&mut self, what: &str) -> String {
        self.next += 1;
        format!("{what}-{}", self.next)
    }
}

impl HarnessBench for Bench {
    fn harness(&self) -> &dyn Harness {
        &self.harness
    }

    fn session_dir(&mut self) -> PathBuf {
        let name = self.fresh("session");
        self.scratch.dir(&name)
    }

    fn keys(&self) -> Keys {
        ConfigBench::keys(self)
    }

    fn configured(&self, plan: &Plan, key: &Key) -> Option<Value> {
        at(&settings_of(&plan.files), key).and_then(from_json)
    }
}

impl GuardBench for Bench {
    /// Read as the program reads its settings, not as the adapter writes
    /// them: what fits any other tool than all three that run a command, runs
    /// under a condition, or may fail without stopping the command, is not
    /// among them.
    fn asked(&self, plan: &Plan) -> Vec<GuardCall> {
        let settings = settings_of(&plan.files);
        let entries = settings["hooks"]["PreToolUse"].as_array().expect("a list");
        let fits_all = |entry: &&Json| {
            let matcher = entry["matcher"].as_str().unwrap_or_default();
            let named: Vec<&str> = matcher.split('|').collect();
            ["Bash", "Monitor", "PowerShell"]
                .iter()
                .all(|tool| named.contains(tool))
        };
        let hooks = entries
            .iter()
            .filter(fits_all)
            .flat_map(|entry| entry["hooks"].as_array().expect("hooks"));
        let stops = |hook: &&Json| {
            let plain = ["if", "once", "async", "shell"]
                .iter()
                .all(|key| hook.get(key).is_none());
            plain && hook["type"] == "command" && hook["onFailure"] == "block"
        };
        let word = |word: &Json| word.as_str().expect("a word").to_owned();
        let call = |hook: &Json| {
            let args = hook["args"].as_array().expect("no shell reads the words");
            GuardCall {
                command: std::iter::once(&hook["command"])
                    .chain(args)
                    .map(word)
                    .collect(),
            }
        };
        hooks.filter(stops).map(call).collect()
    }
}

impl ConfigBench for Bench {
    fn config(&self) -> &dyn HarnessConfig {
        &self.harness
    }

    fn keys(&self) -> Keys {
        Keys {
            // A managed key and a login side by side in one table: the
            // one is written, the other never touched.
            managed: (key("env.DISABLE_AUTOUPDATER"), text("1"), text("0")),
            also_managed: (key("cleanupPeriodDays"), Value::Integer(30)),
            fleeting: (key("theme"), text("dark"), text("light")),
            secret: key("env.ANTHROPIC_AUTH_TOKEN"),
            undeclared: (key("outputStyle"), text("Explanatory")),
        }
    }

    fn host(&mut self) -> Host {
        let name = self.fresh("home");
        self.scratch.host(&name)
    }

    fn found(&self, host: &Host, key: &Key) -> Option<Value> {
        let file = config::settings_file(host);
        if !file.exists() {
            return None;
        }
        at(&object(&file), key).and_then(from_json)
    }

    fn put(&mut self, host: &Host, key: &Key, value: &Value) {
        // A hand with an editor: the nested object, as the harness's own
        // `/config` would write it.
        let file = config::settings_file(host);
        let mut root = if file.exists() {
            Json::Object(object(&file))
        } else {
            json!({})
        };
        let (last, above) = key.names().split_last().expect("a name");
        let mut inner = &mut root;
        for name in above {
            inner = &mut inner[name.as_str()];
            if inner.is_null() {
                *inner = json!({});
            }
        }
        inner[last.as_str()] = to_json(value);
        std::fs::write(&file, root.to_string()).expect("the settings");
    }

    fn instructions(&self, host: &Host) -> Option<String> {
        std::fs::read_to_string(config::instructions_file(host)).ok()
    }

    fn put_instructions(&mut self, host: &Host, text: &str) {
        std::fs::write(config::instructions_file(host), text).expect("the instructions");
    }

    fn break_settings(&mut self, host: &Host) {
        std::fs::write(config::settings_file(host), "{ \"theme\": ").expect("the settings");
    }

    fn session_dir(&mut self) -> PathBuf {
        HarnessBench::session_dir(self)
    }

    fn rendered(&self, rendered: &Rendered, key: &Key) -> Option<Value> {
        at(&settings_of(&rendered.files), key).and_then(from_json)
    }

    fn work_dir(&mut self) -> PathBuf {
        let name = self.fresh("work");
        self.scratch.dir(&name)
    }

    fn trusted(&self, host: &Host, dir: &Path) -> bool {
        let dir = dir.to_str().expect("a path in text");
        trusts(&object(&state_file(host)), dir)
    }
}

/// A state file as the program writes one: its keys in the order they
/// came, numbers in every form, text beyond ASCII, escapes, objects in
/// objects, two spaces of indentation and no new line at the end. `@` is
/// where the entry of one more project goes.
pub const STATE: &str = r#"{
  "numStartups": 412,
  "zeta": true,
  "alpha": null,
  "installMethod": "native",
  "costs": [
    0.9817547999999999,
    134.77643979999993,
    0.1,
    -0,
    -0.0,
    1.0,
    1e21,
    1e+21,
    1.5E-7,
    5e-324,
    1.7976931348623157e308,
    9007199254740993,
    18446744073709551615,
    -9223372036854775808,
    123456789012345678901234567890
  ],
  "tips": {},
  "none": [],
  "Grüße": "Zürich, 日本語, 🦀",
  "escaped": "a\"b\\c\/d\u00e9\ud83e\udd80\n\t\u0007 { \"projects\": [",
  "projects": {
    "/z/last": {
      "lastCost": 0.9817547999999999,
      "allowedTools": [],
      "hasTrustDialogAccepted": true,
      "history": [
        {
          "display": "} , {",
          "at": 1766570000123
        }
      ]
    },
    "/a/first": {
      "lastCost": 134.77643979999993,
      "b": {
        "z": 1,
        "a": 2
      }
    }@
  },
  "cachedGates": {
    "z": 1,
    "a": 0.30000000000000004
  },
  "oauthAccount": {
    "displayName": "Nobody"
  }
}"#;

/// A settings file that three write into, and a person: hooks of several
/// programs, the keys of another system, and one key of ours, which stands
/// where `OURS` is. It has the form and the keys of a real one. Its values
/// are made up, and what no printer gives back as it was is in it.
pub const SHARED: &str = r#"{
  "cleanupPeriodDays": 365,
  "env": {
    "CLAUDE_CODE_PLUGIN_DIRS": "\/opt\/caf\u00e9\/plugins"OURS
  },
  "includeCoAuthoredBy": false,
  "permissions": {
    "allow": [
      "Bash(ls *)",
      "WebFetch(domain:docs.example.invalid)"
    ],
    "deny": [],
    "defaultMode": "default"
  },
  "model": "opus",
  "hooks": {
    "Notification": [
      {
        "matcher": "",
        "hooks": [
          { "type": "command", "command": "bell \"$1\"", "timeout": 1.10 }
        ]
      }
    ],
    "PermissionRequest": [ { "hooks": [ { "type": "command", "command": "bell" } ] } ],
    "PostToolUse": [
      { "matcher": "Edit|Write", "hooks": [ { "type": "command", "command": "tidy" } ] },
      { "matcher": "Bash", "hooks": [ { "type": "command", "command": "log --quiet" } ] }
    ],
    "PreToolUse": [
      { "matcher": "Bash", "hooks": [ { "type": "command", "command": "guard" } ] },
      { "matcher": "", "hooks": [ { "type": "command", "command": "log --before" } ] }
    ],
    "SessionEnd": [ { "hooks": [ { "type": "command", "command": "log --end" } ] } ],
    "SessionStart": [ { "hooks": [ { "type": "command", "command": "log --start" } ] } ],
    "Stop": [ { "hooks": [ { "type": "command", "command": "bell --done" } ] } ],
    "UserPromptSubmit": [ { "hooks": [ { "type": "command", "command": "log" } ] } ]
  },
  "statusLine": {
    "type": "command",
    "command": "line-of-another-tool",
    "padding": 0
  },
  "enabledPlugins": {
    "a-language@official": true,
    "vega-hooks@vega-local": true
  },
  "extraKnownMarketplaces": {
    "vega-local": { "source": { "source": "directory", "path": "/opt/another-tool" } }
  },
  "outputStyle": "Terse",
  "effortLevel": "high",
  "modelSettings": { "opus": { "z": 1e2, "a": -0 } },
  "tui": "default",
  "theme": "light",
  "autoCompactEnabled": false,
  "feedbackSurveyState": { "lastShownTime": 1766570000123, "rate": 0.9817547999999999 }
}
"#;

/// `STATE` before and after `dir` is trusted.
pub fn state_and_trusted(dir: &Path) -> (String, String) {
    let name = dir.to_str().expect("a path in text");
    let entry = format!(",\n    \"{name}\": {{\n      \"hasTrustDialogAccepted\": true\n    }}");
    (STATE.replace('@', ""), STATE.replace('@', &entry))
}

/// What was put into `before`, in one piece, to make `after`. `None`: some
/// byte of `before` is not there any more.
pub fn inserted<'a>(before: &str, after: &'a str) -> Option<&'a str> {
    let more = after.len().checked_sub(before.len())?;
    let same = before
        .bytes()
        .zip(after.bytes())
        .take_while(|(b, a)| b == a);
    let mut at = same.count();
    while !after.is_char_boundary(at) {
        at -= 1;
    }
    let piece = after.get(at..at + more)?;
    (before[at..] == after[at + more..]).then_some(piece)
}

/// Whether `after` is `before`, byte for byte, with the entry of one more
/// project, which says that `dir` is trusted and nothing else. `before`
/// has projects.
pub fn one_project_more(before: &str, after: &str, dir: &Path) -> bool {
    let entry = json!({ (dir.to_str().expect("a path in text")): {
        "hasTrustDialogAccepted": true
    }});
    let piece = inserted(before, after).map(str::trim_start);
    let piece = piece.and_then(|piece| piece.strip_prefix(','));
    let object = piece.and_then(|piece| serde_json::from_str(&format!("{{{piece}}}")).ok());
    object == Some(entry)
}
