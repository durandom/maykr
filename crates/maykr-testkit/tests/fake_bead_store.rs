//! The in-memory work store passes the contract of the Bead facade.

use maykr_core::{Actor, BeadKind, BeadStore, NewBead, OldBead, Timestamp};
use maykr_testkit::FakeBeadStore;

maykr_testkit::bead_store_contract!(|| Box::new(FakeBeadStore::new()));

/// The fake counts its ids up, and an old bead may have one of them.
#[test]
fn a_new_bead_never_gets_the_id_of_an_adopted_one() {
    let at = Timestamp::from_unix_millis(1_798_000_000_000);
    let mut store = FakeBeadStore::new();
    let old = |id: &str| OldBead::new(id.parse().unwrap(), BeadKind::Task, "Old");
    store.adopt(&[old("bead-3"), old("bead-4")], at).unwrap();
    for id in ["bead-5", "bead-6"] {
        let new = NewBead::new(BeadKind::Task, "New");
        assert_eq!(store.create(&Actor::Slayer, new, at).unwrap().as_str(), id);
    }
}
