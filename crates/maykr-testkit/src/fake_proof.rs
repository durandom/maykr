use std::cell::Cell;
use std::rc::Rc;

use maykr_api::{ProofError, SlayerProof};

/// A proof of the Slayer in memory: whoever knows the secret can sign.
///
/// It stands in for a signature with a key that needs the Slayer present.
/// A test signs with `sign`; an agent in a test has no handle and cannot.
#[derive(Debug, Clone)]
pub struct FakeProof {
    secret: String,
    unavailable: Rc<Cell<bool>>,
}

impl FakeProof {
    pub fn new(secret: impl Into<String>) -> Self {
        Self {
            secret: secret.into(),
            unavailable: Rc::default(),
        }
    }

    /// The proof for a challenge, as the Slayer's key would give it.
    pub fn sign(&self, challenge: &str) -> String {
        format!("signed by {} for {challenge}", self.secret)
    }

    /// From now on no proof can be checked.
    pub fn make_unavailable(&self) {
        self.unavailable.set(true);
    }
}

impl SlayerProof for FakeProof {
    fn verify(&self, challenge: &str, proof: &str) -> Result<bool, ProofError> {
        if self.unavailable.get() {
            return Err(ProofError::Unavailable {
                reason: "the test took it away".to_owned(),
            });
        }
        Ok(proof == self.sign(challenge))
    }
}
