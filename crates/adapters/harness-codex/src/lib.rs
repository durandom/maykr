//! The Harness facade (`maykr_core::Harness`) over codex: a shell. The
//! adapter is not built yet. It has the name of the harness and the
//! profile maykr ships for it, and refuses every plan, so no session is
//! started with it.

use std::path::PathBuf;

use maykr_core::harness::{Ask, Plan};
use maykr_core::{Harness, HarnessError};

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

impl Harness for CodexHarness {
    fn plan(&self, _ask: &Ask) -> Result<Plan, HarnessError> {
        Err(HarnessError::Refused {
            reason: format!("{NAME} is not built yet, so no session is started with it"),
        })
    }
}

#[cfg(test)]
mod tests {
    use maykr_core::harness::{Conversation, ConversationId, May};
    use maykr_core::harness_config::{Profile, Setting, Value};
    use maykr_testkit::harness_contract::ask_in;

    use super::*;

    /// No role and no choice of the Slayer gets a session out of it, and
    /// the answer says which harness it was.
    #[test]
    fn the_shell_of_a_harness_that_is_not_built_refuses_every_plan() {
        let harness = CodexHarness {
            program: "/opt/arena/bin/codex".into(),
            path: vec!["/opt/maykr/shims".into(), "/usr/bin".into()],
        };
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
