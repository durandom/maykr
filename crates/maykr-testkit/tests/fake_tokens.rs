//! The in-memory token store passes the contract of the Tokens facade,
//! outlives whoever was given a handle, and can be taken away.

use maykr_api::{Lookup, TokenError, Tokens};
use maykr_core::{SeatAddress, SummonId, Timestamp};
use maykr_testkit::FakeTokens;

const T0: Timestamp = Timestamp::from_unix_millis(1_798_000_000_000);

maykr_testkit::tokens_contract!(|| Box::new(FakeTokens::new()));

fn seat() -> SeatAddress {
    "sentinel@maykr/maykr-2".parse().expect("a seat address")
}

fn summon() -> SummonId {
    "7:r4-assign:sentinel@maykr/maykr-2"
        .parse()
        .expect("a summon id")
}

#[test]
fn what_was_minted_outlives_the_handle_that_minted_it() {
    let kept = FakeTokens::new();
    let mut given = kept.clone();
    let minted = given.mint_session(&seat(), &summon()).unwrap();
    drop(given);
    assert!(matches!(kept.lookup(&minted.token), Ok(Lookup::Live(_))));
}

#[test]
fn the_token_of_a_summon_is_the_newest_live_one() {
    let mut tokens = FakeTokens::new();
    assert_eq!(tokens.token_of(&summon()), None);
    let first = tokens.mint_session(&seat(), &summon()).unwrap();
    let second = tokens.mint_session(&seat(), &summon()).unwrap();
    assert_eq!(tokens.token_of(&summon()), Some(second.token.clone()));
    tokens.kill(&second.token).unwrap();
    assert_eq!(tokens.token_of(&summon()), Some(first.token));
}

#[test]
fn a_store_that_is_taken_away_answers_nothing() {
    let mut tokens = FakeTokens::new();
    let minted = tokens.mint_session(&seat(), &summon()).unwrap();
    tokens.make_unavailable();
    let gone = |result: Result<(), TokenError>| assert!(result.is_err());
    gone(tokens.lookup(&minted.token).map(|_| ()));
    gone(tokens.mint_session(&seat(), &summon()).map(|_| ()));
    gone(tokens.kill(&minted.token));
    gone(tokens.sessions().map(|_| ()));
    gone(tokens.end_session(&minted.session));
    gone(tokens.mint_slayer("a device", T0).map(|_| ()));
    gone(tokens.used(&minted.token, T0));
    gone(tokens.logins("").map(|_| ()));
    gone(tokens.end_logins().map(|_| ()));
    tokens.make_available();
    assert!(matches!(tokens.lookup(&minted.token), Ok(Lookup::Live(_))));
}

#[test]
fn it_forgets_a_dead_token_after_so_many_newer_ones() {
    let mut tokens = FakeTokens::new();
    let first = tokens.mint_slayer("a device", T0).unwrap();
    tokens.kill(&first).unwrap();
    for _ in 0..maykr_api::DEAD_KEPT {
        assert_eq!(tokens.lookup(&first), Ok(Lookup::Dead));
        let next = tokens.mint_slayer("a device", T0).unwrap();
        tokens.kill(&next).unwrap();
    }
    assert_eq!(tokens.lookup(&first), Ok(Lookup::Unknown));
}
