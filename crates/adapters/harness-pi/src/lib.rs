//! The Harness facade (`maykr_core::Harness`) over pi: a shell. The
//! adapter is not built yet. It has the name of the harness and the
//! profile maykr ships for it, and refuses every plan, so no session is
//! started with it.
//!
//! One thing is built: the instruction file of a host
//! (`~/.pi/agent/AGENTS.md`) is owned whole, as every harness adapter does
//! it (`maykr_harness_files::instructions`), without a profile too. The
//! settings of a host stay the user's: what a profile declares is for the
//! Sessions, and `~/.pi/agent/settings.json` is neither read nor written.

use std::path::{Path, PathBuf};

use maykr_core::harness::{Ask, Plan};
use maykr_core::harness_config::{Applied, ConfigError, Drift, Host, Profile, Rendered, Trusted};
use maykr_core::{Harness, HarnessConfig, HarnessError};
use maykr_harness_files::host::{From, refused, set_up};
use maykr_harness_files::instructions;

/// The harness. Every path is one in the Arena.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PiHarness {
    /// The `pi` program.
    pub program: PathBuf,
    /// The whole `PATH` of a session, in order. The directory of the
    /// shims comes first and the directory of the `maykr` CLI must be
    /// among them; no directory with shims of another system may be.
    pub path: Vec<PathBuf>,
}

/// The name of the harness, as role files and the configuration tree of
/// the daemon name it.
pub const NAME: &str = "pi";

/// The global layer of its configuration that maykr ships: a start for
/// `<config>/harness/pi.toml`, which only the Slayer changes.
pub const PROFILE: &str = include_str!("../profile.toml");

/// Why the shell answers no question about a Session.
fn no_session() -> String {
    format!("{NAME} is not built yet, so no session is started with it")
}

impl Harness for PiHarness {
    fn plan(&self, _ask: &Ask) -> Result<Plan, HarnessError> {
        Err(HarnessError::Refused {
            reason: no_session(),
        })
    }
}

/// The directory of the program in the home of its user.
pub const DIR: &str = ".pi/agent";

/// What the program reads in every session of the user.
pub fn instructions_file(host: &Host) -> PathBuf {
    host.home.join(DIR).join("AGENTS.md")
}

impl HarnessConfig for PiHarness {
    fn render(&self, _ask: &Ask) -> Result<Rendered, ConfigError> {
        Err(refused(no_session()))
    }

    fn drift(&self, profile: &Profile, host: &Host) -> Result<Vec<Drift>, ConfigError> {
        set_up(From::Here, &host.home.join(DIR))?;
        let differs =
            instructions::drift(From::Here, &instructions_file(host), profile.host_text());
        Ok(Vec::from_iter(differs?))
    }

    fn apply(&self, profile: &Profile, host: &Host) -> Result<Applied, ConfigError> {
        set_up(From::Here, &host.home.join(DIR))?;
        let written = instructions::apply(&instructions_file(host), profile.host_text())?;
        Ok(Applied {
            written: Vec::from_iter(written),
            ..Applied::default()
        })
    }

    fn trust(&self, _host: &Host, _dir: &Path) -> Result<Trusted, ConfigError> {
        Err(refused(no_session()))
    }
}

#[cfg(test)]
mod tests {
    use maykr_core::harness::{Conversation, ConversationId, May};
    use maykr_core::harness_config::{Key, Value};
    use maykr_testkit::harness_config_contract::{ConfigBench, Keys, run_case};
    use maykr_testkit::harness_contract::ask_in;
    use serde_json::{Map, Value as Json};

    use super::*;

    fn pi() -> PiHarness {
        PiHarness {
            program: "/opt/arena/bin/pi".into(),
            path: vec!["/opt/maykr/shims".into(), "/usr/bin".into()],
        }
    }

    /// The contract's bench, as far as the harness is built: a home that
    /// has the directory of the program, removed when the value is dropped.
    struct Bench(PiHarness, PathBuf);

    impl Bench {
        fn new(what: &str) -> Self {
            let name = format!("maykr-{NAME}-{}-{what}", std::process::id());
            Self(pi(), std::env::temp_dir().join(name))
        }

        fn settings(&self) -> PathBuf {
            self.1.join(DIR).join("settings.json")
        }

        /// What the settings hold. The keys of this bench have one name.
        fn held(&self) -> Map<String, Json> {
            let text = std::fs::read_to_string(self.settings());
            text.map_or_else(|_| Map::new(), |text| serde_json::from_str(&text).unwrap())
        }
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.1);
        }
    }

    impl ConfigBench for Bench {
        fn config(&self) -> &dyn HarnessConfig {
            &self.0
        }

        fn owns_settings(&self) -> bool {
            false
        }

        fn keys(&self) -> Keys {
            let key = |text: &str| text.parse().expect("a key");
            let text = |text: &str| Value::String(text.to_owned());
            Keys {
                managed: (key("defaultModel"), text("a"), text("b")),
                also_managed: (key("shellCommandPrefix"), text("nice")),
                fleeting: (key("theme"), text("dark"), text("light")),
                secret: key("apiKey"),
                undeclared: (key("quietStartup"), Value::Boolean(true)),
            }
        }

        fn host(&mut self) -> Host {
            std::fs::create_dir_all(self.1.join(DIR)).expect("a home");
            Host {
                home: self.1.clone(),
            }
        }

        fn found(&self, _host: &Host, key: &Key) -> Option<Value> {
            let text = self.held().get(&key.to_string())?.as_str()?.to_owned();
            Some(Value::String(text))
        }

        fn put(&mut self, _host: &Host, key: &Key, value: &Value) {
            let mut held = self.held();
            let value = value.as_str().expect("a text").into();
            held.insert(key.to_string(), value);
            let text = serde_json::to_string(&held).unwrap();
            std::fs::write(self.settings(), text).expect("the settings");
        }

        fn instructions(&self, host: &Host) -> Option<String> {
            std::fs::read_to_string(instructions_file(host)).ok()
        }

        fn put_instructions(&mut self, host: &Host, text: &str) {
            std::fs::write(instructions_file(host), text).expect("the instructions");
        }

        fn break_settings(&mut self, _host: &Host) {
            std::fs::write(self.settings(), "{").expect("the settings");
        }

        fn session_dir(&mut self) -> PathBuf {
            unimplemented!("no session is built")
        }

        fn rendered(&self, _rendered: &Rendered, _key: &Key) -> Option<Value> {
            unimplemented!("no session is built")
        }

        fn work_dir(&mut self) -> PathBuf {
            unimplemented!("no session is built")
        }

        fn trusted(&self, _host: &Host, _dir: &Path) -> bool {
            unimplemented!("no session is built")
        }
    }

    /// The contract, as far as it is about the files of a host: the text is
    /// the daemon's, the settings stay the user's.
    #[test]
    fn the_instruction_file_of_a_host_is_owned_and_its_settings_are_not() {
        for case in [
            "the_instructions_of_a_host_are_the_daemons_whole",
            "the_instruction_file_of_a_host_is_the_declared_text_and_names_nothing_of_ours",
            "a_host_without_declared_instructions_keeps_its_own",
            "the_instructions_of_a_session_reach_no_host",
            "a_harness_whose_settings_stay_the_users_writes_none_and_names_none",
            "drift_names_every_write",
        ] {
            run_case(case, &mut Bench::new(case));
        }
        let mut bench = Bench::new("file");
        let host = bench.host();
        // Not even what nobody can read stops it.
        bench.break_settings(&host);
        let mut profile = Profile::default();
        profile.set_host_text("Be brief.\n");
        let applied = pi().apply(&profile, &host).unwrap();
        assert_eq!(applied.written, [host.home.join(".pi/agent/AGENTS.md")]);
        assert_eq!(pi().drift(&profile, &host), Ok(Vec::new()));
    }

    #[test]
    fn a_host_without_the_harness_is_refused_and_nothing_is_made_up() {
        let bench = Bench::new("nobody");
        std::fs::create_dir_all(&bench.1).unwrap();
        let host = Host {
            home: bench.1.clone(),
        };
        let mut profile = Profile::default();
        profile.set_host_text("Be brief.\n");
        for refused in [
            pi().drift(&profile, &host).map(|_| ()),
            pi().apply(&profile, &host).map(|_| ()),
        ] {
            let said = refused.expect_err("nobody has set it up").to_string();
            assert!(said.contains("not been set up"), "{said}");
        }
        assert_eq!(std::fs::read_dir(&host.home).unwrap().count(), 0);
    }

    #[test]
    fn nothing_of_a_session_is_built() {
        let ask = ask_in("/arena/sessions/42".into());
        let host = Host {
            home: "/arena/home".into(),
        };
        for refused in [
            pi().render(&ask).map(|_| ()),
            pi().trust(&host, Path::new("/arena/work")).map(|_| ()),
        ] {
            let said = refused.expect_err("it is not built").to_string();
            assert!(said.contains("pi is not built yet"), "{said}");
        }
    }

    /// No role and no choice of the Slayer gets a session out of it, and
    /// the answer says which harness it was.
    #[test]
    fn the_shell_of_a_harness_that_is_not_built_refuses_every_plan() {
        let harness = pi();
        let resumed = Conversation::Resume(ConversationId::from_salt(7));
        for may in [vec![], vec![May::Read], vec![May::Write, May::Shell]] {
            for (asks, yolo) in [(false, false), (true, false), (true, true), (false, true)] {
                for conversation in [Conversation::Fresh, resumed.clone()] {
                    let mut ask = ask_in("/arena/sessions/42".into());
                    ask.may = may.clone();
                    (ask.asks, ask.yolo) = (asks, yolo);
                    ask.model = asks.then(|| "a-model".to_owned());
                    ask.conversation = conversation;

                    let refused = harness.plan(&ask);

                    let said = refused.expect_err("no plan").to_string();
                    let why = format!("{NAME} is not built yet");
                    assert!(said.contains(&why), "{said}");
                }
            }
        }
    }

    #[test]
    fn the_shipped_profile_declares_nothing() {
        assert_eq!(Profile::parse(PROFILE), Ok(Profile::default()));
    }
}
