use maykr_core::{InboxKind, ParseError, Reaction, ReactionName};

use crate::{HEAD, json_rejected, json_round_trip, parsed, text_round_trip};

/// One value per reaction of the fixed set.
fn every_reaction() -> Vec<Reaction> {
    vec![
        Reaction::Summon {
            seat: parsed("uac@maykr"),
            rule: parsed("r3"),
            reason: "the Slayer said go on maykr-12".to_owned(),
        },
        Reaction::RunGate {
            bead: parsed("maykr-12"),
            head: parsed(HEAD),
        },
        Reaction::Land {
            bead: parsed("maykr-12"),
            head: parsed(HEAD),
        },
        Reaction::StopSession {
            bead: parsed("maykr-12"),
        },
        Reaction::NotifySlayer {
            bead: parsed("maykr-12"),
            kind: InboxKind::Decision,
        },
    ]
}

#[test]
fn every_reaction_round_trips_as_json() {
    let json: Vec<String> = every_reaction().iter().map(json_round_trip).collect();
    assert_eq!(
        json,
        [
            concat!(
                r#"{"type":"summon","seat":"uac@maykr","rule":"r3","#,
                r#""reason":"the Slayer said go on maykr-12"}"#
            )
            .to_owned(),
            format!(r#"{{"type":"run_gate","bead":"maykr-12","head":"{HEAD}"}}"#),
            format!(r#"{{"type":"land","bead":"maykr-12","head":"{HEAD}"}}"#),
            r#"{"type":"stop_session","bead":"maykr-12"}"#.to_owned(),
            r#"{"type":"notify_slayer","bead":"maykr-12","kind":"decision"}"#.to_owned(),
        ]
    );
}

#[test]
fn the_name_of_a_reaction_is_its_json_name() {
    let names: Vec<ReactionName> = every_reaction().iter().map(Reaction::name).collect();
    assert_eq!(names, ReactionName::ALL);
    for reaction in every_reaction() {
        let json = serde_json::to_value(&reaction).unwrap();
        assert_eq!(reaction.name().as_str(), json["type"].as_str().unwrap());
    }
}

#[test]
fn a_reaction_name_round_trips() {
    for name in ReactionName::ALL {
        assert_eq!(text_round_trip::<ReactionName>(name.as_str()), *name);
        assert_eq!(json_round_trip(name), format!("\"{name}\""));
    }
    assert_eq!(
        "close".parse::<ReactionName>(),
        Err(ParseError::Unknown {
            what: "reaction name",
            input: "close".to_owned()
        })
    );
}

#[test]
fn a_malformed_reaction_is_rejected() {
    json_rejected::<Reaction>(r#"{"type":"deploy","bead":"maykr-12"}"#);
    json_rejected::<Reaction>(r#"{"type":"summon","seat":"uac@maykr","rule":"r3"}"#);
    json_rejected::<Reaction>(r#"{"type":"summon","seat":"uac@maykr","reason":"x"}"#);
    json_rejected::<Reaction>(r#"{"type":"land","bead":"maykr-12"}"#);
    assert!(
        json_rejected::<Reaction>(r#"{"type":"summon","seat":"uac","rule":"r3","reason":"x"}"#)
            .contains("seat address")
    );
    assert!(
        json_rejected::<Reaction>(
            r#"{"type":"summon","seat":"uac@maykr","rule":"R 3","reason":"x"}"#
        )
        .contains("rule id")
    );
    assert!(
        json_rejected::<Reaction>(r#"{"type":"run_gate","bead":"maykr-12","head":"main"}"#)
            .contains("commit id")
    );
    assert!(
        json_rejected::<Reaction>(r#"{"type":"stop_session","bead":"a/b"}"#).contains("bead id")
    );
    assert!(
        json_rejected::<Reaction>(r#"{"type":"notify_slayer","bead":"maykr-12","kind":"alarm"}"#)
            .contains("inbox kind")
    );
}

#[test]
fn an_inbox_kind_round_trips() {
    for (text, kind) in [
        ("decision", InboxKind::Decision),
        ("reply", InboxKind::Reply),
        ("notice", InboxKind::Notice),
    ] {
        assert_eq!(text_round_trip::<InboxKind>(text), kind);
        assert_eq!(json_round_trip(&kind), format!("\"{text}\""));
    }
    assert_eq!(
        "alarm".parse::<InboxKind>(),
        Err(ParseError::Unknown {
            what: "inbox kind",
            input: "alarm".to_owned()
        })
    );
}
