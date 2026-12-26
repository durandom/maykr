//! Where the facade and `bd` see a value differently: what the adapter
//! does about it, and what it leaves as `bd` has it.

use maykr_core::{
    Actor, BeadError, BeadKind, BeadState, BeadStore, BeadUpdate, ChangeKind, NewBead,
};

use crate::support::{
    SENTINEL, agent, cursor, done_after, new_store, reason, seat, skipped, t, task,
};

#[test]
#[ignore = "full check: needs the real bd"]
fn a_label_is_one_label_whatever_marks_it_holds() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut store = new_store();
    let id = task(&mut *store, "Task");
    let labels = [
        "a,b",
        "say \"what\"",
        "-dash",
        "Has Space",
        "UPPER",
        "ünï:çødé/✓",
        "inbox:decision",
    ];
    for label in labels {
        store.add_label(&Actor::Slayer, &id, label, t(1)).unwrap();
    }

    let held = store.show(&id).unwrap().labels;
    let mut expected: Vec<&str> = labels.to_vec();
    expected.sort_unstable();
    assert_eq!(
        held.iter().map(String::as_str).collect::<Vec<_>>(),
        expected
    );

    let before = cursor(&*store);
    for label in ["a,b", "say \"what\"", "-dash"] {
        store
            .remove_label(&Actor::Slayer, &id, label, t(2))
            .unwrap();
    }
    assert_eq!(done_after(&*store, before).len(), 3);
    assert_eq!(store.show(&id).unwrap().labels.len(), 4);
    // The parts of a label with a comma never were labels of their own.
    assert!(!store.show(&id).unwrap().labels.contains("a"));
}

/// `bd` cuts blanks off a label and takes no empty one. The adapter does
/// not store another label than the one it was given.
#[test]
#[ignore = "full check: needs the real bd"]
fn a_label_the_tool_would_not_keep_as_given_is_refused_and_nothing_is_written() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut store = new_store();
    let id = task(&mut *store, "Task");
    let before = cursor(&*store);

    for label in ["", " lead", "trail ", "\tboth\n"] {
        let refused = store.add_label(&Actor::Slayer, &id, label, t(1));
        assert!(reason(refused).contains("keeps no label"), "{label:?}");
    }

    assert_eq!(done_after(&*store, before), []);
    assert!(store.show(&id).unwrap().labels.is_empty());
}

#[test]
#[ignore = "full check: needs the real bd"]
fn texts_and_metadata_come_back_as_they_were_given() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut store = new_store();
    let description = "--not a flag\n\n  indented\n@not-a-file\ttab\n";
    let acceptance = "-d \"quoted\" 'single' $HOME `tick` \\ %s";
    let new = NewBead::new(BeadKind::Bug, "--help me, \"please\"")
        .description(description)
        .acceptance(acceptance);
    let id = store.create(&Actor::Slayer, new, t(1)).unwrap();

    let update = BeadUpdate::new()
        .set_metadata("k with space = and \"quote\"", "v\n2")
        .set_metadata("", "the empty key")
        .set_metadata("maykr", "not the adapter's")
        .set_metadata("options", "one\ntwo\n")
        .set_metadata("empty", "");
    store.update(&Actor::Daemon, &id, update, t(2)).unwrap();
    let comment = "  -leading dash\n\n\tand a tab, ünï ✓";
    store
        .comment(&Actor::Slayer, &id, None, comment, t(3))
        .unwrap();

    let bead = store.show(&id).unwrap();
    assert_eq!(bead.title, "--help me, \"please\"");
    assert_eq!(bead.description, description);
    assert_eq!(bead.acceptance, acceptance);
    assert_eq!(bead.metadata.len(), 5);
    assert_eq!(bead.metadata["k with space = and \"quote\""], "v\n2");
    assert_eq!(bead.metadata[""], "the empty key");
    assert_eq!(bead.metadata["maykr"], "not the adapter's");
    assert_eq!(bead.metadata["options"], "one\ntwo\n");
    assert_eq!(bead.metadata["empty"], "");
    assert_eq!(bead.comments[0].text, comment);

    // A text can be made empty again, and an entry taken away.
    let update = BeadUpdate::new()
        .description("")
        .acceptance("")
        .remove_metadata("maykr");
    store.update(&Actor::Daemon, &id, update, t(4)).unwrap();
    let bead = store.show(&id).unwrap();
    assert_eq!(
        (bead.description.as_str(), bead.acceptance.as_str()),
        ("", "")
    );
    assert_eq!(bead.metadata.len(), 4);
    assert_eq!(store.again().show(&id).unwrap(), bead);
}

/// The adapter says what `bd` stored, never what it was asked to store.
#[test]
#[ignore = "full check: needs the real bd"]
fn what_the_tool_changes_in_a_text_is_told_as_the_tool_has_it() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut store = new_store();
    // A new bead keeps the blanks around its title, a new title loses them.
    let new = NewBead::new(BeadKind::Task, "  blanks around  ");
    let id = store.create(&Actor::Slayer, new, t(1)).unwrap();
    assert_eq!(store.show(&id).unwrap().title, "  blanks around  ");

    let before = cursor(&*store);
    let update = BeadUpdate::new().title("\tNew title \n");
    store.update(&Actor::Slayer, &id, update, t(2)).unwrap();
    assert_eq!(
        done_after(&*store, before),
        [ChangeKind::FieldSet {
            field: "title".to_owned(),
            before: Some("  blanks around  ".to_owned()),
            after: Some("New title".to_owned()),
        }]
    );

    // The line ends at the end of a comment are not kept.
    store
        .comment(&Actor::Slayer, &id, None, "Said.\n\n", t(3))
        .unwrap();
    assert_eq!(store.show(&id).unwrap().comments[0].text, "Said.");
}

#[test]
#[ignore = "full check: needs the real bd"]
fn a_bead_without_a_title_and_a_comment_without_a_text_are_refused() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut store = new_store();
    let id = task(&mut *store, "Task");
    let before = cursor(&*store);
    let slayer = Actor::Slayer;

    for title in ["", "  \n"] {
        let new = NewBead::new(BeadKind::Task, title);
        assert!(reason(store.create(&slayer, new, t(1))).contains("without a title"));
        let update = BeadUpdate::new().title(title);
        assert!(reason(store.update(&slayer, &id, update, t(1))).contains("without a title"));
    }
    for text in ["", "\n \n"] {
        let refused = store.comment(&slayer, &id, None, text, t(1));
        assert!(reason(refused).contains("without a text"));
    }

    assert_eq!(done_after(&*store, before), []);
    assert_eq!(store.show(&id).unwrap().title, "Task");
}

#[test]
#[ignore = "full check: needs the real bd"]
fn an_actor_longer_than_the_tool_stores_is_refused_before_anything_is_written() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut store = new_store();
    let id = task(&mut *store, "Task");
    let before = cursor(&*store);
    let long = Actor::Seat {
        seat: seat(SENTINEL),
        session: Some("s".repeat(250).parse().unwrap()),
    };

    let refused = store.add_label(&long, &id, "risky", t(1));

    assert!(reason(refused).contains("at most 255 bytes"));
    assert_eq!(done_after(&*store, before), []);
    // A session id of ordinary length rides along and comes back.
    let known = Actor::Seat {
        seat: seat(SENTINEL),
        session: Some("0196b2a4-7c1e-7d43-9f0a-3b1c2d4e5f60".parse().unwrap()),
    };
    store.add_label(&known, &id, "risky", t(2)).unwrap();
    assert_eq!(store.changes_since(before).unwrap()[0].actor, known);
}

/// For `bd` the assignee of an issue in progress is the one who works on
/// it. For the facade being handed a bead and owning it are two facts.
#[test]
#[ignore = "full check: needs the real bd"]
fn assignment_and_ownership_do_not_touch_each_other() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut store = new_store();
    let id = task(&mut *store, "Task");
    let uac = agent("uac@maykr");
    let other = "sentinel@maykr/maykr-13";

    // Assigned to one seat, claimed by another.
    store.assign(&uac, &id, &seat(SENTINEL), t(1)).unwrap();
    let number = store
        .claim(&agent(other), &id, &seat(other), t(600), t(2))
        .unwrap();
    let bead = store.show(&id).unwrap();
    assert_eq!(bead.assigned, Some(seat(SENTINEL)));
    assert_eq!(bead.owner.as_ref().unwrap().seat, seat(other));

    // Handed on while it is owned: the owner stays.
    let before = cursor(&*store);
    store
        .assign(&uac, &id, &seat("planner@maykr"), t(3))
        .unwrap();
    assert_eq!(
        done_after(&*store, before),
        [ChangeKind::Assigned {
            seat: seat("planner@maykr")
        }]
    );
    let bead = store.show(&id).unwrap();
    assert_eq!(bead.state, BeadState::InProgress);
    assert_eq!(bead.owner.as_ref().unwrap().claim, number);

    // Given up, closed and reopened: still assigned.
    store.release(&agent(other), &id, number, t(4)).unwrap();
    store.close(&Actor::Daemon, &id, t(5)).unwrap();
    store.reopen(&Actor::Slayer, &id, t(6)).unwrap();
    let bead = store.show(&id).unwrap();
    assert_eq!(bead.assigned, Some(seat("planner@maykr")));
    assert_eq!((bead.state, bead.owner), (BeadState::Open, None));
}

/// `bd` refuses both. The first is a wait without end by the facade's own
/// rule for closing. For the second the facade has no word.
#[test]
#[ignore = "full check: needs the real bd"]
fn a_bead_waits_neither_for_a_bead_above_it_nor_for_one_below_it() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut store = new_store();
    let slayer = Actor::Slayer;
    let epic = store
        .create(&slayer, NewBead::new(BeadKind::Epic, "Epic"), t(1))
        .unwrap();
    let new = NewBead::new(BeadKind::Task, "Child").parent(epic.clone());
    let child = store.create(&slayer, new, t(2)).unwrap();
    let new = NewBead::new(BeadKind::Task, "Grandchild").parent(child.clone());
    let grandchild = store.create(&slayer, new, t(3)).unwrap();
    let before = cursor(&*store);

    for below in [&child, &grandchild] {
        assert_eq!(
            store.add_dependency(&slayer, below, &epic, t(4)),
            Err(BeadError::DependencyCycle {
                id: below.clone(),
                on: epic.clone()
            })
        );
        let refused = store.add_dependency(&slayer, &epic, below, t(4));
        assert!(reason(refused).contains("lets no bead wait for a bead below it"));
    }

    assert_eq!(done_after(&*store, before), []);
    // Beads below the same bead wait for each other as any two do.
    let new = NewBead::new(BeadKind::Task, "Second child").parent(epic.clone());
    let second = store.create(&slayer, new, t(5)).unwrap();
    store
        .add_dependency(&slayer, &second, &child, t(6))
        .unwrap();
    assert!(store.show(&second).unwrap().dependencies.contains(&child));
}

/// The facade lets a bead be closed that still waits for another one;
/// `bd` does not, unless forced.
#[test]
#[ignore = "full check: needs the real bd"]
fn a_bead_that_waits_for_an_open_one_can_be_closed() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut store = new_store();
    let first = task(&mut *store, "First");
    let second = task(&mut *store, "Second");
    let slayer = Actor::Slayer;
    store
        .add_dependency(&slayer, &second, &first, t(1))
        .unwrap();
    let before = cursor(&*store);

    store.close(&slayer, &second, t(2)).unwrap();

    assert_eq!(done_after(&*store, before), [ChangeKind::Closed]);
    assert_eq!(store.show(&second).unwrap().state, BeadState::Closed);
}
