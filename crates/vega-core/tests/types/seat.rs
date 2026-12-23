use vega_core::{ParseError, SeatAddress};

use crate::{json_rejected, json_round_trip, parsed, text_round_trip};

#[test]
fn a_seat_of_a_project_round_trips() {
    let seat: SeatAddress = text_round_trip("uac@vega");
    assert_eq!(seat.role, parsed("uac"));
    assert_eq!(seat.project, parsed("vega"));
    assert_eq!(seat.bead, None);
}

#[test]
fn a_seat_of_a_bead_round_trips() {
    let seat: SeatAddress = text_round_trip("sentinel@vega-2/vega-0h4c.106");
    assert_eq!(seat.role, parsed("sentinel"));
    assert_eq!(seat.project, parsed("vega-2"));
    assert_eq!(seat.bead, Some(parsed("vega-0h4c.106")));
}

#[test]
fn a_seat_prints_what_it_is_built_from() {
    let seat = SeatAddress {
        role: parsed("sentinel"),
        project: parsed("vega"),
        bead: Some(parsed("vega-12")),
    };
    assert_eq!(seat.to_string(), "sentinel@vega/vega-12");
}

#[test]
fn a_seat_rejects_malformed_text() {
    let cases = [
        (
            "",
            ParseError::MissingSeparator {
                what: "seat address",
                missing: '@',
            },
        ),
        (
            "uac",
            ParseError::MissingSeparator {
                what: "seat address",
                missing: '@',
            },
        ),
        ("@vega", ParseError::Empty { what: "role name" }),
        (
            "uac@",
            ParseError::Empty {
                what: "project key",
            },
        ),
        ("uac@vega/", ParseError::Empty { what: "bead id" }),
        (
            "uac@/vega-12",
            ParseError::Empty {
                what: "project key",
            },
        ),
        (
            "UAC@vega",
            ParseError::BadChar {
                what: "role name",
                found: 'U',
            },
        ),
        (
            "uac@ve@ga",
            ParseError::BadChar {
                what: "project key",
                found: '@',
            },
        ),
        (
            "uac@vega/a/b",
            ParseError::BadChar {
                what: "bead id",
                found: '/',
            },
        ),
        (
            "uac@vega/a b",
            ParseError::BadChar {
                what: "bead id",
                found: ' ',
            },
        ),
        (
            " uac@vega",
            ParseError::BadChar {
                what: "role name",
                found: ' ',
            },
        ),
    ];
    for (text, error) in cases {
        assert_eq!(text.parse::<SeatAddress>(), Err(error), "{text:?}");
    }
}

#[test]
fn a_seat_is_a_json_string() {
    let seat: SeatAddress = parsed("sentinel@vega/vega-12");
    assert_eq!(json_round_trip(&seat), r#""sentinel@vega/vega-12""#);
    let seat: SeatAddress = parsed("uac@vega");
    assert_eq!(json_round_trip(&seat), r#""uac@vega""#);
}

#[test]
fn a_malformed_seat_is_rejected_in_json() {
    assert!(json_rejected::<SeatAddress>(r#""uac""#).contains("seat address"));
    assert!(json_rejected::<SeatAddress>(r#""uac@Vega""#).contains("project key"));
    json_rejected::<SeatAddress>(r#"{"role":"uac","project":"vega"}"#);
}
