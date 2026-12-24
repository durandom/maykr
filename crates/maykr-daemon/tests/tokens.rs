//! The token store as a file in the daemon's state tree: it passes the
//! Tokens contract, and what it issued is still good, or still dead,
//! after the daemon was started again.

mod scratch;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use maykr_api::{DEAD_KEPT, Grant, Login, Lookup, Minted, SessionGrant, TokenError, Tokens};
use maykr_core::{SeatAddress, SessionId, SummonId, Timestamp};
use maykr_daemon::FileTokens;
use scratch::Scratch;

const T0: Timestamp = t(0);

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

    fn mint_slayer(&mut self, device: &str, now: Timestamp) -> Result<String, TokenError> {
        self.tokens.mint_slayer(device, now)
    }

    fn used(&mut self, token: &str, now: Timestamp) -> Result<(), TokenError> {
        self.tokens.used(token, now)
    }

    fn logins(&self, asking: &str) -> Result<Vec<Login>, TokenError> {
        self.tokens.logins(asking)
    }

    fn end_logins(&mut self) -> Result<u32, TokenError> {
        self.tokens.end_logins()
    }

    fn lookup(&self, token: &str) -> Result<Lookup, TokenError> {
        self.tokens.lookup(token)
    }

    fn kill(&mut self, token: &str) -> Result<(), TokenError> {
        self.tokens.kill(token)
    }

    fn sessions(&self) -> Result<Vec<SessionGrant>, TokenError> {
        self.tokens.sessions()
    }

    fn end_session(&mut self, session: &SessionId) -> Result<(), TokenError> {
        self.tokens.end_session(session)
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

maykr_testkit::tokens_contract!(kept);

fn seat() -> SeatAddress {
    "sentinel@maykr/maykr-7".parse().expect("a seat address")
}

fn summon() -> SummonId {
    "41:r4-assign:sentinel@maykr/maykr-7"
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
    let slayer = before.mint_slayer("a device", T0).unwrap();
    let gone = before.mint_slayer("a device", T0).unwrap();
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
    assert_eq!(after.logins(&slayer).unwrap()[0].device, "a device");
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
    let token = one.mint_slayer("a device", T0).unwrap();
    assert_eq!(other.lookup(&token), Ok(Lookup::Live(Grant::Slayer)));
    one.kill(&token).unwrap();
    assert_eq!(other.lookup(&token), Ok(Lookup::Dead));
}

#[test]
fn the_file_is_for_the_daemon_alone() {
    let scratch = Scratch::new("tokens");
    let path = scratch.path().join("state/tokens.json");
    FileTokens::new(&path).mint_slayer("a device", T0).unwrap();
    let mode = fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn a_file_that_others_can_read_is_not_used() {
    let scratch = Scratch::new("tokens");
    let path = scratch.path().join("tokens.json");
    let mut tokens = FileTokens::new(&path);
    let token = tokens.mint_slayer("a device", T0).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    // What is in it is no secret any more: nobody is anybody by it.
    assert!(matches!(
        tokens.lookup(&token),
        Err(TokenError::Unavailable { .. })
    ));
    assert!(tokens.mint_slayer("a device", T0).is_err());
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
    assert!(tokens.mint_slayer("a device", T0).is_err());
    assert!(reason.contains("tokens.json"), "{reason}");
}

#[test]
fn no_error_and_no_debug_form_shows_a_token() {
    let scratch = Scratch::new("tokens");
    let path = scratch.path().join("tokens.json");
    let mut tokens = FileTokens::new(&path);
    let token = tokens.mint_slayer("a device", T0).unwrap();
    assert!(!format!("{tokens:?}").contains(&token));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    let error = tokens.lookup(&token).unwrap_err();
    assert!(!error.to_string().contains(&token));
}

#[test]
fn a_token_is_long_and_made_of_plain_signs() {
    let scratch = Scratch::new("tokens");
    let mut tokens = FileTokens::new(scratch.path().join("tokens.json"));
    let token = tokens.mint_slayer("a device", T0).unwrap();
    // 256 bits from the system, in hex: nobody guesses it.
    assert!(token.len() >= 64, "{}", token.len());
    assert!(
        token
            .chars()
            .all(|sign| sign.is_ascii_alphanumeric() || sign == '-')
    );
}

/// The bytes of every file below a directory.
fn every_file(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(every_file(&path));
        } else {
            let bytes = fs::read(&path).unwrap();
            found.push((path, bytes));
        }
    }
    found
}

#[test]
fn no_file_of_the_store_holds_a_token_live_or_dead() {
    let scratch = Scratch::new("tokens");
    let path = scratch.path().join("state/tokens.json");
    let mut tokens = FileTokens::new(&path);
    // What the file would keep if a write were cut off beside it, too.
    let mut issued = Vec::new();
    let session = tokens.mint_session(&seat(), &summon()).unwrap();
    let ended = tokens.mint_session(&seat(), &summon()).unwrap();
    issued.extend([session.token, ended.token.clone()]);
    issued.push(tokens.mint_slayer("a device", T0).unwrap());
    let gone = tokens.mint_slayer("a device", T0).unwrap();
    issued.push(gone.clone());
    let mut held = every_file(scratch.path());
    tokens.kill(&gone).unwrap();
    tokens.end_session(&ended.session).unwrap();
    held.extend(every_file(scratch.path()));

    assert!(held.len() >= 2, "the files were looked at");
    for (path, bytes) in held {
        let text = String::from_utf8(bytes).unwrap().to_ascii_lowercase();
        for token in &issued {
            // Not whole, and not a half of it either.
            for part in [&token[..32], &token[32..]] {
                assert!(!text.contains(part), "{} holds a token", path.display());
            }
        }
    }
}

#[test]
fn what_the_file_holds_opens_nothing() {
    let scratch = Scratch::new("tokens");
    let path = scratch.path().join("tokens.json");
    let mut tokens = FileTokens::new(&path);
    let token = tokens.mint_slayer("a device", T0).unwrap();
    tokens.mint_session(&seat(), &summon()).unwrap();
    // Every text in the file, handed in as if it were a token.
    let text = fs::read_to_string(&path).unwrap();
    for part in text.split('"') {
        assert_eq!(tokens.lookup(part), Ok(Lookup::Unknown), "{part:?}");
    }
    assert_eq!(tokens.lookup(&token), Ok(Lookup::Live(Grant::Slayer)));
}

#[test]
fn every_token_has_a_salt_of_its_own() {
    let scratch = Scratch::new("tokens");
    let path = scratch.path().join("tokens.json");
    let mut tokens = FileTokens::new(&path);
    tokens.mint_slayer("a device", T0).unwrap();
    tokens.mint_slayer("a device", T0).unwrap();
    let held: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let salts: Vec<&str> = held["live"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| one["mark"]["salt"].as_str().unwrap())
        .collect();
    assert_eq!(salts.len(), 2);
    assert_ne!(salts[0], salts[1]);
    assert!(salts[0].len() >= 32, "128 bits at least");
}

#[test]
fn a_dead_token_is_forgotten_after_so_many_newer_ones_and_is_refused_all_the_same() {
    let scratch = Scratch::new("tokens");
    let path = scratch.path().join("tokens.json");
    let mut tokens = FileTokens::new(&path).not_waiting_for_the_disk();
    let mut issued = Vec::new();
    for _ in 0..DEAD_KEPT + 3 {
        let token = tokens.mint_slayer("a device", T0).unwrap();
        tokens.kill(&token).unwrap();
        issued.push(token);
    }
    let live = tokens.mint_slayer("a device", T0).unwrap();

    let held: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(held["dead"].as_array().unwrap().len(), DEAD_KEPT);
    // The oldest are forgotten, and not alive again.
    for token in &issued[..3] {
        assert_eq!(tokens.lookup(token), Ok(Lookup::Unknown));
    }
    assert_eq!(tokens.lookup(&issued[3]), Ok(Lookup::Dead));
    assert_eq!(tokens.lookup(issued.last().unwrap()), Ok(Lookup::Dead));
    assert_eq!(tokens.lookup(&live), Ok(Lookup::Live(Grant::Slayer)));
}

#[test]
fn a_file_of_the_form_that_held_the_tokens_themselves_is_not_read() {
    let scratch = Scratch::new("tokens");
    let path = scratch.path().join("tokens.json");
    fs::write(&path, r#"{"format":1,"live":[],"dead":[]}"#).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    let error = FileTokens::new(&path).lookup("anything").unwrap_err();
    assert!(error.to_string().contains("its form is 1"), "{error}");
}
