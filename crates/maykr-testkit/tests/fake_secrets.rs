//! The secrets in memory pass the contract of the Secrets facade, and give
//! a test the handles a real store has no verbs for.

use std::collections::BTreeSet;

use maykr_core::{Asker, Declared, Secret, Secrets, Timestamp};
use maykr_testkit::{FakeSecrets, FakeSecretsBench};

maykr_testkit::secrets_contract!(|| Box::new(FakeSecretsBench::new()));

#[test]
fn a_clone_is_a_handle_to_the_same_secrets_and_shows_what_was_set() {
    let kept = FakeSecrets::new();
    let mut given = kept.clone();
    let declared = Declared {
        name: "catalog".parse().unwrap(),
        variable: "CATALOG".parse().unwrap(),
        purposes: BTreeSet::from(["catalog".parse().unwrap()]),
        arenas: BTreeSet::new(),
    };
    kept.declare(declared.clone());
    assert_eq!(kept.value(&declared.name), None);

    let now = Timestamp::from_unix_millis(1_000);
    given
        .set(&declared.name, &Secret::new("books"), now)
        .unwrap();

    assert_eq!(kept.value(&declared.name).as_deref(), Some("books"));
    assert!(!format!("{given:?}").contains("books"), "{given:?}");
    kept.make_unreadable(&declared.name);
    let purpose = "catalog".parse().unwrap();
    assert!(given.give(&purpose, &Asker::Slayer).is_err());
}
