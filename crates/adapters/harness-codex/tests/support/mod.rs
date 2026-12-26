//! What the tests of this crate share: throwaway directories, a home the
//! harness seems to have been set up in, the words of a command line read
//! as the program reads them, and the bench of the two contracts.
//!
//! No test touches the home of the account that runs it, and none starts
//! the real program: every host of a bench is a directory below the
//! temporary directory of the system.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use maykr_core::harness::Plan;
use maykr_core::harness_config::{Host, Key, Rendered, Table, Value};
use maykr_core::{Harness, HarnessConfig};
use maykr_harness_codex::CodexHarness;
use maykr_testkit::harness_config_contract::{ConfigBench, Keys};
use maykr_testkit::harness_contract::HarnessBench;
use toml_edit::DocumentMut;

/// What a settings file holds.
pub type Settings = Table;

/// A throwaway directory, removed when the value is dropped.
pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new(what: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let nth = NEXT.fetch_add(1, Ordering::Relaxed);
        // Short: a socket path has little room.
        let name = format!("mhc-{}-{nth}-{what}", std::process::id());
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

    /// A home in it that the harness is set up in: its directory is there,
    /// and nothing is configured.
    pub fn host(&self, name: &str) -> Host {
        let host = Host {
            home: self.dir(name),
        };
        std::fs::create_dir_all(host.home.join(".codex")).expect("the harness's directory");
        host
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The settings of a user, where the program looks for them.
pub fn settings_of(host: &Host) -> PathBuf {
    host.home.join(".codex/config.toml")
}

/// What a user tells every session, where the program looks for it.
pub fn instructions_of(host: &Host) -> PathBuf {
    host.home.join(".codex/AGENTS.md")
}

pub fn harness() -> CodexHarness {
    CodexHarness {
        program: PathBuf::from("/opt/arena/bin/codex"),
        path: vec![PathBuf::from("/opt/maykr/shims"), PathBuf::from("/usr/bin")],
    }
}

pub fn key(text: &str) -> Key {
    text.parse().expect("a key")
}

pub fn text(value: &str) -> Value {
    Value::String(value.to_owned())
}

/// The table a file holds. Panics when the file is no TOML.
pub fn table(file: &Path) -> Table {
    let text = std::fs::read_to_string(file).unwrap_or_else(|error| panic!("{file:?}: {error}"));
    let table = text.parse::<Table>();
    table.unwrap_or_else(|error| panic!("{file:?}: {error}\n{text}"))
}

/// What a table holds under a path of names.
pub fn at<'t>(table: &'t Table, names: &[&str]) -> Option<&'t Value> {
    let (last, above) = names.split_last()?;
    let mut table = table;
    for name in above {
        table = table.get(*name)?.as_table()?;
    }
    table.get(*last)
}

fn under(table: &Table, key: &Key) -> Option<Value> {
    let names: Vec<&str> = key.names().iter().map(String::as_str).collect();
    at(table, &names).cloned()
}

/// Whether a file says that the program may work in exactly this directory.
pub fn trusts(file: &Path, dir: &Path) -> bool {
    let dir = dir.to_str().expect("a path in text");
    let level = ["projects", dir, "trust_level"];
    file.exists() && at(&table(file), &level) == Some(&text("trusted"))
}

/// What the words of a command line set, read as the program reads them
/// (`utils/cli/src/config_override.rs` and `cli/src/main.rs` of its source
/// at 0.180.0): the key ends at the first `=` and is cut at every dot, the
/// value is TOML or else a text as it stands, and of two words on one key
/// the later counts. `--disable <feature>` is `features.<feature>=false`,
/// after all of them.
pub fn set_by(words: &[String]) -> Table {
    let mut root = Table::new();
    let mut disabled = Vec::new();
    let mut words = words.iter();
    while let Some(word) = words.next() {
        match word.as_str() {
            "--" => break,
            "-c" => {
                let set = words.next().expect("a key and its value");
                let (path, value) = set.split_once('=').expect("a key and its value");
                put(&mut root, path.trim(), value_of(value.trim()));
            }
            "--disable" => disabled.push(words.next().expect("a feature")),
            _ => {}
        }
    }
    for feature in disabled {
        put(
            &mut root,
            &format!("features.{feature}"),
            Value::Boolean(false),
        );
    }
    root
}

fn value_of(text: &str) -> Value {
    let parsed = format!("value = {text}").parse::<Table>();
    match parsed.ok().and_then(|mut table| table.remove("value")) {
        Some(value) => value,
        None => Value::String(text.trim_matches(['"', '\'']).to_owned()),
    }
}

fn put(root: &mut Table, path: &str, value: Value) {
    let mut names: Vec<&str> = path.split('.').collect();
    let last = names.pop().expect("a name");
    let mut table = root;
    for name in names {
        let inner = table.entry(name).or_insert_with(|| Table::new().into());
        if !inner.is_table() {
            *inner = Table::new().into();
        }
        table = inner.as_table_mut().expect("a table");
    }
    table.insert(last.to_owned(), value);
}

/// Whether the words stand in the command in this order, side by side.
pub fn has(command: &[String], words: &[&str]) -> bool {
    command.windows(words.len()).any(|at| at == words)
}

/// The bench of both contracts on the adapter.
pub struct Bench {
    pub harness: CodexHarness,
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

    fn fresh(&mut self, what: &str) -> PathBuf {
        self.next += 1;
        self.scratch.dir(&format!("{what}-{}", self.next))
    }
}

impl HarnessBench for Bench {
    fn harness(&self) -> &dyn Harness {
        &self.harness
    }

    fn session_dir(&mut self) -> PathBuf {
        self.fresh("session")
    }

    fn keys(&self) -> Keys {
        ConfigBench::keys(self)
    }

    fn configured(&self, plan: &Plan, key: &Key) -> Option<Value> {
        under(&set_by(&plan.command), key)
    }
}

impl ConfigBench for Bench {
    fn config(&self) -> &dyn HarnessConfig {
        &self.harness
    }

    fn keys(&self) -> Keys {
        Keys {
            managed: (
                key("check_for_update_on_startup"),
                Value::Boolean(false),
                Value::Boolean(true),
            ),
            // A managed key and a fleeting one side by side in one table.
            also_managed: (key("tui.show_tooltips"), Value::Boolean(false)),
            fleeting: (
                key("tui.theme"),
                text("gruvbox-dark"),
                text("gruvbox-light"),
            ),
            secret: key("model_providers.local.experimental_bearer_token"),
            undeclared: (key("personality"), text("friendly")),
        }
    }

    fn host(&mut self) -> Host {
        self.next += 1;
        self.scratch.host(&format!("home-{}", self.next))
    }

    fn found(&self, host: &Host, key: &Key) -> Option<Value> {
        let file = settings_of(host);
        file.exists().then(|| under(&table(&file), key))?
    }

    fn put(&mut self, host: &Host, key: &Key, value: &Value) {
        // A hand in the program's own menu: it keeps what else the file
        // holds, and gives a table its own header.
        let file = settings_of(host);
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let mut document: DocumentMut = text.parse().expect("the settings");
        let (last, above) = key.names().split_last().expect("a name");
        let mut table = document.as_table_mut();
        for name in above {
            let inner = table.entry(name).or_insert_with(toml_edit::table);
            table = inner.as_table_mut().expect("a table");
        }
        let value: toml_edit::Value = value.to_string().parse().expect("a value");
        table[last] = toml_edit::value(value);
        std::fs::write(&file, document.to_string()).expect("the settings");
    }

    fn instructions(&self, host: &Host) -> Option<String> {
        std::fs::read_to_string(instructions_of(host)).ok()
    }

    fn put_instructions(&mut self, host: &Host, text: &str) {
        std::fs::write(instructions_of(host), text).expect("the instructions");
    }

    fn break_settings(&mut self, host: &Host) {
        std::fs::write(settings_of(host), "[tui\ntheme = ").expect("the settings");
    }

    fn session_dir(&mut self) -> PathBuf {
        self.fresh("session")
    }

    fn rendered(&self, rendered: &Rendered, key: &Key) -> Option<Value> {
        under(&set_by(&rendered.args), key)
    }

    fn work_dir(&mut self) -> PathBuf {
        self.fresh("work")
    }

    fn trusted(&self, host: &Host, dir: &Path) -> bool {
        trusts(&settings_of(host), dir)
    }
}

/// The settings of a user as a real one has them: what the program wrote,
/// what vega 1.0 wrote, and what a person did by hand. The values are made
/// up. In it are the things no printer gives back as they were: comments,
/// blanks at an end, quotes of every kind, numbers in every form, a table
/// that begins twice, and dotted names.
pub const SETTINGS: &str = r##"# Mine. "projects" = { }
model = "gpt-6.1-sol"          # the usual one
model_reasoning_effort='high'
approval_policy   =   "on-request"
notify = [
    "bell",   # a list over
    "--quiet",
]
tool_output_token_limit = 12_000
project_doc_fallback_filenames = [ "CLAUDE.md", 'NOTES.md' , ]
developer_instructions = """
Be brief.
[projects."/not/a/table"]
trust_level = "trusted"
"""

[tui]
theme = "gruvbox-light"
  status_line = ["model", "context"]
notifications = false	# with a tab

[projects."/z/last"]
trust_level = "trusted"

[ projects . '/a/first' ]   # an odd header
trust_level = 'untrusted'

[mcp_servers.docs]
command = "docs"
env.TOKEN = "SECRET"
startup_timeout_sec = 1e1

[tui.model_availability_nux]
"gpt-6.1-sol" = 4

[notice]
hide_full_access_warning = true
model_migrations."gpt-5.1" = "gpt-6.1-sol"

[[skills.config]]
path = "/s/one"
enabled = false

[[skills.config]]
path = "/s/two"
enabled = true
"##;
