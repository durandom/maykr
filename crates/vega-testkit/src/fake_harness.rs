use std::collections::BTreeMap;
use std::path::PathBuf;

use vega_api::{Reply, Verb};
use vega_core::harness::{
    Ask, Conversation, ConversationId, Delivery, Mode, Plan, PlanFile, own_call,
};
use vega_core::{Harness, HarnessError};

use crate::harness_contract::{Daemon, Gate, HarnessBench, Played, ToolCall, TurnEnd};

/// A harness in memory. It passes the contract in `harness_contract`.
///
/// Its program does not exist: the plan names `fake-agent` and one file,
/// and `FakeHarnessBench` plays what that program would do.
#[derive(Debug, Clone, Default)]
pub struct FakeHarness {
    /// When set, every question is refused with this reason.
    refuses: Option<String>,
}

impl FakeHarness {
    pub fn new() -> Self {
        Self::default()
    }

    /// From now on no session can be planned.
    pub fn refuse(&mut self, reason: &str) {
        self.refuses = Some(reason.to_owned());
    }

    /// The name of the one file of a plan, in the session's directory.
    pub const FILE: &'static str = "session.txt";
}

impl Harness for FakeHarness {
    fn plan(&self, ask: &Ask) -> Result<Plan, HarnessError> {
        if let Some(reason) = &self.refuses {
            return Err(HarnessError::Refused {
                reason: reason.clone(),
            });
        }
        let conversation = match &ask.conversation {
            Conversation::Fresh => ConversationId(format!("fake-{:032x}", ask.salt)),
            Conversation::Resume(earlier) => earlier.clone(),
        };
        let mut command = vec![
            "fake-agent".to_owned(),
            "--mode".to_owned(),
            ask.mode.to_string(),
            "--conversation".to_owned(),
            conversation.0.clone(),
        ];
        if let Some(model) = &ask.model {
            command.extend(["--model".to_owned(), model.clone()]);
        }
        command.push(ask.opening.clone());
        let may: Vec<&str> = ask.may.iter().map(|may| may.as_str()).collect();
        let text = format!("may: {}\n{}\n", may.join(" "), ask.prompt);
        Ok(Plan {
            command,
            env: BTreeMap::from([("FAKE_AGENT_SEAT".to_owned(), ask.seat.to_string())]),
            files: vec![PlanFile {
                path: ask.session_dir.join(Self::FILE),
                text,
            }],
            conversation: Some(conversation),
        })
    }

    fn delivery(&self, _mode: Mode) -> Delivery {
        Delivery::Asked
    }
}

/// The bench of the fake: it plays `fake-agent`.
#[derive(Debug, Default)]
pub struct FakeHarnessBench {
    harness: FakeHarness,
    dirs: u32,
}

impl FakeHarnessBench {
    pub fn new() -> Self {
        Self::default()
    }
}

/// The mode a plan of the fake was made for.
fn mode_of(plan: &Plan) -> Mode {
    let at = plan.command.iter().position(|word| word == "--mode");
    let word = at.and_then(|at| plan.command.get(at + 1));
    word.and_then(|word| word.parse().ok()).expect("a mode")
}

impl HarnessBench for FakeHarnessBench {
    fn harness(&self) -> &dyn Harness {
        &self.harness
    }

    fn session_dir(&mut self) -> PathBuf {
        // Nothing is written: the directory need not be there.
        self.dirs += 1;
        PathBuf::from(format!("/fake/state/sessions/{}", self.dirs))
    }

    fn before_tool(&mut self, _plan: &Plan, call: &ToolCall, daemon: &Daemon) -> Played<Gate> {
        if let ToolCall::Shell(command) = call
            && own_call(command)
        {
            return Played {
                gave: Gate::Runs,
                asked: Vec::new(),
            };
        }
        let on = "Stop here. Tell your seat's owner with `vega report` what you had.";
        let (gave, asked) = match daemon {
            Daemon::Gone => {
                let told = format!("The daemon cannot be asked. {on}");
                (Gate::Blocked { told }, Vec::new())
            }
            Daemon::Says(Reply::Work { allowed: true, .. }) => (Gate::Runs, vec![Verb::MayWork {}]),
            Daemon::Says(Reply::Work { why, .. }) => {
                let why = why.as_ref().map(|why| why.message.clone());
                let told = format!("{}. {on}", why.unwrap_or_default());
                (Gate::Blocked { told }, vec![Verb::MayWork {}])
            }
            Daemon::Refuses(error) => {
                let told = format!("{}. {on}", error.message);
                (Gate::Blocked { told }, vec![Verb::MayWork {}])
            }
            Daemon::Says(other) => panic!("no answer to may-work: {other:?}"),
        };
        Played { gave, asked }
    }

    fn at_turn_end(&mut self, plan: &Plan, daemon: &Daemon) -> Played<TurnEnd> {
        let mode = mode_of(plan);
        let gave = match daemon {
            Daemon::Says(Reply::Stop {
                allowed: false,
                waiting,
                ..
            }) => {
                let fetch: Vec<String> = waiting
                    .iter()
                    .map(|id| format!("Run `vega brief {id}`."))
                    .collect();
                let told = format!("Not yet. {} Or run `vega report`.", fetch.join(" "));
                TurnEnd::GoesOn { told }
            }
            _ => TurnEnd::Stops,
        };
        let asked = match daemon {
            Daemon::Gone => Vec::new(),
            _ => vec![Verb::MayStop { mode }],
        };
        Played { gave, asked }
    }

    fn at_end(&mut self, _plan: &Plan, daemon: &Daemon) -> Played<()> {
        let how = "exit".to_owned();
        let asked = match daemon {
            Daemon::Gone => Vec::new(),
            _ => vec![Verb::Ended { how }],
        };
        Played { gave: (), asked }
    }
}
