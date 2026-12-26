//! The clean after an import. It is there for the room on the disk, and it
//! must cost nothing else: no bead, no link, no comment and no record of the
//! journal, however old the store is and whatever was done in it.

use std::fs;
use std::path::Path;
use std::time::Duration;

use maykr_bead_bd::BdStore;
use maykr_core::{
    Actor, BeadFilter, BeadId, BeadKind, BeadStore, BeadUpdate, Fact, NewBead, OldBead, OldComment,
    Timestamp,
};

use crate::adopt::stand_in_for;
use crate::support::{
    SENTINEL, Scratch, agent, all_changes, new_store_dir, project, seat, skipped, t, tool, tree,
};

/// `many` old beads with a text, two comments each and a link to the one
/// before. Every other one is closed.
fn many(prefix: &str, many: usize) -> Vec<OldBead> {
    let id = |n: usize| -> BeadId { format!("{prefix}-{n}").parse().expect("a bead id") };
    let said = |n: usize, k: u64| OldComment {
        at: t(k),
        text: format!("ada: The word number {k} on {n}."),
    };
    let bead = |n: usize| OldBead {
        closed: n.is_multiple_of(2),
        description: format!("What {n} is about. ").repeat(20),
        dependencies: n.checked_sub(1).map(id).into_iter().collect(),
        comments: vec![said(n, 1), said(n, 2)],
        ..OldBead::new(id(n), BeadKind::Task, format!("Old {n}"))
    };
    (0..many).map(bead).collect()
}

/// How many bytes lie below a directory.
fn size(dir: &Path) -> u64 {
    let files = tree(dir, 20).into_iter();
    let sizes = files.filter_map(|name| fs::metadata(dir.join(name)).ok());
    sizes
        .filter(|held| held.is_file())
        .map(|held| held.len())
        .sum()
}

/// Everything a daemon does to a store, many times over: each is a commit of
/// the engine's own.
fn live_in(store: &mut BdStore, rounds: u64) {
    let uac = agent("uac@maykr");
    let worker = agent(SENTINEL);
    let mut last: Option<BeadId> = None;
    for n in 0..rounds {
        let at = |k: u64| t(100 * n + k);
        let new = NewBead::new(BeadKind::Epic, format!("Epic {n}"));
        let epic = store.create(&Actor::Slayer, new, at(1)).unwrap();
        let new = NewBead::new(BeadKind::Task, "Below").parent(epic.clone());
        let bead = store.create(&uac, new, at(2)).unwrap();
        store
            .add_label(&Actor::Slayer, &epic, "steer:go", at(3))
            .unwrap();
        store.add_label(&uac, &bead, "risky", at(4)).unwrap();
        if let Some(last) = &last {
            store.add_dependency(&uac, &bead, last, at(5)).unwrap();
            store.add_dependency(&uac, last, &epic, at(5)).unwrap();
            store.remove_dependency(&uac, last, &epic, at(5)).unwrap();
        }
        let next = seat(SENTINEL);
        store.assign(&uac, &bead, &next, at(6)).unwrap();
        let update = BeadUpdate::new().set_metadata("head", format!("{n:040}"));
        store.update(&Actor::Daemon, &bead, update, at(6)).unwrap();
        let to = seat("uac@maykr");
        store
            .comment(&worker, &bead, Some(&to), "Seen.", at(7))
            .unwrap();
        let claim = store.claim(&worker, &bead, &seat(SENTINEL), at(900), at(8));
        let claim = claim.unwrap();
        store.renew(&worker, &bead, claim, at(950), at(9)).unwrap();
        store.release(&worker, &bead, claim, at(9)).unwrap();
        store
            .record_fact(&Actor::Daemon, &bead, Fact::TimerFired, at(10))
            .unwrap();
        store.remove_label(&uac, &bead, "risky", at(11)).unwrap();
        store.close(&Actor::Daemon, &bead, at(12)).unwrap();
        if n.is_multiple_of(3) {
            store.reopen(&Actor::Slayer, &bead, at(13)).unwrap();
        }
        last = Some(bead);
    }
}

#[test]
#[ignore = "full check: needs the real bd"]
fn a_store_that_was_worked_in_for_long_loses_nothing_by_the_clean() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (scratch, dir) = new_store_dir("long-history");
    let mut store = BdStore::open(&tool(), &dir).unwrap();
    // Closed three years ago: what the clean of the tool deletes when it is
    // not told to leave it.
    let long_ago = Timestamp::from_unix_millis(1_700_000_000_000);
    store.adopt(&many("ago", 20), long_ago).unwrap();
    live_in(&mut store, 12);
    let backup = scratch.path().join("backup");
    store.backup(&backup).unwrap();
    let beads = store.list(&BeadFilter::default()).unwrap();
    let changes = all_changes(&store);
    assert!(
        beads.len() == 44 && changes.len() > 250,
        "{}",
        changes.len()
    );
    let before = size(&dir);

    // One bead comes over, and the store is cleaned.
    let done = store.adopt(&many("new", 1), t(5000)).unwrap();
    assert_eq!((done.new.len(), done.not_cleaned), (1, None));

    assert!(size(&dir) < before, "{before} before, {} after", size(&dir));
    let mut store = BdStore::open(&tool(), &dir).unwrap();
    let held = store.list(&BeadFilter::default()).unwrap();
    assert_eq!((&held[..44], held.len()), (&beads[..], 45));
    let read = all_changes(&store);
    assert_eq!(read[..changes.len()], changes);
    assert!(
        read[changes.len()..]
            .iter()
            .all(|change| change.bead.as_str() == "new-0")
    );

    // It goes on as before: a write of every sort, and another clean.
    live_in(&mut store, 1);
    store.adopt(&many("next", 1), t(6000)).unwrap();
    let beads = store.list(&BeadFilter::default()).unwrap();
    let changes = all_changes(&store);

    // A backup made after it restores: a new one, and the one from before
    // the clean brought up to date.
    let fresh = scratch.path().join("fresh");
    store.backup(&fresh).unwrap();
    store.backup(&backup).unwrap();
    for (n, from) in [fresh, backup].iter().enumerate() {
        let to = scratch.path().join(format!("restored-{n}/beads"));
        let restored = BdStore::restore(&tool(), &to, &project(), from).unwrap();
        assert_eq!(restored.list(&BeadFilter::default()).unwrap(), beads);
        assert_eq!(all_changes(&restored), changes);
    }
}

/// The store in use is cleaned, and the copy of the rehearsal is not: it is
/// thrown away. Nothing new is no import, and so no clean.
#[test]
#[ignore = "full check: needs the real bd"]
fn only_the_store_in_use_is_cleaned_and_only_after_an_import() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (scratch, dir) = new_store_dir("cleaned-once");
    let (counting, log) = stand_in_for("gc", &scratch, "");
    let mut store = BdStore::open(&counting, &dir).unwrap();
    store.adopt(&many("shop", 200), t(1)).unwrap();
    let once = format!("{}\n", dir.display());
    assert_eq!(fs::read_to_string(&log).unwrap(), once);
    let done = store.adopt(&many("shop", 200), t(2)).unwrap();
    assert_eq!(done.there.len(), 200);
    assert_eq!(fs::read_to_string(&log).unwrap(), once);
    // What an import of so many leaves is a multiple of this.
    assert!(size(&dir) < 5_000_000, "{} bytes", size(&dir));
}

#[test]
#[ignore = "full check: needs the real bd"]
fn a_clean_that_fails_is_named_and_the_beads_are_there() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (scratch, dir) = new_store_dir("not-cleaned");
    let (dirty, _) = stand_in_for("gc", &scratch, "echo 'Error: the disk is full' >&2\nexit 1");
    let mut store = BdStore::open(&dirty, &dir).unwrap();

    let done = store.adopt(&many("shop", 5), t(1)).unwrap();

    assert_eq!(done.new.len(), 5);
    let why = done.not_cleaned.expect("a reason");
    assert!(why.ends_with("gc exited with 1: the disk is full"), "{why}");
    let mut store = BdStore::open(&tool(), &dir).unwrap();
    assert_eq!(store.list(&BeadFilter::default()).unwrap().len(), 5);
    // The next import that works cleans for both.
    let done = store.adopt(&many("more", 1), t(2)).unwrap();
    assert_eq!(done.not_cleaned, None);
}

/// A clean that does not come back is given up like every call of the tool,
/// and one that is killed has taken nothing away.
#[test]
#[ignore = "full check: needs the real bd"]
fn a_clean_that_hangs_is_given_up_and_the_beads_are_there() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (scratch, dir) = new_store_dir("clean-hangs");
    let (hangs, _) = stand_in_for("gc", &scratch, "exec sleep 600");
    let mut store = BdStore::open(&hangs.patience(Duration::from_secs(15)), &dir).unwrap();

    let done = store.adopt(&many("shop", 5), t(1)).unwrap();

    assert_eq!(done.new.len(), 5);
    let why = done.not_cleaned.expect("a reason");
    assert!(why.ends_with("gc gave no answer within 15s"), "{why}");
    let store = BdStore::open(&tool(), &dir).unwrap();
    assert_eq!(store.list(&BeadFilter::default()).unwrap().len(), 5);
}

/// Lines for a stand-in that have an import of an earlier daemon bring one
/// more bead, once. The tool runs on when the daemon that started it dies.
fn an_earlier_import_brings(id: &str, scratch: &Scratch, dir: &Path) -> String {
    let row = serde_json::json!({
        "_type": "issue", "id": id, "title": "Old", "issue_type": "task", "status": "open",
        "metadata": { "data": { "adopted": "task" } },
    });
    let once = scratch.path().join("once");
    format!(
        "if mkdir '{}' 2>/dev/null; then\necho '{row}' | BEADS_DIR='{}' BEADS_ACTOR='at=1 by=maykrd' \
         BD_EVENTS_JOURNAL=1 \"$real\" import - >/dev/null || exit 9\nfi",
        once.display(),
        dir.display()
    )
}

/// The daemon starts again while that import is still at it: a bead comes
/// between the look into the journal and the count.
#[test]
#[ignore = "full check: needs the real bd"]
fn a_store_an_earlier_import_still_writes_to_can_be_opened() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (scratch, dir) = new_store_dir("opened-meanwhile");
    let late = an_earlier_import_brings("shop-1", &scratch, &dir);
    let (tool, _) = stand_in_for("count", &scratch, &late);

    let store = BdStore::open(&tool, &dir).expect("the store");

    assert_eq!(store.list(&BeadFilter::default()).unwrap().len(), 1);
}

/// And the same adoption is asked for again before that import is done. What
/// it brings after the look must not be made a second time.
#[test]
#[ignore = "full check: needs the real bd"]
fn beads_an_earlier_import_brings_meanwhile_are_not_made_twice() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (scratch, dir) = new_store_dir("adopted-meanwhile");
    // The first import is the one on the copy.
    let late = an_earlier_import_brings("shop-1", &scratch, &dir);
    let (tool, _) = stand_in_for("import", &scratch, &late);
    let mut store = BdStore::open(&tool, &dir).unwrap();
    let beads = many("shop", 3);

    let error = store.adopt(&beads, t(1)).unwrap_err().to_string();

    let said = "no old bead was written: the store changed meanwhile, as an import does that a \
                daemon before this one began; the same adoption again brings the rest";
    assert!(error.contains(said), "{error}");
    let done = store.adopt(&beads, t(2)).unwrap();
    assert_eq!((done.new.len(), done.there.len()), (2, 1));
    let store = BdStore::open(&tool, &dir).unwrap();
    assert_eq!(store.list(&BeadFilter::default()).unwrap().len(), 3);
}
