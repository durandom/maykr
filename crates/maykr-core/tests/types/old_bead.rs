use maykr_core::{Backlog, BeadKind, LeftOut, OldBead, OldComment, Timestamp};

use crate::{json_rejected, json_round_trip, parsed};

#[test]
fn an_old_bead_reads_back_from_its_json_which_holds_only_what_there_is() {
    let plain = OldBead::new(parsed("shop-1"), BeadKind::Task, "Add the cart");
    assert_eq!(
        json_round_trip(&plain),
        r#"{"id":"shop-1","kind":"task","title":"Add the cart","was":"task"}"#
    );
    let full = OldBead {
        closed: true,
        description: "Why.".to_owned(),
        acceptance: "Done when it adds.".to_owned(),
        parent: Some(parsed("shop-0")),
        dependencies: [parsed("shop-2"), parsed("shop-3")].into(),
        labels: ["risky".to_owned()].into(),
        comments: vec![OldComment {
            at: Timestamp::from_unix_millis(1_700_000_000_123),
            text: "ada: Seen.".to_owned(),
        }],
        was: "feature, closed".to_owned(),
        ..plain
    };
    let backlog = Backlog {
        beads: vec![full],
        left_out: vec![LeftOut {
            what: "steering labels".to_owned(),
            count: 2,
        }],
    };
    let json = json_round_trip(&backlog);
    assert!(json.ends_with(r#""left_out":[{"what":"steering labels","count":2}]}"#));
}

/// A field a newer client knows and the daemon does not would be lost
/// without a word.
#[test]
fn an_old_bead_with_a_field_nobody_knows_is_rejected() {
    let json = r#"{"id":"shop-1","kind":"task","title":"T","was":"task","owner":"ada"}"#;
    assert!(json_rejected::<OldBead>(json).contains("unknown field `owner`"));
}
