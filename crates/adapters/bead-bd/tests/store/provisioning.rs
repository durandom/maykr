//! Creating and opening the store of a Project, and what `bd` leaves on
//! disk while it is used.

use maykr_bead_bd::{BdStore, StoreError, Tool};
use maykr_core::{Actor, BeadFilter, BeadStore, BeadUpdate, ProjectKey};

use crate::support::{
    Scratch, around, new_store_dir, program, project, skipped, t, task, tool, tree,
};

/// A daemon's home with one Project in it, and a home for the tool that
/// nothing else uses.
#[test]
#[ignore = "full check: needs the real bd"]
fn create_makes_the_store_of_a_project_and_is_safe_to_repeat() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let scratch = Scratch::new("create");
    let tool = Tool::new(program(), scratch.path().join("tool-home")).unwrap();
    let dir = scratch.path().join("projects/maykr/beads");

    let mut store = BdStore::create(&tool, &dir, &project()).unwrap();
    assert_eq!(store.list(&BeadFilter::default()), Ok(vec![]));
    assert_eq!(store.journal_head(), Ok(0));
    let id = task(&mut store, "The first bead");
    // The id starts with the key of the Project.
    assert!(id.as_str().starts_with("maykr-"), "{id}");

    // A second time there is nothing to create: the store is opened.
    let mut again = BdStore::create(&tool, &dir, &project()).unwrap();
    assert_eq!(again.show(&id).unwrap().title, "The first bead");
    assert_eq!(again.journal_head(), Ok(1));

    // The settings file says what the adapter's own calls say by
    // themselves, for a call that goes around the adapter.
    let settings = std::fs::read_to_string(dir.join("config.yaml")).unwrap();
    for line in [
        "events-journal: true",
        "events-journal-retain-days: 0",
        "events-journal-retain-rows: 0",
    ] {
        assert!(
            settings.lines().any(|held| held == line),
            "{line}: {settings}"
        );
    }

    // The tool wrote into its home and the store, and nowhere else.
    again.add_label(&Actor::Slayer, &id, "risky", t(1)).unwrap();
    again.close(&Actor::Daemon, &id, t(2)).unwrap();
    again.backup(&scratch.path().join("backup")).unwrap();
    assert_eq!(again.journal_head(), Ok(3));
    let top = tree(scratch.path(), 1);
    assert_eq!(top, ["backup", "projects", "tool-home"]);
    assert_eq!(
        tree(&scratch.path().join("projects"), 2),
        ["maykr", "maykr/beads", "maykr/beads.gate.lock"]
    );
    assert_eq!(tree(tool.home(), 1), [".dolt", "tmp"]);
}

#[test]
#[ignore = "full check: needs the real bd"]
fn open_refuses_a_place_without_a_store_and_creates_nothing_there() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let scratch = Scratch::new("open");
    let missing = scratch.path().join("projects/maykr/beads");
    let empty = scratch.path().join("empty");
    std::fs::create_dir_all(&empty).unwrap();

    for dir in [&missing, &empty] {
        let refused = BdStore::open(&tool(), dir);
        assert!(
            matches!(&refused, Err(StoreError::NoStore { dir: named }) if named == dir),
            "{refused:?}"
        );
    }
    assert_eq!(tree(scratch.path(), 3), ["empty"]);
}

#[test]
#[ignore = "full check: needs the real bd"]
fn a_store_directory_that_is_not_an_absolute_path_is_refused() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    for dir in ["", "beads", "./projects/maykr/beads"] {
        let dir = std::path::Path::new(dir);
        for refused in [
            BdStore::open(&tool(), dir),
            BdStore::create(&tool(), dir, &project()),
        ] {
            assert!(
                matches!(refused, Err(StoreError::NotAbsolute { .. })),
                "{dir:?}: {refused:?}"
            );
        }
    }
}

#[test]
#[ignore = "full check: needs the real bd"]
fn create_refuses_the_store_of_another_project() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (_scratch, dir) = new_store_dir("other");

    let other: ProjectKey = "racing".parse().unwrap();
    let refused = BdStore::create(&tool(), &dir, &other);

    assert!(
        matches!(&refused, Err(StoreError::OtherProject { found, wanted, .. })
            if found == "maykr" && *wanted == other),
        "{refused:?}"
    );
}

/// bd 1.4.2 names as a known problem that a call which misses the store's
/// settings creates a second database beside the first and writes there.
#[test]
#[ignore = "full check: needs the real bd"]
fn the_engine_of_a_store_holds_one_database_and_a_second_one_is_refused() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (_scratch, dir) = new_store_dir("one-database");
    let mut store = BdStore::open(&tool(), &dir).unwrap();
    let id = task(&mut store, "A bead");
    store.close(&Actor::Daemon, &id, t(1)).unwrap();
    around(&dir, "somebody", &["list", "--json"]);
    drop(store);

    let engine = dir.join("embeddeddolt");
    assert_eq!(tree(&engine, 1), [".lock", "maykr"]);
    BdStore::open(&tool(), &dir).unwrap();

    std::fs::create_dir(engine.join("beads")).unwrap();
    let refused = BdStore::open(&tool(), &dir);
    let Err(StoreError::Unreadable { reason, .. }) = &refused else {
        panic!("{refused:?}");
    };
    assert!(reason.contains(r#"["beads", "maykr"]"#), "{reason}");
}

/// bd 1.4.2 names as a known problem that the embedded engine can stop
/// committing what is written. The adapter does not read the history; this
/// only shows that the writes of a store's first life do reach it.
#[test]
#[ignore = "full check: needs the real bd"]
fn the_writes_of_the_adapter_reach_the_history_of_the_engine() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (_scratch, dir) = new_store_dir("history");
    let mut store = BdStore::open(&tool(), &dir).unwrap();
    let id = task(&mut store, "First title");
    for n in 1..=3 {
        let update = BeadUpdate::new().title(format!("Title {n}"));
        store.update(&Actor::Slayer, &id, update, t(n)).unwrap();
    }

    let history = around(&dir, "somebody", &["history", id.as_str(), "--json"]);
    let history: serde_json::Value = serde_json::from_str(&history).unwrap();
    let titles: Vec<&str> = history
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|commit| commit["Issue"]["title"].as_str())
        .collect();
    for title in ["First title", "Title 1", "Title 2", "Title 3"] {
        assert!(titles.contains(&title), "{title}: {titles:?}");
    }
    assert_eq!(titles[0], "Title 3", "the newest commit comes first");
}
