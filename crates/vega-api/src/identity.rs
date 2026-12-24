//! Who is calling: the daemon alone decides. A client hands in a token and
//! nothing else; what the token stands for is looked up here.
//!
//! Two things can stand behind a token. A session token is minted when the
//! daemon starts a session for a summon; it is bound to the seat, the
//! session and the summon, and it is dead when the session ends. A Slayer
//! session is issued after the Slayer proved who they are, and it is short.
//! No token, a dead token and an unknown token stand for nobody.

use thiserror::Error;
use vega_core::{SeatAddress, SessionId, SummonId, Timestamp};

/// What a client hands in with a request. It names no actor: there is no
/// field for one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Credentials {
    pub token: Option<String>,
}

impl Credentials {
    /// No token at all.
    pub fn none() -> Self {
        Self::default()
    }

    pub fn token(token: impl Into<String>) -> Self {
        Self {
            token: Some(token.into()),
        }
    }
}

/// What a session token is bound to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionGrant {
    /// The seat the session fills.
    pub seat: SeatAddress,
    /// What the daemon calls this run of the seat. It is the session of the
    /// actor on every write, and the session of the receipt.
    pub session: SessionId,
    /// The summon the session was started under.
    pub summon: SummonId,
}

/// What a live token stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Grant {
    Session(SessionGrant),
    /// The Slayer, on the device that logged in, until they log out.
    Slayer,
}

/// What the token store says about a token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    Live(Grant),
    /// It was a token once: its session ended, or it was given back.
    Dead,
    /// The store never issued it.
    Unknown,
}

/// A session token, new, and the session it was minted for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Minted {
    pub token: String,
    pub session: SessionId,
}

/// How many dead tokens a store remembers, the newest ones. Telling a dead
/// token from one that was never issued is a courtesy to whoever still
/// holds it, and both are refused: what is older is forgotten, so the
/// store does not grow with every session there ever was.
pub const DEAD_KEPT: usize = 256;

/// Why the token store did not do what it was asked.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TokenError {
    /// The store could not be asked. Nothing is known: unknown stops.
    #[error("the token store is not available: {reason}")]
    Unavailable { reason: String },
}

/// The token store: what the daemon has issued and not taken back.
///
/// It mints, it remembers and it forgets; it decides nothing, and it reads
/// no clock. A token of the Slayer lives until it is given back: there is
/// no time after which it ends by itself. Tokens and challenges are texts
/// nobody can guess from what they stand for; how a store makes them is
/// its own business.
///
/// A store is asked about a token it is shown, and never gives one out
/// again: a token is told once, when it is minted. So a store needs to
/// keep only what recognises a token.
pub trait Tokens {
    /// Mints a token for a session of a seat, started under a summon. Every
    /// call gives a new token and a new session name.
    fn mint_session(&mut self, seat: &SeatAddress, summon: &SummonId)
    -> Result<Minted, TokenError>;

    /// Mints a token that stands for the Slayer until it is killed: one
    /// per login, and so one per device.
    fn mint_slayer(&mut self) -> Result<String, TokenError>;

    fn lookup(&self, token: &str) -> Result<Lookup, TokenError>;

    /// Makes a token dead. Safe to repeat; a text that never was a token
    /// stays unknown. The store remembers the newest `DEAD_KEPT` dead
    /// tokens as dead; an older one is unknown to it.
    fn kill(&mut self, token: &str) -> Result<(), TokenError>;

    /// What the live session tokens are bound to, in the order they were
    /// minted. The tokens themselves are not given.
    fn sessions(&self) -> Result<Vec<SessionGrant>, TokenError>;

    /// Makes the token of a session dead, by the name of the session. Safe
    /// to repeat; a session the store does not know is none to end.
    fn end_session(&mut self, session: &SessionId) -> Result<(), TokenError>;

    /// A new challenge for the Slayer to sign, good until `until`.
    fn challenge(&mut self, until: Timestamp) -> Result<String, TokenError>;

    /// Takes a challenge back: `true` when the store issued it, nobody took
    /// it back before and `now` is not past its time. It is gone either way,
    /// so a challenge is good once.
    fn redeem(&mut self, challenge: &str, now: Timestamp) -> Result<bool, TokenError>;
}

/// Why a proof could not be judged.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ProofError {
    /// The check itself could not run. That is no proof: unknown stops.
    #[error("the proof could not be checked: {reason}")]
    Unavailable { reason: String },
}

/// The proof that the Slayer is the Slayer, apart from every token.
///
/// The daemon issues a challenge; the Slayer's client has it signed with a
/// key that needs the Slayer present; this facade says whether the proof is
/// a signature of that challenge by a signer the daemon is configured to
/// allow. It knows nothing of sessions and issues nothing.
pub trait SlayerProof {
    fn verify(&self, challenge: &str, proof: &str) -> Result<bool, ProofError>;
}
