use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;

use maykr_api::{
    DEAD_KEPT, Grant, Login, Lookup, Minted, SessionGrant, TokenError, Tokens, USED_STEP,
};
use maykr_core::{SeatAddress, SessionId, SummonId, Timestamp};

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
    /// The logins of the live Slayer tokens, by token.
    logins: BTreeMap<String, Login>,
    /// The newest last.
    dead: VecDeque<String>,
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

    /// Makes dead what `over` picks.
    fn end(&mut self, over: impl Fn(&str, &Grant) -> bool) {
        let (dead, live): (Vec<_>, Vec<_>) = std::mem::take(&mut self.live)
            .into_iter()
            .partition(|(token, grant)| over(token, grant));
        self.live = live;
        for (token, _) in &dead {
            self.logins.remove(token);
        }
        self.dead.extend(dead.into_iter().map(|(token, _)| token));
        while self.dead.len() > DEAD_KEPT {
            self.dead.pop_front();
        }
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

    fn mint_slayer(&mut self, device: &str, now: Timestamp) -> Result<String, TokenError> {
        let mut inner = self.inner.borrow_mut();
        inner.ask()?;
        let token = inner.next("slayer-token");
        inner.live.push((token.clone(), Grant::Slayer));
        let login = Login {
            device: device.to_owned(),
            since: now,
            used: now,
            this: false,
        };
        inner.logins.insert(token.clone(), login);
        Ok(token)
    }

    fn used(&mut self, token: &str, now: Timestamp) -> Result<(), TokenError> {
        let mut inner = self.inner.borrow_mut();
        inner.ask()?;
        if let Some(login) = inner.logins.get_mut(token) {
            let gone = now.unix_millis().checked_sub(login.used.unix_millis());
            if gone.is_none_or(|gone| u128::from(gone) >= USED_STEP.as_millis()) {
                login.used = now;
            }
        }
        Ok(())
    }

    fn logins(&self, asking: &str) -> Result<Vec<Login>, TokenError> {
        let inner = self.inner.borrow();
        inner.ask()?;
        let logins = inner.live.iter().filter_map(|(token, _)| {
            let login = inner.logins.get(token)?.clone();
            Some(Login {
                this: token == asking,
                ..login
            })
        });
        Ok(logins.collect())
    }

    fn end_logins(&mut self) -> Result<u32, TokenError> {
        let mut inner = self.inner.borrow_mut();
        inner.ask()?;
        let logins = inner.logins.len();
        inner.end(|_, grant| *grant == Grant::Slayer);
        inner.challenges.clear();
        Ok(u32::try_from(logins).unwrap_or(u32::MAX))
    }

    fn lookup(&self, token: &str) -> Result<Lookup, TokenError> {
        let inner = self.inner.borrow();
        inner.ask()?;
        if inner.dead.iter().any(|dead| dead == token) {
            return Ok(Lookup::Dead);
        }
        let live = inner.live.iter().find(|(held, _)| held == token);
        Ok(live.map_or(Lookup::Unknown, |(_, grant)| Lookup::Live(grant.clone())))
    }

    fn kill(&mut self, token: &str) -> Result<(), TokenError> {
        let mut inner = self.inner.borrow_mut();
        inner.ask()?;
        inner.end(|held, _| held == token);
        Ok(())
    }

    fn sessions(&self) -> Result<Vec<SessionGrant>, TokenError> {
        let inner = self.inner.borrow();
        inner.ask()?;
        let sessions = inner.live.iter().filter_map(|(_, grant)| match grant {
            Grant::Session(session) => Some(session.clone()),
            Grant::Slayer => None,
        });
        Ok(sessions.collect())
    }

    fn end_session(&mut self, session: &SessionId) -> Result<(), TokenError> {
        let mut inner = self.inner.borrow_mut();
        inner.ask()?;
        inner.end(|_, grant| matches!(grant, Grant::Session(held) if held.session == *session));
        Ok(())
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
