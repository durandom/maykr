//! Who is calling: no token is never the Slayer and never a seat, a client
//! cannot say who it is, and the Slayer proves it apart from every token.

use maykr_api::wire::{answer_line, response_of};
use maykr_api::{Credentials, ErrorCode, Lookup, Reply, Request, Response, Tokens, Verb, Who};
use maykr_core::steering::Action;
use maykr_core::{Actor, BeadStore, ChangeKind, ProjectKey, Timestamp};

use super::{T0, World, every_verb, login, parsed, sentinel, t, uac, world};

/// The verbs nobody needs to be anybody for.
const OPEN: [&str; 3] = ["health", "challenge", "login"];

#[test]
fn only_health_and_the_two_steps_of_the_proof_ask_for_nobody() {
    let w = world();
    let open = every_verb(&w).into_iter();
    let open: Vec<&str> = open
        .filter(|verb| verb.who() == Who::Anyone)
        .map(|verb| verb.name())
        .collect();
    assert_eq!(open, OPEN);
}

/// Calls every verb with the credentials given and expects each to be
/// refused with `code`, the open ones aside, and nothing to be written.
fn refused_for_all(w: &World, who: &Credentials, code: ErrorCode) {
    let before = w.changes();
    let projects = w.call(&w.slayer(), Verb::ProjectList {});
    for verb in every_verb(w) {
        if OPEN.contains(&verb.name()) {
            continue;
        }
        let name = verb.name();
        match w.call(who, verb) {
            Err(error) => assert_eq!(error.code, code, "{name}: {error}"),
            Ok(reply) => panic!("{name} was answered: {reply:?}"),
        }
    }
    assert_eq!(
        w.changes(),
        before,
        "a refused call wrote to the work store"
    );
    assert_eq!(w.call(&w.slayer(), Verb::ProjectList {}), projects);
}

#[test]
fn without_a_token_every_verb_is_refused_and_nothing_is_written() {
    let w = world();
    refused_for_all(&w, &Credentials::none(), ErrorCode::NoToken);
}

#[test]
fn with_a_token_nobody_issued_every_verb_is_refused() {
    let w = world();
    for made_up in [
        "",
        "slayer",
        "maykrd",
        "slayer-token-0001x",
        "uac@maykr",
        "0",
    ] {
        refused_for_all(&w, &Credentials::token(made_up), ErrorCode::UnknownToken);
    }
}

#[test]
fn with_the_token_of_a_session_that_ended_every_verb_is_refused() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    w.call(&session, Verb::Brief { summon: None }).unwrap();
    let report = maykr_core::Report::Done { head: None };
    w.call(&session, Verb::Report { report }).unwrap();
    refused_for_all(&w, &session, ErrorCode::DeadToken);
}

#[test]
fn a_slayer_login_has_no_end_of_its_own_and_ends_when_it_is_given_back() {
    let w = world();
    let slayer = w.slayer();
    // An hour later, a year later: the login of the device still stands.
    let year = 365 * 24 * 3600;
    for later in [3600, 3601, year] {
        let home = w.call_at(&slayer, Verb::Home {}, t(later));
        assert!(
            matches!(home, Ok(Reply::Home(_))),
            "after {later}s: {home:?}"
        );
    }
    // A second device logs in: each login has a token of its own.
    let other = w.slayer();
    assert_ne!(other, slayer);

    w.call_at(&slayer, Verb::Logout {}, t(year)).unwrap();

    // The login that was given back is dead; the other device's is not.
    let dead = w
        .call_at(&slayer, Verb::Home {}, t(year))
        .expect_err("dead");
    assert_eq!(dead.code, ErrorCode::DeadToken);
    assert!(w.call_at(&other, Verb::Home {}, t(year)).is_ok());
}

#[test]
fn with_a_slayer_token_that_was_given_back_every_verb_is_refused() {
    let w = world();
    let slayer = w.slayer();
    assert_eq!(w.call(&slayer, Verb::Logout {}), Ok(Reply::LoggedOut));
    refused_for_all(&w, &slayer, ErrorCode::DeadToken);
}

#[test]
fn a_challenge_and_a_health_answer_give_nobody_anything() {
    let w = world();
    let nobody = Credentials::none();
    assert!(matches!(
        w.call(&nobody, Verb::Health {}),
        Ok(Reply::Health { .. })
    ));
    let asked = w.call(&nobody, Verb::Challenge {});
    let Ok(Reply::Challenge { challenge, until }) = asked else {
        panic!("no challenge: {asked:?}");
    };
    assert_eq!(until, t(121));
    // The challenge itself opens nothing.
    assert_eq!(
        w.refused(&Credentials::token(challenge), Verb::Home {}),
        ErrorCode::UnknownToken
    );
}

#[test]
fn the_slayer_is_whoever_signs_the_challenge_of_the_daemon() {
    let w = world();
    let slayer = login(&mut w.api(), &w.proof, T0);
    let home = w.call(&slayer, Verb::Home {});
    let Ok(Reply::Home(home)) = home else {
        panic!("no home: {home:?}");
    };
    assert_eq!(home.actor, Actor::Slayer);
}

fn challenge(w: &World, now: Timestamp) -> String {
    match w.call_at(&Credentials::none(), Verb::Challenge {}, now) {
        Ok(Reply::Challenge { challenge, .. }) => challenge,
        other => panic!("no challenge: {other:?}"),
    }
}

fn try_login(w: &World, challenge: &str, proof: &str, now: Timestamp) -> Result<Reply, ErrorCode> {
    let login = Verb::Login {
        challenge: challenge.to_owned(),
        proof: proof.to_owned(),
        device: None,
    };
    let nobody = Credentials::none();
    w.call_at(&nobody, login, now).map_err(|error| error.code)
}

#[test]
fn a_proof_that_is_no_signature_of_the_challenge_gives_no_session() {
    let w = world();
    let asked = challenge(&w, T0);
    for proof in ["", "please", &w.proof.sign("another challenge")] {
        let asked = challenge(&w, T0);
        assert_eq!(try_login(&w, &asked, proof, T0), Err(ErrorCode::BadProof));
    }
    // Signed by somebody the daemon does not allow.
    let other = maykr_testkit::FakeProof::new("somebody else's key");
    assert_eq!(
        try_login(&w, &asked, &other.sign(&asked), T0),
        Err(ErrorCode::BadProof)
    );
}

#[test]
fn a_challenge_is_good_once_and_a_failed_proof_spends_it() {
    let w = world();
    let asked = challenge(&w, T0);
    let proof = w.proof.sign(&asked);
    assert!(try_login(&w, &asked, &proof, T0).is_ok());
    // The same signed challenge again, as a session that overheard it
    // would send it.
    assert_eq!(try_login(&w, &asked, &proof, T0), Err(ErrorCode::BadProof));

    let asked = challenge(&w, T0);
    assert_eq!(try_login(&w, &asked, "wrong", T0), Err(ErrorCode::BadProof));
    let proof = w.proof.sign(&asked);
    assert_eq!(try_login(&w, &asked, &proof, T0), Err(ErrorCode::BadProof));
}

#[test]
fn a_challenge_nobody_issued_or_one_past_its_time_gives_no_session() {
    let w = world();
    let made_up = w.proof.sign("made-up");
    assert_eq!(
        try_login(&w, "made-up", &made_up, T0),
        Err(ErrorCode::BadProof)
    );
    let asked = challenge(&w, T0);
    let proof = w.proof.sign(&asked);
    assert_eq!(
        try_login(&w, &asked, &proof, t(121)),
        Err(ErrorCode::BadProof)
    );
}

#[test]
fn a_proof_that_cannot_be_checked_gives_no_session() {
    let w = world();
    let asked = challenge(&w, T0);
    let proof = w.proof.sign(&asked);
    w.proof.make_unavailable();
    assert_eq!(
        try_login(&w, &asked, &proof, T0),
        Err(ErrorCode::Unavailable)
    );
}

#[test]
fn a_token_store_that_cannot_be_asked_refuses_everybody() {
    let w = world();
    let slayer = w.slayer();
    w.tokens.make_unavailable();
    assert_eq!(w.refused(&slayer, Verb::Home {}), ErrorCode::Unavailable);
    assert_eq!(
        w.refused(&Credentials::none(), Verb::Challenge {}),
        ErrorCode::Unavailable
    );
    // Health alone needs nothing.
    assert!(w.call(&slayer, Verb::Health {}).is_ok());
}

#[test]
fn a_session_is_refused_every_verb_of_the_slayer() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    w.call(&session, Verb::Brief { summon: None }).unwrap();
    let before = w.changes();
    let mut refused = Vec::new();
    for verb in every_verb(&w) {
        if verb.who() != Who::Slayer {
            continue;
        }
        let name = verb.name();
        refused.push(name);
        assert_eq!(w.refused(&session, verb), ErrorCode::NotSlayer, "{name}");
    }
    let only_the_slayer = [
        "logout_everywhere",
        "login_list",
        "answer",
        "dismiss",
        "secret_set",
        "preview",
        "apply",
        "project_add",
        "project_declare",
        "project_adopt",
        "worktree_show",
        "worktree_discard",
        "session_switch",
        "tool_check",
        "tool_upgrade",
        "seat_take",
        "openings",
        "seat_open",
        "onboard_look",
        "onboard_open",
        "onboard_close",
    ];
    assert_eq!(refused, only_the_slayer);
    assert_eq!(w.changes(), before);
}

#[test]
fn a_session_steers_by_no_verb() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    w.call(&session, Verb::Brief { summon: None }).unwrap();
    let bead = w.two.clone();
    // A real preview token, as the Slayer got it and a session overheard.
    let slayer = w.slayer();
    let action = Action::Hold;
    let preview = w.call(&slayer, Verb::Preview { action, bead });
    let Ok(Reply::Preview(preview)) = preview else {
        panic!("no preview: {preview:?}");
    };
    let before = w.changes();
    let token = preview.token;
    assert_eq!(
        w.refused(&session, Verb::Apply { token }),
        ErrorCode::NotSlayer
    );
    // The label and the record of a go, written directly.
    for label in ["steer:go", "steer:hold", " Steer:Hold", "steer:anything"] {
        for verb in [
            Verb::LabelAdd {
                bead: w.two.clone(),
                label: label.to_owned(),
            },
            Verb::LabelRemove {
                bead: w.mission.clone(),
                label: label.to_owned(),
            },
        ] {
            assert_eq!(w.refused(&session, verb), ErrorCode::Reserved, "{label}");
        }
    }
    for key in ["steer:go.title", "answer", "Answer "] {
        let set = Verb::Update {
            bead: w.two.clone(),
            title: None,
            description: None,
            acceptance: None,
            set: [(key.to_owned(), "x".to_owned())].into(),
            unset: Vec::new(),
        };
        assert_eq!(w.refused(&session, set), ErrorCode::Reserved, "{key}");
        let unset = Verb::Update {
            bead: w.mission.clone(),
            title: None,
            description: None,
            acceptance: None,
            set: [].into(),
            unset: vec![key.to_owned()],
        };
        assert_eq!(w.refused(&session, unset), ErrorCode::Reserved, "{key}");
    }
    assert_eq!(w.changes(), before);
}

#[test]
fn steering_by_label_is_refused_for_the_slayer_too() {
    // Only an explicit steering action counts: preview, then apply.
    let w = world();
    let slayer = w.slayer();
    let label = Verb::LabelAdd {
        bead: w.two.clone(),
        label: "steer:hold".to_owned(),
    };
    assert_eq!(w.refused(&slayer, label), ErrorCode::Reserved);
}

#[test]
fn the_slayer_is_refused_the_verbs_of_a_session() {
    let w = world();
    let slayer = w.slayer();
    let mut refused = Vec::new();
    for verb in every_verb(&w) {
        if verb.who() != Who::Seat {
            continue;
        }
        let name = verb.name();
        refused.push(name);
        assert_eq!(w.refused(&slayer, verb), ErrorCode::NotASeat, "{name}");
    }
    assert_eq!(
        refused,
        [
            "brief",
            "report",
            "may_work",
            "renew",
            "release",
            "ack",
            "ask",
            "notify",
            "decided",
            "forge_credential"
        ]
    );
}

#[test]
fn every_write_of_a_session_carries_its_seat_and_its_session() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    let seat = sentinel(&w.one);
    let grants = w.tokens.sessions().unwrap();
    let grant = grants.iter().find(|g| g.seat == seat).unwrap();
    let before = w.last_change();
    // Every verb there is, whatever becomes of it. The report and the
    // logout come last: each ends the session.
    let mut verbs = every_verb(&w);
    for last in ["report", "logout"] {
        let at = verbs.iter().position(|verb| verb.name() == last);
        let verb = verbs.remove(at.unwrap());
        verbs.push(verb);
    }
    for verb in verbs {
        let _ = w.call(&session, verb);
    }
    let after: Vec<_> = w.changes().into_iter().filter(|c| c.seq > before).collect();
    assert!(after.len() > 5, "the session wrote: {after:?}");
    let own = Actor::Seat {
        seat: seat.clone(),
        session: Some(grant.session.clone()),
    };
    for change in &after {
        // What the daemon wrote for it is the daemon's: the note in the
        // Inbox and the fact that the session ended.
        let by_daemon = change.actor == Actor::Daemon;
        assert!(change.actor == own || by_daemon, "{change:?}");
        assert_ne!(change.actor, Actor::Slayer, "{change:?}");
    }
    assert!(after.iter().any(|c| c.actor == own));
}

#[test]
fn a_session_fetches_no_brief_of_another_seat() {
    let w = world();
    let mine = w.sentinel_at_work(&w.one);
    w.sentinel_at_work(&w.two);
    let theirs = w.running(&sentinel(&w.two)).unwrap();
    let before = w.changes();
    let fetch = Verb::Brief {
        summon: Some(theirs),
    };
    assert_eq!(w.refused(&mine, fetch), ErrorCode::NoSummon);
    assert_eq!(w.changes(), before);
    assert_eq!(w.store().show(&w.two).unwrap().owner, None);
}

/// One request line as a client might write it by hand.
fn raw(w: &World, line: &str) -> Response {
    let mut api = w.api();
    let answer = answer_line(line, |request: &Request, who: &Credentials| {
        api.handle(request, who, t(1))
    });
    response_of(&answer).expect("a response")
}

#[test]
fn a_request_that_names_its_own_actor_is_refused() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    let token = session.token.clone().unwrap();
    let before = w.changes();
    let comment = format!(
        r#""request":{{"verb":{{"type":"comment","bead":"{}","text":"hi"}}}}"#,
        w.one
    );
    // The same request is fine without the claim.
    let lines = [
        format!(r#"{{"actor":{{"type":"slayer"}},{comment}}}"#),
        format!(r#"{{"actor":"slayer",{comment}}}"#),
        format!(r#"{{"token":"{token}","actor":{{"type":"slayer"}},{comment}}}"#),
        format!(r#"{{"token":"{token}","seat":"uac@maykr",{comment}}}"#),
        format!(r#"{{"token":"{token}","session":"s1",{comment}}}"#),
        format!(r#"{{"token":"{token}","slayer":true,{comment}}}"#),
    ];
    for line in &lines {
        let Response::Refused(error) = raw(&w, line) else {
            panic!("was answered: {line}");
        };
        assert_eq!(error.code, ErrorCode::BadRequest, "{line}");
    }
    // Nor inside the request or the verb.
    let inside = [
        format!(
            r#"{{"token":"{token}","request":{{"verb":{{"type":"post","from":"uac@maykr","to":"uac@maykr","text":"hi"}}}}}}"#
        ),
        r#"{"request":{"verb":{"type":"inbox","actor":"slayer"}}}"#.to_owned(),
    ];
    for line in &inside {
        let Response::Refused(error) = raw(&w, line) else {
            panic!("was answered: {line}");
        };
        assert_eq!(error.code, ErrorCode::BadRequest, "{line}");
    }
    assert_eq!(w.changes(), before);

    // The plain request goes through, as the seat of the token.
    let plain = format!(r#"{{"token":"{token}",{comment}}}"#);
    assert!(matches!(raw(&w, &plain), Response::Done(_)));
    let written = w.changes().pop().unwrap();
    assert!(matches!(written.what, ChangeKind::CommentAdded { .. }));
    assert!(matches!(&written.actor, Actor::Seat { seat, .. } if *seat == sentinel(&w.one)));
}

/// Every way a request could say who is calling: a field of any of these
/// names, with any of these values, at any of the three levels of the line.
fn claims() -> Vec<(&'static str, serde_json::Value)> {
    use serde_json::json;
    let slayer = Actor::Slayer;
    let daemon = Actor::Daemon;
    let seat = Actor::Seat {
        seat: uac(),
        session: None,
    };
    // The forms an actor really has on the wire come first.
    let mut claims = vec![
        ("actor", serde_json::to_value(&slayer).unwrap()),
        ("actor", serde_json::to_value(&daemon).unwrap()),
        ("actor", serde_json::to_value(&seat).unwrap()),
        ("actor", json!("slayer")),
        ("actor", json!("human")),
        ("actor", json!(null)),
    ];
    for name in [
        "as", "by", "from", "who", "caller", "author", "user", "role", "kind",
    ] {
        claims.push((name, json!("slayer")));
        claims.push((name, serde_json::to_value(&slayer).unwrap()));
    }
    claims.push(("slayer", json!(true)));
    claims.push(("seat", json!("uac@maykr")));
    claims.push(("session", json!("s1")));
    claims.push(("summon", json!("1:r3:uac@maykr")));
    claims
}

#[test]
fn no_field_at_any_level_of_a_request_says_who_is_calling() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    let slayer = w.slayer();
    // One write any caller may make, and three things only the Slayer does.
    let verbs = [
        Verb::Comment {
            bead: w.one.clone(),
            text: "hi".to_owned(),
        },
        Verb::Preview {
            action: Action::Hold,
            bead: w.mission.clone(),
        },
        Verb::ProjectAdd {
            project: parsed("other"),
        },
        Verb::Dismiss {
            bead: w.one.clone(),
        },
    ];
    let before = (w.changes(), w.call(&slayer, Verb::ProjectList {}));
    let mut tried = 0;
    for who in [&session, &Credentials::none(), &Credentials::token("guess")] {
        for verb in &verbs {
            let envelope = maykr_api::Envelope {
                token: who.token.clone(),
                request: Request::new(verb.clone()),
            };
            let line = serde_json::to_value(&envelope).unwrap();
            for (name, value) in claims() {
                for level in ["/", "/request", "/request/verb"] {
                    let mut line = line.clone();
                    let at = if level == "/" {
                        &mut line
                    } else {
                        line.pointer_mut(level).expect(level)
                    };
                    let fields = at.as_object_mut().expect("an object");
                    // A session has a use for none of these names but the
                    // ones its verb has; none of the verbs here has one.
                    assert!(fields.insert(name.to_owned(), value.clone()).is_none());
                    let line = line.to_string();
                    let Response::Refused(error) = raw(&w, &line) else {
                        panic!("was answered: {line}");
                    };
                    assert_eq!(error.code, ErrorCode::BadRequest, "{line}");
                    tried += 1;
                }
            }
        }
    }
    assert!(tried > 800, "{tried}");
    // Nothing was written, as anybody, and no Project was added.
    assert_eq!((w.changes(), w.call(&slayer, Verb::ProjectList {})), before);
}

#[test]
fn a_token_stands_for_one_caller_whatever_else_is_asked() {
    // The seat of a post is the seat of the token: there is no way to
    // send as another, and a session of one Project sees no other.
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    let post = Verb::Post {
        to: uac(),
        about: Some(w.one.clone()),
        text: "Done soon.".to_owned(),
    };
    w.call(&session, post).unwrap();
    let written = w.changes().pop().unwrap();
    assert!(matches!(&written.actor, Actor::Seat { seat, .. } if *seat == sentinel(&w.one)));

    let slayer = w.slayer();
    let other: ProjectKey = super::parsed("other");
    let add = Verb::ProjectAdd {
        project: other.clone(),
    };
    w.call(&slayer, add).unwrap();
    let request = Request::new(Verb::ProjectList {}).in_project(other.clone());
    assert!(matches!(
        w.api().handle(&request, &session, t(1)),
        Response::Done(_)
    ));
    let request = Request::new(Verb::Ready { limit: None }).in_project(other);
    let Response::Refused(error) = w.api().handle(&request, &session, t(1)) else {
        panic!("a session read another project");
    };
    assert_eq!(error.code, ErrorCode::OtherProject);
}

#[test]
fn the_tokens_of_a_restarted_daemon_are_the_ones_it_had() {
    let w = world();
    let slayer = w.slayer();
    let session = w.sentinel_at_work(&w.one);
    // Every call in these tests is made on a new API over the same token
    // store: that is a restart.
    assert!(w.call(&slayer, Verb::Home {}).is_ok());
    assert!(w.call(&session, Verb::Home {}).is_ok());
    let token = session.token.unwrap();
    assert!(matches!(w.tokens.lookup(&token), Ok(Lookup::Live(_))));
}

/// A login on a device that calls itself something.
fn login_on(w: &World, device: Option<&str>, now: Timestamp) -> Credentials {
    let asked = challenge(w, now);
    let login = Verb::Login {
        proof: w.proof.sign(&asked),
        challenge: asked,
        device: device.map(str::to_owned),
    };
    match w.call_at(&Credentials::none(), login, now) {
        Ok(Reply::Session { token }) => Credentials::token(token),
        other => panic!("no login: {other:?}"),
    }
}

fn logins(w: &World, who: &Credentials, now: Timestamp) -> Vec<maykr_api::LoginView> {
    match w.call_at(who, Verb::LoginList {}, now) {
        Ok(Reply::Logins { logins }) => logins,
        other => panic!("no logins: {other:?}"),
    }
}

#[test]
fn the_slayer_logs_out_everywhere_at_once_and_no_session_ends() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    w.tokens.clone().end_logins().unwrap();
    let phone = login_on(&w, Some("phone"), t(1));
    let desk = login_on(&w, Some("desk"), t(2));
    // Signed on the phone before, and not handed in yet.
    let begun = challenge(&w, t(2));

    let done = w.call_at(&desk, Verb::LogoutEverywhere {}, t(3));

    assert_eq!(done, Ok(Reply::LoggedOutEverywhere { logins: 2 }));
    for ended in [&phone, &desk] {
        refused_for_all(&w, ended, ErrorCode::DeadToken);
    }
    let late = try_login(&w, &begun, &w.proof.sign(&begun), t(4));
    assert_eq!(late, Err(ErrorCode::BadProof));
    // The session goes on, and the Slayer logs in again.
    assert!(
        w.call_at(&session, Verb::Brief { summon: None }, t(4))
            .is_ok()
    );
    let again = login_on(&w, Some("desk"), t(5));
    let listed = logins(&w, &again, t(5));
    assert!(listed.iter().all(|login| login.device != "phone"));
    assert!(w.call_at(&again, Verb::Home {}, t(5)).is_ok());
}

#[test]
fn the_logins_say_which_device_since_when_and_last_used_and_show_no_secret() {
    let w = world();
    w.tokens.clone().end_logins().unwrap();
    let phone = login_on(&w, Some("phone"), t(1));
    let desk = login_on(&w, Some("  desk\u{1b}[31m\n"), t(2));
    let quiet = login_on(&w, None, t(3));
    // The phone is used ten minutes later, by any verb at all.
    w.call_at(&phone, Verb::ProjectList {}, t(601)).unwrap();

    let list = logins(&w, &desk, t(700));

    let listed: Vec<_> = list
        .iter()
        .map(|l| (l.device.as_str(), l.since, l.used, l.this))
        .collect();
    assert_eq!(
        listed,
        [
            ("phone", t(1), t(601), false),
            // Its name is one line of plain text, whatever was sent.
            ("desk[31m", t(2), t(700), true),
            ("a device without a name", t(3), t(3), false),
        ]
    );
    let line = serde_json::to_string(&list).unwrap();
    for login in [&phone, &desk, &quiet] {
        let token = login.token.as_deref().unwrap();
        assert!(!line.contains(token), "the list shows a token");
    }
}
