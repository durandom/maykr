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

use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use maykr_core::HarnessConfig;
use maykr_core::harness_config::{
    Applied, Differs, Drift, Host, Key, Layers, Profile, Rendered, Setting, Trusted, Value,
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

    /// What the instruction file of the host holds.
    fn instructions(&self, host: &Host) -> Option<String>;

    /// A hand writes the instruction file of the host.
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

    /// Whether the harness asks somebody about a directory before it works
    /// there. One that asks nobody has nothing to trust.
    fn asks_for_trust(&self) -> bool {
        true
    }

    /// Whether the daemon writes settings of the harness on a host. Those
    /// of a harness that is given a directory of its own for each Session
    /// stay the user's, and only the instruction file is the daemon's.
    fn owns_settings(&self) -> bool {
        true
    }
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
    a_key_of_another_owner_is_left_and_is_no_drift,
    a_held_key_still_reaches_a_session,
    without_the_table_of_held_keys_no_settings_are_written_and_the_answer_names_them,
    a_harness_whose_settings_stay_the_users_writes_none_and_names_none,
    drift_names_every_write,
    the_instructions_of_a_host_are_the_daemons_whole,
    the_instruction_file_of_a_host_is_the_declared_text_and_names_nothing_of_ours,
    a_host_without_declared_instructions_keeps_its_own,
    the_text_of_a_host_reaches_no_session,
    the_instructions_of_a_session_reach_no_host,
    settings_the_harness_would_not_read_are_left_as_they_are,
    a_directory_is_trusted_once_and_the_rest_of_the_host_stays,
    a_harness_that_asks_for_no_trust_says_so_twice_and_leaves_the_host,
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

/// The standing instructions of a Session.
const STANDING: &str = "Contract instruction: write English.\n";

/// The declared text of the instruction file of a host.
const DECLARED: &str = "Rules of this host: be brief.\nAsk before you delete.\n";

/// What the user wrote into that file.
const THEIRS: &str = "Write as you like.\n";

fn marker() -> Value {
    Value::String(MARKER.to_owned())
}

/// A host whose settings are the daemon's to write. `None`: those of this
/// harness stay the user's, and one case is about that.
fn host_with_settings(bench: &mut dyn ConfigBench) -> Option<Host> {
    bench.owns_settings().then(|| bench.host())
}

/// A profile that declares the bench's keys, one of each kind and a
/// second managed one, and says that nobody else writes on a host.
fn profile(keys: &Keys) -> Profile {
    declared(Profile::parse("[held]\n").expect("a profile"), keys)
}

/// The bench's keys, declared in a profile.
fn declared(mut profile: Profile, keys: &Keys) -> Profile {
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

/// A directory of a host and everything that lies in it: which file each
/// is, since when, and its bytes as a text. One that was put in place of
/// another is another, whatever it holds. A directory of a host in memory
/// is not there, and nothing lies in it.
fn on_disk(dir: &Path) -> BTreeMap<PathBuf, String> {
    let mut all = BTreeMap::new();
    let mut left = vec![dir.to_owned()];
    while let Some(path) = left.pop() {
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            let below = std::fs::read_dir(&path).expect("what lies there");
            left.extend(below.map(|entry| entry.expect("what lies there").path()));
        }
        let held = std::fs::read(&path).unwrap_or_default();
        let which = (meta.ino(), meta.mode(), meta.mtime(), meta.mtime_nsec());
        all.insert(path, format!("{which:?} {}", held.escape_ascii()));
    }
    all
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
    let keys = bench.keys();
    let plain = profile(&keys);
    let host = bench.host();
    // In the global layer, the one that counts for a host.
    let tiers =
        "[held]\n[tiers]\nflagship = \"large\"\nbalanced = \"medium\"\nbudget = \"small\"\n";
    let with = declared(Profile::parse(tiers).expect("a table of models"), &keys);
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
    let Some(host) = host_with_settings(bench) else {
        return;
    };
    let keys = bench.keys();

    let found = drift(bench, &profile(&keys), &host);

    assert_eq!(of(&found, &keys.managed.0), Some(&Differs::Missing));
    assert_eq!(of(&found, &keys.also_managed.0), Some(&Differs::Missing));
    // So does a default that will be set. A secret is not looked at.
    assert_eq!(of(&found, &keys.fleeting.0), Some(&Differs::Missing));
    assert_eq!(of(&found, &keys.secret), None);
    assert_eq!(bench.found(&host, &keys.managed.0), None);
    assert_eq!(bench.found(&host, &keys.fleeting.0), None);
}

fn apply_puts_the_host_right_and_is_safe_to_repeat(bench: &mut dyn ConfigBench) {
    let Some(host) = host_with_settings(bench) else {
        return;
    };
    let keys = bench.keys();
    let profile = profile(&keys);
    bench.put_instructions(&host, THEIRS);

    let applied = apply(bench, &profile, &host);

    let (key, value, _) = &keys.managed;
    assert_eq!(bench.found(&host, key).as_ref(), Some(value));
    let (also, value) = &keys.also_managed;
    assert_eq!(bench.found(&host, also).as_ref(), Some(value));
    let mut set = [key.to_string(), also.to_string()];
    set.sort();
    assert_eq!(applied.set, set);
    assert!(!applied.written.is_empty());
    assert_eq!(applied.left, [""; 0]);
    // No text is declared: its file is the user's.
    assert_eq!(bench.instructions(&host).as_deref(), Some(THEIRS));
    assert_eq!(drift(bench, &profile, &host), []);
    // Asked again, nothing is left to do.
    assert!(apply(bench, &profile, &host).is_nothing());
}

fn a_change_by_hand_is_drift_and_is_put_right(bench: &mut dyn ConfigBench) {
    let Some(host) = host_with_settings(bench) else {
        return;
    };
    let keys = bench.keys();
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
    let Some(host) = host_with_settings(bench) else {
        return;
    };
    let keys = bench.keys();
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
    let Some(host) = host_with_settings(bench) else {
        return;
    };
    let keys = bench.keys();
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

fn a_key_of_another_owner_is_left_and_is_no_drift(bench: &mut dyn ConfigBench) {
    let Some(host) = host_with_settings(bench) else {
        return;
    };
    let keys = bench.keys();
    let mut profile = profile(&keys);
    let (managed, _, other) = &keys.managed;
    let (fleeting, undeclared) = (&keys.fleeting.0, &keys.undeclared.0);
    for key in [managed, fleeting, undeclared] {
        let held = profile.hold(key.clone(), "another tool");
        held.expect("nobody else holds it");
    }
    // Its owner wrote another value for the first, none for the second,
    // and the third, which nobody declared.
    bench.put(&host, managed, other);
    bench.put(&host, undeclared, &marker());

    let found = drift(bench, &profile, &host);
    let applied = apply(bench, &profile, &host);

    let ours = keys.also_managed.0.to_string();
    let named: Vec<&str> = found.iter().map(|one| &*one.key).collect();
    assert_eq!(named, [&*ours], "{found:?}");
    let expected = Applied {
        set: vec![ours],
        written: applied.written.clone(),
        ..Applied::default()
    };
    assert_eq!(applied, expected);
    assert_eq!(bench.found(&host, managed).as_ref(), Some(other));
    assert_eq!(bench.found(&host, fleeting), None);
    assert_eq!(bench.found(&host, undeclared), Some(marker()));
    assert_eq!(drift(bench, &profile, &host), []);
    assert!(apply(bench, &profile, &host).is_nothing());
}

fn a_held_key_still_reaches_a_session(bench: &mut dyn ConfigBench) {
    let keys = bench.keys();
    let mut ask = ask_in(bench.session_dir());
    ask.profile = profile(&keys);
    let without = bench.config().render(&ask).expect("it renders");
    let mut global = profile(&keys);
    for key in [&keys.managed.0, &keys.fleeting.0] {
        let held = global.hold(key.clone(), "another tool");
        held.expect("nobody else holds it");
    }
    let layers = Layers {
        global: global.clone(),
        ..Layers::default()
    };

    // As the layers give it to a Session, and as the global one has it.
    for profile in [layers.effective().expect("the layers fit"), global] {
        ask.profile = profile;
        let rendered = bench.config().render(&ask).expect("it renders");

        let (key, value, _) = &keys.managed;
        assert_eq!(bench.rendered(&rendered, key).as_ref(), Some(value));
        let (key, default, _) = &keys.fleeting;
        assert_eq!(bench.rendered(&rendered, key).as_ref(), Some(default));
        assert_eq!(rendered, without);
    }
}

fn without_the_table_of_held_keys_no_settings_are_written_and_the_answer_names_them(
    bench: &mut dyn ConfigBench,
) {
    let Some(host) = host_with_settings(bench) else {
        return;
    };
    let keys = bench.keys();
    let mut profile = declared(Profile::default(), &keys);
    profile.set_host_text(DECLARED);
    let ((managed, _, other), also) = (&keys.managed, &keys.also_managed.0);
    let fleeting = &keys.fleeting.0;
    bench.put(&host, managed, other);

    let applied = apply(bench, &profile, &host);

    for (key, there) in [(managed, Some(other)), (also, None), (fleeting, None)] {
        assert_eq!(bench.found(&host, key).as_ref(), there, "{key}");
    }
    // The instruction file has one owner, so its text is written.
    assert_eq!(bench.instructions(&host).as_deref(), Some(DECLARED));
    assert_eq!(applied.written.len(), 1, "{applied:?}");

    // Each time the answer names what was left, and so does a look.
    let mut left = [managed, also, fleeting].map(ToString::to_string).to_vec();
    left.sort();
    assert_eq!(applied.left, left);
    let again = apply(bench, &profile, &host);
    assert!(!again.is_nothing(), "the host is not as declared");
    let expected = Applied {
        left: left.clone(),
        ..Applied::default()
    };
    assert_eq!(again, expected);
    let found = drift(bench, &profile, &host);
    let mut named: Vec<&str> = found.iter().map(|one| &*one.key).collect();
    named.sort();
    assert_eq!(named, left);

    // Once a hand has made the host as it is declared, nothing is left.
    for (key, value) in [
        (managed, &keys.managed.1),
        (also, &keys.also_managed.1),
        (fleeting, &keys.fleeting.2),
    ] {
        bench.put(&host, key, value);
    }
    assert!(apply(bench, &profile, &host).is_nothing());
}

fn a_harness_whose_settings_stay_the_users_writes_none_and_names_none(bench: &mut dyn ConfigBench) {
    if bench.owns_settings() {
        // The cases about the settings of a host are about such a harness.
        return;
    }
    let keys = bench.keys();
    let host = bench.host();
    let (key, _, other) = &keys.managed;
    bench.put(&host, key, other);
    bench.put(&host, &keys.undeclared.0, &marker());
    let before = on_disk(&host.home);

    // Who else writes there makes no difference.
    for profile in [profile(&keys), declared(Profile::default(), &keys)] {
        assert_eq!(drift(bench, &profile, &host), []);
        let applied = apply(bench, &profile, &host);
        assert!(applied.is_nothing(), "{applied:?}");
    }

    assert_eq!(on_disk(&host.home), before);
    assert_eq!(bench.found(&host, key).as_ref(), Some(other));
    assert_eq!(bench.found(&host, &keys.also_managed.0), None);
}

fn drift_names_every_write(bench: &mut dyn ConfigBench) {
    let keys = bench.keys();
    let host = bench.host();
    let mut profile = profile(&keys);
    profile.set_host_text(DECLARED);
    // One key has another value, two have none, and so has the text.
    bench.put(&host, &keys.managed.0, &keys.managed.2);
    bench.put_instructions(&host, THEIRS);

    let found = drift(bench, &profile, &host);
    let applied = apply(bench, &profile, &host);

    let files: BTreeSet<&PathBuf> = found.iter().map(|one| &one.file).collect();
    assert_eq!(files, applied.written.iter().collect(), "{found:?}");
    let mut named: Vec<&str> = found.iter().map(|one| &*one.key).collect();
    let keys = applied.set.iter().chain(&applied.defaulted);
    let mut written: Vec<&str> = keys.map(|key| &**key).collect();
    // The text is one thing with a name, like a key.
    written.push("instructions");
    named.sort();
    written.sort();
    assert_eq!(named, written);
    assert_eq!(named.len(), if bench.owns_settings() { 4 } else { 1 });
    assert_eq!(drift(bench, &profile, &host), []);
    assert!(apply(bench, &profile, &host).is_nothing());
}

fn the_instructions_of_a_host_are_the_daemons_whole(bench: &mut dyn ConfigBench) {
    let host = bench.host();
    let mut profile = Profile::default();
    profile.set_host_text(DECLARED);

    let found = drift(bench, &profile, &host);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].how, Differs::Missing);
    let applied = apply(bench, &profile, &host);
    assert_eq!(applied.written.len(), 1, "{applied:?}");
    assert_eq!(bench.instructions(&host).as_deref(), Some(DECLARED));

    // A hand edits the file: it is replaced whole.
    bench.put_instructions(&host, THEIRS);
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
    assert_eq!(bench.instructions(&host).as_deref(), Some(DECLARED));
    assert!(apply(bench, &profile, &host).is_nothing());
}

fn the_instruction_file_of_a_host_is_the_declared_text_and_names_nothing_of_ours(
    bench: &mut dyn ConfigBench,
) {
    let host = bench.host();
    // Line ends of another system, blanks at an end, no new line at the
    // last one, and nothing at all.
    let odd = format!("# {MARKER}\r\n\r\n  Write \u{fc}ber alles. \t\n\nAsk first");
    for text in [&*odd, "", DECLARED] {
        bench.put_instructions(&host, &format!("My own rules.\n{MARKER}\n"));
        let mut profile = Profile::default();
        profile.set_host_text(text);

        let found = drift(bench, &profile, &host);
        let applied = apply(bench, &profile, &host);

        // Byte for byte. So there is no head in it and no mark: one would
        // name a product of ours in a file that every session reads.
        assert_eq!(bench.instructions(&host).as_deref(), Some(text));
        assert_eq!(drift(bench, &profile, &host), []);
        // No report shows what the user wrote, before or now.
        assert_eq!(found.len(), 1, "{found:?}");
        let said = format!("{found:?}{applied:?}");
        assert!(!said.contains(MARKER), "{said}");
    }
}

fn a_host_without_declared_instructions_keeps_its_own(bench: &mut dyn ConfigBench) {
    let host = bench.host();
    bench.put_instructions(&host, THEIRS);

    assert_eq!(drift(bench, &Profile::default(), &host), []);
    assert!(apply(bench, &Profile::default(), &host).is_nothing());

    assert_eq!(bench.instructions(&host).as_deref(), Some(THEIRS));
}

fn the_text_of_a_host_reaches_no_session(bench: &mut dyn ConfigBench) {
    let mut ask = ask_in(bench.session_dir());
    ask.profile.instruct(STANDING);
    let without = bench.config().render(&ask).expect("it renders");
    assert_eq!(without.instructions, STANDING);
    let mut global = ask.profile.clone();
    global.set_host_text(MARKER);
    let layers = Layers {
        global: global.clone(),
        ..Layers::default()
    };

    // As the layers give it to a Session, and as the global one has it.
    for profile in [layers.effective().expect("the layers fit"), global] {
        ask.profile = profile;
        let rendered = bench.config().render(&ask).expect("it renders");
        assert_eq!(rendered, without);
    }
}

fn the_instructions_of_a_session_reach_no_host(bench: &mut dyn ConfigBench) {
    let host = bench.host();
    let mut profile = Profile::default();
    profile.instruct(STANDING);

    // Without a text for the host its file is the user's, there or not.
    assert_eq!(drift(bench, &profile, &host), []);
    assert!(apply(bench, &profile, &host).is_nothing());
    assert_eq!(bench.instructions(&host), None);
    bench.put_instructions(&host, THEIRS);
    assert_eq!(drift(bench, &profile, &host), []);
    assert!(apply(bench, &profile, &host).is_nothing());
    assert_eq!(bench.instructions(&host).as_deref(), Some(THEIRS));

    // With one, the file holds that alone.
    profile.set_host_text(DECLARED);
    apply(bench, &profile, &host);
    assert_eq!(bench.instructions(&host).as_deref(), Some(DECLARED));
}

fn settings_the_harness_would_not_read_are_left_as_they_are(bench: &mut dyn ConfigBench) {
    let Some(host) = host_with_settings(bench) else {
        return;
    };
    let keys = bench.keys();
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
    if !bench.asks_for_trust() {
        // The case below is about such a harness.
        return;
    }
    let keys = bench.keys();
    let host = bench.host();
    let profile = profile(&keys);
    apply(bench, &profile, &host);
    let key = &keys.managed.0;
    let before = bench.found(&host, key);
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
    assert_eq!(bench.found(&host, key), before);
}

fn a_harness_that_asks_for_no_trust_says_so_twice_and_leaves_the_host(bench: &mut dyn ConfigBench) {
    if bench.asks_for_trust() {
        // The case above is about such a harness: it never says so.
        return;
    }
    // A host its user has set up.
    let (key, value) = &bench.keys().undeclared;
    let (host, dir) = (bench.host(), bench.work_dir());
    bench.put(&host, key, value);
    bench.put_instructions(&host, THEIRS);
    let everything = || [&host.home, &dir].map(|dir| on_disk(dir));
    let (trusted, before) = (bench.trusted(&host, &dir), everything());

    // Never "already": nobody has trusted anything.
    for _ in 0..2 {
        assert_eq!(bench.config().trust(&host, &dir), Ok(Trusted::NotAsked));
        // Nor is anything written, where the bench does not look either.
        assert_eq!(everything(), before);
    }

    assert_eq!(bench.trusted(&host, &dir), trusted);
    assert_eq!(bench.found(&host, key).as_ref(), Some(value));
    assert_eq!(bench.instructions(&host).as_deref(), Some(THEIRS));
}

/// What the contract makes of a harness that asks nobody about a directory
/// or leaves the settings of a host alone, and of one that only says so.
#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use maykr_core::harness::Ask;
    use maykr_core::harness_config::ConfigError;

    use super::*;
    use crate::FakeHarnessBench;

    /// What becomes of a call of `trust`. It gets the fake behind.
    type Answer = Box<dyn Fn(&dyn HarnessConfig, &Host, &Path) -> Result<Trusted, ConfigError>>;

    /// Whose the settings of a host are.
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Settings {
        Ours,
        Theirs,
        /// It says that they are the user's, and writes them.
        SaidToBeTheirs,
    }

    /// The fake and its bench, but for the trust: this harness is said to
    /// ask nobody, and answers what the test wants.
    struct AsksNobody {
        fake: FakeHarnessBench,
        answer: Answer,
        settings: Settings,
        /// The home of its hosts, when that is a real directory.
        home: Option<PathBuf>,
    }

    fn asks_nobody(answer: Answer) -> AsksNobody {
        AsksNobody {
            fake: FakeHarnessBench::new(),
            answer,
            settings: Settings::Ours,
            home: None,
        }
    }

    impl AsksNobody {
        /// What it reads of a profile for a host.
        fn seen(&self, profile: &Profile) -> Profile {
            if self.settings != Settings::Theirs {
                return profile.clone();
            }
            let mut seen = Profile::default();
            if let Some(text) = profile.host_text() {
                seen.set_host_text(text);
            }
            seen
        }
    }

    impl HarnessConfig for AsksNobody {
        fn render(&self, ask: &Ask) -> Result<Rendered, ConfigError> {
            self.fake.config().render(ask)
        }

        fn drift(&self, profile: &Profile, host: &Host) -> Result<Vec<Drift>, ConfigError> {
            let mut drift = self.fake.config().drift(&self.seen(profile), host)?;
            drift.retain(|one| self.settings != Settings::Theirs || one.key == "instructions");
            Ok(drift)
        }

        fn apply(&self, profile: &Profile, host: &Host) -> Result<Applied, ConfigError> {
            self.fake.config().apply(&self.seen(profile), host)
        }

        fn trust(&self, host: &Host, dir: &Path) -> Result<Trusted, ConfigError> {
            (self.answer)(self.fake.config(), host, dir)
        }
    }

    impl ConfigBench for AsksNobody {
        fn config(&self) -> &dyn HarnessConfig {
            self
        }

        fn keys(&self) -> Keys {
            ConfigBench::keys(&self.fake)
        }

        fn host(&mut self) -> Host {
            match &self.home {
                Some(home) => Host { home: home.clone() },
                None => self.fake.host(),
            }
        }

        fn found(&self, host: &Host, key: &Key) -> Option<Value> {
            self.fake.found(host, key)
        }

        fn put(&mut self, host: &Host, key: &Key, value: &Value) {
            self.fake.put(host, key, value);
        }

        fn instructions(&self, host: &Host) -> Option<String> {
            self.fake.instructions(host)
        }

        fn put_instructions(&mut self, host: &Host, text: &str) {
            self.fake.put_instructions(host, text);
        }

        fn break_settings(&mut self, host: &Host) {
            self.fake.break_settings(host);
        }

        fn session_dir(&mut self) -> PathBuf {
            ConfigBench::session_dir(&mut self.fake)
        }

        fn rendered(&self, rendered: &Rendered, key: &Key) -> Option<Value> {
            self.fake.rendered(rendered, key)
        }

        fn work_dir(&mut self) -> PathBuf {
            match &self.home {
                Some(home) => home.with_extension("work"),
                None => self.fake.work_dir(),
            }
        }

        fn trusted(&self, host: &Host, dir: &Path) -> bool {
            self.fake.trusted(host, dir)
        }

        fn asks_for_trust(&self) -> bool {
            false
        }

        fn owns_settings(&self) -> bool {
            self.settings == Settings::Ours
        }
    }

    /// Whether a case of the contract finds something wrong with the
    /// harness.
    fn caught_by(case: &str, mut bench: AsksNobody) -> bool {
        catch_unwind(AssertUnwindSafe(|| run_case(case, &mut bench))).is_err()
    }

    fn caught(bench: AsksNobody) -> bool {
        let case = "a_harness_that_asks_for_no_trust_says_so_twice_and_leaves_the_host";
        caught_by(case, bench)
    }

    #[test]
    fn a_harness_that_asks_nobody_or_owns_no_settings_passes_every_case() {
        for (name, _) in CASES {
            for settings in [Settings::Ours, Settings::Theirs] {
                let mut bench = asks_nobody(Box::new(|_, _, _| Ok(Trusted::NotAsked)));
                bench.settings = settings;
                run_case(name, &mut bench);
            }
        }
    }

    #[test]
    fn a_harness_that_only_says_the_settings_are_the_users_is_caught() {
        let case = "a_harness_whose_settings_stay_the_users_writes_none_and_names_none";
        for settings in [Settings::Theirs, Settings::SaidToBeTheirs] {
            let mut bench = asks_nobody(Box::new(|_, _, _| Ok(Trusted::NotAsked)));
            bench.settings = settings;
            let expected = settings == Settings::SaidToBeTheirs;
            assert_eq!(caught_by(case, bench), expected, "{settings:?}");
        }
    }

    /// Lays a profile over the host, as no `trust` may.
    fn lay(
        fake: &dyn HarnessConfig,
        host: &Host,
        change: fn(&mut Profile),
    ) -> Result<Trusted, ConfigError> {
        let mut profile = Profile::parse("[held]\n").expect("a profile");
        change(&mut profile);
        fake.apply(&profile, host)?;
        Ok(Trusted::NotAsked)
    }

    #[test]
    fn a_harness_that_only_says_it_asks_nobody_is_caught() {
        let asked = Cell::new(false);
        let wrong: [(&str, Answer); 5] = [
            (
                "it trusts the directory",
                Box::new(|fake, host, dir| fake.trust(host, dir)),
            ),
            (
                "it writes an entry and does not say so",
                Box::new(|fake, host, dir| fake.trust(host, dir).map(|_| Trusted::NotAsked)),
            ),
            (
                "it takes its own answer for trust the second time",
                Box::new(move |_, _, _| {
                    Ok(match asked.replace(true) {
                        false => Trusted::NotAsked,
                        true => Trusted::Already,
                    })
                }),
            ),
            (
                "it changes a setting",
                Box::new(|fake, host, _| {
                    lay(fake, host, |profile| {
                        let editor = Setting::Managed(Value::String("ed".to_owned()));
                        let key = "editor".parse().expect("a key");
                        profile.declare(key, editor).expect("the only one");
                    })
                }),
            ),
            (
                "it replaces the instructions",
                Box::new(|fake, host, _| lay(fake, host, |profile| profile.set_host_text("Ours."))),
            ),
        ];
        for (what, answer) in wrong {
            assert!(caught(asks_nobody(answer)), "{what}");
        }
    }

    #[test]
    fn what_it_leaves_on_the_host_is_caught_wherever_the_bench_looks() {
        use std::fs::{create_dir_all, remove_dir_all, rename, write};
        let home = std::env::temp_dir().join(format!("maykr-no-trust-{}", std::process::id()));
        let work = home.with_extension("work");
        type Act = fn(&Path, &Path) -> std::io::Result<()>;
        let does: [(&str, Act); 5] = [
            ("nothing", |_, _| Ok(())),
            ("leaves a lock", |home, _| {
                write(home.join("agent/settings.lock"), "")
            }),
            ("changes a file", |home, _| {
                write(home.join("agent/settings"), "ours")
            }),
            // What the program writes in between would be lost.
            ("puts what was there in place again", |home, _| {
                write(home.join("new"), "theirs")?;
                rename(home.join("new"), home.join("agent/settings"))
            }),
            ("marks the directory", |_, dir| {
                write(dir.join(".trusted"), "")
            }),
        ];
        for (what, act) in does {
            create_dir_all(home.join("agent")).expect("a home");
            create_dir_all(&work).expect("a directory to work in");
            write(home.join("agent/settings"), "theirs").expect("a file");
            let mut bench = asks_nobody(Box::new(move |_, host, dir| {
                act(&host.home, dir).expect("it can be done");
                Ok(Trusted::NotAsked)
            }));
            bench.home = Some(home.clone());
            let caught = caught(bench);
            remove_dir_all(&home).expect("the home goes");
            remove_dir_all(&work).expect("the directory goes");
            assert_eq!(caught, what != "nothing", "it {what}");
        }
    }
}
