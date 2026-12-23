use vega_core::{InboxKind, ParseError, Reaction};

use crate::{HEAD, json_rejected, json_round_trip, parsed, text_round_trip};

#[test]
fn every_reaction_round_trips_as_json() {
    assert_eq!(
        json_round_trip(&Reaction::Summon {
            seat: parsed("uac@vega"),
            reason: "the Slayer said go on vega-12".to_owned(),
        }),
        r#"{"type":"summon","seat":"uac@vega","reason":"the Slayer said go on vega-12"}"#
    );
    assert_eq!(
        json_round_trip(&Reaction::RunGate {
            bead: parsed("vega-12"),
            head: parsed(HEAD),
        }),
        format!(r#"{{"type":"run_gate","bead":"vega-12","head":"{HEAD}"}}"#)
    );
    assert_eq!(
        json_round_trip(&Reaction::Land {
            bead: parsed("vega-12"),
            head: parsed(HEAD),
        }),
        format!(r#"{{"type":"land","bead":"vega-12","head":"{HEAD}"}}"#)
    );
    assert_eq!(
        json_round_trip(&Reaction::StopSession {
            bead: parsed("vega-12"),
        }),
        r#"{"type":"stop_session","bead":"vega-12"}"#
    );
    assert_eq!(
        json_round_trip(&Reaction::NotifySlayer {
            bead: parsed("vega-12"),
            kind: InboxKind::Decision,
        }),
        r#"{"type":"notify_slayer","bead":"vega-12","kind":"decision"}"#
    );
}

#[test]
fn a_malformed_reaction_is_rejected() {
    json_rejected::<Reaction>(r#"{"type":"deploy","bead":"vega-12"}"#);
    json_rejected::<Reaction>(r#"{"type":"summon","seat":"uac@vega"}"#);
    json_rejected::<Reaction>(r#"{"type":"land","bead":"vega-12"}"#);
    assert!(
        json_rejected::<Reaction>(r#"{"type":"summon","seat":"uac","reason":"x"}"#)
            .contains("seat address")
    );
    assert!(
        json_rejected::<Reaction>(r#"{"type":"run_gate","bead":"vega-12","head":"main"}"#)
            .contains("commit id")
    );
    assert!(
        json_rejected::<Reaction>(r#"{"type":"stop_session","bead":"a/b"}"#).contains("bead id")
    );
    assert!(
        json_rejected::<Reaction>(r#"{"type":"notify_slayer","bead":"vega-12","kind":"alarm"}"#)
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
