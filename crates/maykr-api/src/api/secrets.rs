//! The keys of the tools a Session calls: who asks for them is found here,
//! what they are given is the store's to say.

use maykr_core::{Asker, Purpose, SecretName, Secrets, SecretsError, Timestamp};

use super::{Api, Caller, refuse};
use crate::secrets::{SecretValue, SecretView};
use crate::{ApiError, ErrorCode, Projects, Reply, SlayerProof, Tokens};

const NONE: &str = "this daemon keeps no secrets";

impl<P: Projects, T: Tokens, V: SlayerProof> Api<P, T, V> {
    /// The same API with a store of secrets. Without one nobody is given a
    /// secret and no value is taken.
    #[must_use]
    pub fn with_secrets(mut self, secrets: Box<dyn Secrets>) -> Self {
        self.secrets = Some(secrets);
        self
    }

    fn secrets(&self) -> Result<&dyn Secrets, ApiError> {
        let none = || ApiError::new(ErrorCode::Unavailable, NONE);
        self.secrets.as_deref().ok_or_else(none)
    }

    /// Who asks. The Arena of a Session is the one its role runs in, by the
    /// configuration of its Project: no request has a word for it.
    fn asker(&self, caller: &Caller) -> Result<Asker, ApiError> {
        let Caller::Seat { grant, .. } = caller else {
            return Ok(Asker::Slayer);
        };
        let seat = &grant.seat;
        let parts = self.projects.open(&seat.project)?;
        let Some(role) = parts.config.roles.get(&seat.role) else {
            return refuse(ErrorCode::NoSeat, format!("there is no seat {seat}"));
        };
        let arena = role.arena.clone();
        Ok(Asker::Session { arena })
    }

    pub(super) fn secret_list(&self, caller: &Caller) -> Result<Reply, ApiError> {
        let secrets = self.secrets()?.list(&self.asker(caller)?)?;
        Ok(Reply::Secrets {
            secrets: secrets.into_iter().map(SecretView::from).collect(),
        })
    }

    /// The variables of one command. Nothing is written down of it.
    pub(super) fn secret_env(&self, caller: &Caller, purpose: &Purpose) -> Result<Reply, ApiError> {
        let given = self.secrets()?.give(purpose, &self.asker(caller)?)?;
        let env = given.variables.iter();
        Ok(Reply::SecretEnv {
            env: env
                .map(|(name, value)| (name.clone(), value.into()))
                .collect(),
            elsewhere: given.elsewhere,
        })
    }

    pub(super) fn secret_set(
        &mut self,
        name: &SecretName,
        value: &SecretValue,
        now: Timestamp,
    ) -> Result<Reply, ApiError> {
        let Some(secrets) = &mut self.secrets else {
            return refuse(ErrorCode::Unavailable, NONE);
        };
        if value.expose().is_empty() {
            return refuse(ErrorCode::BadRequest, "the value of the secret is empty");
        }
        if value.expose().contains('\0') {
            let message = "the value of the secret holds a NUL, and no variable can hold one";
            return refuse(ErrorCode::BadRequest, message);
        }
        secrets.set(name, &value.into(), now)?;
        Ok(Reply::SecretSet { name: name.clone() })
    }
}

impl From<SecretsError> for ApiError {
    fn from(error: SecretsError) -> Self {
        let code = match &error {
            SecretsError::NoneFor { .. }
            | SecretsError::NotForArena { .. }
            | SecretsError::NoValue { .. }
            | SecretsError::NotDeclared { .. } => ErrorCode::NoSecret,
            SecretsError::Unavailable { .. } => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}
