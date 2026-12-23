use vega_core::{BeadKind, BeadState, ParseError};

use crate::{json_rejected, json_round_trip, text_round_trip};

const KINDS: [(&str, BeadKind); 6] = [
    ("idea", BeadKind::Idea),
    ("epic", BeadKind::Epic),
    ("task", BeadKind::Task),
    ("bug", BeadKind::Bug),
    ("decision", BeadKind::Decision),
    ("tracker", BeadKind::Tracker),
];

#[test]
fn a_bead_kind_round_trips() {
    for (text, kind) in KINDS {
        assert_eq!(text_round_trip::<BeadKind>(text), kind);
        assert_eq!(json_round_trip(&kind), format!("\"{text}\""));
    }
}

#[test]
fn work_kinds_are_epic_task_and_bug() {
    let work: Vec<&str> = KINDS
        .iter()
        .filter(|(_, kind)| kind.is_work())
        .map(|(text, _)| *text)
        .collect();
    assert_eq!(work, ["epic", "task", "bug"]);
}

#[test]
fn an_unknown_bead_kind_is_rejected() {
    for text in ["", "message", "Task", "task ", "feature"] {
        assert_eq!(
            text.parse::<BeadKind>(),
            Err(ParseError::Unknown {
                what: "bead kind",
                input: text.to_owned()
            }),
            "{text:?}"
        );
    }
    assert!(json_rejected::<BeadKind>(r#""message""#).contains("bead kind"));
    json_rejected::<BeadKind>("1");
}

#[test]
fn a_bead_state_round_trips() {
    for (text, state) in [
        ("open", BeadState::Open),
        ("in_progress", BeadState::InProgress),
        ("closed", BeadState::Closed),
    ] {
        assert_eq!(text_round_trip::<BeadState>(text), state);
        assert_eq!(json_round_trip(&state), format!("\"{text}\""));
    }
}

#[test]
fn an_unknown_bead_state_is_rejected() {
    for text in ["", "in progress", "in-progress", "ready", "done", "Open"] {
        assert_eq!(
            text.parse::<BeadState>(),
            Err(ParseError::Unknown {
                what: "bead state",
                input: text.to_owned()
            }),
            "{text:?}"
        );
    }
    assert!(json_rejected::<BeadState>(r#""ready""#).contains("bead state"));
}
