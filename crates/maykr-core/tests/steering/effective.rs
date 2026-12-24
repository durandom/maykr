use maykr_core::rule::MatchContext;
use maykr_core::steering::{Action, Effective, Go, STEER_GO, Steering, Void};
use maykr_core::{Actor, BeadError, BeadKind, BeadStore};

use super::{add, add_as, agent, effective, go_from, parsed, steer, t, world};

#[test]
fn nothing_is_in_effect_on_a_bead_nobody_steered() {
    let w = world();
    let found = effective(&w.store, &w.one);
    assert_eq!(
        found,
        Effective {
            go: Go::Missing,
            hold: None
        }
    );
    assert!(!found.go_in_effect());
    assert!(!found.hold_in_effect());
}

#[test]
fn go_on_a_bead_is_in_effect_and_names_that_bead() {
    let mut w = world();
    steer(&mut w.store, Action::Go, &w.outside);
    let found = effective(&w.store, &w.outside);
    assert_eq!(found.go, go_from(&w.outside));
    assert!(found.go_in_effect());
    assert!(found.may_work());
}

#[test]
fn go_on_a_mission_covers_the_beads_below_and_names_the_mission() {
    let mut w = world();
    steer(&mut w.store, Action::Go, &w.mission);
    assert_eq!(effective(&w.store, &w.one).go, go_from(&w.mission));
    assert_eq!(effective(&w.store, &w.two).go, go_from(&w.mission));
    assert_eq!(effective(&w.store, &w.outside).go, Go::Missing);
}

#[test]
fn go_on_a_mission_covers_a_bead_an_agent_adds_below_it_later() {
    let mut w = world();
    steer(&mut w.store, Action::Go, &w.mission);
    let uac = agent("uac@maykr");
    let later = add_as(
        &mut w.store,
        &uac,
        BeadKind::Task,
        "Add CI",
        Some(&w.mission),
    );
    let deeper = add_as(&mut w.store, &uac, BeadKind::Task, "Pin it", Some(&later));
    assert_eq!(effective(&w.store, &later).go, go_from(&w.mission));
    assert_eq!(effective(&w.store, &deeper).go, go_from(&w.mission));
}

#[test]
fn a_bead_an_agent_adds_outside_an_approved_mission_has_no_go() {
    let mut w = world();
    steer(&mut w.store, Action::Go, &w.mission);
    let uac = agent("uac@maykr");
    let stray = add_as(&mut w.store, &uac, BeadKind::Task, "Something else", None);
    let below = add_as(&mut w.store, &uac, BeadKind::Task, "And more", Some(&stray));
    assert_eq!(effective(&w.store, &stray).go, Go::Missing);
    assert_eq!(effective(&w.store, &below).go, Go::Missing);
}

#[test]
fn go_on_an_idea_covers_the_idea_and_nothing_below_it() {
    let mut w = world();
    let idea = add(&mut w.store, BeadKind::Idea, "A skeleton?", None);
    steer(&mut w.store, Action::Go, &idea);
    let pm = agent("pm@maykr");
    let epic = add_as(&mut w.store, &pm, BeadKind::Epic, "Build it", Some(&idea));
    assert_eq!(effective(&w.store, &idea).go, go_from(&idea));
    assert_eq!(
        effective(&w.store, &epic).go,
        Go::NotCovered {
            source: idea.clone()
        }
    );
}

#[test]
fn hold_flows_down_and_names_its_source() {
    let mut w = world();
    steer(&mut w.store, Action::Hold, &w.mission);
    for bead in [&w.mission, &w.one, &w.two] {
        let found = effective(&w.store, bead);
        assert_eq!(found.hold, Some(w.mission.clone()));
        assert!(found.hold_in_effect());
    }
    assert_eq!(effective(&w.store, &w.outside).hold, None);
}

#[test]
fn hold_covers_a_bead_added_below_later() {
    let mut w = world();
    steer(&mut w.store, Action::Hold, &w.mission);
    let uac = agent("uac@maykr");
    let later = add_as(
        &mut w.store,
        &uac,
        BeadKind::Task,
        "Add CI",
        Some(&w.mission),
    );
    let deeper = add_as(&mut w.store, &uac, BeadKind::Task, "Pin it", Some(&later));
    assert_eq!(effective(&w.store, &deeper).hold, Some(w.mission.clone()));
}

#[test]
fn the_nearest_hold_is_the_one_named() {
    let mut w = world();
    steer(&mut w.store, Action::Hold, &w.mission);
    steer(&mut w.store, Action::Hold, &w.one);
    assert_eq!(effective(&w.store, &w.one).hold, Some(w.one.clone()));
    assert_eq!(effective(&w.store, &w.two).hold, Some(w.mission.clone()));
}

#[test]
fn go_and_hold_are_two_facts_and_hold_wins() {
    let mut w = world();
    steer(&mut w.store, Action::Go, &w.mission);
    steer(&mut w.store, Action::Hold, &w.mission);
    let found = effective(&w.store, &w.one);
    assert_eq!(found.go, go_from(&w.mission));
    assert_eq!(found.hold, Some(w.mission.clone()));
    assert!(found.go_in_effect());
    assert!(found.hold_in_effect());
    assert!(!found.may_work());
}

#[test]
fn a_hold_above_wins_over_a_go_below() {
    let mut w = world();
    steer(&mut w.store, Action::Hold, &w.mission);
    steer(&mut w.store, Action::Go, &w.one);
    let found = effective(&w.store, &w.one);
    assert_eq!(found.go, go_from(&w.one));
    assert_eq!(found.hold, Some(w.mission.clone()));
    assert!(!found.may_work());
}

#[test]
fn the_nearest_go_decides_alone() {
    let mut w = world();
    steer(&mut w.store, Action::Go, &w.mission);
    steer(&mut w.store, Action::Go, &w.one);
    let below = add(&mut w.store, BeadKind::Task, "A part", Some(&w.one));
    assert_eq!(effective(&w.store, &below).go, go_from(&w.one));

    // The Slayer rewrites the nearer bead: its go is void, and the go on the
    // Mission above does not step in.
    let update = maykr_core::BeadUpdate::new().title("Add another workspace");
    w.store
        .update(&Actor::Slayer, &w.one, update, t(2))
        .unwrap();
    let void = Go::Void {
        source: w.one.clone(),
        why: Void::ContentChanged {
            fields: vec!["title"],
        },
    };
    assert_eq!(effective(&w.store, &w.one).go, void);
    assert_eq!(effective(&w.store, &below).go, void);
    assert_eq!(effective(&w.store, &w.two).go, go_from(&w.mission));
}

#[test]
fn a_go_label_without_a_record_of_what_was_approved_is_void() {
    let mut w = world();
    w.store
        .add_label(&Actor::Slayer, &w.mission, STEER_GO, t(1))
        .unwrap();
    let void = Go::Void {
        source: w.mission.clone(),
        why: Void::NoRecord,
    };
    assert_eq!(effective(&w.store, &w.mission).go, void);
    assert_eq!(effective(&w.store, &w.one).go, void);
    assert!(!effective(&w.store, &w.one).go_in_effect());
}

#[test]
fn a_comment_is_never_steering() {
    let mut w = world();
    w.store
        .comment(&Actor::Slayer, &w.mission, None, "go", t(1))
        .unwrap();
    w.store
        .comment(&Actor::Slayer, &w.mission, None, "steer:hold", t(2))
        .unwrap();
    let found = effective(&w.store, &w.one);
    assert_eq!(found.go, Go::Missing);
    assert_eq!(found.hold, None);
}

#[test]
fn an_unknown_bead_is_not_found() {
    let w = world();
    let unknown = parsed("no-such-bead");
    assert_eq!(
        Steering::default().effective(&w.store, &unknown),
        Err(BeadError::NotFound { id: unknown })
    );
}

#[test]
fn what_is_in_effect_fills_the_context_of_the_rule_matcher() {
    let mut w = world();
    let mut context = MatchContext::new(parsed("maykr"));
    effective(&w.store, &w.one).fill(&mut context);
    assert!(!context.go);
    assert!(!context.hold);

    steer(&mut w.store, Action::Go, &w.mission);
    effective(&w.store, &w.one).fill(&mut context);
    assert!(context.go);
    assert!(!context.hold);

    steer(&mut w.store, Action::Hold, &w.mission);
    effective(&w.store, &w.one).fill(&mut context);
    assert!(context.go);
    assert!(context.hold);

    steer(&mut w.store, Action::ClearGo, &w.mission);
    effective(&w.store, &w.one).fill(&mut context);
    assert!(!context.go);
    assert!(context.hold);
}

#[test]
fn the_sources_read_as_plain_text() {
    let mut w = world();
    assert_eq!(effective(&w.store, &w.one).go.to_string(), "no go");
    steer(&mut w.store, Action::Go, &w.mission);
    assert_eq!(
        effective(&w.store, &w.one).go.to_string(),
        format!("go from {}", w.mission)
    );
}
