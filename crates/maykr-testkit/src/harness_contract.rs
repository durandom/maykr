//! The contract of the Harness facade (`maykr_core::Harness`): what every
//! harness must plan, the in-memory fake and a real adapter alike.
//!
//! ```text
//! maykr_testkit::harness_contract!(|| Box::new(MyBench::new()));
//! ```
//!
//! The cases about the guard are a list of their own, for the harnesses that
//! ask it (`harness_guard_contract!`, with a `GuardBench`).
//!
//! A plan is words until a program runs it, and the contract runs none:
//! it reads the plan. What only the real program can show (that it stops
//! at no question, that it acts on the first message) is the adapter's
//! own test against that program.

use std::path::{Path, PathBuf};

use maykr_core::guard::GuardCall;
use maykr_core::harness::{Ask, Conversation, ConversationId, May, Plan};
use maykr_core::harness_config::{Key, Profile, Setting, Value};
use maykr_core::{Harness, SummonId};

use crate::harness_config_contract::Keys;

/// What the contract needs besides the harness itself.
pub trait HarnessBench {
    fn harness(&self) -> &dyn Harness;

    /// A directory for one session, which is there and empty.
    fn session_dir(&mut self) -> PathBuf;

    /// Keys of this harness the contract can declare.
    fn keys(&self) -> Keys;

    /// What the program of `plan` would read for a key of its
    /// configuration.
    fn configured(&self, plan: &Plan, key: &Key) -> Option<Value>;
}

/// What the cases about the guard need besides.
pub trait GuardBench: HarnessBench {
    /// What the program of `plan` runs before every command of its shell,
    /// whatever the command is and whatever it runs by. Each stops the
    /// command unless it ends with exit code 0. The first comes first.
    fn asked(&self, plan: &Plan) -> Vec<GuardCall>;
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
    the_role_and_its_first_task_are_the_first_message_and_stand_nowhere_else,
    every_fresh_start_has_a_conversation_of_its_own,
    a_resumed_session_has_the_conversation_it_is_told_and_is_told_its_role_again,
    what_the_role_may_do_and_whether_it_asks_reach_the_program,
    the_model_reaches_the_program,
    the_declared_configuration_reaches_the_program_and_a_secret_does_not,
    standing_instructions_stand_at_the_head_of_the_first_message,
    what_of_the_host_still_reaches_a_session_is_named,
];

/// A case about the guard, and its name.
pub type GuardCase = (&'static str, fn(&mut dyn GuardBench));

/// Every case about the guard, by name.
pub const GUARD_CASES: &[GuardCase] = &[
    (
        "the_guard_is_asked_before_every_command_in_yolo_too",
        the_guard_is_asked_before_every_command_in_yolo_too,
    ),
    (
        "a_session_without_a_guard_is_not_planned",
        a_session_without_a_guard_is_not_planned,
    ),
];

/// Expands to one test per case about the guard. The argument is as for
/// `harness_contract!`, and gives a `GuardBench`.
#[macro_export]
macro_rules! harness_guard_contract {
    ($make:expr) => {
        #[test]
        fn the_guard_is_asked_before_every_command_in_yolo_too() {
            $crate::harness_contract::run_guard_case(
                "the_guard_is_asked_before_every_command_in_yolo_too",
                &mut *($make)(),
            );
        }

        #[test]
        fn a_session_without_a_guard_is_not_planned() {
            $crate::harness_contract::run_guard_case(
                "a_session_without_a_guard_is_not_planned",
                &mut *($make)(),
            );
        }
    };
}

/// Runs one case about the guard on a new bench, as `run_case` does.
pub fn run_guard_case(name: &str, bench: &mut dyn GuardBench) {
    let Some((_, case)) = GUARD_CASES.iter().find(|(case, _)| *case == name) else {
        panic!("the Harness contract has no case {name:?} about the guard");
    };
    case(bench);
}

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
pub const OPENING: &str = "Fetch your brief now: run `maykr brief`.";

fn summon() -> SummonId {
    "42:r4-assign:sentinel@maykr/maykr-12"
        .parse()
        .expect("a summon id")
}

/// The guard of a session, with a word in it that a shell would read as two.
fn guard_in(session_dir: &Path) -> GuardCall {
    let rules = session_dir.join("guard").display().to_string();
    let words = ["/opt/maykr/bin/shim", "guard", "/opt/a tool/judge", &rules];
    GuardCall {
        command: words.map(str::to_owned).to_vec(),
    }
}

/// A question for a new session of a Sentinel, with its files in
/// `session_dir` and nothing declared.
pub fn ask_in(session_dir: PathBuf) -> Ask {
    let id = summon();
    Ask {
        role: id.seat().role.clone(),
        seat: id.seat().clone(),
        bead: "maykr-12".parse().expect("a bead id"),
        brief: id,
        prompt: PROMPT.to_owned(),
        opening: OPENING.to_owned(),
        may: vec![May::Read, May::Write, May::Shell],
        asks: false,
        as_slayer: false,
        yolo: false,
        guard: guard_in(&session_dir),
        model: None,
        conversation: Conversation::Fresh,
        profile: Profile::default(),
        work_dir: session_dir.join("work"),
        session_dir,
        salt: 0x0123_4567_89ab_cdef_0123_4567_89ab_cdef,
    }
}

/// A question for a new session of a Sentinel.
pub fn ask(bench: &mut dyn HarnessBench) -> Ask {
    ask_in(bench.session_dir())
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

fn the_role_and_its_first_task_are_the_first_message_and_stand_nowhere_else(
    bench: &mut dyn HarnessBench,
) {
    let plan = plan(bench);

    let first = &plan.initial_prompt;
    let (role, task) = (first.find(PROMPT), first.find(OPENING));
    assert!(role.is_some() && task.is_some(), "{first}");
    assert!(role < task, "the role comes before the first task: {first}");
    // The program is handed the message as one of its arguments, whole.
    let handed: Vec<&String> = plan.command.iter().filter(|arg| *arg == first).collect();
    assert_eq!(handed.len(), 1, "{:?}", plan.command);
    // And as nothing else: no file the program is pointed to, no setting,
    // no variable. So it works with any harness and is read in the
    // transcript.
    for file in &plan.files {
        assert!(!file.text.contains(PROMPT), "{}", file.path.display());
    }
    for (name, value) in &plan.env {
        assert!(!value.contains(PROMPT), "{name}");
    }
    let elsewhere = plan.command.iter().filter(|arg| arg.contains(PROMPT));
    assert_eq!(elsewhere.count(), 1, "{:?}", plan.command);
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

fn a_resumed_session_has_the_conversation_it_is_told_and_is_told_its_role_again(
    bench: &mut dyn HarnessBench,
) {
    let fresh = ask(bench);
    let earlier = ConversationId("0f6d2c1e-7a3b-4c5d-8e9f-a1b2c3d4e5f6".to_owned());
    let mut again = fresh.clone();
    again.conversation = Conversation::Resume(earlier.clone());

    let (new, resumed) = (planned(bench, &fresh), planned(bench, &again));

    assert_eq!(resumed.conversation, Some(earlier.clone()));
    assert!(handed(&resumed).contains(&earlier.0), "{resumed:?}");
    assert!(!handed(&new).contains(&earlier.0), "{new:?}");
    // It is told what the role is told again, as its next message: the
    // role file may have changed since, and a long conversation may have
    // lost the text.
    assert!(resumed.initial_prompt.contains(PROMPT));
    assert!(resumed.initial_prompt.contains(OPENING));
    assert!(resumed.command.contains(&resumed.initial_prompt));
}

fn what_the_role_may_do_and_whether_it_asks_reach_the_program(bench: &mut dyn HarnessBench) {
    let all = ask(bench);
    let mut reader = all.clone();
    reader.may = vec![May::Read];
    let mut nothing = all.clone();
    nothing.may = Vec::new();
    let mut asking = all.clone();
    asking.asks = true;
    // The checks of the harness are off: one more plan, and no other.
    let mut yolo = asking.clone();
    yolo.yolo = true;

    let plans = [&all, &reader, &nothing, &asking, &yolo].map(|ask| handed(&planned(bench, ask)));

    for (at, one) in plans.iter().enumerate() {
        for other in &plans[at + 1..] {
            assert_ne!(
                one, other,
                "two roles that may do different things get one plan"
            );
        }
    }
}

fn the_model_reaches_the_program(bench: &mut dyn HarnessBench) {
    let mut ask = ask(bench);
    let without = handed(&planned(bench, &ask));
    ask.model = Some("contract-model-9".to_owned());

    let with = planned(bench, &ask);

    assert!(with.command.iter().any(|arg| arg == "contract-model-9"));
    assert!(!without.contains("contract-model-9"));
}

fn the_declared_configuration_reaches_the_program_and_a_secret_does_not(
    bench: &mut dyn HarnessBench,
) {
    let keys = bench.keys();
    let mut ask = ask(bench);
    // The second value of the bench: one no harness has by itself.
    let (managed, _, value) = &keys.managed;
    let (fleeting, default, _) = &keys.fleeting;
    let declare = |profile: &mut Profile, key: &Key, setting| {
        profile
            .declare(key.clone(), setting)
            .expect("a key of the bench");
    };
    declare(&mut ask.profile, managed, Setting::Managed(value.clone()));
    declare(
        &mut ask.profile,
        fleeting,
        Setting::Fleeting(default.clone()),
    );
    declare(&mut ask.profile, &keys.secret, Setting::Secret);

    let plan = planned(bench, &ask);

    assert_eq!(bench.configured(&plan, managed).as_ref(), Some(value));
    // A session is new: the default of a fleeting key is what it has.
    assert_eq!(bench.configured(&plan, fleeting).as_ref(), Some(default));
    assert_eq!(bench.configured(&plan, &keys.secret), None);
    // And without the profile the program reads neither.
    ask.profile = Profile::default();
    let bare = planned(bench, &ask);
    assert_ne!(bench.configured(&bare, managed).as_ref(), Some(value));
}

fn standing_instructions_stand_at_the_head_of_the_first_message(bench: &mut dyn HarnessBench) {
    const STANDING: &str = "Contract instruction: write English.";
    let mut ask = ask(bench);
    ask.profile.instruct(STANDING);

    let plan = planned(bench, &ask);

    let first = &plan.initial_prompt;
    let (standing, role) = (first.find(STANDING), first.find(PROMPT));
    assert!(standing.is_some(), "{first}");
    assert!(standing < role, "{first}");
    for file in &plan.files {
        assert!(!file.text.contains(STANDING), "{}", file.path.display());
    }
}

fn what_of_the_host_still_reaches_a_session_is_named(bench: &mut dyn HarnessBench) {
    let plan = plan(bench);
    // A harness that keeps everything out names nothing. One that cannot
    // says what and why, so nobody takes a session for cleaner than it is.
    for leak in &plan.leaks {
        assert!(!leak.what.trim().is_empty(), "{leak:?}");
        assert!(!leak.why.trim().is_empty(), "{leak:?}");
    }
    let names: Vec<&String> = plan.leaks.iter().map(|leak| &leak.what).collect();
    let mut once = names.clone();
    once.sort();
    once.dedup();
    assert_eq!(names.len(), once.len(), "{names:?}");
}

// The cases about the guard.

fn the_guard_is_asked_before_every_command_in_yolo_too(bench: &mut dyn GuardBench) {
    let every = ask_in(bench.session_dir());
    let earlier = ConversationId("0f6d2c1e-7a3b-4c5d-8e9f-a1b2c3d4e5f6".to_owned());
    for of in 0..16 {
        let is = |bit: u32| of & (1 << bit) != 0;
        let mut ask = every.clone();
        ask.yolo = is(0);
        ask.asks = is(1);
        if is(2) {
            ask.may = Vec::new();
        }
        if is(3) {
            ask.conversation = Conversation::Resume(earlier.clone());
        }

        let plan = bench.harness().plan(&ask);
        let plan = plan.unwrap_or_else(|error| panic!("no plan for {ask:?}: {error}"));

        // Word for word, and nothing else: nobody declared more.
        assert_eq!(bench.asked(&plan), [ask.guard.clone()], "{ask:?}");
    }
}

fn a_session_without_a_guard_is_not_planned(bench: &mut dyn GuardBench) {
    let mut ask = ask_in(bench.session_dir());
    // None at all, and one that the PATH of the session would find.
    for none in [vec![], vec!["guard".to_owned()]] {
        ask.guard.command = none;
        let refused = bench.harness().plan(&ask);
        let refused = refused.expect_err("nothing would be asked").to_string();
        assert!(refused.contains("guard"), "{refused}");
    }
}
