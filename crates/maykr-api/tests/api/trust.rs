//! A daemon set to trust its host: a call without a token is the Slayer,
//! as it was in vega 1.0. A token is still what it stands for, and a bad
//! one is still nobody.

use maykr_api::{Api, ApiError, Credentials, ErrorCode, Reply, Request, Settings, Trust, Verb};
use maykr_core::steering::Action;
use maykr_core::{Actor, Report};

use super::{TestApi, World, t, world};

/// The API of a daemon that asks for no login, over the fakes of the world.
fn trusting(w: &World) -> TestApi {
    let settings = Settings {
        trust: Trust::None,
        ..Settings::default()
    };
    Api::new(
        w.projects.clone(),
        w.tokens.clone(),
        w.proof.clone(),
        settings,
    )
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
fn without_a_token_the_caller_is_the_slayer_when_the_daemon_trusts_its_host() {
    let w = world();
    let nobody = Credentials::none();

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

#[test]
fn without_a_token_nobody_does_what_only_a_session_in_its_seat_may() {
    let w = world();
    let refused = call(&w, &Credentials::none(), Verb::Brief { summon: None });
    assert_eq!(refused.unwrap_err().code, ErrorCode::NotASeat);
}

#[test]
fn a_logout_without_a_token_ends_no_login_of_a_device() {
    let w = world();
    let device = w.slayer();
    let nobody = Credentials::none();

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
