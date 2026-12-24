use maykr_core::{Report, WaitingOn};

use crate::{HEAD, json_rejected, json_round_trip, parsed};

#[test]
fn a_done_report_round_trips() {
    assert_eq!(
        json_round_trip(&Report::Done { head: None }),
        r#"{"type":"done","head":null}"#
    );
    assert_eq!(
        json_round_trip(&Report::Done {
            head: Some(parsed(HEAD))
        }),
        format!(r#"{{"type":"done","head":"{HEAD}"}}"#)
    );
}

#[test]
fn a_waiting_report_round_trips() {
    assert_eq!(
        json_round_trip(&Report::Waiting {
            on: WaitingOn::Bead {
                bead: parsed("maykr-13")
            }
        }),
        r#"{"type":"waiting","on":{"type":"bead","bead":"maykr-13"}}"#
    );
    assert_eq!(
        json_round_trip(&Report::Waiting {
            on: WaitingOn::Seat {
                seat: parsed("uac@maykr")
            }
        }),
        r#"{"type":"waiting","on":{"type":"seat","seat":"uac@maykr"}}"#
    );
    assert_eq!(
        json_round_trip(&Report::Waiting {
            on: WaitingOn::Slayer
        }),
        r#"{"type":"waiting","on":{"type":"slayer"}}"#
    );
}

#[test]
fn a_gave_up_report_round_trips() {
    assert_eq!(
        json_round_trip(&Report::GaveUp {
            reason: "the acceptance test contradicts itself".to_owned()
        }),
        r#"{"type":"gave_up","reason":"the acceptance test contradicts itself"}"#
    );
}

#[test]
fn a_done_report_without_a_head_field_has_no_head() {
    let report: Report = serde_json::from_str(r#"{"type":"done"}"#).unwrap();
    assert_eq!(report, Report::Done { head: None });
}

#[test]
fn a_malformed_report_is_rejected() {
    json_rejected::<Report>(r#"{"type":"crashed"}"#);
    json_rejected::<Report>(r#"{"type":"waiting"}"#);
    json_rejected::<Report>(r#"{"type":"waiting","on":"slayer"}"#);
    json_rejected::<Report>(r#"{"type":"waiting","on":{"type":"nobody"}}"#);
    json_rejected::<Report>(r#"{"type":"gave_up"}"#);
    json_rejected::<Report>(r#""done""#);
    assert!(json_rejected::<Report>(r#"{"type":"done","head":"main"}"#).contains("commit id"));
    assert!(
        json_rejected::<Report>(r#"{"type":"waiting","on":{"type":"bead","bead":"a b"}}"#)
            .contains("bead id")
    );
    assert!(
        json_rejected::<Report>(r#"{"type":"waiting","on":{"type":"seat","seat":"uac"}}"#)
            .contains("seat address")
    );
}
