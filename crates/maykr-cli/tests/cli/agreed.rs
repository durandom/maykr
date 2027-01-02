//! `maykr agreed`: what it writes, and that it is a mark and no go.

use maykr_core::BeadStore;
use maykr_core::agreed::{MARK, fingerprint};

use super::{mission, project, text};

#[test]
fn the_mark_is_the_fingerprint_of_the_texts_as_they_are_now() {
    let (w, _) = project();
    let line = [
        "create",
        "task",
        "Add the model",
        "--description",
        "It is missing.",
        "--acceptance",
        "The check is green.",
    ];
    let bead = text(&w.slayer(&line)["bead"]).to_owned();
    let id = super::parsed(&bead);
    let mark = || w.store().show(&id).unwrap().metadata.get(MARK).cloned();
    let said = w.slayer(&["agreed", &bead]);
    assert_eq!(said["changed"], true);
    let first = fingerprint("Add the model", "It is missing.", "The check is green.");
    assert_eq!(mark(), Some(first.clone()));
    // Again is no change, and another text is another mark.
    assert_eq!(w.slayer(&["agreed", &bead])["changed"], false);
    w.slayer(&["update", &bead, "--acceptance", "The check is green twice."]);
    assert_eq!(mark(), Some(first.clone()));
    w.slayer(&["agreed", &bead]);
    assert_ne!(mark(), Some(first));
}

#[test]
fn a_session_marks_as_its_seat_and_steers_nothing() {
    let m = mission();
    let session = m.w.sentinel_at_work(&m.one);
    let free = m.w.create(&m.w.slayer, "task", "Alone", None);
    let before = m.w.changes().len();
    m.w.ok(&session, &["agreed", &free.to_string()]);
    let changes = m.w.changes().split_off(before);
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert!(matches!(changes[0].actor, maykr_core::Actor::Seat { .. }));
    let shown = m.w.slayer(&["show", &free.to_string()]);
    assert_eq!(shown["steering"]["go_in_effect"], false, "{shown}");
}

#[test]
fn a_bead_that_is_not_there_is_not_marked_and_the_help_says_what_it_is() {
    let (w, _) = project();
    let before = w.changes().len();
    let (exit, _) = w.fails(Some(&w.slayer), &["agreed", "maykr-999"]);
    assert_eq!((exit, w.changes().len()), (1, before));
    let help = w.toon(&w.slayer, &["agreed", "--help"]);
    assert!(help.contains("no go and no authority"), "{help}");
}
