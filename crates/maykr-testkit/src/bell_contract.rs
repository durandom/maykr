//! The contract of the Bell facade (`maykr_core::Bell`): what every channel
//! that rings the Slayer must do, the fake and a real adapter alike.
//!
//! ```text
//! maykr_testkit::bell_contract!(|| Box::new(MyBench::new()));
//! ```

use maykr_core::{Bell, BellError, Ring};

/// A channel under test, its far end, and two ways to spoil it.
pub trait BellBench {
    fn bell(&mut self) -> &mut dyn Bell;

    /// What came out at the far end, in the order it came.
    fn arrived(&self) -> Vec<Ring>;

    /// From now on the channel answers, and takes no ring.
    fn refuse(&mut self);

    /// From now on the channel does not answer.
    fn cut_off(&mut self);
}

/// Lists the cases once; see `bead_contract`.
macro_rules! cases {
    ($($name:ident),+ $(,)?) => {
        /// Every case of the contract, by name.
        pub const CASES: &[(&str, fn(&mut dyn BellBench))] = &[
            $((stringify!($name), $name)),+
        ];

        /// Expands to one test per case of the Bell contract. The argument
        /// is an expression that can be called without arguments and gives
        /// a new bench in a box, whose channel works and was never rung.
        #[macro_export]
        macro_rules! bell_contract {
            ($make:expr) => {
                $(
                    #[test]
                    fn $name() {
                        $crate::bell_contract::run_case(stringify!($name), &mut *($make)());
                    }
                )+
            };
        }
    };
}

cases![
    a_ring_arrives_with_its_title_and_text,
    a_refused_ring_is_told_apart_from_a_channel_that_does_not_answer,
];

/// Runs one case of the contract. Panics when the channel breaks the
/// contract, and when there is no case of that name.
pub fn run_case(name: &str, bench: &mut dyn BellBench) {
    let Some((_, case)) = CASES.iter().find(|(case, _)| *case == name) else {
        panic!("the Bell contract has no case {name:?}");
    };
    case(bench);
}

/// A ring with what a text of the work may hold: lines, one of them empty,
/// marks a shell would read, and letters that are more than one byte.
fn ring(title: &str) -> Ring {
    let text = "widget-12: Keep the \"old\" API?\n1. keep it\n2. größer machen ✓\n\n\
                maykr answer widget-12 --option 'it'\\''s $HOME, `or` not'\n";
    Ring {
        title: title.to_owned(),
        text: text.to_owned(),
    }
}

fn a_ring_arrives_with_its_title_and_text(bench: &mut dyn BellBench) {
    assert!(!bench.bell().channel().is_empty());
    assert_eq!(bench.arrived(), []);
    let (first, again) = (ring("A decision waits"), ring("It still waits"));
    bench.bell().ring(&first).unwrap();
    assert_eq!(bench.arrived(), std::slice::from_ref(&first));
    // Every ring arrives, one that says the same as the last one too.
    bench.bell().ring(&again).unwrap();
    bench.bell().ring(&again).unwrap();
    assert_eq!(bench.arrived(), [first, again.clone(), again]);
}

fn a_refused_ring_is_told_apart_from_a_channel_that_does_not_answer(bench: &mut dyn BellBench) {
    let ring = ring("A decision waits");
    bench.refuse();
    let refused = bench.bell().ring(&ring).unwrap_err();
    assert!(matches!(refused, BellError::Refused { .. }), "{refused:?}");
    bench.cut_off();
    let silent = bench.bell().ring(&ring).unwrap_err();
    assert!(
        matches!(silent, BellError::Unreachable { .. }),
        "{silent:?}"
    );
    assert_eq!(bench.arrived(), []);
    // Both are written into a log: neither repeats what was to be said.
    for error in [refused, silent] {
        let said = error.to_string();
        for part in ["widget-12", "API", &ring.title] {
            assert!(!said.contains(part), "{said}");
        }
    }
}
