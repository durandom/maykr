use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use vega_api::{Grant, Lookup, Minted, SessionGrant, TokenError, Tokens};
use vega_core::{SeatAddress, SummonId, Timestamp};

/// A token store in memory. It passes the contract in `tokens_contract`.
///
/// A clone is a second handle to the same tokens, so a test keeps one and
/// gives the other to an API, and the tokens outlive the API: a new API
/// over the same handle is a restarted daemon. Its tokens are numbered,
/// not random: a test may read them, nothing may guess them in earnest.
#[derive(Debug, Clone, Default)]
pub struct FakeTokens {
    inner: Rc<RefCell<Inner>>,
}

#[derive(Debug, Default)]
struct Inner {
    minted: u64,
    live: Vec<(String, Grant)>,
    dead: BTreeSet<String>,
    challenges: BTreeMap<String, Timestamp>,
    unavailable: bool,
}

impl Inner {
    fn ask(&self) -> Result<(), TokenError> {
        if self.unavailable {
            return Err(TokenError::Unavailable {
                reason: "the test took it away".to_owned(),
            });
        }
        Ok(())
    }

    fn next(&mut self, what: &str) -> String {
        self.minted += 1;
        format!("{what}-{:04}", self.minted)
    }
}

impl FakeTokens {
    pub fn new() -> Self {
        Self::default()
    }

    /// The live token of the session that was started under a summon: what
    /// the launch hands to the session. The newest, when a session was
    /// started under the id more than once.
    pub fn token_of(&self, summon: &SummonId) -> Option<String> {
        let inner = self.inner.borrow();
        let minted = inner.live.iter().rev().find(
            |(_, grant)| matches!(grant, Grant::Session(session) if session.summon == *summon),
        );
        minted.map(|(token, _)| token.clone())
    }

    /// From now on the store cannot be asked.
    pub fn make_unavailable(&self) {
        self.inner.borrow_mut().unavailable = true;
    }

    pub fn make_available(&self) {
        self.inner.borrow_mut().unavailable = false;
    }
}

impl Tokens for FakeTokens {
    fn mint_session(
        &mut self,
        seat: &SeatAddress,
        summon: &SummonId,
    ) -> Result<Minted, TokenError> {
        let mut inner = self.inner.borrow_mut();
        inner.ask()?;
        let token = inner.next("session-token");
        let name = format!("s{}", inner.minted);
        let session = name.parse().map_err(|error| TokenError::Unavailable {
            reason: format!("{name:?} is no session id: {error}"),
        })?;
        let grant = SessionGrant {
            seat: seat.clone(),
            session,
            summon: summon.clone(),
        };
        let minted = Minted {
            token: token.clone(),
            session: grant.session.clone(),
        };
        inner.live.push((token, Grant::Session(grant)));
        Ok(minted)
    }

    fn mint_slayer(&mut self, until: Timestamp) -> Result<String, TokenError> {
        let mut inner = self.inner.borrow_mut();
        inner.ask()?;
        let token = inner.next("slayer-token");
        inner.live.push((token.clone(), Grant::Slayer { until }));
        Ok(token)
    }

    fn lookup(&self, token: &str) -> Result<Lookup, TokenError> {
        let inner = self.inner.borrow();
        inner.ask()?;
        if inner.dead.contains(token) {
            return Ok(Lookup::Dead);
        }
        let live = inner.live.iter().find(|(held, _)| held == token);
        Ok(live.map_or(Lookup::Unknown, |(_, grant)| Lookup::Live(grant.clone())))
    }

    fn kill(&mut self, token: &str) -> Result<(), TokenError> {
        let mut inner = self.inner.borrow_mut();
        inner.ask()?;
        let before = inner.live.len();
        inner.live.retain(|(held, _)| held != token);
        if inner.live.len() != before {
            inner.dead.insert(token.to_owned());
        }
        Ok(())
    }

    fn sessions(&self) -> Result<Vec<(String, SessionGrant)>, TokenError> {
        let inner = self.inner.borrow();
        inner.ask()?;
        let sessions = inner.live.iter().filter_map(|(token, grant)| match grant {
            Grant::Session(session) => Some((token.clone(), session.clone())),
            Grant::Slayer { .. } => None,
        });
        Ok(sessions.collect())
    }

    fn challenge(&mut self, until: Timestamp) -> Result<String, TokenError> {
        let mut inner = self.inner.borrow_mut();
        inner.ask()?;
        let challenge = inner.next("challenge");
        inner.challenges.insert(challenge.clone(), until);
        Ok(challenge)
    }

    fn redeem(&mut self, challenge: &str, now: Timestamp) -> Result<bool, TokenError> {
        let mut inner = self.inner.borrow_mut();
        inner.ask()?;
        let until = inner.challenges.remove(challenge);
        Ok(until.is_some_and(|until| now <= until))
    }
}
