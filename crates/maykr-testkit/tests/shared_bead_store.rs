//! The shared handle to the in-memory work store passes the contract of the
//! Bead facade, its clones are one store, and it fails a read when a test
//! says so.

use maykr_core::{Actor, BeadError, BeadKind, BeadStore, ChangeSeq, NewBead, Timestamp};
use maykr_testkit::{Crash, SharedBeadStore};

maykr_testkit::bead_store_contract!(|| Box::new(SharedBeadStore::new()));

const T0: Timestamp = Timestamp::from_unix_millis(1_798_000_000_000);

fn task(store: &mut SharedBeadStore, title: &str) -> maykr_core::BeadId {
    let new = NewBead::new(BeadKind::Task, title);
    store.create(&Actor::Slayer, new, T0).expect("create")
}

#[test]
fn the_store_outlives_the_handle_that_wrote_to_it() {
    let kept = SharedBeadStore::new();
    let mut given = kept.clone();
    let id = task(&mut given, "Task");
    drop(given);

    assert_eq!(kept.show(&id).unwrap().title, "Task");
    assert_eq!(kept.changes_since(ChangeSeq(0)).unwrap().len(), 1);
}

#[test]
fn a_crash_after_a_write_leaves_the_write_in_the_store() {
    let crash = Crash::new();
    let mut store = SharedBeadStore::new().crashing(&crash);
    let first = task(&mut store, "First");
    crash.after(1);

    let mut doomed = store.clone();
    let crashed = Crash::catch(move || {
        doomed
            .add_label(&Actor::Slayer, &first, "docs", T0)
            .unwrap();
        // Never reached: the caller died after the label was written.
        task(&mut doomed, "Second");
    });

    assert!(crashed.is_err());
    let beads = store.list(&Default::default()).unwrap();
    assert_eq!(beads.len(), 1);
    assert!(beads[0].labels.contains("docs"));
    assert_eq!(crash.effects(), 2, "the create and the label");
    // It came once: the store works on.
    task(&mut store, "Third");
}

#[test]
fn a_refused_write_is_no_side_effect() {
    let crash = Crash::new();
    let mut store = SharedBeadStore::new().crashing(&crash);
    let unknown = "no-such-bead".parse().unwrap();
    assert!(store.close(&Actor::Slayer, &unknown, T0).is_err());
    assert_eq!(crash.effects(), 0);
}

#[test]
fn a_store_that_was_made_unavailable_is_neither_read_nor_written() {
    let mut store = SharedBeadStore::new();
    let id = task(&mut store, "Task");
    store.clone().make_unavailable();

    let gone = |error| matches!(error, BeadError::Unavailable { .. });
    assert!(store.show(&id).is_err_and(gone));
    assert!(store.list(&Default::default()).is_err_and(gone));
    assert!(store.ready().is_err_and(gone));
    assert!(store.changes_since(ChangeSeq(0)).is_err_and(gone));
    assert!(store.close(&Actor::Slayer, &id, T0).is_err_and(gone));
}

#[test]
fn the_show_that_fails_is_the_one_named_and_only_that_one() {
    let mut store = SharedBeadStore::new();
    let id = task(&mut store, "Task");
    // Said to one handle, it holds for every one: they are one store.
    let other = store.clone();
    assert!(!other.will_fail_a_show());

    store.fail_on_show(2);

    assert_eq!(other.show(&id).unwrap().title, "Task");
    assert!(other.will_fail_a_show());
    let failed = other.show(&id).unwrap_err();
    assert!(matches!(failed, BeadError::Unavailable { .. }), "{failed}");
    assert!(!other.will_fail_a_show());
    // Nothing was lost, and the next one goes through.
    assert_eq!(store.show(&id).unwrap().title, "Task");
}
