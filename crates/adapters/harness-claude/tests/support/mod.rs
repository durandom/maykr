//! What the tests of this crate share: throwaway directories, a home the
//! harness seems to have run in, and the bench of the two contracts.
//!
//! No test touches the home of the account that runs it: every host of a
//! bench is a directory below the temporary directory of the system.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::{Map, Value as Json, json};
use vega_core::harness::{Plan, PlanFile};
use vega_core::harness_config::{Host, Key, Rendered, Value};
use vega_core::{Harness, HarnessConfig};
use vega_harness_claude::config::{self, at, from_json, to_json};
use vega_harness_claude::trust::{state_file, trusts};
use vega_harness_claude::{ClaudeHarness, SETTINGS};
use vega_testkit::harness_config_contract::{ConfigBench, Keys};
use vega_testkit::harness_contract::HarnessBench;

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
        path: vec![PathBuf::from("/opt/vega2/shims"), PathBuf::from("/usr/bin")],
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
