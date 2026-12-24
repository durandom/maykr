//! The contract of the token store (`maykr_api::Tokens`): what every store
//! of tokens must do, the in-memory fake and a real adapter alike.
//!
//! ```text
//! maykr_testkit::tokens_contract!(|| Box::new(MyTokens::new()));
//! ```
//!
//! The expression is called once per case and must give a new store that
//! has issued nothing.

use std::collections::BTreeSet;

use maykr_api::{Grant, Lookup, Tokens, USED_STEP};
use maykr_core::{SeatAddress, SummonId, Timestamp};

/// Lists the cases once; see `bead_contract`.
macro_rules! cases {
    ($($name:ident),+ $(,)?) => {
        /// Every case of the contract, by name.
        pub const CASES: &[(&str, fn(&mut dyn Tokens))] = &[
            $((stringify!($name), $name)),+
        ];

        /// Expands to one test per case of the Tokens contract. The
        /// argument is an expression that can be called without arguments
        /// and gives a new token store in a box.
        #[macro_export]
        macro_rules! tokens_contract {
            ($make:expr) => {
                $(
                    #[test]
                    fn $name() {
                        $crate::tokens_contract::run_case(stringify!($name), &mut *($make)());
                    }
                )+
            };
        }
    };
}

cases![
    a_new_store_knows_no_token,
    a_session_token_is_live_and_bound_to_seat_session_and_summon,
    every_mint_gives_another_token_and_another_session,
    a_token_does_not_spell_out_what_it_stands_for,
    a_killed_token_is_dead_and_stays_dead,
    killing_what_never_was_a_token_leaves_it_unknown,
    a_slayer_token_lives_until_it_is_killed_and_is_no_session,
    sessions_lists_the_live_session_tokens_in_order,
    a_session_that_is_ended_by_its_name_has_a_dead_token_and_no_other_has,
    a_challenge_is_good_once,
    a_challenge_past_its_time_is_not_good,
    a_challenge_nobody_issued_is_not_good,
    a_challenge_is_no_token,
    the_logins_of_the_slayer_are_listed_with_their_device_and_without_a_secret,
    a_login_that_is_used_says_when_to_about_a_minute,
    ending_every_login_ends_them_at_once_and_leaves_the_sessions,
    what_was_begun_before_every_login_ended_gives_no_login_afterwards,
];

/// Runs one case of the contract against a new store. Panics when the
/// store breaks the contract, and when there is no case of that name.
pub fn run_case(name: &str, tokens: &mut dyn Tokens) {
    let Some((_, case)) = CASES.iter().find(|(case, _)| *case == name) else {
        panic!("the Tokens contract has no case {name:?}");
    };
    case(tokens);
}

const T0: Timestamp = Timestamp::from_unix_millis(1_798_000_000_000);

const fn t(seconds: u64) -> Timestamp {
    Timestamp::from_unix_millis(T0.unix_millis() + seconds * 1000)
}

fn seat(text: &str) -> SeatAddress {
    text.parse().expect("a seat address")
}

fn summon(text: &str) -> SummonId {
    text.parse().expect("a summon id")
}

fn a_new_store_knows_no_token(tokens: &mut dyn Tokens) {
    assert_eq!(tokens.lookup("anything"), Ok(Lookup::Unknown));
    assert_eq!(tokens.lookup(""), Ok(Lookup::Unknown));
    assert_eq!(tokens.sessions(), Ok(Vec::new()));
}

fn a_session_token_is_live_and_bound_to_seat_session_and_summon(tokens: &mut dyn Tokens) {
    let (seat, summon) = (
        seat("sentinel@maykr/maykr-2"),
        summon("7:r4-assign:sentinel@maykr/maykr-2"),
    );
    let minted = tokens.mint_session(&seat, &summon).unwrap();
    let Ok(Lookup::Live(Grant::Session(grant))) = tokens.lookup(&minted.token) else {
        panic!("a minted token is live");
    };
    assert_eq!(grant.seat, seat);
    assert_eq!(grant.summon, summon);
    assert_eq!(grant.session, minted.session);
}

fn every_mint_gives_another_token_and_another_session(tokens: &mut dyn Tokens) {
    let (seat, summon) = (seat("uac@maykr"), summon("3:r3:uac@maykr"));
    let mut seen = BTreeSet::new();
    let mut sessions = BTreeSet::new();
    for _ in 0..5 {
        let minted = tokens.mint_session(&seat, &summon).unwrap();
        assert!(seen.insert(minted.token), "a token was issued twice");
        assert!(
            sessions.insert(minted.session),
            "a session name was given twice"
        );
    }
    assert!(seen.insert(tokens.mint_slayer("a device", T0).unwrap()));
    assert!(seen.insert(tokens.mint_slayer("a device", T0).unwrap()));
}

fn a_token_does_not_spell_out_what_it_stands_for(tokens: &mut dyn Tokens) {
    let (seat, summon) = (
        seat("sentinel@maykr/maykr-2"),
        summon("7:r4-assign:sentinel@maykr/maykr-2"),
    );
    let minted = tokens.mint_session(&seat, &summon).unwrap();
    // Nobody shall make a token up from what they know about a seat.
    assert!(!minted.token.contains(&seat.to_string()));
    assert!(!minted.token.contains(&summon.to_string()));
    assert_ne!(minted.token, minted.session.to_string());
    assert!(!minted.token.is_empty());
    assert!(!minted.token.chars().any(char::is_whitespace));
}

fn a_killed_token_is_dead_and_stays_dead(tokens: &mut dyn Tokens) {
    let minted = tokens
        .mint_session(&seat("uac@maykr"), &summon("3:r3:uac@maykr"))
        .unwrap();
    let slayer = tokens.mint_slayer("a device", T0).unwrap();
    tokens.kill(&minted.token).unwrap();
    tokens.kill(&slayer).unwrap();
    assert_eq!(tokens.lookup(&minted.token), Ok(Lookup::Dead));
    assert_eq!(tokens.lookup(&slayer), Ok(Lookup::Dead));
    // Again: harmless.
    tokens.kill(&minted.token).unwrap();
    assert_eq!(tokens.lookup(&minted.token), Ok(Lookup::Dead));
    assert_eq!(tokens.sessions(), Ok(Vec::new()));
    // And nothing brings it back: a new token is another token.
    let next = tokens
        .mint_session(&seat("uac@maykr"), &summon("3:r3:uac@maykr"))
        .unwrap();
    assert_ne!(next.token, minted.token);
    assert_eq!(tokens.lookup(&minted.token), Ok(Lookup::Dead));
}

fn killing_what_never_was_a_token_leaves_it_unknown(tokens: &mut dyn Tokens) {
    tokens.kill("made-up").unwrap();
    assert_eq!(tokens.lookup("made-up"), Ok(Lookup::Unknown));
}

fn a_slayer_token_lives_until_it_is_killed_and_is_no_session(tokens: &mut dyn Tokens) {
    let token = tokens.mint_slayer("a device", T0).unwrap();
    assert_eq!(tokens.lookup(&token), Ok(Lookup::Live(Grant::Slayer)));
    assert_eq!(tokens.sessions(), Ok(Vec::new()));
    // A second login, on a second device, has a token of its own, and
    // giving one back leaves the other.
    let other = tokens.mint_slayer("a device", T0).unwrap();
    tokens.kill(&token).unwrap();
    assert_eq!(tokens.lookup(&token), Ok(Lookup::Dead));
    assert_eq!(tokens.lookup(&other), Ok(Lookup::Live(Grant::Slayer)));
}

fn sessions_lists_the_live_session_tokens_in_order(tokens: &mut dyn Tokens) {
    let first = tokens
        .mint_session(&seat("uac@maykr"), &summon("3:r3:uac@maykr"))
        .unwrap();
    let second = tokens
        .mint_session(&seat("pm@maykr"), &summon("5:r1:pm@maykr"))
        .unwrap();
    let third = tokens
        .mint_session(&seat("uac@maykr"), &summon("9:r9:uac@maykr"))
        .unwrap();
    tokens.mint_slayer("a device", T0).unwrap();
    tokens.kill(&second.token).unwrap();
    let live = tokens.sessions().unwrap();
    let listed: Vec<_> = live.iter().map(|grant| grant.session.clone()).collect();
    assert_eq!(listed, [first.session, third.session]);
    assert_eq!(live[1].summon, summon("9:r9:uac@maykr"));
}

fn a_session_that_is_ended_by_its_name_has_a_dead_token_and_no_other_has(tokens: &mut dyn Tokens) {
    let (seat, summon) = (seat("uac@maykr"), summon("3:r3:uac@maykr"));
    let one = tokens.mint_session(&seat, &summon).unwrap();
    let other = tokens.mint_session(&seat, &summon).unwrap();
    let slayer = tokens.mint_slayer("a device", T0).unwrap();
    tokens.end_session(&one.session).unwrap();
    assert_eq!(tokens.lookup(&one.token), Ok(Lookup::Dead));
    // Again, and one nobody knows: harmless.
    tokens.end_session(&one.session).unwrap();
    tokens.end_session(&"s-made-up".parse().unwrap()).unwrap();
    assert!(matches!(tokens.lookup(&other.token), Ok(Lookup::Live(_))));
    assert_eq!(tokens.lookup(&slayer), Ok(Lookup::Live(Grant::Slayer)));
    let live = tokens.sessions().unwrap();
    assert_eq!(live.len(), 1);
    assert_eq!(live[0].session, other.session);
}

fn a_challenge_is_good_once(tokens: &mut dyn Tokens) {
    let challenge = tokens.challenge(t(120)).unwrap();
    let other = tokens.challenge(t(120)).unwrap();
    assert_ne!(challenge, other);
    assert_eq!(tokens.redeem(&challenge, t(120)), Ok(true));
    assert_eq!(tokens.redeem(&challenge, t(1)), Ok(false));
    assert_eq!(tokens.redeem(&other, t(0)), Ok(true));
}

fn a_challenge_past_its_time_is_not_good(tokens: &mut dyn Tokens) {
    let challenge = tokens.challenge(t(120)).unwrap();
    assert_eq!(tokens.redeem(&challenge, t(121)), Ok(false));
    // It is gone, not waiting for an earlier clock.
    assert_eq!(tokens.redeem(&challenge, t(1)), Ok(false));
}

fn a_challenge_nobody_issued_is_not_good(tokens: &mut dyn Tokens) {
    assert_eq!(tokens.redeem("made-up", t(0)), Ok(false));
    assert_eq!(tokens.redeem("", t(0)), Ok(false));
}

fn a_challenge_is_no_token(tokens: &mut dyn Tokens) {
    let challenge = tokens.challenge(t(120)).unwrap();
    assert_eq!(tokens.lookup(&challenge), Ok(Lookup::Unknown));
}

fn the_logins_of_the_slayer_are_listed_with_their_device_and_without_a_secret(
    tokens: &mut dyn Tokens,
) {
    assert_eq!(tokens.logins("anything"), Ok(Vec::new()));
    let desk = tokens.mint_slayer("desk", t(0)).unwrap();
    let phone = tokens.mint_slayer("phone", t(60)).unwrap();
    let gone = tokens.mint_slayer("lost", t(70)).unwrap();
    let session = tokens
        .mint_session(&seat("uac@maykr"), &summon("3:r3:uac@maykr"))
        .unwrap();
    tokens.kill(&gone).unwrap();
    let logins = tokens.logins(&phone).unwrap();
    let listed: Vec<_> = logins
        .iter()
        .map(|login| (login.device.as_str(), login.since, login.used, login.this))
        .collect();
    assert_eq!(
        listed,
        [("desk", t(0), t(0), false), ("phone", t(60), t(60), true)]
    );
    let shown = format!("{logins:?}");
    for secret in [&desk, &phone, &gone, &session.token] {
        assert!(!shown.contains(secret.as_str()), "a list shows a token");
    }
    // Asked by a session, or by nobody, none is marked.
    for asking in [session.token.as_str(), ""] {
        let logins = tokens.logins(asking).unwrap();
        assert!(logins.iter().all(|login| !login.this));
    }
}

fn a_login_that_is_used_says_when_to_about_a_minute(tokens: &mut dyn Tokens) {
    let desk = tokens.mint_slayer("desk", t(0)).unwrap();
    let phone = tokens.mint_slayer("phone", t(0)).unwrap();
    let step = USED_STEP.as_secs();
    let used = |tokens: &dyn Tokens| -> Vec<_> {
        let logins = tokens.logins("").unwrap();
        logins.iter().map(|login| login.used).collect()
    };
    tokens.used(&desk, t(step - 1)).unwrap();
    assert_eq!(used(tokens), [t(0), t(0)]);
    tokens.used(&desk, t(step)).unwrap();
    assert_eq!(used(tokens), [t(step), t(0)]);
    // A session's token, a dead one and a made-up one change nothing.
    let session = tokens
        .mint_session(&seat("uac@maykr"), &summon("3:r3:uac@maykr"))
        .unwrap();
    tokens.kill(&phone).unwrap();
    for other in [session.token.as_str(), phone.as_str(), "made-up"] {
        tokens.used(other, t(1000)).unwrap();
    }
    assert_eq!(used(tokens), [t(step)]);
    assert_eq!(tokens.lookup(&phone), Ok(Lookup::Dead));
    assert_eq!(tokens.logins("").unwrap()[0].since, t(0));
}

fn ending_every_login_ends_them_at_once_and_leaves_the_sessions(tokens: &mut dyn Tokens) {
    assert_eq!(tokens.end_logins(), Ok(0));
    let desk = tokens.mint_slayer("desk", t(0)).unwrap();
    let one = tokens
        .mint_session(&seat("uac@maykr"), &summon("3:r3:uac@maykr"))
        .unwrap();
    let phone = tokens.mint_slayer("phone", t(1)).unwrap();
    let two = tokens
        .mint_session(&seat("pm@maykr"), &summon("5:r1:pm@maykr"))
        .unwrap();
    assert_eq!(tokens.end_logins(), Ok(2));
    assert_eq!(tokens.lookup(&desk), Ok(Lookup::Dead));
    assert_eq!(tokens.lookup(&phone), Ok(Lookup::Dead));
    assert_eq!(tokens.logins(&desk), Ok(Vec::new()));
    for session in [&one, &two] {
        assert!(matches!(
            tokens.lookup(&session.token),
            Ok(Lookup::Live(Grant::Session(_)))
        ));
    }
    assert_eq!(tokens.sessions().unwrap().len(), 2);
    // The next login is a login like any other.
    let next = tokens.mint_slayer("desk", t(2)).unwrap();
    assert_eq!(tokens.lookup(&next), Ok(Lookup::Live(Grant::Slayer)));
}

fn what_was_begun_before_every_login_ended_gives_no_login_afterwards(tokens: &mut dyn Tokens) {
    let challenge = tokens.challenge(t(120)).unwrap();
    tokens.end_logins().unwrap();
    assert_eq!(tokens.redeem(&challenge, t(1)), Ok(false));
}
