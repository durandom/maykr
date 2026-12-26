//! A backup of a store, and a store made from it somewhere else.

use maykr_bead_bd::{BdStore, StoreError};
use maykr_core::{Actor, BeadFilter, BeadKind, BeadStore, BeadUpdate, Fact, NewBead};

use crate::support::{
    SENTINEL, Scratch, agent, all_changes, new_store, project, seat, skipped, t, task, tool, tree,
};

#[test]
#[ignore = "full check: needs the real bd"]
fn a_backup_restores_into_a_new_directory_with_every_bead_and_the_whole_journal() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut store = new_store();
    let slayer = Actor::Slayer;
    let epic = store
        .create(&slayer, NewBead::new(BeadKind::Epic, "Epic"), t(1))
        .unwrap();
    let new = NewBead::new(BeadKind::Task, "Task").parent(epic.clone());
    let id = store.create(&slayer, new, t(2)).unwrap();
    let other = task(&mut *store, "Other");
    let scratch = Scratch::new("backup");
    let backup = scratch.path().join("backup");
    store.backup(&backup).unwrap();

    // A second backup into the same directory brings it up to date.
    let update = BeadUpdate::new().set_metadata("head", "abc");
    store.update(&slayer, &id, update, t(3)).unwrap();
    store.add_label(&slayer, &id, "steer:go", t(4)).unwrap();
    store.add_dependency(&slayer, &id, &other, t(5)).unwrap();
    store
        .comment(
            &agent(SENTINEL),
            &id,
            Some(&seat("uac@maykr")),
            "Hello.",
            t(6),
        )
        .unwrap();
    let number = store
        .claim(&agent(SENTINEL), &id, &seat(SENTINEL), t(600), t(7))
        .unwrap();
    store
        .record_fact(&Actor::Daemon, &id, Fact::TimerFired, t(8))
        .unwrap();
    store.close(&slayer, &other, t(9)).unwrap();
    store.backup(&backup).unwrap();

    let dir = scratch.path().join("restored/beads");
    let mut restored = BdStore::restore(&tool(), &dir, &project(), &backup).unwrap();

    let beads = store.list(&BeadFilter::default()).unwrap();
    assert_eq!(beads.len(), 3);
    assert_eq!(restored.list(&BeadFilter::default()).unwrap(), beads);
    let changes = all_changes(&*store);
    assert_eq!(changes.len(), 10);
    assert_eq!(all_changes(&restored), changes);
    assert_eq!(restored.journal_head(), store.journal_head());
    assert_eq!(restored.ready().unwrap(), store.ready().unwrap());

    // The restored store goes on where the first one was: the journal
    // counts on, and the claim number is still the fence.
    let head = restored.journal_head().unwrap();
    restored
        .renew(&agent(SENTINEL), &id, number, t(1200), t(10))
        .unwrap();
    assert_eq!(restored.journal_head(), Ok(head + 1));
    assert_eq!(
        restored.show(&id).unwrap().owner.unwrap().lease_until,
        t(1200)
    );
    // The first store knows nothing of it.
    assert_eq!(store.journal_head(), Ok(head));
}

#[test]
#[ignore = "full check: needs the real bd"]
fn a_restore_refuses_a_place_where_something_is_and_a_backup_that_is_none() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let store = new_store();
    let scratch = Scratch::new("restore");
    let backup = scratch.path().join("backup");
    store.backup(&backup).unwrap();

    let taken = BdStore::restore(&tool(), store.dir(), &project(), &backup);
    assert!(
        matches!(&taken, Err(StoreError::Occupied { dir }) if dir == store.dir()),
        "{taken:?}"
    );

    let nothing = scratch.path().join("nothing");
    let dir = scratch.path().join("restored/beads");
    let refused = BdStore::restore(&tool(), &dir, &project(), &nothing);
    assert!(
        matches!(&refused, Err(StoreError::NoBackup { dir }) if *dir == nothing),
        "{refused:?}"
    );

    // A directory that holds no backup makes no store either: what the
    // restore began is taken away, so no empty store passes for the old one.
    std::fs::create_dir(&nothing).unwrap();
    let refused = BdStore::restore(&tool(), &dir, &project(), &nothing);
    assert!(
        matches!(refused, Err(StoreError::Tool { .. })),
        "{refused:?}"
    );
    let left: Vec<String> = tree(scratch.path(), 2)
        .into_iter()
        .filter(|path| !path.starts_with("backup/"))
        .collect();
    assert_eq!(left, ["backup", "nothing", "restored"]);
}
