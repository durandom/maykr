use maykr_core::{ChangeSeq, ParseError, RuleId, SeatAddress, SummonId};

use crate::{json_rejected, json_round_trip, parsed, text_round_trip};

fn summon(seq: u64, rule: &str, seat: &str) -> SummonId {
    SummonId::new(
        ChangeSeq(seq),
        &parsed::<RuleId>(rule),
        &parsed::<SeatAddress>(seat),
    )
}

/// The id is written down here as text. If this test fails, ids computed before
/// and after the change differ, and a restarted daemon would summon twice.
#[test]
fn the_text_of_a_summon_id_is_fixed() {
    assert_eq!(
        summon(42, "r3", "sentinel@maykr/maykr-12").to_string(),
        "42:r3:sentinel@maykr/maykr-12"
    );
    assert_eq!(
        summon(1, "go-on-idea", "pm@maykr").to_string(),
        "1:go-on-idea:pm@maykr"
    );
    assert_eq!(
        summon(u64::MAX, "r1", "uac@maykr").to_string(),
        "18446744073709551615:r1:uac@maykr"
    );
}

#[test]
fn the_same_inputs_give_the_same_summon_id() {
    let first = summon(42, "r3", "sentinel@maykr/maykr-12");
    let second = summon(42, "r3", "sentinel@maykr/maykr-12");
    assert_eq!(first, second);
    assert_eq!(first.to_string(), second.to_string());
}

#[test]
fn each_input_changes_the_summon_id() {
    let id = summon(42, "r3", "sentinel@maykr/maykr-12");
    assert_ne!(id, summon(43, "r3", "sentinel@maykr/maykr-12"));
    assert_ne!(id, summon(42, "r4", "sentinel@maykr/maykr-12"));
    assert_ne!(id, summon(42, "r3", "sentinel@maykr/maykr-13"));
    assert_ne!(id, summon(42, "r3", "sentinel@maykr"));
}

#[test]
fn a_summon_id_gives_its_parts_back() {
    let id = summon(42, "r3", "sentinel@maykr/maykr-12");
    assert_eq!(id.seq(), ChangeSeq(42));
    assert_eq!(id.rule(), &parsed::<RuleId>("r3"));
    assert_eq!(id.seat(), &parsed::<SeatAddress>("sentinel@maykr/maykr-12"));
}

#[test]
fn a_summon_id_round_trips_as_text_and_json() {
    let id: SummonId = text_round_trip("42:r3:sentinel@maykr/maykr-12");
    assert_eq!(id, summon(42, "r3", "sentinel@maykr/maykr-12"));
    assert_eq!(json_round_trip(&id), r#""42:r3:sentinel@maykr/maykr-12""#);
    // A bead id may hold a colon; only the first two colons separate.
    let id: SummonId = text_round_trip("7:r1:sentinel@maykr/a:b");
    assert_eq!(id.seat(), &parsed::<SeatAddress>("sentinel@maykr/a:b"));
}

#[test]
fn a_summon_id_rejects_malformed_text() {
    let no_colon = ParseError::MissingSeparator {
        what: "summon id",
        missing: ':',
    };
    let bad_number = ParseError::BadNumber { what: "summon id" };
    let cases = [
        ("", no_colon.clone()),
        ("42", no_colon.clone()),
        ("42:r3", no_colon),
        ("x:r3:uac@maykr", bad_number.clone()),
        (":r3:uac@maykr", bad_number.clone()),
        ("-1:r3:uac@maykr", bad_number.clone()),
        // Not the one way to write the number: two texts for one id.
        ("042:r3:uac@maykr", bad_number.clone()),
        ("+42:r3:uac@maykr", bad_number.clone()),
        ("18446744073709551616:r3:uac@maykr", bad_number),
        (
            "42:R3:uac@maykr",
            ParseError::BadChar {
                what: "rule id",
                found: 'R',
            },
        ),
        ("42::uac@maykr", ParseError::Empty { what: "rule id" }),
        (
            "42:r3:uac",
            ParseError::MissingSeparator {
                what: "seat address",
                missing: '@',
            },
        ),
    ];
    for (text, error) in cases {
        assert_eq!(text.parse::<SummonId>(), Err(error), "{text:?}");
    }
    assert!(json_rejected::<SummonId>(r#""42:r3""#).contains("summon id"));
}
