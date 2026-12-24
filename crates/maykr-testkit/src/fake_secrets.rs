use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use maykr_core::{
    Asker, Declared, Given, Purpose, Secret, SecretEntry, SecretName, SecretState, Secrets,
    SecretsError, Timestamp, secrets_for,
};

use crate::secrets_contract::SecretsBench;

/// Secrets in memory. They pass the contract in `secrets_contract`.
///
/// A clone is a second handle to the same secrets: a test keeps one and
/// gives the other to an API.
#[derive(Debug, Clone, Default)]
pub struct FakeSecrets {
    inner: Rc<RefCell<Inner>>,
}

#[derive(Debug, Default)]
struct Inner {
    declared: BTreeMap<SecretName, Declared>,
    values: BTreeMap<SecretName, (Secret, Timestamp)>,
    unreadable: BTreeSet<SecretName>,
}

impl Inner {
    fn value(&self, secret: &SecretName) -> Result<&Secret, SecretsError> {
        if self.unreadable.contains(secret) {
            let reason = format!("the test made the value of {secret} unreadable");
            return Err(SecretsError::Unavailable { reason });
        }
        let value = self.values.get(secret).map(|(value, _)| value);
        value.ok_or_else(|| SecretsError::NoValue {
            secret: secret.clone(),
        })
    }
}

impl FakeSecrets {
    /// A store in which nothing is declared.
    pub fn new() -> Self {
        Self::default()
    }

    /// Declares a secret, beside the others or in place of the one of the
    /// same name.
    pub fn declare(&self, secret: Declared) {
        let mut inner = self.inner.borrow_mut();
        inner.declared.insert(secret.name.clone(), secret);
    }

    /// The value a secret has, whoever it is for.
    pub fn value(&self, secret: &SecretName) -> Option<String> {
        let inner = self.inner.borrow();
        let value = inner.values.get(secret);
        value.map(|(value, _)| value.expose().to_owned())
    }

    /// From now on the value of a secret cannot be read, until it is set
    /// again.
    pub fn make_unreadable(&self, secret: &SecretName) {
        self.inner.borrow_mut().unreadable.insert(secret.clone());
    }
}

impl Secrets for FakeSecrets {
    fn list(&self, asker: &Asker) -> Result<Vec<SecretEntry>, SecretsError> {
        let inner = self.inner.borrow();
        let entry = |secret: &Declared| SecretEntry {
            declared: secret.clone(),
            set: inner.values.get(&secret.name).map(|(_, at)| *at),
            state: match inner.value(&secret.name) {
                _ if !secret.is_for(asker) => SecretState::NotForArena,
                Ok(_) => SecretState::Ok,
                Err(SecretsError::NoValue { .. }) => SecretState::NoValue,
                Err(_) => SecretState::Unreadable,
            },
        };
        Ok(inner.declared.values().map(entry).collect())
    }

    fn give(&self, purpose: &Purpose, asker: &Asker) -> Result<Given, SecretsError> {
        let inner = self.inner.borrow();
        let (due, elsewhere) = secrets_for(inner.declared.values(), purpose, asker)?;
        let mut variables = BTreeMap::new();
        for secret in due {
            let value = inner.value(&secret.name)?.clone();
            variables.insert(secret.variable.clone(), value);
        }
        Ok(Given {
            variables,
            elsewhere,
        })
    }

    fn set(
        &mut self,
        secret: &SecretName,
        value: &Secret,
        now: Timestamp,
    ) -> Result<(), SecretsError> {
        let mut inner = self.inner.borrow_mut();
        if !inner.declared.contains_key(secret) {
            return Err(SecretsError::NotDeclared {
                secret: secret.clone(),
            });
        }
        inner.unreadable.remove(secret);
        inner.values.insert(secret.clone(), (value.clone(), now));
        Ok(())
    }
}

/// The fake on the bench of the Secrets contract.
#[derive(Debug, Default)]
pub struct FakeSecretsBench {
    secrets: FakeSecrets,
}

impl FakeSecretsBench {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SecretsBench for FakeSecretsBench {
    fn secrets(&mut self) -> &mut dyn Secrets {
        &mut self.secrets
    }

    fn declare(&mut self, secret: Declared) {
        self.secrets.declare(secret);
    }

    fn spoil(&mut self, secret: &SecretName) {
        self.secrets.make_unreadable(secret);
    }
}
