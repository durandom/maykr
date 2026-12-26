use maykr_core::{ParseError, SeatAddress};

use crate::{json_rejected, json_round_trip, parsed, text_round_trip};

#[test]
fn a_seat_of_a_project_round_trips() {
    let seat: SeatAddress = text_round_trip("uac@maykr");
    assert_eq!(seat.role, parsed("uac"));
    assert_eq!(seat.project, parsed("maykr"));
    assert_eq!(seat.bead, None);
}

#[test]
fn a_seat_of_a_bead_round_trips() {
    let seat: SeatAddress = text_round_trip("sentinel@maykr-2/vega-0h4c.106");
    assert_eq!(seat.role, parsed("sentinel"));
    assert_eq!(seat.project, parsed("maykr-2"));
    assert_eq!(seat.bead, Some(parsed("vega-0h4c.106")));
}

#[test]
fn a_seat_prints_what_it_is_built_from() {
    let seat = SeatAddress {
        role: parsed("sentinel"),
        project: parsed("maykr"),
        bead: Some(parsed("maykr-12")),
    };
    assert_eq!(seat.to_string(), "sentinel@maykr/maykr-12");
}

#[test]
fn the_title_of_a_seat_is_its_role_and_its_bead_when_it_has_one() {
    for (seat, title) in [
        ("uac@maykr", "uac"),
        ("sentinel@token-burn/tb-12", "sentinel tb-12"),
        ("sentinel@maykr-2/vega-0h4c.106", "sentinel vega-0h4c.106"),
    ] {
        let seat: SeatAddress = parsed(seat);
        assert_eq!(seat.title(), title);
        // It names no Project, so it can never pass for an address.
        assert!(seat.title().parse::<SeatAddress>().is_err());
    }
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
        ("@maykr", ParseError::Empty { what: "role name" }),
        (
            "uac@",
            ParseError::Empty {
                what: "project key",
            },
        ),
        ("uac@maykr/", ParseError::Empty { what: "bead id" }),
        (
            "uac@/maykr-12",
            ParseError::Empty {
                what: "project key",
            },
        ),
        (
            "UAC@maykr",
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
            "uac@maykr/a/b",
            ParseError::BadChar {
                what: "bead id",
                found: '/',
            },
        ),
        (
            "uac@maykr/a b",
            ParseError::BadChar {
                what: "bead id",
                found: ' ',
            },
        ),
        (
            " uac@maykr",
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
    let seat: SeatAddress = parsed("sentinel@maykr/maykr-12");
    assert_eq!(json_round_trip(&seat), r#""sentinel@maykr/maykr-12""#);
    let seat: SeatAddress = parsed("uac@maykr");
    assert_eq!(json_round_trip(&seat), r#""uac@maykr""#);
}

#[test]
fn a_malformed_seat_is_rejected_in_json() {
    assert!(json_rejected::<SeatAddress>(r#""uac""#).contains("seat address"));
    assert!(json_rejected::<SeatAddress>(r#""uac@Maykr""#).contains("project key"));
    json_rejected::<SeatAddress>(r#"{"role":"uac","project":"maykr"}"#);
}
