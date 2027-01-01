//! The contract of the Gate facade (`maykr_core::Gate`): what every gate must
//! do, the in-memory fake and a real adapter alike.
//!
//! Each case is one behaviour. `gate_contract!` turns every case into a test
//! of its own:
//!
//! ```text
//! maykr_testkit::gate_contract!(|| Box::new(MyBench::new()));
//! ```
//!
//! A gate observes what it cannot make happen: a head passes or fails. So
//! the cases run on a bench (`GateBench`) that has a head of each kind and
//! can let a run come to its end. The expression is called once per case and
//! must give a new bench without runs.

use maykr_core::{CommitId, Gate, GateError, GateRun, GateStarted, GateStatus};

/// What the contract needs besides the gate itself.
pub trait GateBench {
    fn gate(&mut self) -> &mut dyn Gate;

    /// A run whose head passes on its base.
    fn passing(&self) -> GateRun;

    /// A run of another bead whose head fails on its base.
    fn failing(&self) -> GateRun;

    /// A base none of these runs is on.
    fn other_base(&self) -> CommitId;

    /// A run whose head did not arrive: the gate finds it nowhere.
    fn missing(&self) -> GateRun;

    /// A run whose check cannot run: the gate finds no program for it.
    fn unrunnable(&self) -> GateRun;

    /// What `read_evidence` gives at the pointer of the failing run ends with
    /// this.
    fn last_words(&self) -> &'static str;

    /// From now on the gate has another configuration, with which every
    /// head passes or fails as before.
    fn reconfigure(&mut self);

    /// Lets a run that was started come to its end.
    fn finish(&mut self, run: &GateRun);

    /// From now on the gate cannot be reached.
    fn cut_off(&mut self);
}

/// Lists the cases once; see `bead_contract`.
macro_rules! cases {
    ($($name:ident),+ $(,)?) => {
        /// Every case of the contract, by name.
        pub const CASES: &[(&str, fn(&mut dyn GateBench))] = &[
            $((stringify!($name), $name)),+
        ];

        /// Expands to one test per case of the Gate contract. The argument
        /// is an expression that can be called without arguments and gives a
        /// new bench in a box.
        ///
        /// A mark in front of the expression goes on every case:
        /// `#[ignore = "..."]` keeps a contract that needs a real tool out of
        /// the everyday check. See `docs/build/fast.md`.
        #[macro_export]
        macro_rules! gate_contract {
            (#[$mark:meta] $make:expr) => {
                $(
                    #[test]
                    #[$mark]
                    fn $name() {
                        $crate::gate_contract::run_case(stringify!($name), &mut *($make)());
                    }
                )+
            };
            ($make:expr) => {
                $crate::gate_contract!(#[cfg(test)] $make);
            };
        }
    };
}

cases![
    a_run_never_started_is_unknown,
    start_starts_a_run_that_runs,
    start_of_the_same_run_again_does_nothing_and_says_it_exists,
    a_head_that_passes_is_green,
    a_head_that_fails_is_red_with_a_pointer_to_the_evidence,
    a_verdict_once_given_stays,
    a_run_that_is_over_is_not_started_again,
    a_verdict_is_for_its_head_on_its_base_and_for_no_other,
    the_same_head_on_another_base_is_a_run_of_its_own,
    a_verdict_counts_only_for_the_configuration_it_was_made_with,
    a_check_that_could_not_run_is_no_verdict_and_says_why,
    the_end_of_the_evidence_is_read_at_its_pointer_and_never_more_than_asked_for,
    a_head_that_did_not_arrive_is_named_and_starts_nothing,
    a_gate_that_cannot_be_reached_starts_nothing_and_knows_nothing,
];

/// Runs one case of the contract on a new bench. Panics when the gate
/// breaks the contract, and when there is no case of that name.
pub fn run_case(name: &str, bench: &mut dyn GateBench) {
    let Some((_, case)) = CASES.iter().find(|(case, _)| *case == name) else {
        panic!("the Gate contract has no case {name:?}");
    };
    case(bench);
}

// What the cases share.

/// Starts a run and expects it to be a new one.
fn started(bench: &mut dyn GateBench, run: &GateRun) {
    assert_eq!(bench.gate().start(run), Ok(GateStarted::New));
}

fn unknown(status: &GateStatus) -> bool {
    matches!(status, GateStatus::Unknown { .. })
}

fn red(status: &GateStatus) -> bool {
    matches!(status, GateStatus::Red { .. })
}

/// The run, on another base.
fn rebased(bench: &dyn GateBench, run: &GateRun) -> GateRun {
    GateRun {
        base: bench.other_base(),
        ..run.clone()
    }
}

// The cases.

fn a_run_never_started_is_unknown(bench: &mut dyn GateBench) {
    let run = bench.passing();
    let status = bench.gate().status(&run);
    assert!(unknown(&status), "{status:?}");
}

fn start_starts_a_run_that_runs(bench: &mut dyn GateBench) {
    let run = bench.passing();

    started(bench, &run);

    assert_eq!(bench.gate().status(&run), GateStatus::Running);
}

fn start_of_the_same_run_again_does_nothing_and_says_it_exists(bench: &mut dyn GateBench) {
    let run = bench.passing();
    started(bench, &run);

    for _ in 0..3 {
        assert_eq!(bench.gate().start(&run), Ok(GateStarted::AlreadyExists));
    }

    assert_eq!(bench.gate().status(&run), GateStatus::Running);
}

fn a_head_that_passes_is_green(bench: &mut dyn GateBench) {
    let run = bench.passing();
    started(bench, &run);

    bench.finish(&run);

    assert_eq!(bench.gate().status(&run), GateStatus::Green);
}

fn a_head_that_fails_is_red_with_a_pointer_to_the_evidence(bench: &mut dyn GateBench) {
    let run = bench.failing();
    started(bench, &run);

    bench.finish(&run);

    match bench.gate().status(&run) {
        GateStatus::Red { evidence } => assert!(!evidence.trim().is_empty()),
        other => panic!("the head fails, got: {other:?}"),
    }
}

fn a_verdict_once_given_stays(bench: &mut dyn GateBench) {
    let (passing, failing) = (bench.passing(), bench.failing());
    started(bench, &passing);
    started(bench, &failing);
    bench.finish(&passing);
    bench.finish(&failing);
    let first = bench.gate().status(&failing);

    for _ in 0..3 {
        assert_eq!(bench.gate().status(&passing), GateStatus::Green);
        assert_eq!(bench.gate().status(&failing), first);
    }
}

fn a_run_that_is_over_is_not_started_again(bench: &mut dyn GateBench) {
    let run = bench.failing();
    started(bench, &run);
    bench.finish(&run);

    assert_eq!(bench.gate().start(&run), Ok(GateStarted::AlreadyExists));

    let status = bench.gate().status(&run);
    assert!(red(&status), "the verdict stays, got: {status:?}");
}

fn a_verdict_is_for_its_head_on_its_base_and_for_no_other(bench: &mut dyn GateBench) {
    let (passing, failing) = (bench.passing(), bench.failing());
    started(bench, &passing);
    bench.finish(&passing);
    assert_eq!(bench.gate().status(&passing), GateStatus::Green);

    // Another base, another head, another bead: no verdict.
    let others = [
        rebased(bench, &passing),
        GateRun {
            head: failing.head.clone(),
            ..passing.clone()
        },
        GateRun {
            bead: failing.bead.clone(),
            ..passing.clone()
        },
        failing,
    ];
    for other in others {
        let status = bench.gate().status(&other);
        assert!(unknown(&status), "{other:?}: {status:?}");
    }
}

fn the_same_head_on_another_base_is_a_run_of_its_own(bench: &mut dyn GateBench) {
    let run = bench.passing();
    started(bench, &run);
    bench.finish(&run);

    let again = rebased(bench, &run);
    started(bench, &again);

    assert_eq!(bench.gate().status(&again), GateStatus::Running);
    assert_eq!(bench.gate().status(&run), GateStatus::Green);
}

fn a_verdict_counts_only_for_the_configuration_it_was_made_with(bench: &mut dyn GateBench) {
    let (passing, failing) = (bench.passing(), bench.failing());
    for run in [&passing, &failing] {
        started(bench, run);
        bench.finish(run);
    }

    bench.reconfigure();

    for run in [&passing, &failing] {
        let status = bench.gate().status(run);
        assert!(unknown(&status), "{run:?}: {status:?}");
        started(bench, run);
        bench.finish(run);
    }
    assert_eq!(bench.gate().status(&passing), GateStatus::Green);
    let status = bench.gate().status(&failing);
    assert!(red(&status), "{status:?}");
}

fn a_check_that_could_not_run_is_no_verdict_and_says_why(bench: &mut dyn GateBench) {
    let run = bench.unrunnable();
    started(bench, &run);
    bench.finish(&run);

    // Asked for again, the gate may try again. Until that is over the
    // answer stays: whoever asks sees one fault and not many.
    for _ in 0..3 {
        match bench.gate().status(&run) {
            GateStatus::NotRun { reason } => assert!(!reason.trim().is_empty()),
            other => panic!("the check could not run, got: {other:?}"),
        }
        let started = bench.gate().start(&run);
        assert!(started.is_ok(), "{started:?}");
    }
}

fn the_end_of_the_evidence_is_read_at_its_pointer_and_never_more_than_asked_for(
    bench: &mut dyn GateBench,
) {
    let run = bench.failing();
    started(bench, &run);
    bench.finish(&run);
    let GateStatus::Red { evidence } = bench.gate().status(&run) else {
        panic!("the head fails");
    };
    let end = bench.last_words();

    let whole = bench
        .gate()
        .read_evidence(&evidence, 100_000)
        .expect("evidence");
    assert!(whole.trim_end().ends_with(end), "{whole:?}");
    for most in [0, 1, end.len(), whole.len() - 1] {
        let cut = bench
            .gate()
            .read_evidence(&evidence, most)
            .expect("evidence");
        assert!(cut.len() <= most, "{most}: {cut:?}");
    }
    // What the gate did not point to is not read.
    for other in ["", "/etc/hosts", "no-such-evidence"] {
        assert_eq!(bench.gate().read_evidence(other, 100), None, "{other:?}");
    }
}

fn a_head_that_did_not_arrive_is_named_and_starts_nothing(bench: &mut dyn GateBench) {
    let run = bench.missing();

    // Its own answer, for it is not the fault of the gate. And it is not
    // remembered: the head may arrive.
    for _ in 0..2 {
        match bench.gate().start(&run) {
            Err(GateError::HeadMissing { reason }) => {
                assert!(reason.contains(run.head.as_str()), "{reason}");
            }
            other => panic!("the head is not there, got: {other:?}"),
        }
        let status = bench.gate().status(&run);
        assert!(unknown(&status), "{status:?}");
    }
}

fn a_gate_that_cannot_be_reached_starts_nothing_and_knows_nothing(bench: &mut dyn GateBench) {
    let (known, new) = (bench.passing(), bench.failing());
    started(bench, &known);
    bench.finish(&known);

    bench.cut_off();

    match bench.gate().start(&new) {
        Err(GateError::Unavailable { .. }) => {}
        other => panic!("the gate cannot be reached, got: {other:?}"),
    }
    // Not even a verdict it gave before: unknown, not "no run".
    for run in [known, new] {
        let status = bench.gate().status(&run);
        assert!(unknown(&status), "{run:?}: {status:?}");
    }
}
