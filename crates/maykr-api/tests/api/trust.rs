//! A daemon set to trust its host: a call without a token is the Slayer
//! when it came by the socket in the daemon's home, as it was in vega 1.0.
//! One that came over the network is nobody. A token is still what it
//! stands for wherever it came from, and a bad one is still nobody.

use maykr_api::{
    Api, ApiError, CameFrom, Credentials, ErrorCode, Reply, Request, Settings, Trust, Verb,
    WhichSession,
};
use maykr_core::steering::Action;
use maykr_core::{Actor, Report};

use super::{TestApi, World, every_verb, opening, t, uac, world};

/// The API of a daemon set to this trust, over the fakes of the world.
fn api(w: &World, trust: Trust) -> TestApi {
    let settings = Settings {
        trust,
        ..Settings::default()
    };
    Api::new(
        w.projects.clone(),
        w.tokens.clone(),
        w.proof.clone(),
        settings,
    )
}

/// The API of a daemon that asks its own host for no login.
fn trusting(w: &World) -> TestApi {
    api(w, Trust::None)
}

/// Whoever comes by the socket in the daemon's home and holds no token.
fn by_the_socket() -> Credentials {
    Credentials {
        from: CameFrom::Socket,
        ..Credentials::none()
    }
}

fn call(w: &World, who: &Credentials, verb: Verb) -> Result<Reply, ApiError> {
    trusting(w)
        .handle(&Request::new(verb), who, t(1))
        .into_result()
}

#[test]
fn a_daemon_asks_for_the_login_unless_it_is_set_otherwise() {
    assert_eq!(Settings::default().trust, Trust::Login);
}

#[test]
fn without_a_token_a_call_by_the_socket_is_the_slayer_when_the_daemon_trusts_its_host() {
    let w = world();
    let nobody = by_the_socket();

    let home = call(&w, &nobody, Verb::Home {});
    let Ok(Reply::Home(home)) = home else {
        panic!("no home: {home:?}");
    };
    assert_eq!(home.actor, Actor::Slayer);
    assert_eq!(
        call(&w, &nobody, Verb::ProjectList {}),
        w.call(&w.slayer(), Verb::ProjectList {})
    );

    // It steers, and the change is the Slayer's.
    let before = w.changes().len();
    let bead = w.one.clone();
    let action = Action::Hold;
    let preview = call(&w, &nobody, Verb::Preview { action, bead });
    let Ok(Reply::Preview(preview)) = preview else {
        panic!("no preview: {preview:?}");
    };
    let token = preview.token;
    call(&w, &nobody, Verb::Apply { token }).expect("apply");
    let written = w.changes().split_off(before);
    assert!(!written.is_empty());
    for change in &written {
        assert_eq!(change.actor, Actor::Slayer, "{change:?}");
    }
}

#[test]
fn a_daemon_that_trusts_its_host_still_takes_a_token_for_what_it_stands_for() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);

    // The session is its seat: it gets its brief, and it does not steer.
    assert!(call(&w, &session, Verb::Brief { summon: None }).is_ok());
    let bead = w.two.clone();
    let action = Action::Hold;
    let steered = call(&w, &session, Verb::Preview { action, bead });
    assert_eq!(steered.unwrap_err().code, ErrorCode::NotSlayer);

    // A token nobody issued and a token that is dead stay nobody.
    for made_up in ["", "slayer", "uac@maykr"] {
        let refused = call(&w, &Credentials::token(made_up), Verb::Home {});
        assert_eq!(refused.unwrap_err().code, ErrorCode::UnknownToken);
    }
    let report = Report::Done { head: None };
    call(&w, &session, Verb::Report { report }).unwrap();
    let refused = call(&w, &session, Verb::Home {});
    assert_eq!(refused.unwrap_err().code, ErrorCode::DeadToken);
}

/// This is how the browser and the command line ask in a home that is set
/// so. A session has its token there, too, and opens nothing with it.
#[test]
fn the_slayer_opens_a_seat_by_the_socket_without_a_token_and_a_session_does_not() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    let seat = WhichSession::Seat(uac());
    let verbs = [
        Verb::Openings {},
        opening("uac"),
        Verb::SessionSwitch {
            session: seat,
            asked_from: None,
        },
    ];

    for verb in &verbs {
        let refused = call(&w, &session, verb.clone()).expect_err("a session");
        assert_eq!(refused.code, ErrorCode::NotSlayer, "{verb:?}");
    }
    assert_eq!(w.running(&uac()), None);
    for verb in verbs {
        let answer = call(&w, &by_the_socket(), verb.clone());
        assert!(answer.is_ok(), "{verb:?}: {answer:?}");
    }
    assert!(w.running(&uac()).is_some());
}

#[test]
fn without_a_token_nobody_does_what_only_a_session_in_its_seat_may() {
    let w = world();
    let refused = call(&w, &by_the_socket(), Verb::Brief { summon: None });
    assert_eq!(refused.unwrap_err().code, ErrorCode::NotASeat);
}

#[test]
fn a_logout_without_a_token_ends_no_login_of_a_device() {
    let w = world();
    let device = w.slayer();
    let nobody = by_the_socket();

    assert_eq!(call(&w, &nobody, Verb::Logout {}), Ok(Reply::LoggedOut));
    assert!(matches!(
        call(&w, &device, Verb::Home {}),
        Ok(Reply::Home(_))
    ));

    // The list of the logins marks none as the one that asks.
    let listed = call(&w, &nobody, Verb::LoginList {});
    let Ok(Reply::Logins { logins }) = listed else {
        panic!("no logins: {listed:?}");
    };
    assert!(!logins.is_empty());
    assert!(logins.iter().all(|login| !login.this), "{logins:?}");
}

/// The host of the daemon is trusted, and no other: who comes over the
/// network says who it is with a token, as when the daemon asks everybody.
#[test]
fn without_a_token_a_call_over_the_network_is_nobody_whatever_the_trust() {
    let w = world();
    // What nobody said the way of came over the network.
    let nobody = Credentials::none();
    assert_eq!(nobody.from, CameFrom::Network);
    assert_eq!(Credentials::token("some").from, CameFrom::Network);
    let before = w.changes();
    for trust in [Trust::Login, Trust::None] {
        for verb in every_verb(&w) {
            let open = matches!(verb.name(), "health" | "challenge" | "login");
            let request = Request::new(verb.clone()).in_project(w.project.clone());
            let mut api = api(&w, trust);
            assert_eq!(api.project_about(&request, &nobody), None, "{verb:?}");
            assert_eq!(api.begin_upgrade(&request, &nobody), None, "{verb:?}");
            let answer = api.handle(&request, &nobody, t(1)).into_result();
            let code = answer.map_err(|error| error.code);
            let refused = code == Err(ErrorCode::NoToken);
            assert_eq!(refused, !open, "{trust:?} {verb:?}: {code:?}");
        }
    }
    assert_eq!(w.changes(), before, "nobody changed something");
}

/// What a session and the Slayer hold is the same wherever they are.
#[test]
fn a_session_on_another_host_is_its_seat_when_the_daemon_trusts_its_host() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    assert_eq!(session.from, CameFrom::Network);

    assert!(call(&w, &session, Verb::Brief { summon: None }).is_ok());
    let home = call(&w, &session, Verb::Home {});
    let Ok(Reply::Home(home)) = home else {
        panic!("no home: {home:?}");
    };
    assert!(matches!(home.actor, Actor::Seat { .. }), "{:?}", home.actor);
    let bead = w.two.clone();
    let action = Action::Hold;
    let steered = call(&w, &session, Verb::Preview { action, bead });
    assert_eq!(steered.unwrap_err().code, ErrorCode::NotSlayer);

    // A session there that drops its token is nobody, and not the Slayer.
    let dropped = Credentials {
        token: None,
        ..session
    };
    let refused = call(&w, &dropped, Verb::Home {});
    assert_eq!(refused.unwrap_err().code, ErrorCode::NoToken);
}

#[test]
fn from_another_host_the_slayer_logs_in_when_the_daemon_trusts_its_host() {
    let w = world();
    let mut api = trusting(&w);

    let device = super::login(&mut api, &w.proof, t(1));

    assert_eq!(device.from, CameFrom::Network);
    let home = call(&w, &device, Verb::Home {});
    let Ok(Reply::Home(home)) = home else {
        panic!("no home: {home:?}");
    };
    assert_eq!(home.actor, Actor::Slayer);
    let guess = Credentials::token("guess");
    let refused = call(&w, &guess, Verb::Home {});
    assert_eq!(refused.unwrap_err().code, ErrorCode::UnknownToken);
}
