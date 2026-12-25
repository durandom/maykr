//! The contract of the Tool facade (`maykr_core::Tool`): what everything
//! that installs, checks and switches a tool must do, the in-memory fake
//! and a real one alike.
//!
//! Each case is one behaviour. `tool_contract!` turns every case into a
//! test of its own:
//!
//! ```text
//! maykr_testkit::tool_contract!(|| Box::new(MyBench::new()));
//! ```
//!
//! The cases run on a bench (`ToolBench`) that has versions of each kind
//! to install. The expression is called once per case and must give a new
//! bench with nothing on disk and nothing in use.
//!
//! A tool the daemon cannot install (a person does) cannot pass the cases
//! that install: it answers `NotPossible`, and has tests of its own.

use maykr_core::{Installed, Tool, ToolError, ToolVersion, Wanted};

/// What the contract needs besides the tool itself.
pub trait ToolBench {
    fn tool(&mut self) -> &mut dyn Tool;

    /// A version that can be installed and passes its check.
    fn good(&self) -> ToolVersion;

    /// A second such version.
    fn other(&self) -> ToolVersion;

    /// A version that can be installed and fails its check.
    fn bad(&self) -> ToolVersion;

    /// A version nobody offers.
    fn missing(&self) -> ToolVersion;

    /// From now on the place the tool lives in cannot be asked.
    fn cut_off(&mut self);
}

/// Lists the cases once; see `bead_contract`.
macro_rules! cases {
    ($($name:ident),+ $(,)?) => {
        /// Every case of the contract, by name.
        pub const CASES: &[(&str, fn(&mut dyn ToolBench))] = &[
            $((stringify!($name), $name)),+
        ];

        /// Expands to one test per case of the Tool contract. The argument
        /// is an expression that can be called without arguments and gives
        /// a new bench in a box.
        ///
        /// A second argument, `unless <expression>`, is for a tool that
        /// cannot be tried everywhere. The expression is called without
        /// arguments before each case; when it gives a reason, the case is
        /// not run and says so.
        ///
        /// A mark in front of the expression goes on every case:
        /// `#[ignore = "..."]` keeps a contract that needs a real tool out of
        /// the everyday check. See `docs/build/fast.md`.
        #[macro_export]
        macro_rules! tool_contract {
            (#[$mark:meta] $make:expr) => {
                $crate::tool_contract!(#[$mark] $make, unless || None::<String>);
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
                        $crate::tool_contract::run_case(stringify!($name), &mut *($make)());
                    }
                )+
            };
            ($make:expr) => {
                $crate::tool_contract!(#[cfg(test)] $make, unless || None::<String>);
            };
            ($make:expr, unless $skip:expr) => {
                $crate::tool_contract!(#[cfg(test)] $make, unless $skip);
            };
        }
    };
}

cases![
    nothing_is_in_use_before_a_version_was_activated,
    available_names_what_could_be_installed,
    install_puts_a_version_on_disk_and_takes_nothing_into_use,
    install_of_a_version_that_is_there_does_nothing_and_says_so,
    install_of_a_version_nobody_offers_fails_and_leaves_nothing,
    check_of_a_version_that_is_not_on_disk_is_refused,
    check_of_a_good_version_passes_and_names_its_cases,
    check_of_a_bad_version_fails_and_says_what_failed,
    check_takes_nothing_into_use,
    activate_takes_a_version_into_use,
    activate_of_a_version_that_is_not_on_disk_is_refused_and_changes_nothing,
    activate_of_a_second_version_keeps_the_one_before_on_disk,
    activate_of_the_version_in_use_changes_nothing,
    rollback_goes_back_to_the_version_before,
    rollback_leaves_the_version_it_left_on_disk,
    rollback_without_a_version_before_is_refused,
    install_of_a_further_version_changes_nothing_in_use,
    a_tool_that_cannot_be_asked_says_so_and_changes_nothing,
];

/// Runs one case of the contract on a new bench. Panics when the tool
/// breaks the contract, and when there is no case of that name.
pub fn run_case(name: &str, bench: &mut dyn ToolBench) {
    let Some((_, case)) = CASES.iter().find(|(case, _)| *case == name) else {
        panic!("the Tool contract has no case {name:?}");
    };
    case(bench);
}

// What the cases share.

/// Installs a version and expects it to be new on disk.
fn installed(bench: &mut dyn ToolBench, version: &ToolVersion) {
    let wanted = Wanted::Version(version.clone());
    assert_eq!(
        bench.tool().install(&wanted),
        Ok(Installed::New(version.clone()))
    );
}

/// Installs a version and takes it into use.
fn in_use(bench: &mut dyn ToolBench, version: &ToolVersion) {
    installed(bench, version);
    assert_eq!(bench.tool().activate(version), Ok(()));
}

fn now(bench: &mut dyn ToolBench) -> Option<ToolVersion> {
    bench.tool().installed().expect("the tool can be asked")
}

// The cases.

fn nothing_is_in_use_before_a_version_was_activated(bench: &mut dyn ToolBench) {
    assert_eq!(bench.tool().installed(), Ok(None));
}

fn available_names_what_could_be_installed(bench: &mut dyn ToolBench) {
    let wanted = bench.tool().available().expect("an offer");

    // Whatever is offered can be installed, and is then a version.
    match bench.tool().install(&wanted) {
        Ok(Installed::New(version)) => {
            if let Wanted::Version(offered) = wanted {
                assert_eq!(version, offered);
            }
        }
        other => panic!("what is offered can be installed, got: {other:?}"),
    }
}

fn install_puts_a_version_on_disk_and_takes_nothing_into_use(bench: &mut dyn ToolBench) {
    let good = bench.good();

    installed(bench, &good);

    assert_eq!(now(bench), None);
    // It is on disk: it can be checked.
    assert!(bench.tool().check(&good).is_ok());
}

fn install_of_a_version_that_is_there_does_nothing_and_says_so(bench: &mut dyn ToolBench) {
    let good = bench.good();
    in_use(bench, &good);

    for _ in 0..3 {
        let again = bench.tool().install(&Wanted::Version(good.clone()));
        assert_eq!(again, Ok(Installed::AlreadyThere(good.clone())));
    }

    assert_eq!(now(bench), Some(good));
}

fn install_of_a_version_nobody_offers_fails_and_leaves_nothing(bench: &mut dyn ToolBench) {
    let missing = bench.missing();

    let refused = bench.tool().install(&Wanted::Version(missing.clone()));

    assert!(
        matches!(refused, Err(ToolError::Failed { .. })),
        "{refused:?}"
    );
    assert_eq!(
        bench.tool().check(&missing),
        Err(ToolError::NotInstalled {
            version: missing.clone()
        })
    );
    assert_eq!(now(bench), None);
}

fn check_of_a_version_that_is_not_on_disk_is_refused(bench: &mut dyn ToolBench) {
    let good = bench.good();

    assert_eq!(
        bench.tool().check(&good),
        Err(ToolError::NotInstalled { version: good })
    );
}

fn check_of_a_good_version_passes_and_names_its_cases(bench: &mut dyn ToolBench) {
    let good = bench.good();
    installed(bench, &good);

    let report = bench.tool().check(&good).expect("a report");

    assert!(report.passed(), "{report:?}");
    assert!(!report.cases.is_empty());
    assert!(report.cases.iter().all(|case| !case.name.trim().is_empty()));
    assert_eq!(report.failures(), []);
}

fn check_of_a_bad_version_fails_and_says_what_failed(bench: &mut dyn ToolBench) {
    let bad = bench.bad();
    installed(bench, &bad);

    let report = bench.tool().check(&bad).expect("a report");

    assert!(!report.passed(), "{report:?}");
    let failures = report.failures();
    assert!(!failures.is_empty());
    for case in failures {
        let why = case.failure.unwrap_or_default();
        assert!(!why.trim().is_empty(), "{} says no reason", case.name);
    }
}

fn check_takes_nothing_into_use(bench: &mut dyn ToolBench) {
    let (good, other, bad) = (bench.good(), bench.other(), bench.bad());
    in_use(bench, &good);
    installed(bench, &other);
    installed(bench, &bad);

    for version in [&other, &bad, &good] {
        bench.tool().check(version).expect("a report");
        assert_eq!(now(bench), Some(good.clone()));
    }
}

fn activate_takes_a_version_into_use(bench: &mut dyn ToolBench) {
    let good = bench.good();
    installed(bench, &good);

    assert_eq!(bench.tool().activate(&good), Ok(()));

    assert_eq!(now(bench), Some(good));
}

fn activate_of_a_version_that_is_not_on_disk_is_refused_and_changes_nothing(
    bench: &mut dyn ToolBench,
) {
    let (good, other) = (bench.good(), bench.other());
    in_use(bench, &good);

    assert_eq!(
        bench.tool().activate(&other),
        Err(ToolError::NotInstalled {
            version: other.clone()
        })
    );

    assert_eq!(now(bench), Some(good));
    // And nothing became "the one before".
    assert_eq!(bench.tool().rollback(), Err(ToolError::NoPrevious));
}

fn activate_of_a_second_version_keeps_the_one_before_on_disk(bench: &mut dyn ToolBench) {
    let (good, other) = (bench.good(), bench.other());
    in_use(bench, &good);

    in_use(bench, &other);

    assert_eq!(now(bench), Some(other));
    let before = bench.tool().check(&good).expect("it is still on disk");
    assert!(before.passed(), "{before:?}");
    let again = bench.tool().install(&Wanted::Version(good.clone()));
    assert_eq!(again, Ok(Installed::AlreadyThere(good)));
}

fn activate_of_the_version_in_use_changes_nothing(bench: &mut dyn ToolBench) {
    let (good, other) = (bench.good(), bench.other());
    in_use(bench, &good);
    in_use(bench, &other);

    assert_eq!(bench.tool().activate(&other), Ok(()));

    assert_eq!(now(bench), Some(other));
    // The one to go back to is still the first, not the one in use.
    assert_eq!(bench.tool().rollback(), Ok(good));
}

fn rollback_goes_back_to_the_version_before(bench: &mut dyn ToolBench) {
    let (good, other) = (bench.good(), bench.other());
    in_use(bench, &good);
    in_use(bench, &other);

    assert_eq!(bench.tool().rollback(), Ok(good.clone()));

    assert_eq!(now(bench), Some(good));
}

fn rollback_leaves_the_version_it_left_on_disk(bench: &mut dyn ToolBench) {
    let (good, other) = (bench.good(), bench.other());
    in_use(bench, &good);
    in_use(bench, &other);
    bench.tool().rollback().expect("a version before");

    let left = bench.tool().check(&other).expect("it is still on disk");
    assert!(left.passed(), "{left:?}");

    // The two changed places: going back again is going forward.
    assert_eq!(bench.tool().rollback(), Ok(other.clone()));
    assert_eq!(now(bench), Some(other));
}

fn rollback_without_a_version_before_is_refused(bench: &mut dyn ToolBench) {
    assert_eq!(bench.tool().rollback(), Err(ToolError::NoPrevious));

    let good = bench.good();
    in_use(bench, &good);

    assert_eq!(bench.tool().rollback(), Err(ToolError::NoPrevious));
    assert_eq!(now(bench), Some(good));
}

fn install_of_a_further_version_changes_nothing_in_use(bench: &mut dyn ToolBench) {
    let (good, other, bad) = (bench.good(), bench.other(), bench.bad());
    in_use(bench, &good);

    installed(bench, &other);
    installed(bench, &bad);

    assert_eq!(now(bench), Some(good));
    assert_eq!(bench.tool().rollback(), Err(ToolError::NoPrevious));
}

fn a_tool_that_cannot_be_asked_says_so_and_changes_nothing(bench: &mut dyn ToolBench) {
    let (good, other) = (bench.good(), bench.other());
    in_use(bench, &good);
    installed(bench, &other);

    bench.cut_off();

    let unavailable = |error: &ToolError| matches!(error, ToolError::Unavailable { .. });
    let tool = bench.tool();
    assert!(tool.installed().is_err_and(|e| unavailable(&e)));
    assert!(tool.available().is_err_and(|e| unavailable(&e)));
    assert!(tool.check(&good).is_err_and(|e| unavailable(&e)));
    assert!(tool.activate(&other).is_err_and(|e| unavailable(&e)));
    assert!(tool.rollback().is_err_and(|e| unavailable(&e)));
    let wanted = Wanted::Version(other);
    assert!(tool.install(&wanted).is_err_and(|e| unavailable(&e)));
}
