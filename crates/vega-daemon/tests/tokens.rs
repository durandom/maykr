//! The token store as a file in the daemon's state tree: it passes the
//! Tokens contract, and what it issued is still good, or still dead,
//! after the daemon was started again.

mod scratch;

use std::fs;
use std::os::unix::fs::PermissionsExt;

use scratch::Scratch;
use vega_api::{Grant, Lookup, Minted, SessionGrant, TokenError, Tokens};
use vega_core::{SeatAddress, SummonId, Timestamp};
use vega_daemon::FileTokens;

/// A store with the directory it lives in, which goes when the store does.
struct Kept {
    tokens: FileTokens,
    _scratch: Scratch,
}

impl Tokens for Kept {
    fn mint_session(
        &mut self,
        seat: &SeatAddress,
        summon: &SummonId,
    ) -> Result<Minted, TokenError> {
        self.tokens.mint_session(seat, summon)
    }

    fn mint_slayer(&mut self) -> Result<String, TokenError> {
        self.tokens.mint_slayer()
    }

    fn lookup(&self, token: &str) -> Result<Lookup, TokenError> {
        self.tokens.lookup(token)
    }

    fn kill(&mut self, token: &str) -> Result<(), TokenError> {
        self.tokens.kill(token)
    }

    fn sessions(&self) -> Result<Vec<(String, SessionGrant)>, TokenError> {
        self.tokens.sessions()
    }

    fn challenge(&mut self, until: Timestamp) -> Result<String, TokenError> {
        self.tokens.challenge(until)
    }

    fn redeem(&mut self, challenge: &str, now: Timestamp) -> Result<bool, TokenError> {
        self.tokens.redeem(challenge, now)
    }
}

fn kept() -> Box<Kept> {
    let scratch = Scratch::new("tokens");
    let tokens = FileTokens::new(scratch.path().join("state/tokens.json"));
    Box::new(Kept {
        tokens,
        _scratch: scratch,
    })
}

vega_testkit::tokens_contract!(kept);

fn seat() -> SeatAddress {
    "sentinel@vega/vega-7".parse().expect("a seat address")
}

fn summon() -> SummonId {
    "41:r4-assign:sentinel@vega/vega-7"
        .parse()
        .expect("a summon id")
}

const fn t(seconds: u64) -> Timestamp {
    Timestamp::from_unix_millis(1_798_000_000_000 + seconds * 1000)
}

#[test]
fn what_was_issued_is_still_good_after_the_daemon_was_started_again() {
    let scratch = Scratch::new("tokens");
    let path = scratch.path().join("tokens.json");
    let mut before = FileTokens::new(&path);
    let session = before.mint_session(&seat(), &summon()).unwrap();
    let slayer = before.mint_slayer().unwrap();
    let gone = before.mint_slayer().unwrap();
    before.kill(&gone).unwrap();
    let challenge = before.challenge(t(120)).unwrap();
    drop(before);

    // A new value over the same file is the daemon after a restart.
    let mut after = FileTokens::new(&path);
    let Lookup::Live(Grant::Session(grant)) = after.lookup(&session.token).unwrap() else {
        panic!("the session's token did not outlive the daemon");
    };
    assert_eq!(grant.seat, seat());
    assert_eq!(grant.summon, summon());
    assert_eq!(grant.session, session.session);
    assert_eq!(after.lookup(&slayer), Ok(Lookup::Live(Grant::Slayer)));
    // A login that was given back stays given back.
    assert_eq!(after.lookup(&gone), Ok(Lookup::Dead));
    assert_eq!(after.redeem(&challenge, t(60)), Ok(true));
    // And a new token is none of the old ones.
    let next = after.mint_session(&seat(), &summon()).unwrap();
    assert_ne!(next.token, session.token);
    assert_ne!(next.session, session.session);
}

#[test]
fn two_handles_to_one_file_see_the_same_tokens() {
    let scratch = Scratch::new("tokens");
    let path = scratch.path().join("tokens.json");
    let mut one = FileTokens::new(&path);
    let other = FileTokens::new(&path);
    let token = one.mint_slayer().unwrap();
    assert_eq!(other.lookup(&token), Ok(Lookup::Live(Grant::Slayer)));
    one.kill(&token).unwrap();
    assert_eq!(other.lookup(&token), Ok(Lookup::Dead));
}

#[test]
fn the_file_is_for_the_daemon_alone() {
    let scratch = Scratch::new("tokens");
    let path = scratch.path().join("state/tokens.json");
    FileTokens::new(&path).mint_slayer().unwrap();
    let mode = fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn a_file_that_others_can_read_is_not_used() {
    let scratch = Scratch::new("tokens");
    let path = scratch.path().join("tokens.json");
    let mut tokens = FileTokens::new(&path);
    let token = tokens.mint_slayer().unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    // What is in it is no secret any more: nobody is anybody by it.
    assert!(matches!(
        tokens.lookup(&token),
        Err(TokenError::Unavailable { .. })
    ));
    assert!(tokens.mint_slayer().is_err());
}

#[test]
fn a_file_nobody_can_read_is_not_an_empty_store() {
    let scratch = Scratch::new("tokens");
    let path = scratch.path().join("tokens.json");
    fs::write(&path, "not tokens").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    let mut tokens = FileTokens::new(&path);
    // Unknown stops: an empty store would call every session's token
    // unknown and every dead one never issued.
    let Err(TokenError::Unavailable { reason }) = tokens.lookup("anything") else {
        panic!("a broken file was taken for a token store");
    };
    assert!(tokens.mint_slayer().is_err());
    assert!(reason.contains("tokens.json"), "{reason}");
}

#[test]
fn no_error_and_no_debug_form_shows_a_token() {
    let scratch = Scratch::new("tokens");
    let path = scratch.path().join("tokens.json");
    let mut tokens = FileTokens::new(&path);
    let token = tokens.mint_slayer().unwrap();
    assert!(!format!("{tokens:?}").contains(&token));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    let error = tokens.lookup(&token).unwrap_err();
    assert!(!error.to_string().contains(&token));
}

#[test]
fn a_token_is_long_and_made_of_plain_signs() {
    let scratch = Scratch::new("tokens");
    let mut tokens = FileTokens::new(scratch.path().join("tokens.json"));
    let token = tokens.mint_slayer().unwrap();
    // 256 bits from the system, in hex: nobody guesses it.
    assert!(token.len() >= 64, "{}", token.len());
    assert!(
        token
            .chars()
            .all(|sign| sign.is_ascii_alphanumeric() || sign == '-')
    );
}
