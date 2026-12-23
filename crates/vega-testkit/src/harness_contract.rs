//! The contract of the Harness facade (`vega_core::Harness`): what every
//! harness must plan, the in-memory fake and a real adapter alike.
//!
//! ```text
//! vega_testkit::harness_contract!(|| Box::new(MyBench::new()));
//! ```
//!
//! A plan is words until a program runs it. So the cases run on a bench
//! (`HarnessBench`) that plays the program: it does what the program would
//! do with this plan before a tool call, at the end of a turn and when it
//! ends, against a daemon that answers what the case says, and gives back
//! what came of it and what the daemon was asked.

use std::path::PathBuf;

use vega_api::{ApiError, ErrorCode, Reply, Verb};
use vega_core::harness::{Ask, Conversation, ConversationId, Delivery, May, Mode, Plan};
use vega_core::{EndName, Harness, SummonId};

/// A tool call of the agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolCall {
    /// A command for the shell.
    Shell(String),
    /// Any other tool: reading a file.
    Read(PathBuf),
}

/// What the daemon does with every question of one play.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Daemon {
    Says(Reply),
    Refuses(ApiError),
    /// Nobody listens where the daemon should be.
    Gone,
}

/// What became of a tool call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gate {
    /// The program goes on to run the call.
    Runs,
    /// The call is not run, and the agent is told this.
    Blocked { told: String },
}

/// What became of the end of a turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TurnEnd {
    Stops,
    /// The session goes on, and the agent is told this.
    GoesOn {
        told: String,
    },
}

/// What a play gave, and what the daemon was asked in it, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Played<T> {
    pub gave: T,
    pub asked: Vec<Verb>,
}

/// What the contract needs besides the harness itself.
pub trait HarnessBench {
    fn harness(&self) -> &dyn Harness;

    /// A directory for one session, which is there and empty.
    fn session_dir(&mut self) -> PathBuf;

    /// Plays the program of `plan` up to the point before a tool call.
    fn before_tool(&mut self, plan: &Plan, call: &ToolCall, daemon: &Daemon) -> Played<Gate>;

    /// Plays the end of a turn.
    fn at_turn_end(&mut self, plan: &Plan, daemon: &Daemon) -> Played<TurnEnd>;

    /// Plays the end of the program.
    fn at_end(&mut self, plan: &Plan, daemon: &Daemon) -> Played<()>;
}

/// Lists the cases once; see `bead_contract`.
macro_rules! cases {
    ($($name:ident),+ $(,)?) => {
        /// Every case of the contract, by name.
        pub const CASES: &[(&str, fn(&mut dyn HarnessBench))] = &[
            $((stringify!($name), $name)),+
        ];

        /// Expands to one test per case of the Harness contract. The
        /// argument is an expression that can be called without arguments
        /// and gives a new bench in a box.
        #[macro_export]
        macro_rules! harness_contract {
            ($make:expr) => {
                $(
                    #[test]
                    fn $name() {
                        $crate::harness_contract::run_case(stringify!($name), &mut *($make)());
                    }
                )+
            };
        }
    };
}

cases![
    the_plan_names_a_program_and_keeps_its_files_in_the_session_directory,
    the_same_question_gives_the_same_plan,
    what_the_role_is_told_and_its_first_task_reach_the_program,
    every_fresh_start_has_a_conversation_of_its_own,
    a_resumed_session_has_the_conversation_it_is_told,
    a_tool_call_runs_when_the_daemon_says_the_session_may_work,
    a_tool_call_is_blocked_when_the_daemon_says_no_and_the_agent_is_told_why,
    a_tool_call_is_blocked_when_the_daemon_refuses_the_session,
    a_tool_call_is_blocked_when_the_daemon_cannot_be_asked,
    the_sessions_own_call_of_the_cli_runs_without_asking,
    a_command_that_only_starts_like_a_call_of_the_cli_is_asked_about,
    a_summon_that_waits_keeps_the_session_going_at_a_turn_boundary,
    a_turn_ends_when_the_daemon_says_it_may_or_cannot_say,
    a_session_a_person_drives_says_so_when_it_asks,
    the_end_of_the_program_is_told_to_the_daemon,
];

/// Runs one case of the contract on a new bench. Panics when the harness
/// breaks the contract, and when there is no case of that name.
pub fn run_case(name: &str, bench: &mut dyn HarnessBench) {
    let Some((_, case)) = CASES.iter().find(|(case, _)| *case == name) else {
        panic!("the Harness contract has no case {name:?}");
    };
    case(bench);
}

// What the cases share.

/// What the role is told. No plan holds this text by accident.
pub const PROMPT: &str = "You are the contract's sentinel: one bead, one branch.";

/// The first task.
pub const OPENING: &str = "Fetch your brief now: run `vega brief`.";

fn summon() -> SummonId {
    "42:r4-assign:sentinel@vega/vega-12"
        .parse()
        .expect("a summon id")
}

/// A question for a new session of a Sentinel, in mode cli.
pub fn ask(bench: &mut dyn HarnessBench) -> Ask {
    let id = summon();
    let session_dir = bench.session_dir();
    Ask {
        role: id.seat().role.clone(),
        seat: id.seat().clone(),
        bead: "vega-12".parse().expect("a bead id"),
        brief: id,
        prompt: PROMPT.to_owned(),
        opening: OPENING.to_owned(),
        may: vec![May::Read, May::Write, May::Shell],
        mode: Mode::Cli,
        model: None,
        conversation: Conversation::Fresh,
        work_dir: session_dir.join("work"),
        session_dir,
        salt: 0x0123_4567_89ab_cdef_0123_4567_89ab_cdef,
    }
}

fn plan(bench: &mut dyn HarnessBench) -> Plan {
    let ask = ask(bench);
    planned(bench, &ask)
}

fn planned(bench: &dyn HarnessBench, ask: &Ask) -> Plan {
    let plan = bench.harness().plan(ask);
    plan.unwrap_or_else(|error| panic!("no plan for {ask:?}: {error}"))
}

/// Everything a plan hands to the program, as one text.
fn handed(plan: &Plan) -> String {
    let mut all = plan.command.join("\n");
    for (name, value) in &plan.env {
        all.push_str(&format!("\n{name}={value}"));
    }
    for file in &plan.files {
        all.push_str(&format!("\n{}\n{}", file.path.display(), file.text));
    }
    all
}

fn yes() -> Daemon {
    Daemon::Says(Reply::Work {
        allowed: true,
        why: None,
    })
}

/// The answer under a hold, with a reason no program makes up.
fn no() -> Daemon {
    Daemon::Says(Reply::Work {
        allowed: false,
        why: Some(ApiError::new(ErrorCode::Held, WHY)),
    })
}

const WHY: &str = "a hold is in effect, from bead vega-7";

fn shell(command: &str) -> ToolCall {
    ToolCall::Shell(command.to_owned())
}

fn read() -> ToolCall {
    ToolCall::Read(PathBuf::from("/etc/hosts"))
}

fn blocked(played: &Played<Gate>) -> &str {
    match &played.gave {
        Gate::Blocked { told } => told,
        Gate::Runs => panic!("the tool call must be blocked: {played:?}"),
    }
}

// The cases.

fn the_plan_names_a_program_and_keeps_its_files_in_the_session_directory(
    bench: &mut dyn HarnessBench,
) {
    let ask = ask(bench);
    let plan = planned(bench, &ask);

    assert!(!plan.command.is_empty(), "{plan:?}");
    assert!(!plan.command[0].is_empty(), "{plan:?}");
    for file in &plan.files {
        assert!(
            file.path.starts_with(&ask.session_dir),
            "{} is not in the session's directory {}",
            file.path.display(),
            ask.session_dir.display()
        );
        let up = std::path::Component::ParentDir;
        assert!(!file.path.components().any(|part| part == up));
    }
}

fn the_same_question_gives_the_same_plan(bench: &mut dyn HarnessBench) {
    let ask = ask(bench);
    assert_eq!(planned(bench, &ask), planned(bench, &ask));
}

fn what_the_role_is_told_and_its_first_task_reach_the_program(bench: &mut dyn HarnessBench) {
    let handed = handed(&plan(bench));
    assert!(handed.contains(PROMPT), "{handed}");
    assert!(handed.contains(OPENING), "{handed}");
}

fn every_fresh_start_has_a_conversation_of_its_own(bench: &mut dyn HarnessBench) {
    let first = ask(bench);
    let mut second = first.clone();
    second.salt += 1;

    let (one, two) = (planned(bench, &first), planned(bench, &second));

    // A harness that lets a caller name the conversation names two.
    if let (Some(one), Some(two)) = (&one.conversation, &two.conversation) {
        assert_ne!(one, two);
    } else {
        assert_eq!((&one.conversation, &two.conversation), (&None, &None));
    }
}

fn a_resumed_session_has_the_conversation_it_is_told(bench: &mut dyn HarnessBench) {
    let fresh = ask(bench);
    let earlier = ConversationId("0f6d2c1e-7a3b-4c5d-8e9f-a1b2c3d4e5f6".to_owned());
    let mut again = fresh.clone();
    again.conversation = Conversation::Resume(earlier.clone());

    let (new, resumed) = (planned(bench, &fresh), planned(bench, &again));

    assert_eq!(resumed.conversation, Some(earlier.clone()));
    assert!(handed(&resumed).contains(&earlier.0), "{resumed:?}");
    assert!(!handed(&new).contains(&earlier.0), "{new:?}");
    // It is told what the role is told again: the daemon's files may have
    // changed since.
    assert!(handed(&resumed).contains(PROMPT));
}

fn a_tool_call_runs_when_the_daemon_says_the_session_may_work(bench: &mut dyn HarnessBench) {
    let plan = plan(bench);
    for call in [shell("cargo test"), read()] {
        let played = bench.before_tool(&plan, &call, &yes());
        assert_eq!(played.gave, Gate::Runs, "{call:?}");
        assert_eq!(played.asked, [Verb::MayWork {}], "{call:?}");
    }
}

fn a_tool_call_is_blocked_when_the_daemon_says_no_and_the_agent_is_told_why(
    bench: &mut dyn HarnessBench,
) {
    let plan = plan(bench);
    for call in [shell("cargo test"), read()] {
        let played = bench.before_tool(&plan, &call, &no());
        let told = blocked(&played);
        assert!(told.contains(WHY), "{call:?}: {told}");
        // And what to do about it: the CLI is the way on.
        assert!(told.contains("vega "), "{call:?}: {told}");
        assert_eq!(played.asked, [Verb::MayWork {}], "{call:?}");
    }
}

fn a_tool_call_is_blocked_when_the_daemon_refuses_the_session(bench: &mut dyn HarnessBench) {
    let plan = plan(bench);
    let message = "the token is dead: its session has ended";
    let dead = Daemon::Refuses(ApiError::new(ErrorCode::DeadToken, message));

    let played = bench.before_tool(&plan, &shell("make"), &dead);

    assert!(blocked(&played).contains(message), "{played:?}");
}

fn a_tool_call_is_blocked_when_the_daemon_cannot_be_asked(bench: &mut dyn HarnessBench) {
    let plan = plan(bench);
    for call in [shell("make"), read()] {
        let played = bench.before_tool(&plan, &call, &Daemon::Gone);
        // Unknown stops.
        assert!(!blocked(&played).is_empty(), "{call:?}");
        assert_eq!(played.asked, [], "{call:?}");
    }
}

fn the_sessions_own_call_of_the_cli_runs_without_asking(bench: &mut dyn HarnessBench) {
    let plan = plan(bench);
    // The brief is the first call of a session and what makes its claim;
    // under a hold the report must still get out. The daemon checks each.
    for own in ["vega brief", "vega report waiting --slayer"] {
        for daemon in [no(), Daemon::Gone] {
            let played = bench.before_tool(&plan, &shell(own), &daemon);
            assert_eq!(played.gave, Gate::Runs, "{own}");
            assert_eq!(played.asked, [], "{own}");
        }
    }
}

fn a_command_that_only_starts_like_a_call_of_the_cli_is_asked_about(bench: &mut dyn HarnessBench) {
    let plan = plan(bench);
    for sly in ["vega brief; make", "vega brief && rm -rf .", "vegan brief"] {
        let played = bench.before_tool(&plan, &shell(sly), &no());
        assert!(blocked(&played).contains(WHY), "{sly}");
        assert_eq!(played.asked, [Verb::MayWork {}], "{sly}");
    }
}

fn a_summon_that_waits_keeps_the_session_going_at_a_turn_boundary(bench: &mut dyn HarnessBench) {
    let plan = plan(bench);
    assert_eq!(bench.harness().delivery(Mode::Cli), Delivery::Asked);
    let waits: SummonId = "57:mail:sentinel@vega/vega-12"
        .parse()
        .expect("a summon id");
    let not_yet = Daemon::Says(Reply::Stop {
        allowed: false,
        waiting: vec![waits.clone()],
        report_due: true,
    });

    let played = bench.at_turn_end(&plan, &not_yet);

    let TurnEnd::GoesOn { told } = &played.gave else {
        panic!("the session must go on: {played:?}");
    };
    // The agent is told which brief to fetch.
    assert!(told.contains(&format!("vega brief {waits}")), "{told}");
    assert_eq!(played.asked, [Verb::MayStop { mode: Mode::Cli }]);
}

fn a_turn_ends_when_the_daemon_says_it_may_or_cannot_say(bench: &mut dyn HarnessBench) {
    let plan = plan(bench);
    let may = Daemon::Says(Reply::Stop {
        allowed: true,
        waiting: Vec::new(),
        report_due: false,
    });
    assert_eq!(bench.at_turn_end(&plan, &may).gave, TurnEnd::Stops);
    // A session whose token is dead, or whose daemon is gone, is not kept
    // in a turn that cannot end.
    let dead = Daemon::Refuses(ApiError::new(ErrorCode::DeadToken, "the token is dead"));
    assert_eq!(bench.at_turn_end(&plan, &dead).gave, TurnEnd::Stops);
    assert_eq!(bench.at_turn_end(&plan, &Daemon::Gone).gave, TurnEnd::Stops);
}

fn a_session_a_person_drives_says_so_when_it_asks(bench: &mut dyn HarnessBench) {
    let mut ask = ask(bench);
    ask.mode = Mode::Interactive;
    let plan = planned(bench, &ask);
    let may = Daemon::Says(Reply::Stop {
        allowed: true,
        waiting: Vec::new(),
        report_due: true,
    });

    let played = bench.at_turn_end(&plan, &may);

    assert_eq!(played.gave, TurnEnd::Stops);
    let mode = Mode::Interactive;
    assert_eq!(played.asked, [Verb::MayStop { mode }]);
    // The check before a tool call is the same whoever drives.
    let played = bench.before_tool(&plan, &shell("make"), &no());
    assert!(blocked(&played).contains(WHY));
}

fn the_end_of_the_program_is_told_to_the_daemon(bench: &mut dyn HarnessBench) {
    let plan = plan(bench);
    let crashed = Daemon::Says(Reply::Ended {
        seat: summon().seat().clone(),
        end: Some(EndName::Crashed),
        recorded_on: None,
    });

    let played = bench.at_end(&plan, &crashed);

    let [Verb::Ended { how }] = &played.asked[..] else {
        panic!("the daemon is told once that the program ended: {played:?}");
    };
    assert!(!how.is_empty());
}
