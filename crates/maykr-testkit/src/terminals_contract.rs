//! The contract of the Terminals facade (`maykr_core::Terminals`): what
//! every way to find a terminal the daemon did not start must do, the
//! in-memory fake and a real adapter alike.
//!
//! Each case is one behaviour. `terminals_contract!` turns every case into
//! a test of its own:
//!
//! ```text
//! maykr_testkit::terminals_contract!(|| Box::new(MyBench::new()));
//! ```
//!
//! The facade opens and closes nothing, so the cases run on a bench
//! (`TerminalsBench`) that can. The expression is called once per case and
//! must give a new bench without terminals.

use maykr_core::{ArenaName, InputBox, Sent, SessionState, Source, TerminalError, Terminals};

use crate::mux_contract::Shown;

/// What the contract needs besides the facade itself.
pub trait TerminalsBench {
    fn terminals(&mut self) -> &mut dyn Terminals;

    /// An Arena that can be reached.
    fn arena(&self) -> ArenaName;

    /// An Arena that cannot be reached.
    fn unreachable_arena(&self) -> ArenaName;

    /// Opens a terminal as a person does: a shell, and in front of it a
    /// program that shows an empty input box. Comes back when the facade
    /// can see it.
    fn open(&mut self) -> Opened;

    /// Closes the terminal.
    fn close(&mut self, name: &str);

    /// Makes the program in front of the terminal draw a screen. Comes
    /// back when the facade can see it.
    fn show(&mut self, name: &str, shown: Shown);

    /// The program in front of the terminal goes. The terminal stays open
    /// with what the program drew last, and its shell is in front again.
    fn quit(&mut self, name: &str);

    /// Whether anything in the terminal, the program or the shell below
    /// it, was handed `text` as a line of its input.
    fn received(&mut self, name: &str, text: &str) -> bool;
}

/// A terminal a bench opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    /// What the mux calls the terminal.
    pub name: String,
    /// The process id of the program in front of it.
    pub program: u32,
}

/// Lists the cases once; see `bead_contract`.
macro_rules! cases {
    ($($name:ident),+ $(,)?) => {
        /// Every case of the contract, by name.
        pub const CASES: &[(&str, fn(&mut dyn TerminalsBench))] = &[
            $((stringify!($name), $name)),+
        ];

        /// Expands to one test per case of the Terminals contract. The
        /// argument is an expression that can be called without arguments
        /// and gives a new bench in a box.
        ///
        /// A second argument, `unless <expression>`, is for an adapter
        /// whose tool is not installed everywhere. The expression is
        /// called without arguments before each case; when it gives a
        /// reason, the case is not run and says so.
        ///
        /// A mark in front of the expression goes on every case:
        /// `#[ignore = "..."]` keeps a contract that needs a real tool out of
        /// the everyday check. See `docs/build/fast.md`.
        #[macro_export]
        macro_rules! terminals_contract {
            (#[$mark:meta] $make:expr) => {
                $crate::terminals_contract!(#[$mark] $make, unless || None::<String>);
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
                        $crate::terminals_contract::run_case(stringify!($name), &mut *($make)());
                    }
                )+
            };
            ($make:expr) => {
                $crate::terminals_contract!(#[cfg(test)] $make, unless || None::<String>);
            };
            ($make:expr, unless $skip:expr) => {
                $crate::terminals_contract!(#[cfg(test)] $make, unless $skip);
            };
        }
    };
}

cases![
    a_terminal_is_found_by_its_name_only_for_a_program_that_runs_in_it,
    a_text_reaches_that_terminal_and_no_other,
    a_text_is_not_typed_into_a_screen_that_changed,
    a_closed_terminal_is_absent_and_nothing_is_typed,
    an_arena_that_cannot_be_reached_is_unknown_not_absent,
    after_the_program_that_took_the_seat_is_gone_nothing_is_typed,
];

/// Runs one case of the contract on a new bench. Panics when the facade
/// breaks the contract, and when there is no case of that name.
pub fn run_case(name: &str, bench: &mut dyn TerminalsBench) {
    let Some((_, case)) = CASES.iter().find(|(case, _)| *case == name) else {
        panic!("the Terminals contract has no case {name:?}");
    };
    case(bench);
}

/// A process id no bench gives a program.
const NOBODY: u32 = 1;

const POINTER: &str = "A new summon waits for your seat.";

fn a_terminal_is_found_by_its_name_only_for_a_program_that_runs_in_it(
    bench: &mut dyn TerminalsBench,
) {
    let arena = bench.arena();
    let opened = bench.open();
    let name = opened.name.as_str();

    // Whoever names the terminal and does not run under its program: the
    // name is in the environment of everything that was started there.
    let terminals = bench.terminals();
    assert_eq!(terminals.find(&arena, name, &[]), Ok(None));
    assert_eq!(terminals.find(&arena, name, &[NOBODY]), Ok(None));
    // And whoever runs under a program and names another terminal.
    let elsewhere = terminals.find(&arena, "no-such-terminal", &[opened.program]);
    assert_eq!(elsewhere, Ok(None));

    // The caller lists the processes above itself, nearest first.
    let found = terminals.find(&arena, name, &[NOBODY, opened.program]);
    let found = found.expect("the arena answers").expect("the terminal");
    assert_eq!(found.name, name);
    assert_eq!(found.program.pid, opened.program);
    assert_eq!(terminals.state(&arena, &found), SessionState::Running);
    // Asked again, it is the same terminal.
    assert_eq!(
        terminals.find(&arena, name, &[opened.program]),
        Ok(Some(found))
    );
}

fn a_text_reaches_that_terminal_and_no_other(bench: &mut dyn TerminalsBench) {
    let arena = bench.arena();
    let (one, other) = (bench.open(), bench.open());
    assert_ne!(one.name, other.name);
    let terminals = bench.terminals();
    let found = terminals.find(&arena, &one.name, &[one.program]);
    let found = found.expect("the arena answers").expect("the terminal");

    let view = terminals.view(&arena, &found);
    assert_eq!(view.state, SessionState::Running);
    assert_eq!(view.input.what, InputBox::Empty);
    assert_ne!(view.input.source, Source::Nobody);
    let seen = view.seen.expect("an empty input box that was seen");
    let sent = terminals.send_if_unchanged(&arena, &found, POINTER, &seen);

    assert_eq!(sent, Ok(Sent::Typed));
    assert!(bench.received(&one.name, POINTER));
    assert!(!bench.received(&other.name, POINTER));
}

fn a_text_is_not_typed_into_a_screen_that_changed(bench: &mut dyn TerminalsBench) {
    let arena = bench.arena();
    let opened = bench.open();
    let terminals = bench.terminals();
    let found = terminals.find(&arena, &opened.name, &[opened.program]);
    let found = found.expect("the arena answers").expect("the terminal");
    let seen = terminals.view(&arena, &found).seen.expect("seen");

    // A person begins to type between the look and the typing.
    bench.show(&opened.name, Shown::Draft);
    let terminals = bench.terminals();
    assert_eq!(terminals.view(&arena, &found).input.what, InputBox::Draft);
    let sent = terminals.send_if_unchanged(&arena, &found, POINTER, &seen);

    assert_eq!(sent, Ok(Sent::Changed));
    assert!(!bench.received(&opened.name, POINTER));
}

fn a_closed_terminal_is_absent_and_nothing_is_typed(bench: &mut dyn TerminalsBench) {
    let arena = bench.arena();
    let (closed, stays) = (bench.open(), bench.open());
    let terminals = bench.terminals();
    let found = terminals.find(&arena, &closed.name, &[closed.program]);
    let found = found.expect("the arena answers").expect("the terminal");
    let seen = terminals.view(&arena, &found).seen.expect("seen");

    bench.close(&closed.name);

    let terminals = bench.terminals();
    assert_eq!(terminals.state(&arena, &found), SessionState::Absent);
    let view = terminals.view(&arena, &found);
    assert_eq!(view.state, SessionState::Absent);
    assert!(view.seen.is_none());
    assert_eq!(
        terminals.send_if_unchanged(&arena, &found, POINTER, &seen),
        Err(TerminalError::Gone {
            name: closed.name.clone()
        })
    );
    assert_eq!(
        terminals.find(&arena, &closed.name, &[closed.program]),
        Ok(None)
    );
    // The one beside it is as it was.
    let beside = terminals.find(&arena, &stays.name, &[stays.program]);
    assert!(matches!(beside, Ok(Some(_))), "{beside:?}");
    assert!(!bench.received(&stays.name, POINTER));
}

fn an_arena_that_cannot_be_reached_is_unknown_not_absent(bench: &mut dyn TerminalsBench) {
    let (arena, away) = (bench.arena(), bench.unreachable_arena());
    let opened = bench.open();
    let terminals = bench.terminals();
    let found = terminals.find(&arena, &opened.name, &[opened.program]);
    let found = found.expect("the arena answers").expect("the terminal");
    let seen = terminals.view(&arena, &found).seen.expect("seen");
    let unreachable = |error: &TerminalError| matches!(error, TerminalError::Unreachable { arena, .. } if *arena == away);

    // Asked in an Arena that is away, nobody knows what became of it.
    let asked = terminals.find(&away, &opened.name, &[opened.program]);
    assert!(asked.as_ref().is_err_and(unreachable), "{asked:?}");
    let state = terminals.state(&away, &found);
    assert!(matches!(state, SessionState::Unknown { .. }), "{state:?}");
    let view = terminals.view(&away, &found);
    assert!(matches!(view.state, SessionState::Unknown { .. }));
    assert!(view.seen.is_none());
    let sent = terminals.send_if_unchanged(&away, &found, POINTER, &seen);
    assert!(sent.as_ref().is_err_and(unreachable), "{sent:?}");
    assert!(!bench.received(&opened.name, POINTER));
}

fn after_the_program_that_took_the_seat_is_gone_nothing_is_typed(bench: &mut dyn TerminalsBench) {
    let arena = bench.arena();
    let opened = bench.open();
    let terminals = bench.terminals();
    let found = terminals.find(&arena, &opened.name, &[opened.program]);
    let found = found.expect("the arena answers").expect("the terminal");
    let seen = terminals.view(&arena, &found).seen.expect("seen");

    // The program quits and leaves its last frame behind: an empty input
    // box, with a shell reading below it.
    bench.quit(&opened.name);

    let terminals = bench.terminals();
    // The terminal is open still.
    assert_eq!(terminals.state(&arena, &found), SessionState::Running);
    let view = terminals.view(&arena, &found);
    assert_eq!(view.state, SessionState::Running);
    assert_eq!(view.input.what, InputBox::Unknown);
    assert_eq!(view.input.source, Source::Nobody);
    assert!(view.seen.is_none(), "nothing to type into was seen");
    // What was seen before does not open the shell either.
    let sent = terminals.send_if_unchanged(&arena, &found, POINTER, &seen);
    assert_eq!(sent, Ok(Sent::Changed));
    assert!(!bench.received(&opened.name, POINTER));
    // And nobody takes the terminal in the name of the program that left.
    let again = (bench.terminals()).find(&arena, &opened.name, &[opened.program]);
    assert_eq!(again, Ok(None));
}
