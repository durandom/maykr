//! The rule per Project that narrows a go: on a bead that carries the
//! configured label, a go covers exactly the beads of its preview.

use maykr_core::steering::{Action, DEFAULT_NARROW_LABEL, Go, Steering, key};
use maykr_core::{Actor, BeadId, BeadKind, BeadStore};

use super::{add_as, agent, effective, go_from, show, steer, steer_with, t, world};

fn not_covered(source: &BeadId) -> Go {
    Go::NotCovered {
        source: source.clone(),
    }
}

#[test]
fn the_default_label_is_risky() {
    assert_eq!(DEFAULT_NARROW_LABEL, "risky");
    assert_eq!(Steering::default().narrow_label(), "risky");
}

#[test]
fn a_go_on_a_risky_mission_covers_the_beads_of_the_preview_and_nothing_added_later() {
    let mut w = world();
    w.store
        .add_label(&Actor::Slayer, &w.mission, "risky", t(0))
        .unwrap();
    let preview = Steering::default()
        .preview(&w.store, Action::Go, &w.mission)
        .unwrap();
    assert!(preview.narrow);
    steer(&mut w.store, Action::Go, &w.mission);

    for bead in [&w.mission, &w.one, &w.two] {
        assert_eq!(effective(&w.store, bead).go, go_from(&w.mission));
    }
    let uac = agent("uac@maykr");
    let later = add_as(
        &mut w.store,
        &uac,
        BeadKind::Task,
        "Add CI",
        Some(&w.mission),
    );
    let deeper = add_as(&mut w.store, &uac, BeadKind::Task, "Pin it", Some(&w.one));
    assert_eq!(effective(&w.store, &later).go, not_covered(&w.mission));
    assert_eq!(effective(&w.store, &deeper).go, not_covered(&w.mission));
    assert_eq!(
        effective(&w.store, &later).go.to_string(),
        format!(
            "the go on {} covers only the beads of its preview",
            w.mission
        )
    );
}

#[test]
fn without_the_label_the_same_go_covers_what_is_added_later() {
    let mut w = world();
    let preview = Steering::default()
        .preview(&w.store, Action::Go, &w.mission)
        .unwrap();
    assert!(!preview.narrow);
    steer(&mut w.store, Action::Go, &w.mission);
    let uac = agent("uac@maykr");
    let later = add_as(
        &mut w.store,
        &uac,
        BeadKind::Task,
        "Add CI",
        Some(&w.mission),
    );
    assert_eq!(effective(&w.store, &later).go, go_from(&w.mission));
}

#[test]
fn the_beads_a_narrow_go_covers_are_recorded_on_the_bead() {
    let mut w = world();
    w.store
        .add_label(&Actor::Slayer, &w.mission, "risky", t(0))
        .unwrap();
    steer(&mut w.store, Action::Go, &w.mission);
    let bead = show(&w.store, &w.mission);
    assert_eq!(
        bead.metadata.get(key::GO_COVERS),
        Some(&format!("{} {} {}", w.mission, w.one, w.two))
    );
}

#[test]
fn the_label_is_configured_per_project() {
    let steering = Steering::with_narrow_label("needs-eyes");
    let mut w = world();
    w.store
        .add_label(&Actor::Slayer, &w.mission, "needs-eyes", t(0))
        .unwrap();
    steer_with(&steering, &mut w.store, Action::Go, &w.mission);
    let later = add_as(
        &mut w.store,
        &agent("uac@maykr"),
        BeadKind::Task,
        "Add CI",
        Some(&w.mission),
    );
    assert_eq!(effective(&w.store, &later).go, not_covered(&w.mission));

    // Under that configuration `risky` is a label like any other.
    let mut w = world();
    w.store
        .add_label(&Actor::Slayer, &w.mission, "risky", t(0))
        .unwrap();
    steer_with(&steering, &mut w.store, Action::Go, &w.mission);
    let later = add_as(
        &mut w.store,
        &agent("uac@maykr"),
        BeadKind::Task,
        "Add CI",
        Some(&w.mission),
    );
    assert_eq!(effective(&w.store, &later).go, go_from(&w.mission));
}

#[test]
fn what_a_go_covers_is_fixed_when_it_is_applied() {
    // Taking the label off afterwards does not widen the go.
    let mut w = world();
    w.store
        .add_label(&Actor::Slayer, &w.mission, "risky", t(0))
        .unwrap();
    steer(&mut w.store, Action::Go, &w.mission);
    w.store
        .remove_label(&Actor::Slayer, &w.mission, "risky", t(2))
        .unwrap();
    let uac = agent("uac@maykr");
    let later = add_as(
        &mut w.store,
        &uac,
        BeadKind::Task,
        "Add CI",
        Some(&w.mission),
    );
    assert_eq!(effective(&w.store, &later).go, not_covered(&w.mission));

    // Putting it on afterwards does not narrow the go.
    let mut w = world();
    steer(&mut w.store, Action::Go, &w.mission);
    w.store
        .add_label(&Actor::Slayer, &w.mission, "risky", t(2))
        .unwrap();
    let later = add_as(
        &mut w.store,
        &uac,
        BeadKind::Task,
        "Add CI",
        Some(&w.mission),
    );
    assert_eq!(effective(&w.store, &later).go, go_from(&w.mission));
}

#[test]
fn a_new_go_on_the_risky_mission_takes_in_what_was_added() {
    let mut w = world();
    w.store
        .add_label(&Actor::Slayer, &w.mission, "risky", t(0))
        .unwrap();
    steer(&mut w.store, Action::Go, &w.mission);
    let uac = agent("uac@maykr");
    let later = add_as(
        &mut w.store,
        &uac,
        BeadKind::Task,
        "Add CI",
        Some(&w.mission),
    );
    assert!(!effective(&w.store, &later).go_in_effect());
    steer(&mut w.store, Action::Go, &w.mission);
    assert_eq!(effective(&w.store, &later).go, go_from(&w.mission));
}
