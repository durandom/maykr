use maykr_core::{
    BeadError, BeadKind, BeadState, BeadStore, ClaimNumber, Owner, ParseError, Timestamp, field,
};

use crate::{json_rejected, json_round_trip, parsed, text_round_trip};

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

#[test]
fn a_metadata_field_name_cannot_be_taken_for_a_plain_field() {
    assert_eq!(field::metadata("head"), "metadata.head");
    assert_ne!(field::metadata(field::TITLE), field::TITLE);
    assert!(field::metadata("").starts_with(field::METADATA_PREFIX));
}

#[test]
fn a_refused_claim_names_the_owner_in_its_text() {
    let error = BeadError::AlreadyOwned {
        id: parsed("maykr-12"),
        owner: Owner {
            seat: parsed("sentinel@maykr/maykr-12"),
            claim: ClaimNumber(3),
            lease_until: Timestamp::from_unix_millis(1_798_000_600_000),
        },
    };
    assert_eq!(
        error.to_string(),
        "bead maykr-12 is owned by sentinel@maykr/maykr-12 under claim 3 until 1798000600000"
    );
}

#[test]
fn open_children_are_listed_in_the_error_text() {
    let error = BeadError::OpenChildren {
        id: parsed("maykr-1"),
        open: vec![parsed("maykr-2"), parsed("maykr-3")],
    };
    assert_eq!(
        error.to_string(),
        "bead maykr-1 has children that are not closed: maykr-2, maykr-3"
    );
}

/// The facade can be held as a trait object: the daemon does not know which
/// store it talks to.
#[test]
fn the_bead_facade_is_object_safe() {
    fn _takes(_: &mut dyn BeadStore) {}
}
