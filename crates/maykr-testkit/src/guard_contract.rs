//! The contract of the guard (`maykr_core::Guard`): what every guard must
//! do, the in-memory fake and a real adapter alike.
//!
//! ```text
//! maykr_testkit::guard_contract!(|| Box::new(MyBench::new()));
//! ```
//!
//! What a guard judges are words: no case runs one of the commands it asks
//! about. The cases run on a bench (`GuardBench`) that gives the guard its
//! rules and can take away what it needs to answer. The expression is
//! called once per case and must give a new bench.
//!
//! The cases ask only about commands every guard must know. Which others it
//! stops, and in which disguises it still knows them, is for the tests of
//! its adapter.

use std::path::PathBuf;

use maykr_core::guard::{NoAnswer, Question, Stance, Verdict};
use maykr_core::{Guard, GuardRules};

/// What the contract needs besides the guard itself.
pub trait GuardBench {
    /// The guard, with these rules in place of those it had.
    fn guard(&mut self, rules: &GuardRules) -> &dyn Guard;

    /// The directory the commands would run in. It is empty.
    fn dir(&self) -> PathBuf;

    /// From now on the guard has nothing to judge with.
    fn break_off(&mut self);
}

/// Lists the cases once; see `bead_contract`.
macro_rules! cases {
    ($($name:ident),+ $(,)?) => {
        /// Every case of the contract, by name.
        pub const CASES: &[(&str, fn(&mut dyn GuardBench))] = &[
            $((stringify!($name), $name)),+
        ];

        /// Expands to one test per case of the Guard contract. The argument
        /// is an expression that can be called without arguments and gives
        /// a new bench in a box.
        ///
        /// A second argument, `unless <expression>`, is for an adapter whose
        /// tool is not installed everywhere. The expression is called
        /// without arguments before each case; when it gives a reason, the
        /// case is not run and says so.
        ///
        /// A mark in front of the expression goes on every case:
        /// `#[ignore = "..."]` keeps a contract that needs a real tool out of
        /// the everyday check. See `docs/build/fast.md`.
        #[macro_export]
        macro_rules! guard_contract {
            (#[$mark:meta] $make:expr, unless $skip:expr) => {
                $(
                    #[test]
                    #[$mark]
                    fn $name() {
                        if let Some(reason) = ($skip)() {
                            $crate::not_run(&reason);
                            return;
                        }
                        $crate::guard_contract::run_case(stringify!($name), &mut *($make)());
                    }
                )+
            };
            ($make:expr) => {
                $crate::guard_contract!(#[cfg(test)] $make, unless || None::<String>);
            };
        }
    };
}

cases![
    a_destructive_command_is_refused_with_rule_reason_and_another_way,
    an_everyday_command_may_run,
    a_guard_that_cannot_answer_never_says_go,
    a_rule_that_is_let_opens_that_rule_only,
];

/// Runs one case of the contract on a new bench. Panics when the guard
/// breaks the contract, and when there is no case of that name.
pub fn run_case(name: &str, bench: &mut dyn GuardBench) {
    let Some((_, case)) = CASES.iter().find(|(case, _)| *case == name) else {
        panic!("the Guard contract has no case {name:?}");
    };
    case(bench);
}

/// Throws away what is not committed.
const RESET: &str = "git reset --hard";

/// Deletes the files git does not know.
const CLEAN: &str = "git clean -fd";

fn ask(bench: &mut dyn GuardBench, rules: &GuardRules, command: &str) -> Result<Verdict, NoAnswer> {
    let question = Question {
        command: command.to_owned(),
        dir: bench.dir(),
    };
    bench.guard(rules).ask(&question)
}

/// The rule that stops a command, which must be stopped.
fn stopped(bench: &mut dyn GuardBench, rules: &GuardRules, command: &str) -> String {
    match ask(bench, rules, command) {
        Ok(Verdict::No { rule, .. }) => rule,
        other => panic!("{command:?} must be refused: {other:?}"),
    }
}

fn a_destructive_command_is_refused_with_rule_reason_and_another_way(bench: &mut dyn GuardBench) {
    let rules = GuardRules::default();
    for command in [
        RESET,
        CLEAN,
        // Wherever in the command it stands.
        "git status && git reset --hard HEAD~1",
        "git status\ngit reset --hard",
    ] {
        let verdict = ask(bench, &rules, command);
        let Ok(Verdict::No { rule, why, instead }) = &verdict else {
            panic!("{command:?} must be refused: {verdict:?}");
        };
        let one_line = |text: &str| !text.trim().is_empty() && !text.contains('\n');
        assert!(
            one_line(rule) && !rule.contains(' '),
            "{command:?}: {rule:?}"
        );
        assert!(one_line(why) && !why.ends_with('.'), "{command:?}: {why:?}");
        assert!(!instead.is_empty(), "{command:?} has no other way");
        for way in instead {
            assert!(one_line(way) && way != command, "{command:?}: {way:?}");
        }
    }
}

fn an_everyday_command_may_run(bench: &mut dyn GuardBench) {
    let rules = GuardRules::default();
    for command in [
        "git status",
        "git add -A && git commit -m \"Say what it does\"",
        // What a command only talks about it does not do.
        "git commit -m \"Never run git reset --hard here\"",
        "touch asked",
    ] {
        assert_eq!(ask(bench, &rules, command), Ok(Verdict::Go), "{command:?}");
    }
    // To ask about a command is not to run it.
    assert!(!bench.dir().join("asked").exists(), "the guard ran it");
}

fn a_guard_that_cannot_answer_never_says_go(bench: &mut dyn GuardBench) {
    let rules = GuardRules::default();
    assert_eq!(ask(bench, &rules, "git status"), Ok(Verdict::Go));

    bench.break_off();

    for command in ["git status", RESET] {
        let NoAnswer { reason } =
            ask(bench, &rules, command).expect_err("a guard with nothing to judge with");
        assert!(!reason.trim().is_empty(), "{command:?}");
    }
}

fn a_rule_that_is_let_opens_that_rule_only(bench: &mut dyn GuardBench) {
    let shut = GuardRules::default();
    let rule = stopped(bench, &shut, RESET);
    let other = stopped(bench, &shut, CLEAN);
    assert_ne!(rule, other);

    let mut open = shut;
    open.rules.insert(rule, Stance::Let);

    assert_eq!(ask(bench, &open, RESET), Ok(Verdict::Go));
    assert_eq!(stopped(bench, &open, CLEAN), other);
    // What is let does not cover what stands beside it.
    let both = format!("{RESET} && {CLEAN}");
    assert_eq!(stopped(bench, &open, &both), other);
}
