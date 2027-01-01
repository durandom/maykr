//! The contract of the Forge facade (`maykr_core::Forge`) and of what a
//! session lands with (`maykr_core::Lander`): what every forge must do, the
//! in-memory fake and a real adapter alike. The two are one contract: what
//! the one says may land the other puts on the main line, and the first sees
//! it there.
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

use maykr_core::{BeadId, CommitId, Forge, ForgeError, Lander, MayLand, Put, Standing};

/// What the contract needs besides the forge itself.
pub trait ForgeBench {
    fn forge(&mut self) -> &mut dyn Forge;

    /// What a session lands with, on the same remote.
    fn lander(&mut self) -> &mut dyn Lander;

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
    a_look_at_a_head_puts_nothing_on_the_main_line,
    land_puts_the_head_on_the_main_line_and_the_forge_sees_the_commit,
    landing_the_same_head_again_lands_nothing_and_it_stays_the_same_commit,
    a_head_does_not_land_on_a_base_that_moved,
    a_landing_that_is_taken_back_lands_nothing,
    a_conflict_lands_nothing,
    a_refusal_lands_nothing_and_says_why,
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

fn standing(
    bench: &mut dyn ForgeBench,
    (bead, head): &(BeadId, CommitId),
    onto: &CommitId,
) -> Result<Standing, ForgeError> {
    bench.forge().standing(bead, head, onto)
}

/// What may land of a head on the base as it is.
fn ready(bench: &mut dyn ForgeBench, branch: &(BeadId, CommitId)) -> MayLand {
    let onto = base(bench);
    match standing(bench, branch, &onto) {
        Ok(Standing::Ready(may)) => {
            assert_eq!(
                (&may.bead, &may.head, &may.onto),
                (&branch.0, &branch.1, &onto)
            );
            may
        }
        other => panic!("{} goes onto {onto}, got: {other:?}", branch.1),
    }
}

/// Lands a head on the base as it is and expects it to land. Gives the
/// commit, as the forge sees it.
fn landed(bench: &mut dyn ForgeBench, branch: (BeadId, CommitId)) -> CommitId {
    let may = ready(bench, &branch);
    assert_eq!(bench.lander().land(&may, &mut || true), Ok(Put::Done));
    match standing(bench, &branch, &may.onto) {
        Ok(Standing::Landed { commit }) => commit,
        other => panic!("{} landed on {}, got: {other:?}", branch.1, may.onto),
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

fn a_look_at_a_head_puts_nothing_on_the_main_line(bench: &mut dyn ForgeBench) {
    let before = base(bench);
    for branch in [bench.landing(), bench.other_landing(), bench.refused()] {
        let first = ready(bench, &branch);
        assert_eq!(ready(bench, &branch), first, "the same each time");
    }
    assert_eq!(base(bench), before);
}

fn land_puts_the_head_on_the_main_line_and_the_forge_sees_the_commit(bench: &mut dyn ForgeBench) {
    let before = base(bench);

    let branch = bench.landing();
    let commit = landed(bench, branch);

    assert_ne!(commit, before, "the main line moved");
    assert_eq!(base(bench), commit);
}

fn landing_the_same_head_again_lands_nothing_and_it_stays_the_same_commit(
    bench: &mut dyn ForgeBench,
) {
    let branch = bench.landing();
    let may = ready(bench, &branch);
    let commit = landed(bench, branch.clone());
    let same = Ok(Standing::Landed {
        commit: commit.clone(),
    });

    // Done again, as by a session that never got the answer.
    assert_eq!(bench.lander().land(&may, &mut || true), Ok(Put::Done));
    assert_eq!(base(bench), commit, "nothing landed a second time");
    // Looked at with the base of the first time, and with the one of now.
    for onto in [&may.onto, &commit] {
        assert_eq!(standing(bench, &branch, onto), same);
    }
    // Also after the main line went on.
    let moved = bench.advance();
    assert_eq!(standing(bench, &branch, &moved), same);
    assert_eq!(bench.lander().land(&may, &mut || true), Ok(Put::Done));
    assert_eq!(base(bench), moved);
}

fn a_head_does_not_land_on_a_base_that_moved(bench: &mut dyn ForgeBench) {
    let branch = bench.landing();
    let may = ready(bench, &branch);
    let moved = bench.advance();

    assert_eq!(bench.lander().land(&may, &mut || true), Ok(Put::Moved));

    assert_eq!(base(bench), moved, "nothing landed");
    let base = moved.clone();
    let seen = standing(bench, &branch, &may.onto);
    assert_eq!(seen, Err(ForgeError::BaseMoved { base }));
    // On the base as it is, it lands.
    landed(bench, branch);
}

fn a_landing_that_is_taken_back_lands_nothing(bench: &mut dyn ForgeBench) {
    let branch = bench.landing();
    let may = ready(bench, &branch);
    let mut asked = 0;

    let put = bench.lander().land(&may, &mut || {
        asked += 1;
        false
    });

    assert_eq!((put, asked), (Ok(Put::Moved), 1));
    assert_eq!(base(bench), may.onto);
    landed(bench, branch);
}

fn a_conflict_lands_nothing(bench: &mut dyn ForgeBench) {
    let branch = bench.conflicting();
    let onto = base(bench);

    for _ in 0..2 {
        assert_eq!(standing(bench, &branch, &onto), Ok(Standing::Conflict));
        assert_eq!(base(bench), onto);
    }
    // Nor does it when it is tried all the same.
    let landing = bench.landing();
    let may = MayLand {
        bead: branch.0,
        head: branch.1,
        ..ready(bench, &landing)
    };
    let put = bench.lander().land(&may, &mut || true);
    assert!(put.is_err(), "{put:?}");
    assert_eq!(base(bench), onto);
    // The main line is as it was: another head lands on it.
    landed(bench, landing);
}

fn a_refusal_lands_nothing_and_says_why(bench: &mut dyn ForgeBench) {
    let branch = bench.refused();
    let may = ready(bench, &branch);

    for _ in 0..2 {
        let put = bench.lander().land(&may, &mut || true);
        let said = matches!(&put, Ok(Put::Refused { reason }) if !reason.is_empty());
        assert!(said, "{put:?}");
        assert_eq!(base(bench), may.onto);
    }
    let landing = bench.landing();
    landed(bench, landing);
}

fn heads_land_one_after_the_other_each_on_the_base_as_it_is(bench: &mut dyn ForgeBench) {
    // Both were judged on the base before the first landed.
    let other = bench.other_landing();
    let stale = ready(bench, &other);
    let branch = bench.landing();
    let first = landed(bench, branch);

    assert_eq!(bench.lander().land(&stale, &mut || true), Ok(Put::Moved));
    assert_eq!(base(bench), first);
    let second = landed(bench, other);

    assert_ne!(second, first);
    assert_eq!(base(bench), second);
}

fn a_forge_that_cannot_be_reached_says_so_and_lands_nothing(bench: &mut dyn ForgeBench) {
    let branch = bench.landing();
    let may = ready(bench, &branch);

    bench.cut_off();

    let unavailable = |error: &ForgeError| matches!(error, ForgeError::Unavailable { .. });
    let asked = bench.forge().base();
    assert!(asked.as_ref().is_err_and(unavailable), "{asked:?}");
    let seen = standing(bench, &branch, &may.onto);
    assert!(seen.as_ref().is_err_and(unavailable), "{seen:?}");
    let put = bench.lander().land(&may, &mut || true);
    assert!(put.as_ref().is_err_and(unavailable), "{put:?}");
}
