//! The contract of the ArenaExec facade (`maykr_core::ArenaExec`): what
//! whoever runs a command on an Arena must do, on the daemon's own host
//! and on another one alike.
//!
//! ```text
//! maykr_testkit::arena_exec_contract!(|| Box::new(MyBench::new()));
//! ```
//!
//! The cases run real commands, so a fake that only records calls cannot
//! pass them. They write nothing but below the home of the Arena's user.

use std::time::Duration;

use maykr_bounded::Job;
use maykr_core::{ArenaExec, ArenaName, Call, ExecError, Ran};

/// An Arena to run commands on.
pub trait ArenaExecBench {
    fn exec(&self) -> &dyn ArenaExec;

    fn arena(&self) -> ArenaName;
}

/// Lists the cases once; see `bead_contract`.
macro_rules! cases {
    ($($name:ident),+ $(,)?) => {
        /// Every case of the contract, by name.
        pub const CASES: &[(&str, fn(&dyn ArenaExecBench))] = &[
            $((stringify!($name), $name)),+
        ];

        /// Expands to one test per case of the ArenaExec contract. The
        /// argument is an expression that can be called without arguments
        /// and gives a bench in a box. With `unless <expression>` a case
        /// is not run when the expression, called, gives a reason.
        ///
        /// A mark in front of the expression goes on every case:
        /// `#[ignore = "..."]` keeps a contract that needs a real tool out of
        /// the everyday check. See `docs/build/fast.md`.
        #[macro_export]
        macro_rules! arena_exec_contract {
            (#[$mark:meta] $make:expr) => {
                $crate::arena_exec_contract!(#[$mark] $make, unless || None::<String>);
            };
            (#[$mark:meta] $make:expr, unless $skip:expr) => {
                $(
                    #[test]
                    #[$mark]
                    fn $name() {
                        if let Some(reason) = ($skip)() {
                            $crate::not_run(&reason);
                            return;
                        }
                        $crate::arena_exec_contract::run_case(stringify!($name), &*($make)());
                    }
                )+
            };
            ($make:expr) => {
                $crate::arena_exec_contract!(#[cfg(test)] $make, unless || None::<String>);
            };
            ($make:expr, unless $skip:expr) => {
                $crate::arena_exec_contract!(#[cfg(test)] $make, unless $skip);
            };
        }
    };
}

cases![
    what_a_command_writes_and_its_exit_code_come_back_as_they_are,
    an_argument_arrives_as_it_is_whatever_is_in_it,
    a_command_reads_the_whole_text_it_is_given_and_nothing_without_one,
    a_command_that_does_not_read_its_text_is_no_failure,
    a_command_runs_in_the_home_of_the_arenas_user_and_sees_little_else,
    a_variable_of_the_call_arrives_as_it_is_and_wins,
    a_program_that_is_not_there_is_an_answer,
    another_arena_is_not_reached,
    a_command_that_broke_off_is_not_one_that_never_began,
];

/// Runs one case by name.
pub fn run_case(name: &str, bench: &dyn ArenaExecBench) {
    let case = CASES.iter().find(|(known, _)| *known == name);
    let (_, case) = case.unwrap_or_else(|| panic!("no case is called {name}"));
    case(bench);
}

fn run(bench: &dyn ArenaExecBench, call: &Call) -> Ran {
    let ran = bench.exec().run(&bench.arena(), call);
    ran.unwrap_or_else(|error| panic!("{error}"))
}

const NONE: &[&str] = &[];

/// What a shell, a pattern or a careless quoting would change.
const ODD: &[&str] = &[
    "",
    " two  words ",
    "it's \"quoted\"",
    "$HOME `id` $(id) \\ \\n * ? [a] ~ # ! & | ; < >",
    "two\nlines\n",
    "-n",
    "ä € 日本",
];

fn what_a_command_writes_and_its_exit_code_come_back_as_they_are(bench: &dyn ArenaExecBench) {
    let script = "printf 'no newline'; printf 'to stderr\\n' >&2; exit 3";
    let ran = run(bench, &Call::sh(script, NONE));
    assert_eq!(ran.code, Some(3));
    assert_eq!(ran.stdout, "no newline");
    assert_eq!(ran.stderr, "to stderr\n");
    // An exit code of its own is not mistaken for one of the connection.
    let ran = run(bench, &Call::sh("exit 255", NONE));
    assert_eq!((ran.code, ran.stdout.as_str()), (Some(255), ""));
    let ran = run(bench, &Call::sh("printf 'a\\n\\n'", NONE));
    assert_eq!((ran.ok(), ran.stdout.as_str()), (true, "a\n\n"));
    // A command a signal ends has not ended well.
    assert!(!run(bench, &Call::sh("kill -9 $$", NONE)).ok());
}

fn an_argument_arrives_as_it_is_whatever_is_in_it(bench: &dyn ArenaExecBench) {
    let ran = run(
        bench,
        &Call::sh("for one in \"$@\"; do printf '<%s>' \"$one\"; done", ODD),
    );
    let wanted: String = ODD.iter().map(|one| format!("<{one}>")).collect();
    assert_eq!(ran.stdout, wanted);
}

fn a_command_reads_the_whole_text_it_is_given_and_nothing_without_one(bench: &dyn ArenaExecBench) {
    // More than a pipe takes at once, and no newline at its end.
    let mut long = ODD.join("|");
    while long.len() < 300_000 {
        long.push_str("0123456789\nabcdef");
    }
    let ran = run(bench, &Call::new("/bin/cat", NONE).stdin(&long));
    assert!(ran.ok());
    assert!(ran.stdout == long, "{} bytes came back", ran.stdout.len());
    let ran = run(bench, &Call::new("/bin/cat", NONE));
    assert_eq!((ran.ok(), ran.stdout.as_str()), (true, ""));
}

fn a_command_that_does_not_read_its_text_is_no_failure(bench: &dyn ArenaExecBench) {
    let long = "x".repeat(300_000);
    let ran = run(bench, &Call::sh("echo done", NONE).stdin(&long));
    assert_eq!((ran.ok(), ran.stdout.as_str()), (true, "done\n"));
}

fn a_command_runs_in_the_home_of_the_arenas_user_and_sees_little_else(bench: &dyn ArenaExecBench) {
    let script =
        r#"[ "$(pwd -P)" = "$(cd "$HOME" && pwd -P)" ] && echo home; printf '%s\n' "$PATH""#;
    assert_eq!(
        run(bench, &Call::sh(script, NONE)).stdout,
        "home\n/usr/bin:/bin\n"
    );
    // Nothing of whoever runs the daemon: names only, no value is shown.
    let names = "env | sed -n 's/^\\([A-Za-z_][A-Za-z_0-9]*\\)=.*/\\1/p'";
    let ran = run(bench, &Call::sh(names, NONE));
    let known = ["HOME", "PATH", "PWD", "OLDPWD", "SHLVL", "_"];
    // The system of a Mac puts a variable of its own into every process.
    let strange = |name: &&str| !known.contains(name) && !name.starts_with("__CF");
    let strange: Vec<&str> = ran.stdout.lines().filter(strange).collect();
    assert!(strange.is_empty(), "{strange:?}");
}

fn a_variable_of_the_call_arrives_as_it_is_and_wins(bench: &dyn ArenaExecBench) {
    for odd in ODD {
        let call = Call::sh("printf '%s' \"$ODD\"", NONE).env("ODD", odd);
        assert_eq!(run(bench, &call).stdout, *odd);
    }
    let call = Call::sh("printf '%s' \"$HOME:$PATH\"", NONE);
    let call = call.env("HOME", "/another").env("PATH", "/bin");
    assert_eq!(run(bench, &call).stdout, "/another:/bin");
}

fn a_program_that_is_not_there_is_an_answer(bench: &dyn ArenaExecBench) {
    let ran = run(bench, &Call::new("/no/such/program", NONE));
    assert_eq!(ran.code, Some(127));
    assert!(!ran.stderr.is_empty(), "it says so");
}

fn another_arena_is_not_reached(bench: &dyn ArenaExecBench) {
    let other: ArenaName = "elsewhere-entirely".parse().expect("an arena name");
    let refused = bench.exec().run(&other, &Call::sh("echo here", NONE));
    let Err(ExecError::Unreachable { arena, .. }) = refused else {
        panic!("a command ran on the wrong arena: {refused:?}");
    };
    assert_eq!(arena, other);
}

/// Whoever hears that a command never began can say that nothing was done,
/// and only then.
fn a_command_that_broke_off_is_not_one_that_never_began(bench: &dyn ArenaExecBench) {
    let within = |time: Duration, script: &str| {
        let _job = Job::begin(time);
        bench.exec().run(&bench.arena(), &Call::sh(script, NONE))
    };
    // It is given up on, and nobody knows how far it got.
    let given_up = within(Duration::from_millis(500), "sleep 30");
    let Err(ExecError::BrokeOff { arena, .. }) = given_up else {
        panic!("it did not break off: {given_up:?}");
    };
    assert_eq!(arena, bench.arena());
    // No time is left for this one: it is not begun.
    let never = within(Duration::ZERO, "echo > maykr-never-begun");
    let Err(ExecError::Unreachable { arena, .. }) = never else {
        panic!("it may have begun: {never:?}");
    };
    assert_eq!(arena, bench.arena());
    assert!(!run(bench, &Call::sh("cat maykr-never-begun", NONE)).ok());
}
