//! The contract of the Forge facade (`maykr_core::Forge`): what every forge
//! must do, the in-memory fake and a real adapter alike.
//!
//! Each case is one behaviour. `forge_contract!` turns every case into a
//! test of its own:
//!
//! ```text
//! maykr_testkit::forge_contract!(|| Box::new(MyBench::new()));
//! ```
//!
//! A forge answers by what its repository holds, which the contract cannot
//! make up: the cases run on a bench (`ForgeBench`) that has heads of every
//! kind ready and can move the main line. The expression is called once per
//! case and must give a new bench on which nothing has landed.

use maykr_core::{BeadId, CommitId, Forge, ForgeError, LandingResult};

/// What the contract needs besides the forge itself.
pub trait ForgeBench {
    fn forge(&mut self) -> &mut dyn Forge;

    /// A bead and a head of its branch that lands on the main line.
    fn landing(&self) -> (BeadId, CommitId);

    /// Another bead with a head that lands as well, also after the first.
    fn other_landing(&self) -> (BeadId, CommitId);

    /// A bead whose head does not go onto the main line as it is.
    fn conflicting(&self) -> (BeadId, CommitId);

    /// A bead whose head the forge will not take.
    fn refused(&self) -> (BeadId, CommitId);

    /// Moves the main line, as when somebody else lands. Gives the new tip.
    fn advance(&mut self) -> CommitId;

    /// From now on the forge cannot be reached.
    fn cut_off(&mut self);
}

/// Lists the cases once; see `bead_contract`.
macro_rules! cases {
    ($($name:ident),+ $(,)?) => {
        /// Every case of the contract, by name.
        pub const CASES: &[(&str, fn(&mut dyn ForgeBench))] = &[
            $((stringify!($name), $name)),+
        ];

        /// Expands to one test per case of the Forge contract. The argument
        /// is an expression that can be called without arguments and gives a
        /// new bench in a box.
        ///
        /// A mark in front of the expression goes on every case:
        /// `#[ignore = "..."]` keeps a contract that needs a real tool out of
        /// the everyday check. See `docs/build/fast.md`.
        #[macro_export]
        macro_rules! forge_contract {
            (#[$mark:meta] $make:expr) => {
                $(
                    #[test]
                    #[$mark]
                    fn $name() {
                        $crate::forge_contract::run_case(stringify!($name), &mut *($make)());
                    }
                )+
            };
            ($make:expr) => {
                $crate::forge_contract!(#[cfg(test)] $make);
            };
        }
    };
}

cases![
    the_base_is_the_tip_of_the_main_line_and_stays_until_it_moves,
    land_puts_the_head_on_the_main_line_and_gives_the_commit,
    landing_the_same_head_again_lands_nothing_and_gives_the_same_commit,
    a_head_does_not_land_on_a_base_that_moved,
    a_conflict_lands_nothing,
    a_refusal_lands_nothing,
    heads_land_one_after_the_other_each_on_the_base_as_it_is,
    a_forge_that_cannot_be_reached_says_so_and_lands_nothing,
];

/// Runs one case of the contract on a new bench. Panics when the forge
/// breaks the contract, and when there is no case of that name.
pub fn run_case(name: &str, bench: &mut dyn ForgeBench) {
    let Some((_, case)) = CASES.iter().find(|(case, _)| *case == name) else {
        panic!("the Forge contract has no case {name:?}");
    };
    case(bench);
}

// What the cases share.

fn base(bench: &mut dyn ForgeBench) -> CommitId {
    bench.forge().base().expect("the base")
}

/// Lands a head on the base as it is and expects it to land. Gives the
/// commit.
fn landed(bench: &mut dyn ForgeBench, (bead, head): (BeadId, CommitId)) -> CommitId {
    let onto = base(bench);
    match bench.forge().land(&bead, &head, &onto) {
        Ok(LandingResult::Landed { commit }) => commit,
        other => panic!("{head} lands on {onto}, got: {other:?}"),
    }
}

// The cases.

fn the_base_is_the_tip_of_the_main_line_and_stays_until_it_moves(bench: &mut dyn ForgeBench) {
    let first = base(bench);
    assert_eq!(base(bench), first);

    let moved = bench.advance();

    assert_ne!(moved, first);
    assert_eq!(base(bench), moved);
}

fn land_puts_the_head_on_the_main_line_and_gives_the_commit(bench: &mut dyn ForgeBench) {
    let before = base(bench);

    let commit = {
        let branch = bench.landing();
        landed(bench, branch)
    };

    assert_ne!(commit, before, "the main line moved");
    assert_eq!(base(bench), commit);
}

fn landing_the_same_head_again_lands_nothing_and_gives_the_same_commit(bench: &mut dyn ForgeBench) {
    let (bead, head) = bench.landing();
    let onto = base(bench);
    let commit = landed(bench, (bead.clone(), head.clone()));

    // Asked again with the base of the first time, as a caller would that
    // never got the answer; and with the base as it is now.
    for onto in [onto, commit.clone()] {
        let again = bench.forge().land(&bead, &head, &onto);
        assert_eq!(
            again,
            Ok(LandingResult::Landed {
                commit: commit.clone()
            })
        );
        assert_eq!(base(bench), commit, "nothing landed a second time");
    }
    // Also after the main line went on.
    let moved = bench.advance();
    let again = bench.forge().land(&bead, &head, &moved);
    assert_eq!(again, Ok(LandingResult::Landed { commit }));
    assert_eq!(base(bench), moved);
}

fn a_head_does_not_land_on_a_base_that_moved(bench: &mut dyn ForgeBench) {
    let (bead, head) = bench.landing();
    let gated_on = base(bench);
    let moved = bench.advance();

    let result = bench.forge().land(&bead, &head, &gated_on);

    assert_eq!(
        result,
        Err(ForgeError::BaseMoved {
            base: moved.clone()
        })
    );
    assert_eq!(base(bench), moved, "nothing landed");
    // On the base as it is, it lands.
    landed(bench, (bead, head));
}

fn a_conflict_lands_nothing(bench: &mut dyn ForgeBench) {
    let (bead, head) = bench.conflicting();
    let onto = base(bench);

    for _ in 0..2 {
        let result = bench.forge().land(&bead, &head, &onto);
        assert_eq!(result, Ok(LandingResult::Conflict));
        assert_eq!(base(bench), onto);
    }
    // The main line is as it was: another head lands on it.
    {
        let branch = bench.landing();
        landed(bench, branch)
    };
}

fn a_refusal_lands_nothing(bench: &mut dyn ForgeBench) {
    let (bead, head) = bench.refused();
    let onto = base(bench);

    for _ in 0..2 {
        let result = bench.forge().land(&bead, &head, &onto);
        assert_eq!(result, Ok(LandingResult::Refused));
        assert_eq!(base(bench), onto);
    }
    {
        let branch = bench.landing();
        landed(bench, branch)
    };
}

fn heads_land_one_after_the_other_each_on_the_base_as_it_is(bench: &mut dyn ForgeBench) {
    let start = base(bench);
    let first = {
        let branch = bench.landing();
        landed(bench, branch)
    };

    // The second was judged on the base before the first landed.
    let (bead, head) = bench.other_landing();
    let stale = bench.forge().land(&bead, &head, &start);
    assert_eq!(
        stale,
        Err(ForgeError::BaseMoved {
            base: first.clone()
        })
    );
    let second = landed(bench, (bead, head));

    assert_ne!(second, first);
    assert_eq!(base(bench), second);
}

fn a_forge_that_cannot_be_reached_says_so_and_lands_nothing(bench: &mut dyn ForgeBench) {
    let (bead, head) = bench.landing();
    let onto = base(bench);

    bench.cut_off();

    let unavailable = |error: &ForgeError| matches!(error, ForgeError::Unavailable { .. });
    let asked = bench.forge().base();
    assert!(asked.as_ref().is_err_and(unavailable), "{asked:?}");
    let result = bench.forge().land(&bead, &head, &onto);
    assert!(result.as_ref().is_err_and(unavailable), "{result:?}");
}
