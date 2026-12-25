use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use maykr_core::{Incident, IncidentId, IncidentStatus, Pager, PagerError};

use crate::pager_contract::PagerBench;

/// A pager in memory. It passes the contract in `pager_contract`.
///
/// A clone is a second handle to the same pager, on another thread too: a
/// test keeps one and gives the other to whoever looks there.
#[derive(Debug, Clone, Default)]
pub struct FakePager {
    inner: Arc<Mutex<Inner>>,
}

#[derive(Debug, Default)]
struct Inner {
    incidents: BTreeMap<IncidentId, Incident>,
    /// What every call gives instead of an answer.
    trouble: Option<PagerError>,
    /// The incidents nobody can ask for by their id.
    silent: BTreeSet<IncidentId>,
    looks: u32,
    asked: Vec<IncidentId>,
}

impl FakePager {
    /// A pager that knows no incident.
    pub fn new() -> Self {
        Self::default()
    }

    /// An incident of the service `PTEST01`, with something in every field.
    pub fn sample(id: &str, status: IncidentStatus) -> Incident {
        Incident {
            id: id.parse().expect("an incident id"),
            number: 43,
            status,
            changed: "2026-12-24T20:11:05Z".to_owned(),
            title: "disk full".to_owned(),
            service: "PTEST01".parse().expect("a service id"),
            service_name: "Example Service".to_owned(),
            urgency: "high".to_owned(),
            created: "2026-12-24T20:11:05Z".to_owned(),
            address: format!("https://pager.example/incidents/{id}"),
        }
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Puts an incident there, in place of the one with its id.
    pub fn put(&self, incident: Incident) {
        self.inner().incidents.insert(incident.id.clone(), incident);
    }

    /// The pager knows nothing of this incident any more.
    pub fn forget(&self, id: &IncidentId) {
        self.inner().incidents.remove(id);
    }

    /// From now on every call gives this error; `None` ends it.
    pub fn fail_with(&self, trouble: Option<PagerError>) {
        self.inner().trouble = trouble;
    }

    /// From now on nobody gets an answer who asks for this one incident.
    /// The list goes on.
    pub fn fail_for(&self, id: &IncidentId) {
        self.inner().silent.insert(id.clone());
    }

    /// How often the open list was asked for.
    pub fn looks(&self) -> u32 {
        self.inner().looks
    }

    /// Every incident that was asked for by its id, in order.
    pub fn asked(&self) -> Vec<IncidentId> {
        self.inner().asked.clone()
    }
}

fn no_answer() -> PagerError {
    PagerError::Unreachable {
        reason: "the test cut the pager off".to_owned(),
    }
}

impl Pager for FakePager {
    fn open(&self) -> Result<Vec<Incident>, PagerError> {
        let mut inner = self.inner();
        inner.looks += 1;
        if let Some(trouble) = &inner.trouble {
            return Err(trouble.clone());
        }
        let open = |incident: &&Incident| incident.status != IncidentStatus::Resolved;
        Ok(inner.incidents.values().filter(open).cloned().collect())
    }

    fn incident(&self, id: &IncidentId) -> Result<Option<Incident>, PagerError> {
        let mut inner = self.inner();
        inner.asked.push(id.clone());
        if let Some(trouble) = &inner.trouble {
            return Err(trouble.clone());
        }
        if inner.silent.contains(id) {
            return Err(no_answer());
        }
        Ok(inner.incidents.get(id).cloned())
    }
}

/// The fake on the bench of the Pager contract.
#[derive(Debug, Default)]
pub struct FakePagerBench {
    pager: FakePager,
}

impl FakePagerBench {
    pub fn new() -> Self {
        Self::default()
    }
}

impl PagerBench for FakePagerBench {
    fn pager(&self) -> &dyn Pager {
        &self.pager
    }

    fn put(&mut self, incident: Incident) {
        self.pager.put(incident);
    }

    fn break_off(&mut self) {
        self.pager.fail_with(Some(PagerError::Incomplete {
            reason: "the test broke the list off".to_owned(),
        }));
    }

    fn refuse_the_key(&mut self) {
        self.pager.fail_with(Some(PagerError::KeyRefused {
            reason: "the test has another key".to_owned(),
        }));
    }

    fn cut_off(&mut self) {
        self.pager.fail_with(Some(no_answer()));
    }
}
