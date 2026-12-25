use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use maykr_core::harness::{Ask, Conversation, ConversationId, Plan, PlanFile};
use maykr_core::harness_config::{
    Applied, ConfigError, Differs, Drift, Host, Key, Profile, Rendered, Setting, Trusted, Value,
};
use maykr_core::{Harness, HarnessConfig, HarnessError};

use crate::harness_config_contract::{ConfigBench, Keys};
use crate::harness_contract::HarnessBench;

/// A harness in memory. It passes the contracts in `harness_contract`
/// and `harness_config_contract`.
///
/// Its program does not exist: the plan names `fake-agent` and one file.
/// Its hosts are in memory too: a clone is a second handle to the same
/// hosts, so a test keeps one and looks at what the other was made to do.
#[derive(Debug, Clone, Default)]
pub struct FakeHarness {
    /// When set, every question is refused with this reason.
    refuses: Option<String>,
    hosts: Rc<RefCell<BTreeMap<PathBuf, FakeHost>>>,
}

/// What the fake harness of one user has on its host.
#[derive(Debug, Clone, Default)]
struct FakeHost {
    settings: BTreeMap<Key, Value>,
    instructions: Option<String>,
    trusted: BTreeSet<PathBuf>,
    /// The settings are not what the harness writes.
    broken: bool,
    /// The harness will not take a trust entry.
    distrusts: bool,
}

/// The file of the fake's settings on a host, as its errors name it.
fn settings_file(host: &Host) -> PathBuf {
    host.home.join("fake-agent/settings")
}

fn instructions_file(host: &Host) -> PathBuf {
    host.home.join("fake-agent/instructions")
}

impl FakeHarness {
    pub fn new() -> Self {
        Self::default()
    }

    /// From now on no session can be planned.
    pub fn refuse(&mut self, reason: &str) {
        self.refuses = Some(reason.to_owned());
    }

    /// From now on the harness of this host takes no trust entry.
    pub fn distrust(&self, host: &Host) {
        self.with(host, |found| found.distrusts = true);
    }

    /// The directories the harness of this host trusts, in order.
    pub fn trusted(&self, host: &Host) -> Vec<PathBuf> {
        self.with(host, |found| found.trusted.iter().cloned().collect())
    }

    /// The name of the one file of a plan, in the session's directory.
    pub const FILE: &'static str = "session.txt";

    fn with<T>(&self, host: &Host, f: impl FnOnce(&mut FakeHost) -> T) -> T {
        f(self
            .hosts
            .borrow_mut()
            .entry(host.home.clone())
            .or_default())
    }

    fn readable(&self, host: &Host) -> Result<(), ConfigError> {
        if self.with(host, |found| found.broken) {
            return Err(ConfigError::Unreadable {
                path: settings_file(host),
                reason: "it is not what fake-agent writes".to_owned(),
            });
        }
        Ok(())
    }
}

/// The lines of a rendered configuration: `<key> = <value>`.
fn line(key: &Key, value: &Value) -> String {
    format!("{key} = {value}\n")
}

impl HarnessConfig for FakeHarness {
    fn render(&self, ask: &Ask) -> Result<Rendered, ConfigError> {
        let may: Vec<&str> = ask.may.iter().map(|may| may.as_str()).collect();
        let unlisted = if ask.asks { "ask" } else { "deny" };
        let mut text = format!("may: {}\nunlisted: {unlisted}\n", may.join(" "));
        if ask.yolo {
            text.push_str("checks: off\n");
        }
        for (key, setting) in ask.profile.settings() {
            // A secret has no value to render.
            if let Some(value) = setting.value() {
                text.push_str(&line(key, value));
            }
        }
        let mut args = Vec::new();
        for (flag, list) in [
            ("--skill", ask.profile.skills()),
            ("--plugin", ask.profile.plugins()),
        ] {
            for item in list {
                args.extend([flag.to_owned(), item.clone()]);
            }
        }
        Ok(Rendered {
            files: vec![PlanFile {
                path: ask.session_dir.join(Self::FILE),
                text,
            }],
            args,
            env: BTreeMap::from([("FAKE_AGENT_SEAT".to_owned(), ask.seat.to_string())]),
            instructions: ask.profile.instructions(),
            leaks: Vec::new(),
        })
    }

    fn drift(&self, profile: &Profile, host: &Host) -> Result<Vec<Drift>, ConfigError> {
        self.readable(host)?;
        let found = self.with(host, |found| found.clone());
        let mut drift = Vec::new();
        let differs = |key: &dyn ToString, how| Drift {
            file: settings_file(host),
            key: key.to_string(),
            how,
        };
        for (key, setting) in profile.settings() {
            let Setting::Managed(wanted) = setting else {
                continue;
            };
            match found.settings.get(key) {
                Some(there) if there == wanted => {}
                Some(there) => drift.push(differs(
                    key,
                    Differs::Changed {
                        wanted: wanted.to_string(),
                        found: there.to_string(),
                    },
                )),
                None => drift.push(differs(key, Differs::Missing)),
            }
        }
        for key in found.settings.keys() {
            if !profile
                .settings()
                .any(|(declared, _)| declared.touches(key))
            {
                drift.push(differs(key, Differs::Undeclared));
            }
        }
        let wanted = profile.instructions();
        let how = match &found.instructions {
            _ if wanted.is_empty() => None,
            None => Some(Differs::Missing),
            Some(there) if *there == wanted => None,
            Some(there) => Some(Differs::Changed {
                wanted,
                found: there.clone(),
            }),
        };
        if let Some(how) = how {
            drift.push(Drift {
                file: instructions_file(host),
                key: "instructions".to_owned(),
                how,
            });
        }
        Ok(drift)
    }

    fn apply(&self, profile: &Profile, host: &Host) -> Result<Applied, ConfigError> {
        self.readable(host)?;
        let mut applied = Applied::default();
        self.with(host, |found| {
            for (key, setting) in profile.settings() {
                let there = found.settings.get(key);
                match setting {
                    Setting::Managed(wanted) if there != Some(wanted) => {
                        found.settings.insert(key.clone(), wanted.clone());
                        applied.set.push(key.to_string());
                    }
                    Setting::Fleeting(default) if there.is_none() => {
                        found.settings.insert(key.clone(), default.clone());
                        applied.defaulted.push(key.to_string());
                    }
                    _ => {}
                }
            }
            if !applied.set.is_empty() || !applied.defaulted.is_empty() {
                applied.written.push(settings_file(host));
            }
            let wanted = profile.instructions();
            if !wanted.is_empty() && found.instructions.as_ref() != Some(&wanted) {
                found.instructions = Some(wanted);
                applied.written.push(instructions_file(host));
            }
        });
        Ok(applied)
    }

    fn trust(&self, host: &Host, dir: &Path) -> Result<Trusted, ConfigError> {
        self.with(host, |found| {
            if found.distrusts {
                return Err(ConfigError::NotWritten {
                    path: settings_file(host),
                    reason: "the test made the harness take no trust".to_owned(),
                });
            }
            Ok(if found.trusted.insert(dir.to_owned()) {
                Trusted::New
            } else {
                Trusted::Already
            })
        })
    }
}

impl Harness for FakeHarness {
    fn plan(&self, ask: &Ask) -> Result<Plan, HarnessError> {
        if let Some(reason) = &self.refuses {
            return Err(HarnessError::Refused {
                reason: reason.clone(),
            });
        }
        let rendered = self.render(ask).map_err(|error| HarnessError::Refused {
            reason: error.to_string(),
        })?;
        let conversation = match &ask.conversation {
            Conversation::Fresh => ConversationId(format!("fake-{:032x}", ask.salt)),
            Conversation::Resume(earlier) => earlier.clone(),
        };
        let mut command = vec![
            "fake-agent".to_owned(),
            "--conversation".to_owned(),
            conversation.0.clone(),
        ];
        if let Some(model) = &ask.model {
            command.extend(["--model".to_owned(), model.clone()]);
        }
        command.extend(rendered.args);
        // The first message: the standing instructions, what the role is
        // told, the first instruction.
        let mut initial_prompt = rendered.instructions;
        if !initial_prompt.is_empty() {
            initial_prompt.push('\n');
        }
        initial_prompt.push_str(&format!("{}\n{}", ask.prompt, ask.opening));
        command.push(initial_prompt.clone());
        Ok(Plan {
            command,
            env: rendered.env,
            files: rendered.files,
            conversation: Some(conversation),
            initial_prompt,
            leaks: rendered.leaks,
        })
    }
}

/// The bench of the fake for both contracts.
#[derive(Debug, Default)]
pub struct FakeHarnessBench {
    harness: FakeHarness,
    dirs: u32,
}

impl FakeHarnessBench {
    pub fn new() -> Self {
        Self::default()
    }

    fn next(&mut self, what: &str) -> PathBuf {
        // Nothing is written: the directory need not be there.
        self.dirs += 1;
        PathBuf::from(format!("/fake/{what}/{}", self.dirs))
    }
}

impl HarnessBench for FakeHarnessBench {
    fn harness(&self) -> &dyn Harness {
        &self.harness
    }

    fn session_dir(&mut self) -> PathBuf {
        self.next("state/sessions")
    }

    fn keys(&self) -> Keys {
        ConfigBench::keys(self)
    }

    fn configured(&self, plan: &Plan, key: &Key) -> Option<Value> {
        let text = &plan.files.first()?.text;
        said(text, key)
    }
}

/// What the lines of the fake's file say for a key.
fn said(text: &str, key: &Key) -> Option<Value> {
    let start = format!("{key} = ");
    let line = text.lines().find_map(|line| line.strip_prefix(&start))?;
    let table: toml::Table = format!("value = {line}").parse().ok()?;
    table.get("value").cloned()
}

impl ConfigBench for FakeHarnessBench {
    fn config(&self) -> &dyn HarnessConfig {
        &self.harness
    }

    fn keys(&self) -> Keys {
        let key = |text: &str| text.parse().expect("a key");
        let text = |text: &str| Value::String(text.to_owned());
        Keys {
            managed: (key("updates.background"), text("off"), text("on")),
            also_managed: (key("retention"), Value::Integer(30)),
            fleeting: (key("theme"), text("dark"), text("light")),
            secret: key("login.token"),
            undeclared: (key("editor"), text("vi")),
        }
    }

    fn host(&mut self) -> Host {
        Host {
            home: self.next("home"),
        }
    }

    fn found(&self, host: &Host, key: &Key) -> Option<Value> {
        self.harness
            .with(host, |found| found.settings.get(key).cloned())
    }

    fn put(&mut self, host: &Host, key: &Key, value: &Value) {
        self.harness.with(host, |found| {
            found.settings.insert(key.clone(), value.clone());
        });
    }

    fn instructions(&self, host: &Host) -> Option<String> {
        self.harness.with(host, |found| found.instructions.clone())
    }

    fn put_instructions(&mut self, host: &Host, text: &str) {
        self.harness
            .with(host, |found| found.instructions = Some(text.to_owned()));
    }

    fn break_settings(&mut self, host: &Host) {
        self.harness.with(host, |found| found.broken = true);
    }

    fn session_dir(&mut self) -> PathBuf {
        self.next("state/sessions")
    }

    fn rendered(&self, rendered: &Rendered, key: &Key) -> Option<Value> {
        said(&rendered.files.first()?.text, key)
    }

    fn work_dir(&mut self) -> PathBuf {
        self.next("work")
    }

    fn trusted(&self, host: &Host, dir: &Path) -> bool {
        self.harness.with(host, |found| found.trusted.contains(dir))
    }
}
