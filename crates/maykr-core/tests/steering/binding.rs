use maykr_core::steering::{Action, Go, STEER_GO, Void, key};
use maykr_core::{Actor, BeadStore, BeadUpdate};

use super::{effective, go_from, show, steer, t, world};

#[test]
fn applying_go_records_what_was_approved_on_the_bead() {
    let mut w = world();
    steer(&mut w.store, Action::Go, &w.mission);
    let bead = show(&w.store, &w.mission);
    assert!(bead.labels.contains(STEER_GO));
    let recorded = |key: &str| bead.metadata.get(key).map(String::as_str);
    assert_eq!(recorded(key::GO_KIND), Some("epic"));
    assert_eq!(recorded(key::GO_TITLE), Some("Ship the skeleton"));
    assert_eq!(recorded(key::GO_DESCRIPTION), Some("What it is about."));
    assert_eq!(recorded(key::GO_ACCEPTANCE), Some("The check is green."));
    // A go on a Mission covers what is added later: no list of beads.
    assert_eq!(recorded(key::GO_COVERS), None);
}

#[test]
fn the_record_is_all_there_is_so_it_survives_a_restart() {
    let mut w = world();
    steer(&mut w.store, Action::Go, &w.mission);
    // Nothing but the store is asked: a new value, as after a restart.
    let steering = maykr_core::steering::Steering::default();
    assert_eq!(
        steering.effective(&w.store, &w.one).unwrap().go,
        go_from(&w.mission)
    );
}

#[test]
fn a_changed_title_description_or_acceptance_makes_the_go_void() {
    let updates = [
        ("title", BeadUpdate::new().title("Ship something else")),
        ("description", BeadUpdate::new().description("Another aim.")),
        (
            "acceptance",
            BeadUpdate::new().acceptance("Nobody complains."),
        ),
    ];
    for (field, update) in updates {
        let mut w = world();
        steer(&mut w.store, Action::Go, &w.mission);
        w.store
            .update(&Actor::Slayer, &w.mission, update, t(2))
            .unwrap();
        let void = Go::Void {
            source: w.mission.clone(),
            why: Void::ContentChanged {
                fields: vec![field],
            },
        };
        // For the bead that carries the go and for everything it covered.
        for bead in [&w.mission, &w.one, &w.two] {
            let found = effective(&w.store, bead);
            assert_eq!(found.go, void, "{field}");
            assert!(!found.go_in_effect());
            assert!(!found.may_work());
        }
    }
}

#[test]
fn a_void_go_says_that_the_content_changed() {
    let mut w = world();
    steer(&mut w.store, Action::Go, &w.mission);
    let update = BeadUpdate::new().title("Ship something else");
    w.store
        .update(&Actor::Slayer, &w.mission, update, t(2))
        .unwrap();
    let Go::Void { why, .. } = effective(&w.store, &w.one).go else {
        panic!("the go must be void");
    };
    assert_eq!(why.to_string(), "go void: content changed");
    assert_eq!(
        effective(&w.store, &w.one).go.to_string(),
        format!("go void: content changed on {}", w.mission)
    );
}

#[test]
fn every_changed_field_is_named() {
    let mut w = world();
    steer(&mut w.store, Action::Go, &w.mission);
    let update = BeadUpdate::new().title("Other").acceptance("Other");
    w.store
        .update(&Actor::Slayer, &w.mission, update, t(2))
        .unwrap();
    let Go::Void { why, .. } = effective(&w.store, &w.mission).go else {
        panic!("the go must be void");
    };
    assert_eq!(
        why,
        Void::ContentChanged {
            fields: vec!["title", "acceptance"]
        }
    );
}

#[test]
fn notes_comments_and_other_labels_leave_the_go_in_effect() {
    let mut w = world();
    steer(&mut w.store, Action::Go, &w.mission);
    let update = BeadUpdate::new().set_metadata("notes", "Started.");
    w.store
        .update(&Actor::Slayer, &w.mission, update, t(2))
        .unwrap();
    w.store
        .comment(&Actor::Slayer, &w.mission, None, "Looks good.", t(3))
        .unwrap();
    w.store
        .add_label(&Actor::Slayer, &w.mission, "docs", t(4))
        .unwrap();
    assert_eq!(effective(&w.store, &w.one).go, go_from(&w.mission));
}

#[test]
fn the_content_of_a_bead_below_is_not_bound() {
    let mut w = world();
    steer(&mut w.store, Action::Go, &w.mission);
    let update = BeadUpdate::new().title("Add the workspace and its lints");
    w.store
        .update(&Actor::Slayer, &w.one, update, t(2))
        .unwrap();
    assert_eq!(effective(&w.store, &w.one).go, go_from(&w.mission));
}

#[test]
fn a_new_go_approves_the_changed_content() {
    let mut w = world();
    steer(&mut w.store, Action::Go, &w.mission);
    let update = BeadUpdate::new().title("Ship something else");
    w.store
        .update(&Actor::Slayer, &w.mission, update, t(2))
        .unwrap();
    assert!(!effective(&w.store, &w.one).go_in_effect());

    steer(&mut w.store, Action::Go, &w.mission);
    assert_eq!(effective(&w.store, &w.one).go, go_from(&w.mission));
    let bead = show(&w.store, &w.mission);
    assert_eq!(
        bead.metadata.get(key::GO_TITLE).map(String::as_str),
        Some("Ship something else")
    );
}
