//! A session gets a forge token for the repository of its Project from
//! the daemon, and for nothing else. Nothing about it is written anywhere.

use maykr_api::{Api, ErrorCode, Reply, Request, Verb};
use maykr_core::{FORGE_TOKEN_MAX_LIFE, ProjectKey, Repository, Timestamp};
use maykr_testkit::FakeForgeTokens;

use super::{World, parsed, t, uac, world};

fn repository() -> Repository {
    parsed("forge.example/slayer/maykr")
}

fn credential(repository: Repository) -> Verb {
    Verb::ForgeCredential { repository }
}

/// The mint of the daemon's host: the Project `maykr` has one repository.
fn mint(w: &World) -> FakeForgeTokens {
    let mint = FakeForgeTokens::new();
    mint.allow(&w.project, &repository());
    mint
}

/// One call to a daemon with a mint.
fn call(
    w: &World,
    mint: &FakeForgeTokens,
    who: &maykr_api::Credentials,
    verb: Verb,
    now: Timestamp,
) -> Result<Reply, maykr_api::ApiError> {
    let api = Api::new(
        w.projects.clone(),
        w.tokens.clone(),
        w.proof.clone(),
        maykr_api::Settings::default(),
    );
    let mut api = api.with_forge_tokens(Box::new(mint.clone()));
    api.handle(&Request::new(verb), who, now).into_result()
}

#[test]
fn a_session_gets_a_token_for_the_repository_of_its_project() {
    let w = world();
    let mint = mint(&w);
    let session = w.sentinel_at_work(&w.one);

    let reply = call(&w, &mint, &session, credential(repository()), t(5));

    let Ok(Reply::ForgeCredential {
        repository: for_repository,
        username,
        secret,
        expires,
    }) = reply
    else {
        panic!("no credential: {reply:?}");
    };
    assert_eq!(for_repository, repository());
    assert!(!username.is_empty() && !secret.is_empty());
    // The mint was asked for the Project of the seat, and the token is
    // short-lived by the daemon's clock.
    assert_eq!(mint.scope(&secret), Some(repository()));
    let minted = mint.minted();
    assert_eq!(minted.len(), 1);
    assert_eq!((&minted[0].1, minted[0].2), (&repository(), expires));
    let life = expires.unix_millis() - t(5).unix_millis();
    assert!(life > 0 && u128::from(life) <= FORGE_TOKEN_MAX_LIFE.as_millis());
}

#[test]
fn every_call_mints_anew() {
    let w = world();
    let mint = mint(&w);
    let session = w.sentinel_at_work(&w.one);
    let secret = |now| match call(&w, &mint, &session, credential(repository()), now) {
        Ok(Reply::ForgeCredential { secret, .. }) => secret,
        other => panic!("no credential: {other:?}"),
    };

    assert_ne!(secret(t(5)), secret(t(6)));
    assert_eq!(mint.minted().len(), 2);
}

#[test]
fn another_repository_gets_no_token_however_it_is_asked_for() {
    let w = world();
    let mint = mint(&w);
    let session = w.sentinel_at_work(&w.one);
    let others = [
        "forge.example/slayer/other",
        "forge.example/slayer/maykr/sub",
        "forge.example/someone/maykr",
        "elsewhere.example/slayer/maykr",
    ];

    for other in others {
        let asked = call(&w, &mint, &session, credential(parsed(other)), t(5));
        let error = asked.expect_err(other);
        assert_eq!(error.code, ErrorCode::NoCredential, "{other}");
        // The refusal says what was asked for, and nothing of a token.
        assert!(error.message.contains(other), "{}", error.message);
    }
    assert_eq!(mint.minted(), []);
}

#[test]
fn the_project_is_the_one_of_the_seat_and_never_the_callers_word() {
    let w = world();
    // The repository of another Project of the same daemon.
    let other: ProjectKey = parsed("other");
    let theirs: Repository = parsed("forge.example/slayer/other");
    let mint = mint(&w);
    mint.allow(&other, &theirs);
    let session = w.sentinel_at_work(&w.one);
    let request = Request::new(credential(theirs.clone())).in_project(other);
    let mut api = w.api().with_forge_tokens(Box::new(mint.clone()));

    let asked = api.handle(&request, &session, t(5)).into_result();

    assert_eq!(asked.unwrap_err().code, ErrorCode::OtherProject);
    let asked = call(&w, &mint, &session, credential(theirs), t(5));
    assert_eq!(asked.unwrap_err().code, ErrorCode::NoCredential);
    assert_eq!(mint.minted(), []);
}

#[test]
fn only_a_session_in_its_seat_gets_a_token() {
    let w = world();
    let mint = mint(&w);
    let session = w.sentinel_at_work(&w.one);
    let verb = || credential(repository());

    // The Slayer has credentials of their own for the forge.
    let slayer = call(&w, &mint, &w.slayer(), verb(), t(5));
    assert_eq!(slayer.unwrap_err().code, ErrorCode::NotASeat);
    let nobody = maykr_api::Credentials::none();
    let none = call(&w, &mint, &nobody, verb(), t(5));
    assert_eq!(none.unwrap_err().code, ErrorCode::NoToken);
    // The session ends with its report: its token gets it nothing more.
    let report = Verb::Report {
        report: maykr_core::Report::Done { head: None },
    };
    w.call(&session, Verb::Brief { summon: None })
        .expect("brief");
    w.call(&session, report).expect("report");
    let ended = call(&w, &mint, &session, verb(), t(5));
    assert_eq!(ended.unwrap_err().code, ErrorCode::DeadToken);
    assert_eq!(mint.minted(), []);
}

/// The role that works with the Slayer's own login gets no token of the
/// factory, and every other role gets one as before.
#[test]
fn a_role_that_acts_as_the_slayer_gets_no_token() {
    let w = world();
    let mint = mint(&w);
    let uac = {
        let post = Verb::Post {
            to: uac(),
            about: Some(w.one.clone()),
            text: "Look at this.".to_owned(),
        };
        w.call(&w.slayer(), post).unwrap();
        w.beat(t(1));
        w.session(&uac())
    };
    let sentinel = w.sentinel_at_work(&w.one);
    assert!(call(&w, &mint, &uac, credential(repository()), t(5)).is_ok());

    w.projects.act_as_slayer(&w.project, &parsed("uac"));

    let asked = call(&w, &mint, &uac, credential(repository()), t(5));
    let error = asked.unwrap_err();
    assert_eq!(error.code, ErrorCode::NoCredential);
    assert!(error.message.contains("login"), "{}", error.message);
    assert_eq!(mint.minted().len(), 1);
    assert!(call(&w, &mint, &sentinel, credential(repository()), t(5)).is_ok());
}

#[test]
fn a_daemon_without_a_mint_and_a_mint_that_cannot_be_asked_give_no_token() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);

    // No mint is configured on this daemon's host.
    let none = w.call(&session, credential(repository()));
    let error = none.unwrap_err();
    assert_eq!(error.code, ErrorCode::Unavailable);
    assert!(
        error.message.contains("mints no forge tokens"),
        "{}",
        error.message
    );

    let mint = mint(&w);
    mint.make_unavailable();
    let down = call(&w, &mint, &session, credential(repository()), t(5));
    assert_eq!(down.unwrap_err().code, ErrorCode::Unavailable);
}

#[test]
fn a_token_is_written_nowhere() {
    let w = world();
    let mint = mint(&w);
    let session = w.sentinel_at_work(&w.one);
    let changes = w.changes();
    let ledger = w.projects.ledger(&w.project).state();

    let reply = call(&w, &mint, &session, credential(repository()), t(5));

    let Ok(Reply::ForgeCredential { secret, .. }) = reply else {
        panic!("no credential: {reply:?}");
    };
    assert_eq!(w.changes(), changes);
    assert_eq!(w.projects.ledger(&w.project).state(), ledger);
    let written = format!("{:?} {:?}", w.changes(), ledger);
    assert!(!written.contains(&secret));
}
