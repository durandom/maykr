//! The Onboardings facade in memory.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use maykr_core::ProjectKey;
use maykr_core::onboarding::{Onboarding, Onboardings};

use crate::onboardings_contract::OnboardingsBench;

/// The records of the onboarding sessions in memory. It passes the
/// contract in `onboardings_contract`. A clone is a second handle to the
/// same records.
#[derive(Debug, Clone, Default)]
pub struct FakeOnboardings {
    inner: Arc<Mutex<Inner>>,
}

#[derive(Debug, Default)]
struct Inner {
    kept: BTreeMap<ProjectKey, Onboarding>,
    trouble: Option<String>,
}

impl FakeOnboardings {
    pub fn new() -> Self {
        Self::default()
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().expect("no test died with it in hand")
    }

    /// From now on nothing is kept and nothing is read, and this is why;
    /// `None` ends it.
    pub fn fail_with(&self, trouble: Option<&str>) {
        self.inner().trouble = trouble.map(str::to_owned);
    }

    fn ready(&self) -> Result<MutexGuard<'_, Inner>, String> {
        let inner = self.inner();
        match &inner.trouble {
            Some(trouble) => Err(trouble.clone()),
            None => Ok(inner),
        }
    }
}

impl Onboardings for FakeOnboardings {
    fn list(&self) -> Result<Vec<Onboarding>, String> {
        Ok(self.ready()?.kept.values().cloned().collect())
    }

    fn put(&mut self, onboarding: &Onboarding) -> Result<(), String> {
        let mut inner = self.ready()?;
        inner
            .kept
            .insert(onboarding.key.clone(), onboarding.clone());
        Ok(())
    }

    fn remove(&mut self, key: &ProjectKey) -> Result<(), String> {
        self.ready()?.kept.remove(key);
        Ok(())
    }
}

impl OnboardingsBench for FakeOnboardings {
    fn onboardings(&mut self) -> &mut dyn Onboardings {
        self
    }

    fn again(&self) -> Box<dyn Onboardings> {
        Box::new(self.clone())
    }
}
