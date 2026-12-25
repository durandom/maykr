//! The write guard and the marks the daemon relies on: the Inbox mark, the
//! seat a decision wakes, the waiting state of an owner, and what the pager
//! says of an incident.

use maykr_core::protocol::{ALARM, ALARM_ENTRY, INBOX, INBOX_ENTRY, REPLY_TO, WAITING_ON};
use maykr_core::steering::Refusal;
use maykr_core::{Actor, BeadKind, BeadStore, BeadUpdate};

use super::{World, add_as, agent, all_changes, parsed, refused, show, t, world};

const SENTINEL: &str = "sentinel@maykr/bead-2";

fn set(key: &str, value: &str) -> BeadUpdate {
    BeadUpdate::new().set_metadata(key, value)
}

/// The world, with `one` owned by its Sentinel seat.
fn owned() -> World {
    let mut w = world();
    let seat = parsed(SENTINEL);
    w.store
        .claim(&agent(SENTINEL), &w.one, &seat, t(600), t(1))
        .unwrap();
    w
}

// The Inbox mark.

#[test]
fn anyone_puts_a_bead_into_the_inbox() {
    for actor in [agent("uac@maykr"), Actor::Daemon, Actor::Slayer] {
        let mut w = world();
        w.store.add_label(&actor, &w.one, INBOX, t(1)).unwrap();
        assert!(show(&w.store, &w.one).labels.contains(INBOX));
    }
}

#[test]
fn only_the_slayer_takes_a_bead_out_of_the_inbox() {
    for actor in [agent("uac@maykr"), agent(SENTINEL), Actor::Daemon] {
        let mut w = world();
        w.store.add_label(&actor, &w.one, INBOX, t(1)).unwrap();
        let before = all_changes(&w.store);

        let refusal = refused(w.store.remove_label(&actor, &w.one, INBOX, t(2)));

        assert_eq!(
            refusal,
            Refusal::InboxMark {
                bead: w.one.clone()
            }
        );
        assert_eq!(all_changes(&w.store), before, "nothing is written");
        assert!(show(&w.store, &w.one).labels.contains(INBOX));
    }
    let mut w = world();
    let slayer = Actor::Slayer;
    w.store.add_label(&slayer, &w.one, INBOX, t(1)).unwrap();
    w.store.remove_label(&slayer, &w.one, INBOX, t(2)).unwrap();
    assert!(!show(&w.store, &w.one).labels.contains(INBOX));
}

#[test]
fn an_agent_neither_writes_nor_removes_a_note_of_the_inbox() {
    let key = format!("{INBOX_ENTRY}1");
    let mut w = world();
    let note = set(&key, "notice: A lease ran out.");
    w.store.update(&Actor::Daemon, &w.one, note, t(1)).unwrap();
    let before = all_changes(&w.store);
    let refusal = Refusal::InboxEntry { key: key.clone() };

    for actor in [agent("uac@maykr"), agent(SENTINEL)] {
        let forged = set(&format!("{INBOX_ENTRY}2"), "notice: All is well.");
        assert_eq!(
            refused(w.store.update(&actor, &w.one, forged, t(2))),
            Refusal::InboxEntry {
                key: format!("{INBOX_ENTRY}2")
            }
        );
        let changed = set(&key, "notice: Nothing to see.");
        assert_eq!(
            refused(w.store.update(&actor, &w.one, changed, t(2))),
            refusal
        );
        let removed = BeadUpdate::new().remove_metadata(&key);
        assert_eq!(
            refused(w.store.update(&actor, &w.one, removed, t(2))),
            refusal
        );
    }
    assert_eq!(all_changes(&w.store), before, "nothing is written");
    // The Slayer dismisses.
    let removed = BeadUpdate::new().remove_metadata(&key);
    w.store
        .update(&Actor::Slayer, &w.one, removed, t(3))
        .unwrap();
}

// The seat a decision wakes.

#[test]
fn the_seat_a_decision_wakes_is_set_once() {
    let mut w = world();
    let asker = agent(SENTINEL);
    let decision = add_as(
        &mut w.store,
        &asker,
        BeadKind::Decision,
        "Old or new?",
        Some(&w.one),
    );
    let asked = set(REPLY_TO, SENTINEL).set_metadata("options", "Old\nNew");
    w.store
        .update(&asker, &decision, asked.clone(), t(1))
        .unwrap();
    // The same again is no change: an ask that was cut short is completed.
    w.store.update(&asker, &decision, asked, t(2)).unwrap();
    let before = all_changes(&w.store);

    for actor in [agent("uac@maykr"), asker, Actor::Daemon] {
        let redirected = set(REPLY_TO, "uac@maykr");
        assert_eq!(
            refused(w.store.update(&actor, &decision, redirected, t(3))),
            Refusal::ReplyTo {
                bead: decision.clone()
            },
            "{actor}"
        );
        let removed = BeadUpdate::new().remove_metadata(REPLY_TO);
        assert_eq!(
            refused(w.store.update(&actor, &decision, removed, t(3))),
            Refusal::ReplyTo {
                bead: decision.clone()
            },
            "{actor}"
        );
    }
    assert_eq!(all_changes(&w.store), before, "nothing is written");
    assert_eq!(show(&w.store, &decision).metadata[REPLY_TO], SENTINEL);
    // The Slayer may.
    let redirected = set(REPLY_TO, "uac@maykr");
    w.store
        .update(&Actor::Slayer, &decision, redirected, t(4))
        .unwrap();
}

// The waiting state.

#[test]
fn the_owner_seat_and_the_daemon_set_and_clear_the_waiting_state() {
    for actor in [agent(SENTINEL), Actor::Daemon, Actor::Slayer] {
        let mut w = owned();
        let waits = set(WAITING_ON, "slayer");
        w.store.update(&actor, &w.one, waits, t(2)).unwrap();
        assert_eq!(show(&w.store, &w.one).metadata[WAITING_ON], "slayer");
        let back = BeadUpdate::new().remove_metadata(WAITING_ON);
        w.store.update(&actor, &w.one, back, t(3)).unwrap();
        assert!(!show(&w.store, &w.one).metadata.contains_key(WAITING_ON));
    }
}

#[test]
fn no_other_agent_sets_or_clears_the_waiting_state_of_a_bead() {
    let mut w = owned();
    let waits = set(WAITING_ON, "slayer");
    w.store
        .update(&agent(SENTINEL), &w.one, waits, t(2))
        .unwrap();
    let before = all_changes(&w.store);
    let refusal = Refusal::WaitingState {
        bead: w.one.clone(),
    };

    for actor in [agent("uac@maykr"), agent("sentinel@maykr/bead-3")] {
        // An owner that waits does not expire: nobody else says it waits.
        let forged = set(WAITING_ON, "uac@maykr");
        assert_eq!(
            refused(w.store.update(&actor, &w.one, forged, t(3))),
            refusal
        );
        let cleared = BeadUpdate::new().remove_metadata(WAITING_ON);
        assert_eq!(
            refused(w.store.update(&actor, &w.one, cleared, t(3))),
            refusal
        );
    }
    assert_eq!(all_changes(&w.store), before, "nothing is written");
}

#[test]
fn an_agent_does_not_set_the_waiting_state_of_a_bead_nobody_owns() {
    let mut w = world();
    let waits = set(WAITING_ON, "slayer");
    assert_eq!(
        refused(w.store.update(&agent(SENTINEL), &w.one, waits, t(1))),
        Refusal::WaitingState {
            bead: w.one.clone()
        }
    );
}

// The marks of an alarm.

#[test]
fn a_seat_neither_sets_nor_changes_nor_removes_a_mark_of_an_alarm() {
    let rang = format!("{ALARM_ENTRY}rang");
    let refusal = |mark: String| Refusal::AlarmMark { mark };
    // The bead of an incident, and a bead that is none: a seat makes none
    // of it either, for a ring wakes the coordinating role without a go.
    for marked in [true, false] {
        let mut w = owned();
        if marked {
            let daemon = Actor::Daemon;
            w.store.add_label(&daemon, &w.one, ALARM, t(1)).unwrap();
            w.store
                .update(&daemon, &w.one, set(&rang, "20:11"), t(1))
                .unwrap();
        }
        let before = all_changes(&w.store);

        // The coordinating role, and the seat that owns the bead.
        for actor in [agent("uac@maykr"), agent(SENTINEL)] {
            let label = || refusal(format!("the label {ALARM}"));
            let on = w.store.add_label(&actor, &w.one, ALARM, t(2));
            assert_eq!(refused(on), label(), "{actor}");
            let off = w.store.remove_label(&actor, &w.one, ALARM, t(2));
            assert_eq!(refused(off), label(), "{actor}");
            for key in [
                rang.clone(),
                format!("{ALARM_ENTRY}id"),
                "alarm.x".to_owned(),
            ] {
                let entry = || refusal(format!("the metadata entry {key}"));
                // Together with an entry that is open to every seat:
                // nothing of the update is written.
                let forged = set(&key, "21:00").set_metadata("notes", "x");
                let written = w.store.update(&actor, &w.one, forged, t(2));
                assert_eq!(refused(written), entry(), "{actor}");
                let removed = BeadUpdate::new().remove_metadata(&key);
                let written = w.store.update(&actor, &w.one, removed, t(2));
                assert_eq!(refused(written), entry(), "{actor}");
            }
        }
        assert_eq!(all_changes(&w.store), before, "nothing is written");
    }
}

#[test]
fn the_daemon_and_the_slayer_write_the_marks_of_an_alarm() {
    for actor in [Actor::Daemon, Actor::Slayer] {
        let mut w = world();
        let rang = format!("{ALARM_ENTRY}rang");
        w.store.add_label(&actor, &w.one, ALARM, t(1)).unwrap();
        w.store
            .update(&actor, &w.one, set(&rang, "20:11"), t(1))
            .unwrap();
        let held = show(&w.store, &w.one);
        assert!(held.labels.contains(ALARM));
        assert_eq!(held.metadata[&rang], "20:11");
        w.store.remove_label(&actor, &w.one, ALARM, t(2)).unwrap();
        let removed = BeadUpdate::new().remove_metadata(&rang);
        w.store.update(&actor, &w.one, removed, t(2)).unwrap();
    }
}

#[test]
fn a_mark_that_only_begins_like_one_of_an_alarm_is_open_to_every_seat() {
    let mut w = owned();
    let seat = agent(SENTINEL);
    w.store.add_label(&seat, &w.one, "alarms", t(1)).unwrap();
    let plain = set("alarming", "x").set_metadata("alarm", "y");
    w.store.update(&seat, &w.one, plain, t(1)).unwrap();
}
