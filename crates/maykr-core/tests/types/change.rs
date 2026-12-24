use maykr_core::{
    Actor, BeadKind, Change, ChangeKind, ChangeName, ChangeSeq, ClaimNumber, EndName, LandingName,
    LandingResult, ParseError, Report, SessionEnd, Timestamp, Verdict, WaitingOn,
};

use crate::{BASE, HEAD, json_rejected, json_round_trip, parsed};

fn change(seq: u64, what: ChangeKind) -> Change {
    Change {
        seq: ChangeSeq(seq),
        bead: parsed("maykr-12"),
        actor: Actor::Daemon,
        at: Timestamp::from_unix_millis(1_798_000_000_000),
        what,
    }
}

/// One value per kind of change the manifest and step 2 name.
fn every_change_kind() -> Vec<ChangeKind> {
    vec![
        ChangeKind::Created {
            kind: BeadKind::Task,
        },
        ChangeKind::FieldSet {
            field: "title".to_owned(),
            before: None,
            after: Some("Add the skeleton".to_owned()),
        },
        ChangeKind::FieldSet {
            field: "title".to_owned(),
            before: Some("Add the skeleton".to_owned()),
            after: None,
        },
        ChangeKind::LabelAdded {
            label: "steer:go".to_owned(),
        },
        ChangeKind::LabelRemoved {
            label: "steer:hold".to_owned(),
        },
        ChangeKind::DependencyAdded {
            on: parsed("maykr-11"),
        },
        ChangeKind::DependencyRemoved {
            on: parsed("maykr-11"),
        },
        ChangeKind::CommentAdded { to: None },
        ChangeKind::CommentAdded {
            to: Some(parsed("uac@maykr")),
        },
        ChangeKind::Assigned {
            seat: parsed("sentinel@maykr/maykr-12"),
        },
        ChangeKind::Claimed {
            owner: parsed("sentinel@maykr/maykr-12"),
            claim: ClaimNumber(3),
            lease_until: Timestamp::from_unix_millis(1_798_000_600_000),
        },
        ChangeKind::Renewed {
            claim: ClaimNumber(3),
            lease_until: Timestamp::from_unix_millis(1_798_001_200_000),
        },
        ChangeKind::Released,
        ChangeKind::Closed,
        ChangeKind::Reopened,
        ChangeKind::SessionEnded {
            seat: parsed("sentinel@maykr/maykr-12"),
            end: SessionEnd::Reported {
                report: Report::Done {
                    head: Some(parsed(HEAD)),
                },
            },
        },
        ChangeKind::SessionEnded {
            seat: parsed("sentinel@maykr/maykr-12"),
            end: SessionEnd::Reported {
                report: Report::Waiting {
                    on: WaitingOn::Slayer,
                },
            },
        },
        ChangeKind::SessionEnded {
            seat: parsed("sentinel@maykr/maykr-12"),
            end: SessionEnd::Crashed,
        },
        ChangeKind::GateVerdict {
            head: parsed(HEAD),
            base: parsed(BASE),
            verdict: Verdict::Green,
            evidence: None,
        },
        ChangeKind::GateVerdict {
            head: parsed(HEAD),
            base: parsed(BASE),
            verdict: Verdict::Red,
            evidence: Some("gate/maykr-12/1.log".to_owned()),
        },
        ChangeKind::LandingResult {
            result: LandingResult::Landed {
                commit: parsed(HEAD),
            },
        },
        ChangeKind::LandingResult {
            result: LandingResult::Conflict,
        },
        ChangeKind::LandingResult {
            result: LandingResult::Refused,
        },
        ChangeKind::LeaseExpired,
        ChangeKind::TimerFired,
        ChangeKind::BecameReady,
    ]
}

#[test]
fn every_kind_of_change_round_trips_as_json() {
    for (seq, what) in (1..).zip(every_change_kind()) {
        json_round_trip(&change(seq, what));
    }
}

#[test]
fn every_actor_round_trips_inside_a_change() {
    for actor in [
        Actor::Slayer,
        Actor::Daemon,
        Actor::Seat {
            seat: parsed("sentinel@maykr/maykr-12"),
            session: Some(parsed("s-1")),
        },
    ] {
        let mut change = change(1, ChangeKind::Closed);
        change.actor = actor;
        json_round_trip(&change);
    }
}

#[test]
fn the_json_form_of_a_change_is_fixed() {
    let label = Change {
        seq: ChangeSeq(7),
        bead: parsed("maykr-12"),
        actor: Actor::Slayer,
        at: Timestamp::from_unix_millis(1_798_000_000_000),
        what: ChangeKind::LabelAdded {
            label: "steer:go".to_owned(),
        },
    };
    assert_eq!(
        json_round_trip(&label),
        concat!(
            r#"{"seq":7,"bead":"maykr-12","actor":{"type":"slayer"},"at":1798000000000,"#,
            r#""what":{"type":"label_added","label":"steer:go"}}"#
        )
    );

    let verdict = change(
        8,
        ChangeKind::GateVerdict {
            head: parsed(HEAD),
            base: parsed(BASE),
            verdict: Verdict::Red,
            evidence: Some("gate/maykr-12/1.log".to_owned()),
        },
    );
    assert_eq!(
        json_round_trip(&verdict),
        format!(
            concat!(
                r#"{{"seq":8,"bead":"maykr-12","actor":{{"type":"maykrd"}},"at":1798000000000,"#,
                r#""what":{{"type":"gate_verdict","head":"{}","base":"{}","verdict":"red","#,
                r#""evidence":"gate/maykr-12/1.log"}}}}"#
            ),
            HEAD, BASE
        )
    );

    let ended = change(
        9,
        ChangeKind::SessionEnded {
            seat: parsed("sentinel@maykr/maykr-12"),
            end: SessionEnd::Crashed,
        },
    );
    assert!(json_round_trip(&ended).ends_with(concat!(
        r#""what":{"type":"session_ended","seat":"sentinel@maykr/maykr-12","#,
        r#""end":{"type":"crashed"}}}"#
    )));
}

#[test]
fn the_json_names_of_the_change_kinds_are_fixed() {
    let mut names: Vec<String> = every_change_kind()
        .iter()
        .map(|what| {
            let json = serde_json::to_value(what).unwrap();
            json["type"].as_str().unwrap().to_owned()
        })
        .collect();
    names.dedup();
    assert_eq!(
        names,
        [
            "created",
            "field_set",
            "label_added",
            "label_removed",
            "dependency_added",
            "dependency_removed",
            "comment_added",
            "assigned",
            "claimed",
            "renewed",
            "released",
            "closed",
            "reopened",
            "session_ended",
            "gate_verdict",
            "landing_result",
            "lease_expired",
            "timer_fired",
            "became_ready",
        ]
    );
}

#[test]
fn the_name_of_a_change_kind_is_its_json_name() {
    for what in every_change_kind() {
        let json = serde_json::to_value(&what).unwrap();
        assert_eq!(what.name().as_str(), json["type"].as_str().unwrap());
    }
}

#[test]
fn every_change_name_belongs_to_a_kind_of_change() {
    let mut names: Vec<ChangeName> = every_change_kind().iter().map(ChangeKind::name).collect();
    names.dedup();
    assert_eq!(names, ChangeName::ALL);
}

#[test]
fn a_change_name_round_trips() {
    for name in ChangeName::ALL {
        assert_eq!(crate::text_round_trip::<ChangeName>(name.as_str()), *name);
        assert_eq!(json_round_trip(name), format!("\"{name}\""));
    }
    assert_eq!(
        "go_applied".parse::<ChangeName>(),
        Err(ParseError::Unknown {
            what: "change name",
            input: "go_applied".to_owned()
        })
    );
}

#[test]
fn the_end_of_a_session_has_a_name() {
    let ends = [
        SessionEnd::Crashed,
        SessionEnd::Reported {
            report: Report::Done { head: None },
        },
        SessionEnd::Reported {
            report: Report::Waiting {
                on: WaitingOn::Slayer,
            },
        },
        SessionEnd::Reported {
            report: Report::GaveUp {
                reason: "the acceptance cannot be met".to_owned(),
            },
        },
    ];
    let names: Vec<EndName> = ends.iter().map(SessionEnd::name).collect();
    assert_eq!(names, EndName::ALL);
    let texts: Vec<&str> = names.iter().map(|name| name.as_str()).collect();
    assert_eq!(texts, ["crashed", "done", "waiting", "gave_up"]);
    for name in EndName::ALL {
        assert_eq!(crate::text_round_trip::<EndName>(name.as_str()), *name);
    }
    assert!("reported".parse::<EndName>().is_err());
}

#[test]
fn the_result_of_a_landing_has_a_name() {
    let results = [
        LandingResult::Landed {
            commit: parsed(HEAD),
        },
        LandingResult::Conflict,
        LandingResult::Refused,
    ];
    let names: Vec<LandingName> = results.iter().map(LandingResult::name).collect();
    assert_eq!(names, LandingName::ALL);
    for (result, name) in results.iter().zip(LandingName::ALL) {
        let json = serde_json::to_value(result).unwrap();
        assert_eq!(name.as_str(), json["type"].as_str().unwrap());
        assert_eq!(crate::text_round_trip::<LandingName>(name.as_str()), *name);
    }
    assert!("merged".parse::<LandingName>().is_err());
}

#[test]
fn a_malformed_change_is_rejected() {
    let good =
        r#"{"seq":7,"bead":"maykr-12","actor":{"type":"slayer"},"at":1,"what":{"type":"closed"}}"#;
    serde_json::from_str::<Change>(good).expect("the well-formed change parses");

    // An unknown kind of change.
    json_rejected::<Change>(&good.replace("closed", "teleported"));
    // A bead id that is not one.
    assert!(json_rejected::<Change>(&good.replace("maykr-12", "maykr 12")).contains("bead id"));
    // An actor that is not one.
    json_rejected::<Change>(&good.replace("slayer", "nobody"));
    // Numbers that are not unsigned whole numbers.
    json_rejected::<Change>(&good.replace(r#""seq":7"#, r#""seq":-7"#));
    json_rejected::<Change>(&good.replace(r#""seq":7"#, r#""seq":"7""#));
    json_rejected::<Change>(&good.replace(r#""at":1"#, r#""at":1.5"#));
    // A missing field.
    json_rejected::<Change>(&good.replace(r#""seq":7,"#, ""));
    json_rejected::<Change>(r#"{"seq":7,"bead":"maykr-12","actor":{"type":"slayer"},"at":1}"#);
}

#[test]
fn a_malformed_kind_of_change_is_rejected() {
    json_rejected::<ChangeKind>(r#"{"type":"created"}"#);
    assert!(
        json_rejected::<ChangeKind>(r#"{"type":"created","kind":"message"}"#).contains("bead kind")
    );
    assert!(
        json_rejected::<ChangeKind>(r#"{"type":"comment_added","to":"uac"}"#)
            .contains("seat address")
    );
    json_rejected::<ChangeKind>(r#"{"type":"claimed","claim":-1}"#);
    assert!(
        json_rejected::<ChangeKind>(&format!(
            r#"{{"type":"gate_verdict","head":"main","base":"{BASE}","verdict":"green"}}"#
        ))
        .contains("commit id")
    );
    assert!(
        json_rejected::<ChangeKind>(&format!(
            r#"{{"type":"gate_verdict","head":"{HEAD}","base":"{BASE}","verdict":"unknown"}}"#
        ))
        .contains("verdict")
    );
    json_rejected::<ChangeKind>(r#"{"type":"landing_result","result":{"type":"landed"}}"#);
    json_rejected::<ChangeKind>(r#"{"type":"session_ended","end":{"type":"reported"}}"#);
    json_rejected::<ChangeKind>(r#"{"type":"session_ended"}"#);
}

#[test]
fn a_comment_without_an_addressee_field_has_none() {
    let what: ChangeKind = serde_json::from_str(r#"{"type":"comment_added"}"#).unwrap();
    assert_eq!(what, ChangeKind::CommentAdded { to: None });
}

#[test]
fn change_numbers_are_ordered_json_numbers() {
    assert!(ChangeSeq(1) < ChangeSeq(2));
    assert_eq!(json_round_trip(&ChangeSeq(u64::MAX)), u64::MAX.to_string());
    assert_eq!(ChangeSeq(42).to_string(), "42");
    json_rejected::<ChangeSeq>("-1");
    json_rejected::<ChangeSeq>(r#""1""#);
}

#[test]
fn claim_numbers_are_ordered_json_numbers() {
    assert!(ClaimNumber(1) < ClaimNumber(2));
    assert_eq!(json_round_trip(&ClaimNumber(3)), "3");
    assert_eq!(ClaimNumber(3).to_string(), "3");
    json_rejected::<ClaimNumber>("1.5");
}

#[test]
fn a_timestamp_is_unix_milliseconds() {
    let at = Timestamp::from_unix_millis(1_798_000_000_000);
    assert_eq!(at.unix_millis(), 1_798_000_000_000);
    assert_eq!(json_round_trip(&at), "1798000000000");
    assert!(Timestamp::from_unix_millis(1) < Timestamp::from_unix_millis(2));
    json_rejected::<Timestamp>("-1");
    json_rejected::<Timestamp>(r#""2026-12-23""#);
}

#[test]
fn a_verdict_is_green_or_red() {
    assert_eq!(crate::text_round_trip::<Verdict>("green"), Verdict::Green);
    assert_eq!(crate::text_round_trip::<Verdict>("red"), Verdict::Red);
    assert_eq!(json_round_trip(&Verdict::Green), r#""green""#);
    assert!("unknown".parse::<Verdict>().is_err());
}
