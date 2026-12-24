//! Steering through the API: a preview in one call, the apply in another,
//! and only for the Slayer.

use maykr_api::{Credentials, ErrorCode, PreviewView, Reply, Verb};
use maykr_core::steering::Action;
use maykr_core::{Actor, BeadId, BeadStore, ChangeKind};

use super::{World, sentinel, t, world};

fn preview(w: &World, slayer: &Credentials, action: Action, bead: &BeadId) -> PreviewView {
    let bead = bead.clone();
    match w.call(slayer, Verb::Preview { action, bead }) {
        Ok(Reply::Preview(preview)) => *preview,
        other => panic!("no preview: {other:?}"),
    }
}

#[test]
fn a_preview_shows_the_affected_beads_and_writes_nothing() {
    let w = world();
    let slayer = w.slayer();
    let session = w.sentinel_at_work(&w.one);
    w.call(&session, Verb::Brief { summon: None }).unwrap();
    let before = w.changes();
    let hold = preview(&w, &slayer, Action::Hold, &w.mission);
    assert_eq!(w.changes(), before);
    assert_eq!((hold.action, &hold.bead), (Action::Hold, &w.mission));
    assert_eq!(hold.changed, 3);
    let rows: Vec<_> = hold
        .affected
        .iter()
        .map(|row| (&row.bead, row.title.as_str()))
        .collect();
    assert_eq!(
        rows,
        [
            (&w.mission, "Ship the skeleton"),
            (&w.one, "Add the workspace"),
            (&w.two, "Add the check")
        ]
    );
    // Whose session a hold stops.
    assert_eq!(hold.affected[1].owner, Some(sentinel(&w.one)));
    assert_eq!(hold.affected[1].before.hold, None);
    assert_eq!(hold.affected[1].after.hold, Some(w.mission.clone()));
    assert!(hold.affected[1].after.go_in_effect);
    assert!(hold.token.starts_with("hold:"));
}

#[test]
fn the_slayer_applies_what_the_preview_showed_and_it_is_the_slayers_write() {
    let w = world();
    let slayer = w.slayer();
    let hold = preview(&w, &slayer, Action::Hold, &w.mission);
    let before = w.last_change();
    let applied = w.call(&slayer, Verb::Apply { token: hold.token });
    assert_eq!(
        applied,
        Ok(Reply::Applied {
            action: Action::Hold,
            bead: w.mission.clone()
        })
    );
    let after: Vec<_> = w.changes().into_iter().filter(|c| c.seq > before).collect();
    let [change] = &after[..] else {
        panic!("one label: {after:?}");
    };
    assert_eq!(change.actor, Actor::Slayer);
    let label = "steer:hold".to_owned();
    assert_eq!(change.what, ChangeKind::LabelAdded { label });
    assert!(
        w.store()
            .show(&w.mission)
            .unwrap()
            .labels
            .contains("steer:hold")
    );
}

#[test]
fn a_go_whose_preview_is_stale_is_refused_and_a_hold_never_is() {
    let w = world();
    let slayer = w.slayer();
    let clear = preview(&w, &slayer, Action::ClearGo, &w.mission);
    let hold = preview(&w, &slayer, Action::Hold, &w.mission);
    // A bead joins the Mission between the preview and the apply.
    let create = Verb::Create {
        kind: maykr_core::BeadKind::Task,
        title: "One more".to_owned(),
        description: String::new(),
        acceptance: String::new(),
        parent: Some(w.mission.clone()),
    };
    w.call(&slayer, create).unwrap();
    let before = w.changes();
    assert_eq!(
        w.refused(&slayer, Verb::Apply { token: clear.token }),
        ErrorCode::Stale
    );
    assert_eq!(w.changes(), before);
    assert!(w.call(&slayer, Verb::Apply { token: hold.token }).is_ok());
}

#[test]
fn a_text_that_is_no_preview_token_is_a_bad_request() {
    let w = world();
    let slayer = w.slayer();
    for token in ["", "go", "go:xyz:one", "yes"] {
        let apply = Verb::Apply {
            token: token.to_owned(),
        };
        assert_eq!(
            w.refused(&slayer, apply),
            ErrorCode::BadRequest,
            "{token:?}"
        );
    }
    // A token nobody previewed, of the right form.
    let apply = Verb::Apply {
        token: format!("go:0000000000000000:{}", w.two),
    };
    assert_eq!(w.refused(&slayer, apply), ErrorCode::Stale);
}

#[test]
fn a_go_by_the_slayer_through_the_api_starts_the_work() {
    let w = world();
    let slayer = w.slayer();
    let create = Verb::Create {
        kind: maykr_core::BeadKind::Epic,
        title: "One more Mission".to_owned(),
        description: String::new(),
        acceptance: String::new(),
        parent: None,
    };
    let Ok(Reply::Created { bead: epic }) = w.call(&slayer, create) else {
        panic!("no epic");
    };
    w.beat(t(1));
    assert_eq!(w.projects.mux().started(), []);
    let go = preview(&w, &slayer, Action::Go, &epic);
    assert!(!go.narrow);
    assert_eq!(go.changed, 1);
    w.call(&slayer, Verb::Apply { token: go.token }).unwrap();
    w.beat(t(2));
    assert!(w.running(&super::uac()).is_some());
}
