use maykr_core::{IncidentId, IncidentStatus, ParseError, ServiceId};

use crate::text_round_trip;

#[test]
fn an_id_of_the_pager_is_made_of_letters_digits_dashes_and_underscores() {
    for text in ["QTEST01", "ptest01", "Q-1_b", "7"] {
        text_round_trip::<IncidentId>(text);
        text_round_trip::<ServiceId>(text);
    }
    // It stands in an address and in a title: nothing in it leads out.
    let bad = [
        ("Q/1", '/'),
        ("Q?a=b", '?'),
        ("Q%2f", '%'),
        ("..", '.'),
        ("Q 1", ' '),
        ("Q\n1", '\n'),
        ("Qä", 'ä'),
        ("Q:1", ':'),
    ];
    for (text, found) in bad {
        let what = "incident id";
        let refused = Err(ParseError::BadChar { what, found });
        assert_eq!(text.parse::<IncidentId>(), refused, "{text:?}");
        let what = "service id";
        let refused = Err(ParseError::BadChar { what, found });
        assert_eq!(text.parse::<ServiceId>(), refused, "{text:?}");
    }
}

#[test]
fn an_id_of_the_pager_has_one_to_64_characters() {
    let what = "incident id";
    assert_eq!("".parse::<IncidentId>(), Err(ParseError::Empty { what }));
    text_round_trip::<IncidentId>(&"Q".repeat(64));
    assert_eq!(
        "Q".repeat(65).parse::<IncidentId>(),
        Err(ParseError::TooLong { what, max: 64 })
    );
}

#[test]
fn an_incident_rings_is_taken_or_is_over() {
    let words: Vec<&str> = IncidentStatus::ALL.iter().map(|s| s.as_str()).collect();
    assert_eq!(words, ["triggered", "acknowledged", "resolved"]);
    for word in words {
        text_round_trip::<IncidentStatus>(word);
    }
    let input = "open".to_owned();
    assert_eq!(
        "open".parse::<IncidentStatus>(),
        Err(ParseError::Unknown {
            what: "incident status",
            input
        })
    );
}
