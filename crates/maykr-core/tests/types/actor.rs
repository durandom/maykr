use maykr_core::{Actor, ActorKind, ParseError};

use crate::{json_rejected, json_round_trip, parsed, text_round_trip};

fn seat_actor(seat: &str, session: Option<&str>) -> Actor {
    Actor::Seat {
        seat: parsed(seat),
        session: session.map(parsed),
    }
}

#[test]
fn every_actor_has_a_kind() {
    assert_eq!(Actor::Slayer.kind(), ActorKind::Human);
    assert_eq!(Actor::Daemon.kind(), ActorKind::System);
    assert_eq!(seat_actor("uac@maykr", None).kind(), ActorKind::Agent);
    assert_eq!(
        seat_actor("sentinel@maykr/maykr-12", Some("s-1")).kind(),
        ActorKind::Agent
    );
}

#[test]
fn an_actor_prints_as_the_manifest_names_it() {
    assert_eq!(Actor::Slayer.to_string(), "slayer");
    assert_eq!(Actor::Daemon.to_string(), "maykrd");
    assert_eq!(
        seat_actor("sentinel@maykr/maykr-12", Some("s-1")).to_string(),
        "sentinel@maykr/maykr-12"
    );
}

#[test]
fn an_actor_round_trips_as_json() {
    assert_eq!(json_round_trip(&Actor::Slayer), r#"{"type":"slayer"}"#);
    assert_eq!(json_round_trip(&Actor::Daemon), r#"{"type":"maykrd"}"#);
    assert_eq!(
        json_round_trip(&seat_actor("uac@maykr", None)),
        r#"{"type":"seat","seat":"uac@maykr","session":null}"#
    );
    assert_eq!(
        json_round_trip(&seat_actor("sentinel@maykr/maykr-12", Some("s-1"))),
        r#"{"type":"seat","seat":"sentinel@maykr/maykr-12","session":"s-1"}"#
    );
}

#[test]
fn a_seat_actor_without_a_session_field_has_no_session() {
    let actor: Actor = serde_json::from_str(r#"{"type":"seat","seat":"uac@maykr"}"#).unwrap();
    assert_eq!(actor, seat_actor("uac@maykr", None));
}

#[test]
fn a_malformed_actor_is_rejected_in_json() {
    json_rejected::<Actor>(r#"{"type":"robot"}"#);
    json_rejected::<Actor>(r#"{"type":"seat"}"#);
    json_rejected::<Actor>(r#"{}"#);
    json_rejected::<Actor>(r#""slayer""#);
    assert!(json_rejected::<Actor>(r#"{"type":"seat","seat":"uac"}"#).contains("seat address"));
    assert!(
        json_rejected::<Actor>(r#"{"type":"seat","seat":"uac@maykr","session":"a b"}"#)
            .contains("session id")
    );
}

#[test]
fn an_actor_kind_round_trips() {
    for (text, kind) in [
        ("human", ActorKind::Human),
        ("system", ActorKind::System),
        ("agent", ActorKind::Agent),
    ] {
        assert_eq!(text_round_trip::<ActorKind>(text), kind);
        assert_eq!(json_round_trip(&kind), format!("\"{text}\""));
    }
}

#[test]
fn an_unknown_actor_kind_is_rejected() {
    assert_eq!(
        "robot".parse::<ActorKind>(),
        Err(ParseError::Unknown {
            what: "actor kind",
            input: "robot".to_owned()
        })
    );
    assert_eq!(
        "Human".parse::<ActorKind>(),
        Err(ParseError::Unknown {
            what: "actor kind",
            input: "Human".to_owned()
        })
    );
    assert!(json_rejected::<ActorKind>(r#""robot""#).contains("actor kind"));
}
