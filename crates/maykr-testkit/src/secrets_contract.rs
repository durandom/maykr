//! The contract of the Secrets facade (`maykr_core::Secrets`): what every
//! store of secrets must do, the in-memory fake and a real one alike.
//!
//! ```text
//! maykr_testkit::secrets_contract!(|| Box::new(MyBench::new()));
//! ```
//!
//! What is declared is the Slayer's to say, not the store's. So the cases
//! run on a bench (`SecretsBench`) that declares a secret as the Slayer
//! would. The expression is called once per case and must give a new bench
//! that declares nothing.

use maykr_core::{
    Asker, Declared, Given, Purpose, Secret, SecretEntry, SecretName, SecretState, Secrets,
    SecretsError, Timestamp,
};

/// What the contract needs besides the store itself.
pub trait SecretsBench {
    fn secrets(&mut self) -> &mut dyn Secrets;

    /// From now on this secret is declared as it says here, beside the
    /// others or in place of one of the same name. The store knows of it,
    /// and has the values it had.
    fn declare(&mut self, secret: Declared);

    /// From now on the value of this secret cannot be read.
    fn spoil(&mut self, secret: &SecretName);
}

/// Lists the cases once; see `bead_contract`.
macro_rules! cases {
    ($($name:ident),+ $(,)?) => {
        /// Every case of the contract, by name.
        pub const CASES: &[(&str, fn(&mut dyn SecretsBench))] = &[
            $((stringify!($name), $name)),+
        ];

        /// Expands to one test per case of the Secrets contract. The
        /// argument is an expression that can be called without arguments
        /// and gives a new bench in a box.
        #[macro_export]
        macro_rules! secrets_contract {
            ($make:expr) => {
                $(
                    #[test]
                    fn $name() {
                        $crate::secrets_contract::run_case(stringify!($name), &mut *($make)());
                    }
                )+
            };
        }
    };
}

cases![
    a_purpose_gets_its_own_secrets_and_no_other,
    a_new_value_takes_the_place_of_the_old_one,
    while_one_secret_has_no_value_it_is_named_and_none_is_given,
    a_value_that_cannot_be_read_is_named_and_none_is_given,
    a_secret_for_another_arena_is_named_and_the_others_are_given,
    a_purpose_with_secrets_for_other_arenas_only_is_refused,
    a_secret_without_an_arena_is_for_the_slayer_alone,
    a_purpose_no_secret_is_declared_for_is_refused,
    a_name_that_is_not_declared_takes_no_value,
    the_list_says_what_whoever_asks_would_get_and_shows_no_value,
];

/// Runs one case of the contract on a new bench. Panics when the store
/// breaks the contract, and when there is no case of that name.
pub fn run_case(name: &str, bench: &mut dyn SecretsBench) {
    let Some((_, case)) = CASES.iter().find(|(case, _)| *case == name) else {
        panic!("the Secrets contract has no case {name:?}");
    };
    case(bench);
}

const NOW: Timestamp = Timestamp::from_unix_millis(1_798_000_000_000);
const LATER: Timestamp = Timestamp::from_unix_millis(1_798_000_060_000);

fn secret(name: &str) -> SecretName {
    name.parse().expect("the name of a secret")
}

fn purpose(name: &str) -> Purpose {
    name.parse().expect("a purpose")
}

/// A Session in one of the two Arenas of the cases.
fn session_in(arena: &str) -> Asker {
    Asker::Session {
        arena: arena.parse().expect("the name of an arena"),
    }
}

/// A secret whose variable is its name in capital letters.
fn declared(name: &str, purposes: &[&str], arenas: &[&str]) -> Declared {
    let variable = name.to_ascii_uppercase().replace('-', "_");
    Declared {
        name: secret(name),
        variable: variable.parse().expect("the name of a variable"),
        purposes: purposes.iter().map(|text| purpose(text)).collect(),
        arenas: arenas
            .iter()
            .map(|text| text.parse().expect("the name of an arena"))
            .collect(),
    }
}

/// Declares a secret and sets its value.
fn with_value(bench: &mut dyn SecretsBench, declared: Declared, value: &str) {
    let name = declared.name.clone();
    bench.declare(declared);
    set(bench, &name, value, NOW);
}

fn set(bench: &mut dyn SecretsBench, name: &SecretName, value: &str, now: Timestamp) {
    let value = Secret::new(value);
    let kept = bench.secrets().set(name, &value, now);
    assert_eq!(kept, Ok(()), "{name}");
}

/// The variables and their values, in the order of the names.
fn variables(given: &Given) -> Vec<(&str, &str)> {
    given
        .variables
        .iter()
        .map(|(name, value)| (name.as_str(), value.expose()))
        .collect()
}

fn a_purpose_gets_its_own_secrets_and_no_other(bench: &mut dyn SecretsBench) {
    let main = ["main"];
    with_value(bench, declared("catalog", &["catalog"], &main), "books");
    with_value(
        bench,
        declared("shared", &["catalog", "weather"], &main),
        "both",
    );
    with_value(bench, declared("weather", &["weather"], &main), "rain");

    let given = bench
        .secrets()
        .give(&purpose("catalog"), &session_in("main"))
        .expect("the secrets");

    assert_eq!(
        variables(&given),
        [("CATALOG", "books"), ("SHARED", "both")]
    );
    assert_eq!(given.elsewhere, []);
    assert!(!format!("{given:?}").contains("books"), "{given:?}");
}

fn a_new_value_takes_the_place_of_the_old_one(bench: &mut dyn SecretsBench) {
    with_value(bench, declared("catalog", &["catalog"], &[]), "the first");
    set(bench, &secret("catalog"), "the second", LATER);

    let given = bench
        .secrets()
        .give(&purpose("catalog"), &Asker::Slayer)
        .expect("the secrets");
    assert_eq!(variables(&given), [("CATALOG", "the second")]);
    let list = bench.secrets().list(&Asker::Slayer).expect("the list");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].set, Some(LATER));
}

fn while_one_secret_has_no_value_it_is_named_and_none_is_given(bench: &mut dyn SecretsBench) {
    with_value(bench, declared("account", &["catalog"], &["main"]), "me");
    bench.declare(declared("catalog", &["catalog"], &["main"]));

    for asker in [session_in("main"), Asker::Slayer] {
        let refused = bench.secrets().give(&purpose("catalog"), &asker);
        let secret = secret("catalog");
        assert_eq!(refused, Err(SecretsError::NoValue { secret }));
    }
}

fn a_value_that_cannot_be_read_is_named_and_none_is_given(bench: &mut dyn SecretsBench) {
    with_value(bench, declared("account", &["catalog"], &["main"]), "me");
    with_value(bench, declared("catalog", &["catalog"], &["main"]), "books");
    bench.spoil(&secret("catalog"));

    let refused = bench
        .secrets()
        .give(&purpose("catalog"), &session_in("main"));

    let Err(SecretsError::Unavailable { reason }) = refused else {
        panic!("given without the value that cannot be read: {refused:?}");
    };
    assert!(reason.contains("catalog"), "{reason}");
    assert!(!reason.contains("books"), "{reason}");
    // Set again it is whole again.
    set(bench, &secret("catalog"), "books", LATER);
    let given = bench
        .secrets()
        .give(&purpose("catalog"), &session_in("main"))
        .expect("the secrets");
    assert_eq!(variables(&given), [("ACCOUNT", "me"), ("CATALOG", "books")]);
}

fn a_secret_for_another_arena_is_named_and_the_others_are_given(bench: &mut dyn SecretsBench) {
    let both = ["main", "second"];
    with_value(bench, declared("catalog", &["catalog"], &both), "books");
    with_value(bench, declared("rare", &["catalog"], &["second"]), "rare");
    // One that is for another Arena holds nothing up here without a value.
    bench.declare(declared("unset", &["catalog"], &["second"]));

    let given = bench
        .secrets()
        .give(&purpose("catalog"), &session_in("main"))
        .expect("the secrets");

    assert_eq!(variables(&given), [("CATALOG", "books")]);
    assert_eq!(given.elsewhere, [secret("rare"), secret("unset")]);
    // In the Arena it is for it is due.
    let there = bench
        .secrets()
        .give(&purpose("catalog"), &session_in("second"));
    let secret = secret("unset");
    assert_eq!(there, Err(SecretsError::NoValue { secret }));
}

fn a_purpose_with_secrets_for_other_arenas_only_is_refused(bench: &mut dyn SecretsBench) {
    with_value(bench, declared("rare", &["catalog"], &["second"]), "rare");

    let refused = bench
        .secrets()
        .give(&purpose("catalog"), &session_in("main"));

    let refusal = SecretsError::NotForArena {
        purpose: purpose("catalog"),
        arena: "main".parse().expect("the name of an arena"),
    };
    assert_eq!(refused, Err(refusal));
}

fn a_secret_without_an_arena_is_for_the_slayer_alone(bench: &mut dyn SecretsBench) {
    with_value(bench, declared("catalog", &["catalog"], &[]), "books");

    let refused = bench
        .secrets()
        .give(&purpose("catalog"), &session_in("main"));
    assert!(
        matches!(refused, Err(SecretsError::NotForArena { .. })),
        "{refused:?}"
    );
    let given = bench
        .secrets()
        .give(&purpose("catalog"), &Asker::Slayer)
        .expect("the secrets");
    assert_eq!(variables(&given), [("CATALOG", "books")]);
}

fn a_purpose_no_secret_is_declared_for_is_refused(bench: &mut dyn SecretsBench) {
    with_value(bench, declared("catalog", &["catalog"], &["main"]), "books");

    for asker in [session_in("main"), Asker::Slayer] {
        let refused = bench.secrets().give(&purpose("weather"), &asker);
        let purpose = purpose("weather");
        assert_eq!(refused, Err(SecretsError::NoneFor { purpose }));
    }
}

fn a_name_that_is_not_declared_takes_no_value(bench: &mut dyn SecretsBench) {
    bench.declare(declared("catalog", &["catalog"], &[]));

    let value = Secret::new("a stray value");
    let refused = bench.secrets().set(&secret("katalog"), &value, NOW);

    let secret = secret("katalog");
    assert_eq!(refused, Err(SecretsError::NotDeclared { secret }));
    let list = bench.secrets().list(&Asker::Slayer).expect("the list");
    assert_eq!(list.len(), 1, "{list:?}");
}

fn the_list_says_what_whoever_asks_would_get_and_shows_no_value(bench: &mut dyn SecretsBench) {
    let here = declared("here", &["catalog"], &["main"]);
    let spoilt = declared("spoilt", &["catalog"], &["main"]);
    let there = declared("there", &["weather"], &["second"]);
    let unset = declared("unset", &["catalog"], &["main"]);
    with_value(bench, there.clone(), "shown to nobody");
    with_value(bench, here.clone(), "shown to nobody");
    with_value(bench, spoilt.clone(), "shown to nobody");
    bench.declare(unset.clone());
    bench.spoil(&spoilt.name);

    let states = |list: &[SecretEntry]| -> Vec<(Declared, SecretState)> {
        let state = |entry: &SecretEntry| (entry.declared.clone(), entry.state);
        list.iter().map(state).collect()
    };
    let list = bench.secrets().list(&session_in("main")).expect("the list");
    assert_eq!(
        states(&list),
        [
            (here.clone(), SecretState::Ok),
            (spoilt.clone(), SecretState::Unreadable),
            (there.clone(), SecretState::NotForArena),
            (unset.clone(), SecretState::NoValue),
        ]
    );
    assert_eq!((list[0].set, list[3].set), (Some(NOW), None));
    assert!(!format!("{list:?}").contains("nobody"), "{list:?}");
    // Each of them is due to the Slayer.
    let list = bench.secrets().list(&Asker::Slayer).expect("the list");
    let state: Vec<_> = list.iter().map(|entry| entry.state).collect();
    assert_eq!(
        state,
        [
            SecretState::Ok,
            SecretState::Unreadable,
            SecretState::Ok,
            SecretState::NoValue
        ]
    );
}
