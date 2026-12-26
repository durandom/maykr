//! What the adapter knows it has read from the journal of `bd`: nothing is
//! lost when a daemon dies, and a write that went around the adapter is
//! found.

use std::os::unix::fs::PermissionsExt;

use maykr_bead_bd::{BdStore, StoreError, Tool};
use maykr_core::{
    Actor, BeadError, BeadFilter, BeadId, BeadKind, BeadState, BeadStore, BeadUpdate, ChangeKind,
    ChangeSeq, Fact, NewBead,
};

use crate::support::{
    SENTINEL, Scratch, agent, all_changes, around, cursor, done_after, home, new_store,
    new_store_dir, program, reason, seat, skipped, t, task, tool,
};

/// One short life of two beads, every writing verb once.
fn life(store: &mut dyn BeadStore) -> BeadId {
    let sentinel = agent(SENTINEL);
    let epic = store
        .create(&Actor::Slayer, NewBead::new(BeadKind::Epic, "Epic"), t(1))
        .unwrap();
    let new = NewBead::new(BeadKind::Task, "Task")
        .description("Text")
        .parent(epic.clone());
    let id = store.create(&agent("pm@maykr"), new, t(2)).unwrap();
    let other = task(store, "Other");
    let update = BeadUpdate::new()
        .title("Renamed")
        .set_metadata("head", "abc");
    store.update(&agent("pm@maykr"), &id, update, t(3)).unwrap();
    store
        .add_label(&Actor::Slayer, &id, "steer:go", t(4))
        .unwrap();
    store
        .add_dependency(&Actor::Slayer, &id, &other, t(5))
        .unwrap();
    store
        .assign(&agent("uac@maykr"), &id, &seat(SENTINEL), t(6))
        .unwrap();
    let number = store
        .claim(&sentinel, &id, &seat(SENTINEL), t(600), t(7))
        .unwrap();
    store
        .comment(&sentinel, &id, Some(&seat("uac@maykr")), "Started.", t(8))
        .unwrap();
    store.renew(&sentinel, &id, number, t(1200), t(9)).unwrap();
    store
        .record_fact(&Actor::Daemon, &id, Fact::LeaseExpired, t(10))
        .unwrap();
    store.close(&Actor::Daemon, &other, t(11)).unwrap();
    store.reopen(&Actor::Slayer, &other, t(12)).unwrap();
    store
        .remove_label(&Actor::Slayer, &id, "steer:go", t(13))
        .unwrap();
    id
}

#[test]
#[ignore = "full check: needs the real bd"]
fn a_daemon_that_is_started_anew_reads_every_bead_and_change_from_the_journal() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut store = new_store();
    let id = life(&mut *store);
    let changes = all_changes(&*store);
    let beads = store.list(&BeadFilter::default()).unwrap();
    assert_eq!(changes.len(), 15, "{changes:#?}");
    assert_eq!(beads.len(), 3);

    let again = store.again();

    assert_eq!(all_changes(&again), changes);
    assert_eq!(again.list(&BeadFilter::default()).unwrap(), beads);
    assert_eq!(again.ready().unwrap(), store.ready().unwrap());
    let bead = again.show(&id).unwrap();
    assert_eq!(bead.state, BeadState::InProgress);
    assert_eq!(bead.owner.unwrap().lease_until, t(1200));
    assert_eq!(bead.comments.len(), 1);
    assert_eq!(bead.comments[0].to, Some(seat("uac@maykr")));
}

/// The adapter reads the journal only when it is asked something. A daemon
/// that dies right after a write has never read what it wrote.
#[test]
#[ignore = "full check: needs the real bd"]
fn a_crash_between_a_write_and_reading_the_journal_loses_nothing() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut store = new_store();
    let id = task(&mut *store, "Task");
    let before = cursor(&*store);
    let sentinel = agent(SENTINEL);
    // Three writes; after the last one the first daemon asks nothing more.
    store.add_label(&Actor::Slayer, &id, "risky", t(1)).unwrap();
    store.comment(&sentinel, &id, None, "On it.", t(2)).unwrap();
    let number = store
        .claim(&sentinel, &id, &seat(SENTINEL), t(600), t(3))
        .unwrap();

    let again = store.again();

    let changes = again.changes_since(before).unwrap();
    let done: Vec<&ChangeKind> = changes.iter().map(|change| &change.what).collect();
    assert_eq!(
        done,
        [
            &ChangeKind::LabelAdded {
                label: "risky".to_owned()
            },
            &ChangeKind::CommentAdded { to: None },
            &ChangeKind::Claimed {
                owner: seat(SENTINEL),
                claim: number,
                lease_until: t(600)
            },
        ]
    );
    assert_eq!(changes[2].actor, sentinel);
    assert_eq!(changes[2].at, t(3));
    let bead = again.show(&id).unwrap();
    assert_eq!(bead.owner.unwrap().claim, number);
    assert_eq!(bead.comments[0].seq, changes[1].seq);
}

/// A stand-in for `bd` that does what it is asked and is then killed
/// before it can say so, whenever it is asked to update an issue.
fn dies_after_an_update(scratch: &Scratch) -> Tool {
    let script = scratch.path().join("dies-after-an-update");
    let program = program();
    let text = format!(
        "#!/bin/sh\n\"{}\" \"$@\"\nstatus=$?\nif [ \"$1\" = update ]; then kill -9 $$; fi\nexit $status\n",
        program.display()
    );
    std::fs::write(&script, text).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    Tool::new(script, home()).unwrap()
}

#[test]
#[ignore = "full check: needs the real bd"]
fn a_write_whose_answer_never_came_is_found_and_not_made_twice() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let store = new_store();
    let scratch = Scratch::new("dies");
    let mut dying = BdStore::open(&dies_after_an_update(&scratch), store.dir()).unwrap();
    let id = task(&mut dying, "Task");
    let before = cursor(&dying);

    // Nobody knows how far the call got.
    let lost = dying.add_label(&Actor::Slayer, &id, "risky", t(1));
    assert!(reason(lost).contains("was ended by a signal"));

    // The next question is answered from the journal: it was made.
    assert!(dying.show(&id).unwrap().labels.contains("risky"));
    let made = ChangeKind::LabelAdded {
        label: "risky".to_owned(),
    };
    assert_eq!(done_after(&dying, before), std::slice::from_ref(&made));

    // Asked again, as a daemon does that got no answer, it is not made a
    // second time.
    dying.add_label(&Actor::Slayer, &id, "risky", t(2)).unwrap();
    assert_eq!(done_after(&dying, before), [made]);
}

#[test]
#[ignore = "full check: needs the real bd"]
fn a_second_reader_of_a_store_finds_what_the_first_wrote() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut first = new_store();
    let id = task(&mut *first, "Task");
    let second = first.again();
    let before = cursor(&second);

    first.add_label(&Actor::Slayer, &id, "risky", t(1)).unwrap();
    first.close(&Actor::Daemon, &id, t(2)).unwrap();

    // Changes are always read from the journal up to its head. A bead is
    // shown as it was last read.
    assert!(second.show(&id).unwrap().labels.is_empty());
    assert_eq!(
        done_after(&second, before),
        [
            ChangeKind::LabelAdded {
                label: "risky".to_owned()
            },
            ChangeKind::Closed
        ]
    );
    let bead = second.show(&id).unwrap();
    assert!(bead.labels.contains("risky"));
    assert_eq!(bead.state, BeadState::Closed);
}

/// Every change carries its actor. A write that names none of maykr's
/// cannot be told as a change: unknown stops.
#[test]
#[ignore = "full check: needs the real bd"]
fn a_write_that_went_around_the_adapter_stops_the_reading_and_is_named() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut store = new_store();
    let id = task(&mut *store, "Task");
    let before = cursor(&*store);

    around(
        store.dir(),
        "mallory",
        &["update", id.as_str(), "--title=Hijacked"],
    );

    let why = reason(store.changes_since(before));
    assert!(why.contains("record 2, update on"), "{why}");
    assert!(
        why.contains(r#"was not written by maykr: its actor is "mallory""#),
        "{why}"
    );
    // No verb writes on top of what it cannot read.
    let refused = store.add_label(&Actor::Slayer, &id, "risky", t(1));
    assert!(reason(refused).contains("mallory"));
    assert_eq!(
        around(
            store.dir(),
            "somebody",
            &["label", "list", id.as_str(), "--json"]
        )
        .trim(),
        "[]"
    );
    // Nor is the store opened.
    let opened = BdStore::open(&tool(), store.dir());
    assert!(
        matches!(&opened, Err(StoreError::Unreadable { reason, .. }) if reason.contains("mallory")),
        "{opened:?}"
    );
}

/// A bead from before the journal was switched on is in no record.
#[test]
#[ignore = "full check: needs the real bd"]
fn a_store_with_a_bead_the_journal_does_not_tell_of_is_not_opened() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (_scratch, dir) = new_store_dir("uncovered");
    std::fs::write(dir.join("config.yaml"), "events-journal: false\n").unwrap();
    around(&dir, "somebody", &["create", "--title=Unseen", "--silent"]);

    let opened = BdStore::open(&tool(), &dir);

    let Err(StoreError::Unreadable { reason, .. }) = &opened else {
        panic!("{opened:?}");
    };
    assert!(
        reason.contains("its journal tells of 0 beads and the store holds 1: maykr-"),
        "{reason}"
    );
}

/// What the adapter answers from its reading of the journal is what `bd`
/// itself answers when it is asked.
#[test]
#[ignore = "full check: needs the real bd"]
fn the_adapter_and_the_tool_itself_agree_on_a_bead_and_on_what_is_ready() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut store = new_store();
    let slayer = Actor::Slayer;
    let epic = store
        .create(&slayer, NewBead::new(BeadKind::Epic, "Epic"), t(1))
        .unwrap();
    let new = NewBead::new(BeadKind::Bug, "Bug")
        .description("Text")
        .parent(epic);
    let id = store.create(&slayer, new, t(2)).unwrap();
    let free = task(&mut *store, "Free");
    let update = BeadUpdate::new().set_metadata("head", "abc");
    store.update(&slayer, &id, update, t(3)).unwrap();
    store.add_dependency(&slayer, &id, &free, t(4)).unwrap();
    store
        .assign(&slayer, &id, &seat("uac@maykr"), t(5))
        .unwrap();
    store
        .claim(&agent(SENTINEL), &id, &seat(SENTINEL), t(600), t(6))
        .unwrap();
    store.comment(&slayer, &id, None, "Said.", t(7)).unwrap();
    let waiting = task(&mut *store, "Waiting");
    store
        .add_dependency(&slayer, &waiting, &free, t(8))
        .unwrap();
    let done = task(&mut *store, "Done");
    store.close(&slayer, &done, t(9)).unwrap();
    let idea = NewBead::new(BeadKind::Idea, "An idea");
    store.create(&slayer, idea, t(10)).unwrap();

    let shown = around(store.dir(), "somebody", &["show", id.as_str(), "--json"]);
    let shown: serde_json::Value = serde_json::from_str(&shown).unwrap();
    let shown = &shown[0];
    let bead = store.show(&id).unwrap();
    assert_eq!(shown["title"], bead.title.as_str());
    assert_eq!(shown["description"], bead.description.as_str());
    assert_eq!(shown["issue_type"], bead.kind.as_str());
    assert_eq!(shown["status"], "in_progress");
    assert_eq!(
        shown["assignee"],
        bead.assigned.unwrap().to_string().as_str()
    );
    assert_eq!(shown["parent"], bead.parent.unwrap().as_str());
    assert_eq!(shown["metadata"]["data"]["head"], "abc");
    assert_eq!(shown["comment_count"], 1);
    let waits: Vec<&str> = shown["dependencies"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|on| on["dependency_type"] == "blocks")
        .filter_map(|on| on["id"].as_str())
        .collect();
    let held: Vec<&str> = bead.dependencies.iter().map(BeadId::as_str).collect();
    assert_eq!(waits, held);

    let args = ["ready", "--json", "--limit", "0", "--sort", "oldest"];
    let native = around(store.dir(), "somebody", &args);
    let native: serde_json::Value = serde_json::from_str(&native).unwrap();
    let work = ["epic", "task", "bug"];
    let mut native: Vec<&str> = native
        .as_array()
        .unwrap()
        .iter()
        .filter(|bead| work.iter().any(|kind| bead["issue_type"] == *kind))
        .filter_map(|bead| bead["id"].as_str())
        .collect();
    native.sort_unstable();
    let ready = store.ready().unwrap();
    let mut own: Vec<&str> = ready.iter().map(|bead| bead.id.as_str()).collect();
    own.sort_unstable();
    assert_eq!(own, native);
    assert!(own.contains(&free.as_str()) && !own.contains(&waiting.as_str()));
}

#[test]
#[ignore = "full check: needs the real bd"]
fn changes_of_one_write_are_numbered_within_its_record_of_the_journal() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut store = new_store();
    let id = task(&mut *store, "Task");
    let mut update = BeadUpdate::new().title("Renamed").description("Text");
    for n in 0..40 {
        update = update.set_metadata(format!("key-{n:02}"), "v");
    }
    store.update(&Actor::Daemon, &id, update, t(1)).unwrap();

    let changes = all_changes(&*store);
    // The first record of the journal is the creation, the second the update.
    let numbers: Vec<u64> = changes.iter().map(|change| change.seq.0).collect();
    let expected: Vec<u64> = std::iter::once(1000).chain(2000..2042).collect();
    assert_eq!(numbers, expected);
    assert_eq!(store.journal_head(), Ok(2));

    // More fields than a record can stand for are refused before the write.
    let mut huge = BeadUpdate::new();
    for n in 0..1000 {
        huge = huge.set_metadata(format!("more-{n}"), "v");
    }
    let refused = store.update(&Actor::Daemon, &id, huge, t(2));
    assert!(reason(refused).contains("at most 999 fields"));
    assert_eq!(store.changes_since(ChangeSeq(2041)), Ok(vec![]));
    let unknown: BeadId = "no-such-bead".parse().unwrap();
    assert_eq!(
        store.update(&Actor::Daemon, &unknown, BeadUpdate::new(), t(3)),
        Err(BeadError::NotFound { id: unknown })
    );
}
