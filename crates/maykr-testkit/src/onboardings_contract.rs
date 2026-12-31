//! The contract of the Onboardings facade (`maykr_core::Onboardings`): what
//! whoever keeps the records of the onboarding sessions must do.
//!
//! ```text
//! maykr_testkit::onboardings_contract!(|| Box::new(MyBench::new()));
//! ```

use std::path::PathBuf;

use maykr_core::harness::Choice;
use maykr_core::onboarding::{Onboarding, Onboardings, summon};
use maykr_core::{ProjectKey, Timestamp};

/// A place that keeps records, and a second hand on it.
pub trait OnboardingsBench {
    fn onboardings(&mut self) -> &mut dyn Onboardings;

    /// Another handle to the same records, as a daemon that started anew
    /// has it.
    fn again(&self) -> Box<dyn Onboardings>;
}

/// Lists the cases once; see `bead_contract`.
macro_rules! cases {
    ($($name:ident),+ $(,)?) => {
        /// Every case of the contract, by name.
        pub const CASES: &[(&str, fn(&mut dyn OnboardingsBench))] = &[
            $((stringify!($name), $name)),+
        ];

        /// Expands to one test per case of the Onboardings contract. The
        /// argument is an expression that can be called without arguments
        /// and gives a new bench in a box, with no record in it.
        #[macro_export]
        macro_rules! onboardings_contract {
            ($make:expr) => {
                $(
                    #[test]
                    fn $name() {
                        $crate::onboardings_contract::run_case(stringify!($name), &mut *($make)());
                    }
                )+
            };
        }
    };
}

cases![
    nothing_is_kept_before_something_is_put,
    what_is_put_is_listed_in_the_order_of_the_keys,
    a_record_of_the_same_key_is_replaced,
    a_removed_record_is_gone_and_removing_none_is_fine,
    a_later_handle_finds_what_an_earlier_one_put,
];

/// Runs one case by name.
pub fn run_case(name: &str, bench: &mut dyn OnboardingsBench) {
    let case = CASES.iter().find(|(known, _)| *known == name);
    let (_, case) = case.unwrap_or_else(|| panic!("no case is called {name}"));
    case(bench);
}

/// The record of a key, in a checkout that is called as the key.
pub fn record(key: &str) -> Onboarding {
    let key: ProjectKey = key.parse().expect("a key");
    Onboarding {
        arena: "near".parse().expect("an arena"),
        path: PathBuf::from(format!("/work/{key}")),
        remote: format!("git@forge.example:acme/{key}.git"),
        base: "main".to_owned(),
        old: Some(PathBuf::from(format!("/work/{key}/.bare"))),
        choice: Choice {
            interactive: true,
            harness: "agent".to_owned(),
            yolo: true,
        },
        id: summon(&key),
        since: Timestamp::from_unix_millis(1_000),
        gone_since: None,
        key,
    }
}

fn listed(onboardings: &dyn Onboardings) -> Vec<Onboarding> {
    onboardings.list().unwrap_or_else(|error| panic!("{error}"))
}

fn put(bench: &mut dyn OnboardingsBench, record: &Onboarding) {
    let put = bench.onboardings().put(record);
    put.unwrap_or_else(|error| panic!("{error}"));
}

fn nothing_is_kept_before_something_is_put(bench: &mut dyn OnboardingsBench) {
    assert_eq!(listed(bench.onboardings()), []);
}

fn what_is_put_is_listed_in_the_order_of_the_keys(bench: &mut dyn OnboardingsBench) {
    for key in ["widget", "gadget", "wd"] {
        put(bench, &record(key));
    }
    let kept = listed(bench.onboardings());
    assert_eq!(kept, [record("gadget"), record("wd"), record("widget")]);
}

fn a_record_of_the_same_key_is_replaced(bench: &mut dyn OnboardingsBench) {
    put(bench, &record("widget"));
    put(bench, &record("gadget"));
    let gone = Onboarding {
        gone_since: Some(Timestamp::from_unix_millis(5_000)),
        old: None,
        ..record("widget")
    };
    put(bench, &gone);
    assert_eq!(listed(bench.onboardings()), [record("gadget"), gone]);
}

fn a_removed_record_is_gone_and_removing_none_is_fine(bench: &mut dyn OnboardingsBench) {
    put(bench, &record("widget"));
    put(bench, &record("gadget"));
    let widget: ProjectKey = "widget".parse().expect("a key");

    assert_eq!(bench.onboardings().remove(&widget), Ok(()));
    assert_eq!(listed(bench.onboardings()), [record("gadget")]);
    // Twice is once, and so is a key that never had one.
    assert_eq!(bench.onboardings().remove(&widget), Ok(()));
    let never: ProjectKey = "never".parse().expect("a key");
    assert_eq!(bench.onboardings().remove(&never), Ok(()));
    assert_eq!(listed(bench.onboardings()), [record("gadget")]);
}

fn a_later_handle_finds_what_an_earlier_one_put(bench: &mut dyn OnboardingsBench) {
    put(bench, &record("widget"));
    let mut later = bench.again();
    assert_eq!(listed(&*later), [record("widget")]);
    // And the other way round.
    let gadget: ProjectKey = "widget".parse().expect("a key");
    assert_eq!(later.remove(&gadget), Ok(()));
    assert_eq!(listed(bench.onboardings()), []);
}
