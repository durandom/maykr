//! The Harness facade (`maykr_core::Harness`) over codex: a shell. The
//! adapter is not built yet. It has the name of the harness and the
//! profile maykr ships for it, and refuses every plan, so no session is
//! started with it.
//!
//! One thing is built: the instruction file of a host
//! (`~/.codex/AGENTS.md`) is owned whole, as every harness adapter does it
//! (`maykr_harness_files::instructions`), without a profile too. The
//! settings of a host are neither compared nor written yet, and a profile
//! that declares one for a host is refused.

pub mod toml_text;

use std::path::{Path, PathBuf};

use maykr_core::harness::{Ask, Plan};
use maykr_core::harness_config::{Applied, ConfigError, Drift, Host, Profile, Rendered, Trusted};
use maykr_core::{Harness, HarnessConfig, HarnessError};
use maykr_harness_files::host::{From, refused, set_up};
use maykr_harness_files::instructions;

/// The harness. Every path is one in the Arena.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexHarness {
    /// The `codex` program.
    pub program: PathBuf,
    /// The whole `PATH` of a session, in order. The directory of the
    /// shims comes first and the directory of the `maykr` CLI must be
    /// among them; no directory with shims of another system may be.
    pub path: Vec<PathBuf>,
}

/// The name of the harness, as role files and the configuration tree of
/// the daemon name it.
pub const NAME: &str = "codex";

/// The global layer of its configuration that maykr ships: a start for
/// `<config>/harness/codex.toml`, which only the Slayer changes.
pub const PROFILE: &str = include_str!("../profile.toml");

/// Why the shell answers no question about a Session.
fn no_session() -> String {
    format!("{NAME} is not built yet, so no session is started with it")
}

impl Harness for CodexHarness {
    fn plan(&self, _ask: &Ask) -> Result<Plan, HarnessError> {
        Err(HarnessError::Refused {
            reason: no_session(),
        })
    }
}

/// The directory of the program in the home of its user.
pub const DIR: &str = ".codex";

/// What the program reads in every session of the user.
pub fn instructions_file(host: &Host) -> PathBuf {
    host.home.join(DIR).join("AGENTS.md")
}

/// A setting the profile has for a host stops all of it: nobody compares
/// or writes it, and that is said and not passed over.
fn no_settings(profile: &Profile) -> Result<(), ConfigError> {
    let mut declared = (profile.host_settings()).filter(|(_, setting)| setting.value().is_some());
    match declared.next() {
        None => Ok(()),
        Some((key, _)) => Err(refused(format!(
            "{NAME} is not built yet, so no setting of a host is written, and the profile \
             declares {key}"
        ))),
    }
}

impl HarnessConfig for CodexHarness {
    fn render(&self, _ask: &Ask) -> Result<Rendered, ConfigError> {
        Err(refused(no_session()))
    }

    fn drift(&self, profile: &Profile, host: &Host) -> Result<Vec<Drift>, ConfigError> {
        no_settings(profile)?;
        set_up(From::Here, &host.home.join(DIR))?;
        let differs =
            instructions::drift(From::Here, &instructions_file(host), profile.host_text());
        Ok(Vec::from_iter(differs?))
    }

    fn apply(&self, profile: &Profile, host: &Host) -> Result<Applied, ConfigError> {
        no_settings(profile)?;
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
    use maykr_core::harness_config::{Key, Setting, Value};
    use maykr_testkit::harness_config_contract::{ConfigBench, Keys, run_case};
    use maykr_testkit::harness_contract::ask_in;

    use super::*;

    fn codex() -> CodexHarness {
        CodexHarness {
            program: "/opt/arena/bin/codex".into(),
            path: vec!["/opt/maykr/shims".into(), "/usr/bin".into()],
        }
    }

    /// The contract's bench, as far as the harness is built: a home that
    /// has the directory of the program, removed when the value is dropped.
    struct Bench(CodexHarness, PathBuf);

    impl Bench {
        fn new(what: &str) -> Self {
            let name = format!("maykr-{NAME}-{}-{what}", std::process::id());
            Self(codex(), std::env::temp_dir().join(name))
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

        fn host(&mut self) -> Host {
            std::fs::create_dir_all(self.1.join(DIR)).expect("a home");
            Host {
                home: self.1.clone(),
            }
        }

        fn instructions(&self, host: &Host) -> Option<String> {
            std::fs::read_to_string(instructions_file(host)).ok()
        }

        fn put_instructions(&mut self, host: &Host, text: &str) {
            std::fs::write(instructions_file(host), text).expect("the instructions");
        }

        fn keys(&self) -> Keys {
            unimplemented!("no setting is built")
        }

        fn found(&self, _host: &Host, _key: &Key) -> Option<Value> {
            unimplemented!("no setting is built")
        }

        fn put(&mut self, _host: &Host, _key: &Key, _value: &Value) {
            unimplemented!("no setting is built")
        }

        fn break_settings(&mut self, _host: &Host) {
            unimplemented!("no setting is built")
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

    /// The contract, as far as it is about the text of a host.
    #[test]
    fn the_instruction_file_of_a_host_is_owned_though_the_harness_is_not_built() {
        for case in [
            "the_instructions_of_a_host_are_the_daemons_whole",
            "the_instruction_file_of_a_host_is_the_declared_text_and_names_nothing_of_ours",
            "a_host_without_declared_instructions_keeps_its_own",
            "the_instructions_of_a_session_reach_no_host",
        ] {
            run_case(case, &mut Bench::new(case));
        }
        let mut bench = Bench::new("file");
        let host = bench.host();
        let mut profile = Profile::default();
        profile.set_host_text("Be brief.\n");
        let applied = codex().apply(&profile, &host).unwrap();
        assert_eq!(applied.written, [host.home.join(".codex/AGENTS.md")]);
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
            codex().drift(&profile, &host).map(|_| ()),
            codex().apply(&profile, &host).map(|_| ()),
        ] {
            let said = refused.expect_err("nobody has set it up").to_string();
            assert!(said.contains("not been set up"), "{said}");
        }
        assert_eq!(std::fs::read_dir(&host.home).unwrap().count(), 0);
    }

    /// Neither compared nor written, which is never passed over.
    #[test]
    fn a_setting_of_a_host_is_refused_while_the_harness_is_not_built() {
        let mut bench = Bench::new("settings");
        let host = bench.host();
        let mut shipped = Profile::parse(PROFILE).unwrap();
        shipped.set_host_text("Be brief.\n");
        let refused = |profile: &Profile| {
            for answer in [
                codex().drift(profile, &host).map(|_| ()),
                codex().apply(profile, &host).map(|_| ()),
            ] {
                let said = answer.expect_err("it is not built").to_string();
                assert!(said.contains("codex is not built yet"), "{said}");
                assert!(said.contains("check_for_update_on_startup"), "{said}");
            }
            assert_eq!(std::fs::read_dir(host.home.join(DIR)).unwrap().count(), 0);
        };
        refused(&shipped);
        // Whoever else writes there.
        shipped.hold("tui.theme".parse().unwrap(), "tool").unwrap();
        refused(&shipped);
        // What somebody else holds is not ours to compare, and a secret is
        // never looked at.
        let key = "check_for_update_on_startup".parse().unwrap();
        shipped.hold(key, "tool").unwrap();
        assert_eq!(codex().apply(&shipped, &host).unwrap().written.len(), 1);
    }

    #[test]
    fn nothing_of_a_session_is_built() {
        let ask = ask_in("/arena/sessions/42".into());
        let host = Host {
            home: "/arena/home".into(),
        };
        for refused in [
            codex().render(&ask).map(|_| ()),
            codex().trust(&host, Path::new("/arena/work")).map(|_| ()),
        ] {
            let said = refused.expect_err("it is not built").to_string();
            assert!(said.contains("codex is not built yet"), "{said}");
        }
    }

    /// No role and no choice of the Slayer gets a session out of it, and
    /// the answer says which harness it was.
    #[test]
    fn the_shell_of_a_harness_that_is_not_built_refuses_every_plan() {
        let harness = codex();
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
    fn the_shipped_profile_keeps_tokens_out_and_leaves_upgrades_to_the_daemon() {
        let profile = Profile::parse(PROFILE).expect("a profile");
        let declared: Vec<(String, &Setting)> = (profile.settings())
            .map(|(key, setting)| (key.to_string(), setting))
            .collect();
        let off = Setting::Managed(Value::Boolean(false));
        assert_eq!(
            declared,
            [
                ("check_for_update_on_startup".to_owned(), &off),
                ("mcp_servers".to_owned(), &Setting::Secret),
                ("model_providers".to_owned(), &Setting::Secret),
            ]
        );
    }
}
