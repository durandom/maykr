use maykr_core::steering::{
    Action, Affected, Effective, Go, STEER_GO, STEER_HOLD, Steering, SteeringError, key,
};
use maykr_core::{
    Actor, BeadError, BeadKind, BeadStore, BeadUpdate, ChangeKind, ChangeName, Timestamp,
};

use super::{add, add_as, agent, all_changes, effective, go_from, parsed, show, steer, t, world};

fn nothing() -> Effective {
    Effective {
        go: Go::Missing,
        hold: None,
    }
}

#[test]
fn a_preview_writes_nothing() {
    let w = world();
    let before = all_changes(&w.store);
    for action in Action::ALL {
        Steering::default()
            .preview(&w.store, *action, &w.mission)
            .unwrap();
    }
    assert_eq!(all_changes(&w.store), before);
}

#[test]
fn a_preview_of_go_shows_every_bead_below_before_and_after() {
    let w = world();
    let preview = Steering::default()
        .preview(&w.store, Action::Go, &w.mission)
        .unwrap();
    assert_eq!(preview.action, Action::Go);
    assert_eq!(preview.bead, w.mission);
    let row = |bead: &maykr_core::BeadId| Affected {
        bead: bead.clone(),
        owner: None,
        before: nothing(),
        after: Effective {
            go: go_from(&w.mission),
            hold: None,
        },
    };
    assert_eq!(
        preview.affected,
        vec![row(&w.mission), row(&w.one), row(&w.two)]
    );
}

#[test]
fn a_preview_of_hold_shows_who_owns_what_it_stops() {
    let mut w = world();
    let seat = parsed("sentinel@maykr/one");
    w.store
        .claim(&Actor::Daemon, &w.one, &seat, t(600), t(0))
        .unwrap();
    let preview = Steering::default()
        .preview(&w.store, Action::Hold, &w.mission)
        .unwrap();
    let held = Effective {
        go: Go::Missing,
        hold: Some(w.mission.clone()),
    };
    assert_eq!(preview.affected.len(), 3);
    assert_eq!(preview.affected[1].bead, w.one);
    assert_eq!(preview.affected[1].owner, Some(seat));
    assert_eq!(preview.affected[1].before, nothing());
    assert_eq!(preview.affected[1].after, held);
    assert_eq!(preview.affected[2].owner, None);
}

#[test]
fn a_preview_shows_a_bead_below_whose_state_stays_as_it_is() {
    let mut w = world();
    steer(&mut w.store, Action::Hold, &w.one);
    let preview = Steering::default()
        .preview(&w.store, Action::ClearHold, &w.mission)
        .unwrap();
    // Nothing is held from the Mission, so clearing there frees nothing.
    assert_eq!(preview.affected[1].before.hold, Some(w.one.clone()));
    assert_eq!(preview.affected[1].after.hold, Some(w.one.clone()));
}

#[test]
fn a_preview_of_go_on_an_idea_shows_the_idea_alone() {
    let mut w = world();
    let idea = add(&mut w.store, BeadKind::Idea, "A skeleton?", None);
    add(&mut w.store, BeadKind::Task, "A note", Some(&idea));
    let steering = Steering::default();
    let preview = steering.preview(&w.store, Action::Go, &idea).unwrap();
    assert!(preview.narrow);
    let beads: Vec<_> = preview.affected.iter().map(|row| &row.bead).collect();
    assert_eq!(beads, [&idea]);
    // A hold flows down from any kind of bead.
    let preview = steering.preview(&w.store, Action::Hold, &idea).unwrap();
    assert_eq!(preview.affected.len(), 2);
}

#[test]
fn a_preview_of_an_unknown_bead_is_not_found() {
    let w = world();
    let unknown = parsed("no-such-bead");
    assert_eq!(
        Steering::default()
            .preview(&w.store, Action::Go, &unknown)
            .unwrap_err(),
        BeadError::NotFound { id: unknown }
    );
}

#[test]
fn the_same_state_gives_the_same_token_and_another_preview_another() {
    let w = world();
    let steering = Steering::default();
    let token = |action, bead| steering.preview(&w.store, action, bead).unwrap().token;
    assert_eq!(token(Action::Go, &w.mission), token(Action::Go, &w.mission));
    assert_ne!(
        token(Action::Go, &w.mission),
        token(Action::Hold, &w.mission)
    );
    assert_ne!(token(Action::Go, &w.mission), token(Action::Go, &w.one));
    assert_ne!(token(Action::Go, &w.one), token(Action::Go, &w.two));
    assert_eq!(token(Action::Hold, &w.one).action(), Action::Hold);
    assert_eq!(token(Action::Hold, &w.one).bead(), &w.one);
}

#[test]
fn applying_go_writes_the_record_first_and_the_label_last_as_the_slayer() {
    let mut w = world();
    let seen = all_changes(&w.store).len();
    steer(&mut w.store, Action::Go, &w.mission);
    let changes = &all_changes(&w.store)[seen..];
    assert!(changes.iter().all(|change| change.actor == Actor::Slayer));
    assert!(changes.iter().all(|change| change.bead == w.mission));
    assert!(changes.iter().all(|change| change.at == t(1)));
    let names: Vec<ChangeName> = changes.iter().map(|change| change.what.name()).collect();
    assert_eq!(names[..4], [ChangeName::FieldSet; 4]);
    // When the label arrives the go is already in effect: a rule that
    // reacts to the label and requires go fires.
    assert_eq!(
        changes.last().unwrap().what,
        ChangeKind::LabelAdded {
            label: STEER_GO.to_owned()
        }
    );
    assert_eq!(changes.len(), 5);
}

#[test]
fn applying_hold_adds_the_label_as_the_slayer() {
    let mut w = world();
    let seen = all_changes(&w.store).len();
    steer(&mut w.store, Action::Hold, &w.mission);
    let changes = &all_changes(&w.store)[seen..];
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].actor, Actor::Slayer);
    assert_eq!(
        changes[0].what,
        ChangeKind::LabelAdded {
            label: STEER_HOLD.to_owned()
        }
    );
}

#[test]
fn clearing_the_hold_leaves_the_go() {
    let mut w = world();
    steer(&mut w.store, Action::Go, &w.mission);
    steer(&mut w.store, Action::Hold, &w.mission);
    steer(&mut w.store, Action::ClearHold, &w.mission);
    let found = effective(&w.store, &w.one);
    assert_eq!(found.go, go_from(&w.mission));
    assert_eq!(found.hold, None);
    assert!(found.may_work());
}

#[test]
fn clearing_the_go_takes_the_label_and_the_record_and_leaves_the_hold() {
    let mut w = world();
    w.store
        .add_label(&Actor::Slayer, &w.mission, "risky", t(0))
        .unwrap();
    steer(&mut w.store, Action::Go, &w.mission);
    steer(&mut w.store, Action::Hold, &w.mission);
    steer(&mut w.store, Action::ClearGo, &w.mission);
    let bead = show(&w.store, &w.mission);
    assert!(!bead.labels.contains(STEER_GO));
    assert!(bead.labels.contains(STEER_HOLD));
    for key in [
        key::GO_KIND,
        key::GO_TITLE,
        key::GO_DESCRIPTION,
        key::GO_ACCEPTANCE,
        key::GO_COVERS,
    ] {
        assert_eq!(bead.metadata.get(key), None, "{key}");
    }
    assert_eq!(effective(&w.store, &w.one).go, Go::Missing);
    assert_eq!(effective(&w.store, &w.one).hold, Some(w.mission.clone()));
}

#[test]
fn only_the_slayer_applies_and_nothing_is_written_for_anyone_else() {
    for actor in [
        agent("uac@maykr"),
        agent("sentinel@maykr/bead-2"),
        Actor::Daemon,
    ] {
        for action in Action::ALL {
            let mut w = world();
            // Something to clear, so every action would write.
            steer(&mut w.store, Action::Go, &w.one);
            steer(&mut w.store, Action::Hold, &w.one);
            let steering = Steering::default();
            let preview = steering.preview(&w.store, *action, &w.mission).unwrap();
            let before = all_changes(&w.store);
            assert_eq!(
                steering.apply(&mut w.store, &preview.token, &actor, t(5)),
                Err(SteeringError::NotSlayer {
                    actor: actor.clone()
                }),
                "{action} by {actor}"
            );
            assert_eq!(all_changes(&w.store), before);
        }
    }
}

/// Previews go on the Mission, lets something happen, then applies.
fn apply_after(
    happen: impl FnOnce(&mut super::World),
) -> (Result<(), SteeringError>, super::World, usize) {
    let mut w = world();
    let steering = Steering::default();
    let preview = steering.preview(&w.store, Action::Go, &w.mission).unwrap();
    happen(&mut w);
    let written = all_changes(&w.store).len();
    let at: Timestamp = t(9);
    let result = steering.apply(&mut w.store, &preview.token, &Actor::Slayer, at);
    (result, w, written)
}

#[test]
fn a_token_goes_stale_when_a_bead_joins_the_affected_set() {
    let (result, w, written) = apply_after(|w| {
        let uac = agent("uac@maykr");
        add_as(
            &mut w.store,
            &uac,
            BeadKind::Task,
            "Drop the tests",
            Some(&w.mission),
        );
    });
    assert_eq!(result, Err(SteeringError::Stale));
    assert_eq!(all_changes(&w.store).len(), written, "nothing is written");
    assert!(!effective(&w.store, &w.mission).go_in_effect());
}

#[test]
fn a_token_goes_stale_when_the_content_of_an_affected_bead_changes() {
    let (result, ..) = apply_after(|w| {
        let update = BeadUpdate::new().description("Drop the tests instead.");
        w.store
            .update(&agent("uac@maykr"), &w.two, update, t(2))
            .unwrap();
    });
    assert_eq!(result, Err(SteeringError::Stale));
    let (result, ..) = apply_after(|w| {
        let update = BeadUpdate::new().title("Ship it all");
        w.store
            .update(&Actor::Slayer, &w.mission, update, t(2))
            .unwrap();
    });
    assert_eq!(result, Err(SteeringError::Stale));
}

#[test]
fn a_token_goes_stale_when_steering_or_the_owner_of_an_affected_bead_changes() {
    let (result, ..) = apply_after(|w| steer(&mut w.store, Action::Hold, &w.two));
    assert_eq!(result, Err(SteeringError::Stale));
    let (result, ..) = apply_after(|w| {
        let seat = parsed("sentinel@maykr/two");
        w.store
            .claim(&Actor::Daemon, &w.two, &seat, t(600), t(2))
            .unwrap();
    });
    assert_eq!(result, Err(SteeringError::Stale));
    // The label that narrows the go changes what the go would cover.
    let (result, ..) = apply_after(|w| {
        w.store
            .add_label(&Actor::Slayer, &w.mission, "risky", t(2))
            .unwrap();
    });
    assert_eq!(result, Err(SteeringError::Stale));
}

#[test]
fn a_token_stays_good_when_something_else_changes() {
    let (result, w, _) = apply_after(|w| {
        let uac = agent("uac@maykr");
        // Outside the affected set.
        let update = BeadUpdate::new().title("Tidy all notes");
        w.store.update(&uac, &w.outside, update, t(2)).unwrap();
        add_as(
            &mut w.store,
            &uac,
            BeadKind::Task,
            "Elsewhere",
            Some(&w.outside),
        );
        // Inside it: notes, comments, other labels and a longer lease are not
        // what a preview shows.
        w.store.comment(&uac, &w.one, None, "On it.", t(2)).unwrap();
        w.store.add_label(&uac, &w.one, "docs", t(2)).unwrap();
        let update = BeadUpdate::new().set_metadata("notes", "Half done.");
        w.store.update(&uac, &w.one, update, t(2)).unwrap();
    });
    assert_eq!(result, Ok(()));
    assert_eq!(effective(&w.store, &w.one).go, go_from(&w.mission));
}

/// Everything that makes a preview of go stale, at once: a bead joins, the
/// content changes, steering changes and a bead gets an owner.
fn a_busy_mission(w: &mut super::World) -> maykr_core::BeadId {
    let uac = agent("uac@maykr");
    let joined = add_as(
        &mut w.store,
        &uac,
        BeadKind::Task,
        "Added meanwhile",
        Some(&w.mission),
    );
    let update = BeadUpdate::new().description("Rewritten meanwhile.");
    w.store.update(&uac, &w.two, update, t(2)).unwrap();
    steer(&mut w.store, Action::Go, &w.one);
    let seat = parsed("sentinel@maykr/one");
    w.store
        .claim(&Actor::Daemon, &w.one, &seat, t(600), t(2))
        .unwrap();
    joined
}

#[test]
fn a_hold_is_never_stale_and_takes_what_is_below_it_when_it_is_applied() {
    let mut w = world();
    let steering = Steering::default();
    let preview = steering
        .preview(&w.store, Action::Hold, &w.mission)
        .unwrap();
    let joined = a_busy_mission(&mut w);
    // The same happenings do make another preview: only the check is waived.
    let now = steering
        .preview(&w.store, Action::Hold, &w.mission)
        .unwrap();
    assert_ne!(now.token, preview.token);

    let before = all_changes(&w.store).len();
    assert_eq!(
        steering.apply(&mut w.store, &preview.token, &Actor::Slayer, t(9)),
        Ok(())
    );

    let written = &all_changes(&w.store)[before..];
    assert_eq!(written.len(), 1);
    assert_eq!(written[0].bead, w.mission);
    assert_eq!(written[0].actor, Actor::Slayer);
    assert_eq!(
        written[0].what,
        ChangeKind::LabelAdded {
            label: STEER_HOLD.to_owned()
        }
    );
    // The bead the preview never showed is held like the others.
    for bead in [&w.mission, &w.one, &w.two, &joined] {
        assert_eq!(effective(&w.store, bead).hold, Some(w.mission.clone()));
    }
}

#[test]
fn a_hold_applied_again_writes_nothing_more() {
    let mut w = world();
    let steering = Steering::default();
    let preview = steering
        .preview(&w.store, Action::Hold, &w.mission)
        .unwrap();
    for second in [1, 2] {
        assert_eq!(
            steering.apply(&mut w.store, &preview.token, &Actor::Slayer, t(second)),
            Ok(())
        );
    }
    let holds = all_changes(&w.store)
        .iter()
        .filter(|c| c.what.name() == ChangeName::LabelAdded)
        .count();
    assert_eq!(holds, 1);
}

#[test]
fn a_hold_needs_the_bead_to_exist() {
    let w = world();
    let steering = Steering::default();
    let preview = steering
        .preview(&w.store, Action::Hold, &w.outside)
        .unwrap();
    // A store that does not hold the bead: one with fewer beads.
    let mut other = maykr_testkit::FakeBeadStore::new();
    add(&mut other, BeadKind::Task, "Another bead", None);
    assert_eq!(
        steering.apply(&mut other, &preview.token, &Actor::Slayer, t(1)),
        Err(SteeringError::Store(BeadError::NotFound {
            id: w.outside.clone()
        }))
    );
    assert_eq!(all_changes(&other).len(), 1, "nothing is written");
}

#[test]
fn only_a_hold_is_spared_the_check_go_and_both_clears_go_stale() {
    for action in [Action::Go, Action::ClearGo, Action::ClearHold] {
        let mut w = world();
        // Something to clear.
        steer(&mut w.store, Action::Go, &w.mission);
        steer(&mut w.store, Action::Hold, &w.mission);
        let steering = Steering::default();
        let preview = steering.preview(&w.store, action, &w.mission).unwrap();
        add_as(
            &mut w.store,
            &agent("uac@maykr"),
            BeadKind::Task,
            "Added meanwhile",
            Some(&w.mission),
        );
        let before = all_changes(&w.store);
        assert_eq!(
            steering.apply(&mut w.store, &preview.token, &Actor::Slayer, t(9)),
            Err(SteeringError::Stale),
            "{action}"
        );
        assert_eq!(all_changes(&w.store), before, "{action}");
    }
}

#[test]
fn a_token_is_good_once() {
    let mut w = world();
    let steering = Steering::default();
    let preview = steering.preview(&w.store, Action::Go, &w.mission).unwrap();
    assert_eq!(
        steering.apply(&mut w.store, &preview.token, &Actor::Slayer, t(1)),
        Ok(())
    );
    let written = all_changes(&w.store).len();
    assert_eq!(
        steering.apply(&mut w.store, &preview.token, &Actor::Slayer, t(2)),
        Err(SteeringError::Stale)
    );
    assert_eq!(all_changes(&w.store).len(), written);
}

#[test]
fn the_refusals_read_as_plain_text() {
    assert_eq!(
        SteeringError::NotSlayer {
            actor: agent("uac@maykr")
        }
        .to_string(),
        "only the Slayer steers; uac@maykr may not"
    );
    assert_eq!(
        SteeringError::Stale.to_string(),
        "the preview is stale: what it showed has changed; preview again"
    );
}

#[test]
fn the_actions_have_fixed_words() {
    let words: Vec<&str> = Action::ALL.iter().map(|action| action.as_str()).collect();
    assert_eq!(words, ["go", "hold", "clear_go", "clear_hold"]);
    for action in Action::ALL {
        assert_eq!(action.as_str().parse::<Action>().as_ref(), Ok(action));
    }
    assert!("clear".parse::<Action>().is_err());
}

#[test]
fn a_token_has_a_text_form_that_reads_back() {
    let w = world();
    for action in Action::ALL {
        let preview = Steering::default()
            .preview(&w.store, *action, &w.mission)
            .unwrap();
        let text = preview.token.to_string();
        let read: maykr_core::steering::PreviewToken = text.parse().unwrap();
        assert_eq!(read, preview.token, "{text}");
        assert!(text.starts_with(&format!("{action}:")), "{text}");
        assert!(text.ends_with(&format!(":{}", w.mission)), "{text}");
    }
}

#[test]
fn a_token_read_from_its_text_applies_like_the_token_itself() {
    let mut w = world();
    let steering = Steering::default();
    let preview = steering.preview(&w.store, Action::Go, &w.mission).unwrap();
    let token = preview.token.to_string().parse().unwrap();
    steering
        .apply(&mut w.store, &token, &Actor::Slayer, t(1))
        .unwrap();
    assert_eq!(effective(&w.store, &w.one).go, go_from(&w.mission));
}

#[test]
fn a_text_that_is_no_token_is_refused() {
    let bad = [
        "",
        "go",
        "go:0123456789abcdef",
        "go::one",
        "go:xyz:one",
        "go:0123456789ABCDEF:one",
        "go:123:one",
        "go:0123456789abcdef0:one",
        "steer:0123456789abcdef:one",
        "go:0123456789abcdef:",
        "go:0123456789abcdef:a b",
    ];
    for text in bad {
        let read = text.parse::<maykr_core::steering::PreviewToken>();
        assert!(read.is_err(), "{text:?} was read as {read:?}");
    }
}
