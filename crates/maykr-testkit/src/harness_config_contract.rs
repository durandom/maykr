//! The contract of the managed configuration of a harness
//! (`maykr_core::HarnessConfig`): what every adapter does with a declared
//! profile, the in-memory fake and a real adapter alike.
//!
//! ```text
//! maykr_testkit::harness_config_contract!(|| Box::new(MyBench::new()));
//! ```
//!
//! The cases run on a bench (`ConfigBench`) that has hosts of its own:
//! homes with the harness set up and nothing configured, never the home
//! of the account that runs the tests. Through the bench a case plays the
//! hand that changes a setting behind the daemon's back.

use std::path::{Path, PathBuf};

use maykr_core::HarnessConfig;
use maykr_core::harness_config::{
    Applied, Differs, Drift, Host, Key, Profile, Rendered, Setting, Trusted, Value,
};

use crate::harness_contract::ask_in;

/// Keys of the harness on the bench that a case can declare, each with
/// values the harness takes.
#[derive(Debug, Clone)]
pub struct Keys {
    /// A key, a value for it, and another value: one the harness does
    /// not have by itself.
    pub managed: (Key, Value, Value),
    /// A second key that touches none of the others.
    pub also_managed: (Key, Value),
    /// A key, its default, and what a hand chose instead.
    pub fleeting: (Key, Value, Value),
    /// A key that holds a login.
    pub secret: Key,
    /// A key no case declares, with a value a hand left on the host.
    pub undeclared: (Key, Value),
}

/// What the contract needs besides the adapter itself.
pub trait ConfigBench {
    fn config(&self) -> &dyn HarnessConfig;

    fn keys(&self) -> Keys;

    /// A host of its own: the harness is set up there and nothing is
    /// configured.
    fn host(&mut self) -> Host;

    /// What the host has under a key, as a hand that looks finds it.
    fn found(&self, host: &Host, key: &Key) -> Option<Value>;

    /// A hand writes a key on the host, a secret too.
    fn put(&mut self, host: &Host, key: &Key, value: &Value);

    /// The standing instructions on the host.
    fn instructions(&self, host: &Host) -> Option<String>;

    /// A hand writes the standing instructions on the host.
    fn put_instructions(&mut self, host: &Host, text: &str);

    /// Makes the settings of the host something the harness would not
    /// read.
    fn break_settings(&mut self, host: &Host);

    /// A directory for one session, which is there and empty.
    fn session_dir(&mut self) -> PathBuf;

    /// What a rendered configuration says for a key.
    fn rendered(&self, rendered: &Rendered, key: &Key) -> Option<Value>;

    /// A directory a session could work in, which is there.
    fn work_dir(&mut self) -> PathBuf;

    /// Whether the harness of the host trusts the directory.
    fn trusted(&self, host: &Host, dir: &Path) -> bool;
}

/// Lists the cases once; see `bead_contract`.
macro_rules! cases {
    ($($name:ident),+ $(,)?) => {
        /// Every case of the contract, by name.
        pub const CASES: &[(&str, fn(&mut dyn ConfigBench))] = &[
            $((stringify!($name), $name)),+
        ];

        /// Expands to one test per case of the contract. The argument is
        /// an expression that can be called without arguments and gives a
        /// new bench in a box.
        #[macro_export]
        macro_rules! harness_config_contract {
            ($make:expr) => {
                $(
                    #[test]
                    fn $name() {
                        $crate::harness_config_contract::run_case(
                            stringify!($name),
                            &mut *($make)(),
                        );
                    }
                )+
            };
        }
    };
}

cases![
    a_managed_key_and_a_fleeting_default_are_rendered_and_a_secret_is_not,
    what_is_rendered_lies_in_the_session_directory_and_is_the_same_each_time,
    the_standing_instructions_are_rendered,
    the_models_of_the_tiers_reach_no_file_and_never_differ,
    a_fresh_host_lacks_every_managed_key_and_looking_writes_nothing,
    apply_puts_the_host_right_and_is_safe_to_repeat,
    a_change_by_hand_is_drift_and_is_put_right,
    a_fleeting_key_gets_its_default_once_and_is_left_alone,
    a_secret_is_never_written_and_never_shown,
    what_no_layer_declares_is_named_without_its_value_and_left_alone,
    the_instructions_of_a_host_are_the_daemons_whole,
    a_host_without_declared_instructions_keeps_its_own,
    settings_the_harness_would_not_read_are_left_as_they_are,
    a_directory_is_trusted_once_and_the_rest_of_the_host_stays,
];

/// Runs one case of the contract on a new bench. Panics when the adapter
/// breaks the contract, and when there is no case of that name.
pub fn run_case(name: &str, bench: &mut dyn ConfigBench) {
    let Some((_, case)) = CASES.iter().find(|(case, _)| *case == name) else {
        panic!("the contract of the harness configuration has no case {name:?}");
    };
    case(bench);
}

// What the cases share.

/// A value no adapter makes up: if it shows anywhere, a secret leaked.
pub const MARKER: &str = "contract-marker-not-a-real-login";

const STANDING: &str = "Contract instruction: write English.\n";

fn marker() -> Value {
    Value::String(MARKER.to_owned())
}

/// A profile that declares the bench's keys, one of each kind and a
/// second managed one.
fn profile(keys: &Keys) -> Profile {
    let mut profile = Profile::default();
    let mut declare = |key: &Key, setting| {
        profile
            .declare(key.clone(), setting)
            .expect("the keys of a bench do not touch");
    };
    declare(&keys.managed.0, Setting::Managed(keys.managed.1.clone()));
    declare(
        &keys.also_managed.0,
        Setting::Managed(keys.also_managed.1.clone()),
    );
    declare(&keys.fleeting.0, Setting::Fleeting(keys.fleeting.1.clone()));
    declare(&keys.secret, Setting::Secret);
    profile
}

fn drift(bench: &dyn ConfigBench, profile: &Profile, host: &Host) -> Vec<Drift> {
    let drift = bench.config().drift(profile, host);
    drift.unwrap_or_else(|error| panic!("the host cannot be looked at: {error}"))
}

fn apply(bench: &dyn ConfigBench, profile: &Profile, host: &Host) -> Applied {
    let applied = bench.config().apply(profile, host);
    applied.unwrap_or_else(|error| panic!("the host cannot be put right: {error}"))
}

/// The drift of one key, if there is one.
fn of<'d>(drift: &'d [Drift], key: &Key) -> Option<&'d Differs> {
    let key = key.to_string();
    drift.iter().find(|one| one.key == key).map(|one| &one.how)
}

// The cases.

fn a_managed_key_and_a_fleeting_default_are_rendered_and_a_secret_is_not(
    bench: &mut dyn ConfigBench,
) {
    let keys = bench.keys();
    let mut ask = ask_in(bench.session_dir());
    ask.profile = profile(&keys);

    let rendered = bench.config().render(&ask).expect("it renders");

    let (key, value, _) = &keys.managed;
    assert_eq!(bench.rendered(&rendered, key).as_ref(), Some(value));
    let (key, value) = &keys.also_managed;
    assert_eq!(bench.rendered(&rendered, key).as_ref(), Some(value));
    let (key, default, _) = &keys.fleeting;
    assert_eq!(bench.rendered(&rendered, key).as_ref(), Some(default));
    assert_eq!(bench.rendered(&rendered, &keys.secret), None);
}

fn what_is_rendered_lies_in_the_session_directory_and_is_the_same_each_time(
    bench: &mut dyn ConfigBench,
) {
    let keys = bench.keys();
    let mut ask = ask_in(bench.session_dir());
    ask.profile = profile(&keys);

    let rendered = bench.config().render(&ask).expect("it renders");

    for file in &rendered.files {
        assert!(
            file.path.starts_with(&ask.session_dir),
            "{}",
            file.path.display()
        );
    }
    assert_eq!(bench.config().render(&ask).as_ref(), Ok(&rendered));
}

fn the_standing_instructions_are_rendered(bench: &mut dyn ConfigBench) {
    let mut ask = ask_in(bench.session_dir());
    assert_eq!(
        bench
            .config()
            .render(&ask)
            .expect("it renders")
            .instructions,
        ""
    );
    ask.profile.instruct(STANDING);

    let rendered = bench.config().render(&ask).expect("it renders");

    assert_eq!(rendered.instructions, STANDING);
}

fn the_models_of_the_tiers_reach_no_file_and_never_differ(bench: &mut dyn ConfigBench) {
    let plain = profile(&bench.keys());
    let host = bench.host();
    let tiers = "[tiers]\nflagship = \"large\"\nbalanced = \"medium\"\nbudget = \"small\"\n";
    let tiers = Profile::parse(tiers).expect("a table of models");
    let with = tiers.over(&plain).expect("a tier touches no key");
    let mut ask = ask_in(bench.session_dir());

    ask.profile = plain.clone();
    let rendered = bench.config().render(&ask).expect("it renders");
    ask.profile = with.clone();
    assert_eq!(bench.config().render(&ask).as_ref(), Ok(&rendered));

    assert_eq!(drift(bench, &with, &host), drift(bench, &plain, &host));
    apply(bench, &plain, &host);
    assert_eq!(drift(bench, &with, &host), []);
    assert!(apply(bench, &with, &host).is_nothing());
}

fn a_fresh_host_lacks_every_managed_key_and_looking_writes_nothing(bench: &mut dyn ConfigBench) {
    let keys = bench.keys();
    let host = bench.host();

    let found = drift(bench, &profile(&keys), &host);

    assert_eq!(of(&found, &keys.managed.0), Some(&Differs::Missing));
    assert_eq!(of(&found, &keys.also_managed.0), Some(&Differs::Missing));
    // A fleeting key never differs, and a secret is not looked at.
    assert_eq!(of(&found, &keys.fleeting.0), None);
    assert_eq!(of(&found, &keys.secret), None);
    assert_eq!(bench.found(&host, &keys.managed.0), None);
    assert_eq!(bench.found(&host, &keys.fleeting.0), None);
}

fn apply_puts_the_host_right_and_is_safe_to_repeat(bench: &mut dyn ConfigBench) {
    let keys = bench.keys();
    let host = bench.host();
    let profile = profile(&keys);

    let applied = apply(bench, &profile, &host);

    let (key, value, _) = &keys.managed;
    assert_eq!(bench.found(&host, key).as_ref(), Some(value));
    let (also, value) = &keys.also_managed;
    assert_eq!(bench.found(&host, also).as_ref(), Some(value));
    let mut set = [key.to_string(), also.to_string()];
    set.sort();
    assert_eq!(applied.set, set);
    assert!(!applied.written.is_empty());
    assert_eq!(drift(bench, &profile, &host), []);
    // Asked again, nothing is left to do.
    assert!(apply(bench, &profile, &host).is_nothing());
}

fn a_change_by_hand_is_drift_and_is_put_right(bench: &mut dyn ConfigBench) {
    let keys = bench.keys();
    let host = bench.host();
    let profile = profile(&keys);
    apply(bench, &profile, &host);
    let (key, value, other) = &keys.managed;

    bench.put(&host, key, other);

    let found = drift(bench, &profile, &host);
    let Some(Differs::Changed { .. }) = of(&found, key) else {
        panic!("a managed key that a hand changed is drift: {found:?}");
    };
    assert_eq!(found.len(), 1, "{found:?}");
    let applied = apply(bench, &profile, &host);
    assert_eq!(applied.set, [key.to_string()]);
    assert_eq!(bench.found(&host, key).as_ref(), Some(value));
    assert_eq!(drift(bench, &profile, &host), []);
}

fn a_fleeting_key_gets_its_default_once_and_is_left_alone(bench: &mut dyn ConfigBench) {
    let keys = bench.keys();
    let host = bench.host();
    let profile = profile(&keys);
    let (key, default, chosen) = &keys.fleeting;

    let applied = apply(bench, &profile, &host);
    assert_eq!(applied.defaulted, [key.to_string()]);
    assert_eq!(bench.found(&host, key).as_ref(), Some(default));

    // A hand chooses otherwise: that is no drift, and it stays.
    bench.put(&host, key, chosen);
    assert_eq!(drift(bench, &profile, &host), []);
    assert!(apply(bench, &profile, &host).is_nothing());
    assert_eq!(bench.found(&host, key).as_ref(), Some(chosen));
}

fn a_secret_is_never_written_and_never_shown(bench: &mut dyn ConfigBench) {
    let keys = bench.keys();
    let host = bench.host();
    let profile = profile(&keys);

    // Without one on the host, none is made up.
    apply(bench, &profile, &host);
    assert_eq!(bench.found(&host, &keys.secret), None);

    // With one there, it stays as it is and is in no answer.
    bench.put(&host, &keys.secret, &marker());
    let found = drift(bench, &profile, &host);
    let applied = apply(bench, &profile, &host);
    assert_eq!(found, []);
    assert!(applied.is_nothing(), "{applied:?}");
    assert_eq!(bench.found(&host, &keys.secret), Some(marker()));
    let mut ask = ask_in(bench.session_dir());
    ask.profile = profile;
    let rendered = bench.config().render(&ask).expect("it renders");
    let said = format!("{found:?}{applied:?}{rendered:?}");
    assert!(!said.contains(MARKER), "{said}");
}

fn what_no_layer_declares_is_named_without_its_value_and_left_alone(bench: &mut dyn ConfigBench) {
    let keys = bench.keys();
    let host = bench.host();
    let profile = profile(&keys);
    apply(bench, &profile, &host);
    let (key, _) = &keys.undeclared;

    // It may be a login nobody has declared yet.
    bench.put(&host, key, &marker());

    let found = drift(bench, &profile, &host);
    assert_eq!(of(&found, key), Some(&Differs::Undeclared), "{found:?}");
    assert!(!format!("{found:?}").contains(MARKER), "{found:?}");
    assert!(apply(bench, &profile, &host).is_nothing());
    assert_eq!(bench.found(&host, key), Some(marker()));
}

fn the_instructions_of_a_host_are_the_daemons_whole(bench: &mut dyn ConfigBench) {
    let host = bench.host();
    let mut profile = Profile::default();
    profile.instruct(STANDING);

    let found = drift(bench, &profile, &host);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].how, Differs::Missing);
    let applied = apply(bench, &profile, &host);
    assert_eq!(applied.written.len(), 1, "{applied:?}");
    assert_eq!(bench.instructions(&host).as_deref(), Some(STANDING));

    // A hand edits the file: it is replaced whole.
    bench.put_instructions(&host, "Write as you like.\n");
    let found = drift(bench, &profile, &host);
    assert!(
        matches!(
            found[..],
            [Drift {
                how: Differs::Changed { .. },
                ..
            }]
        ),
        "{found:?}"
    );
    apply(bench, &profile, &host);
    assert_eq!(bench.instructions(&host).as_deref(), Some(STANDING));
    assert!(apply(bench, &profile, &host).is_nothing());
}

fn a_host_without_declared_instructions_keeps_its_own(bench: &mut dyn ConfigBench) {
    let keys = bench.keys();
    let host = bench.host();
    bench.put_instructions(&host, "Write as you like.\n");

    apply(bench, &profile(&keys), &host);

    assert_eq!(
        bench.instructions(&host).as_deref(),
        Some("Write as you like.\n")
    );
}

fn settings_the_harness_would_not_read_are_left_as_they_are(bench: &mut dyn ConfigBench) {
    let keys = bench.keys();
    let host = bench.host();
    let profile = profile(&keys);
    bench.break_settings(&host);

    // Unknown stops: nothing is written over what cannot be read.
    assert!(bench.config().drift(&profile, &host).is_err());
    assert!(bench.config().apply(&profile, &host).is_err());
    assert!(
        bench.config().drift(&profile, &host).is_err(),
        "apply repaired nothing"
    );
}

fn a_directory_is_trusted_once_and_the_rest_of_the_host_stays(bench: &mut dyn ConfigBench) {
    let keys = bench.keys();
    let host = bench.host();
    let profile = profile(&keys);
    apply(bench, &profile, &host);
    let (dir, other) = (bench.work_dir(), bench.work_dir());
    assert!(!bench.trusted(&host, &dir));

    assert_eq!(bench.config().trust(&host, &dir), Ok(Trusted::New));

    assert!(bench.trusted(&host, &dir));
    assert!(
        !bench.trusted(&host, &other),
        "one directory, not every one"
    );
    assert_eq!(bench.config().trust(&host, &dir), Ok(Trusted::Already));
    // Nothing else of the host was touched.
    assert_eq!(drift(bench, &profile, &host), []);
    let (key, value, _) = &keys.managed;
    assert_eq!(bench.found(&host, key).as_ref(), Some(value));
}
