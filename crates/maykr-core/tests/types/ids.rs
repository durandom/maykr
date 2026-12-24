use maykr_core::{
    ArenaName, BeadId, CommitId, ParseError, ProjectKey, RoleName, RuleId, SessionId,
};

use crate::{HEAD, json_rejected, json_round_trip, text_round_trip};

#[test]
fn slugs_round_trip_as_text() {
    for text in ["maykr", "maykr-2", "2fast", "a", "a-b-c", "x1"] {
        text_round_trip::<ProjectKey>(text);
        text_round_trip::<RoleName>(text);
        text_round_trip::<ArenaName>(text);
        text_round_trip::<RuleId>(text);
    }
}

#[test]
fn a_slug_of_64_bytes_is_the_longest() {
    let longest = "a".repeat(64);
    text_round_trip::<ProjectKey>(&longest);
    let too_long = "a".repeat(65);
    assert_eq!(
        too_long.parse::<ProjectKey>(),
        Err(ParseError::TooLong {
            what: "project key",
            max: 64
        })
    );
}

#[test]
fn a_project_key_rejects_malformed_text() {
    let cases = [
        (
            "",
            ParseError::Empty {
                what: "project key",
            },
        ),
        (
            "Maykr",
            ParseError::BadChar {
                what: "project key",
                found: 'M',
            },
        ),
        (
            "ve ga",
            ParseError::BadChar {
                what: "project key",
                found: ' ',
            },
        ),
        (
            "maykr_2",
            ParseError::BadChar {
                what: "project key",
                found: '_',
            },
        ),
        (
            "ve@ga",
            ParseError::BadChar {
                what: "project key",
                found: '@',
            },
        ),
        (
            "ve/ga",
            ParseError::BadChar {
                what: "project key",
                found: '/',
            },
        ),
        (
            "vegä",
            ParseError::BadChar {
                what: "project key",
                found: 'ä',
            },
        ),
        (
            "-maykr",
            ParseError::LeadingDash {
                what: "project key",
            },
        ),
    ];
    for (text, error) in cases {
        assert_eq!(text.parse::<ProjectKey>(), Err(error), "{text:?}");
    }
}

#[test]
fn each_slug_type_names_itself_in_its_error() {
    assert_eq!(
        "".parse::<RoleName>(),
        Err(ParseError::Empty { what: "role name" })
    );
    assert_eq!(
        "Uac".parse::<RoleName>(),
        Err(ParseError::BadChar {
            what: "role name",
            found: 'U'
        })
    );
    assert_eq!(
        "".parse::<ArenaName>(),
        Err(ParseError::Empty { what: "arena name" })
    );
    assert_eq!(
        "r 1".parse::<RuleId>(),
        Err(ParseError::BadChar {
            what: "rule id",
            found: ' '
        })
    );
}

#[test]
fn bead_and_session_ids_round_trip_as_text() {
    for text in ["maykr-12", "vega-0h4c.106", "X", "a:b_c"] {
        text_round_trip::<BeadId>(text);
        text_round_trip::<SessionId>(text);
    }
}

#[test]
fn a_bead_id_rejects_malformed_text() {
    let cases = [
        ("", ParseError::Empty { what: "bead id" }),
        (
            "maykr 12",
            ParseError::BadChar {
                what: "bead id",
                found: ' ',
            },
        ),
        (
            "maykr\t12",
            ParseError::BadChar {
                what: "bead id",
                found: '\t',
            },
        ),
        (
            "maykr-12\n",
            ParseError::BadChar {
                what: "bead id",
                found: '\n',
            },
        ),
        (
            "maykr/12",
            ParseError::BadChar {
                what: "bead id",
                found: '/',
            },
        ),
        (
            "maykr@12",
            ParseError::BadChar {
                what: "bead id",
                found: '@',
            },
        ),
        (
            "maykr\u{0}12",
            ParseError::BadChar {
                what: "bead id",
                found: '\u{0}',
            },
        ),
    ];
    for (text, error) in cases {
        assert_eq!(text.parse::<BeadId>(), Err(error), "{text:?}");
    }
}

#[test]
fn a_session_id_rejects_malformed_text() {
    assert_eq!(
        "".parse::<SessionId>(),
        Err(ParseError::Empty { what: "session id" })
    );
    assert_eq!(
        "s 1".parse::<SessionId>(),
        Err(ParseError::BadChar {
            what: "session id",
            found: ' '
        })
    );
}

#[test]
fn a_commit_id_is_a_full_lowercase_hex_hash() {
    text_round_trip::<CommitId>(HEAD);
    text_round_trip::<CommitId>(&"f".repeat(64));
}

#[test]
fn a_commit_id_rejects_malformed_text() {
    let cases = [
        ("".to_owned(), ParseError::Empty { what: "commit id" }),
        (
            "HEAD".to_owned(),
            ParseError::BadChar {
                what: "commit id",
                found: 'H',
            },
        ),
        (
            "0123abc".to_owned(),
            ParseError::BadLength {
                what: "commit id",
                len: 7,
            },
        ),
        (
            "a".repeat(41),
            ParseError::BadLength {
                what: "commit id",
                len: 41,
            },
        ),
        (
            HEAD.to_uppercase(),
            ParseError::BadChar {
                what: "commit id",
                found: 'A',
            },
        ),
        (
            "g".repeat(40),
            ParseError::BadChar {
                what: "commit id",
                found: 'g',
            },
        ),
    ];
    for (text, error) in cases {
        assert_eq!(text.parse::<CommitId>(), Err(error), "{text:?}");
    }
}

#[test]
fn ids_are_json_strings() {
    let project: ProjectKey = "maykr".parse().unwrap();
    assert_eq!(json_round_trip(&project), r#""maykr""#);
    let role: RoleName = "uac".parse().unwrap();
    assert_eq!(json_round_trip(&role), r#""uac""#);
    let arena: ArenaName = "ganymede".parse().unwrap();
    assert_eq!(json_round_trip(&arena), r#""ganymede""#);
    let rule: RuleId = "r3".parse().unwrap();
    assert_eq!(json_round_trip(&rule), r#""r3""#);
    let bead: BeadId = "maykr-12".parse().unwrap();
    assert_eq!(json_round_trip(&bead), r#""maykr-12""#);
    let session: SessionId = "s-1".parse().unwrap();
    assert_eq!(json_round_trip(&session), r#""s-1""#);
    let commit: CommitId = HEAD.parse().unwrap();
    assert_eq!(json_round_trip(&commit), format!("\"{HEAD}\""));
}

#[test]
fn malformed_ids_are_rejected_in_json() {
    assert!(json_rejected::<ProjectKey>(r#""Maykr""#).contains("project key"));
    assert!(json_rejected::<RoleName>(r#""""#).contains("role name"));
    assert!(json_rejected::<ArenaName>(r#""gany mede""#).contains("arena name"));
    assert!(json_rejected::<RuleId>(r#""R3""#).contains("rule id"));
    assert!(json_rejected::<BeadId>(r#""a/b""#).contains("bead id"));
    assert!(json_rejected::<SessionId>(r#""a@b""#).contains("session id"));
    assert!(json_rejected::<CommitId>(r#""main""#).contains("commit id"));
    json_rejected::<BeadId>("12");
    json_rejected::<ProjectKey>("null");
}

#[test]
fn an_id_lends_its_text() {
    let bead: BeadId = "maykr-12".parse().unwrap();
    assert_eq!(bead.as_str(), "maykr-12");
    assert_eq!(String::from(bead), "maykr-12");
}
