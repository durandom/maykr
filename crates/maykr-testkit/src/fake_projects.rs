use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use maykr_api::{Added, Parts, ProjectError, Projects};
use maykr_core::rule::RuleSet;
use maykr_core::steering::Steering;
use maykr_core::{ArenaName, ProjectKey, Worktrees};
use maykr_engine::Config;

use crate::{FakeForge, FakeGate, FakeLedger, FakeMux, FakeWorktrees, SharedBeadStore};

/// The Projects of a factory in memory: per Project a work store, a ledger,
/// a gate and a forge, and one mux for all of them.
///
/// A clone is a second handle to the same Projects. A Project that is added
/// gets the default rules and the configuration the fake was made with,
/// under its own key. Through its handle a test reaches every fake below.
#[derive(Debug, Clone)]
pub struct FakeProjects {
    inner: Rc<RefCell<BTreeMap<ProjectKey, Project>>>,
    mux: FakeMux,
    /// What a Project that is added is configured with.
    template: Config,
}

#[derive(Debug, Clone)]
struct Project {
    store: SharedBeadStore,
    ledger: FakeLedger,
    gate: FakeGate,
    forge: FakeForge,
    /// Its clone in each Arena.
    trees: BTreeMap<ArenaName, FakeWorktrees>,
    rules: RuleSet,
    config: Config,
    unavailable: bool,
}

impl FakeProjects {
    /// No Project yet. `template` is the configuration every Project gets
    /// that is added; its Project key is replaced.
    pub fn new(template: Config) -> Self {
        Self {
            inner: Rc::default(),
            mux: FakeMux::new(),
            template,
        }
    }

    fn with<V>(&self, project: &ProjectKey, read: impl FnOnce(&mut Project) -> V) -> V {
        let mut inner = self.inner.borrow_mut();
        let held = inner.get_mut(project);
        read(held.unwrap_or_else(|| panic!("the fake has no project {project}")))
    }

    /// The one mux of the factory.
    pub fn mux(&self) -> FakeMux {
        self.mux.clone()
    }

    /// The work store of a Project, without the write guard: for what a
    /// test sets up and looks at.
    pub fn store(&self, project: &ProjectKey) -> SharedBeadStore {
        self.with(project, |held| held.store.clone())
    }

    pub fn ledger(&self, project: &ProjectKey) -> FakeLedger {
        self.with(project, |held| held.ledger.clone())
    }

    pub fn gate(&self, project: &ProjectKey) -> FakeGate {
        self.with(project, |held| held.gate.clone())
    }

    pub fn forge(&self, project: &ProjectKey) -> FakeForge {
        self.with(project, |held| held.forge.clone())
    }

    /// The clone of a Project in an Arena.
    pub fn trees(&self, project: &ProjectKey, arena: &ArenaName) -> FakeWorktrees {
        self.with(project, |held| {
            held.trees.entry(arena.clone()).or_default().clone()
        })
    }

    pub fn config(&self, project: &ProjectKey) -> Config {
        self.with(project, |held| held.config.clone())
    }

    /// Changes the configuration of a Project, as the Slayer would in the
    /// daemon's configuration.
    pub fn configure(&self, project: &ProjectKey, change: impl FnOnce(&mut Config)) {
        self.with(project, |held| change(&mut held.config));
    }

    /// From now on the Project cannot be opened.
    pub fn make_unavailable(&self, project: &ProjectKey) {
        self.with(project, |held| held.unavailable = true);
    }
}

impl Projects for FakeProjects {
    type Store = SharedBeadStore;
    type Mux = FakeMux;
    type Ledger = FakeLedger;
    type Gate = FakeGate;
    type Forge = FakeForge;

    fn add(&mut self, project: &ProjectKey) -> Result<Added, ProjectError> {
        let mut inner = self.inner.borrow_mut();
        if inner.contains_key(project) {
            return Ok(Added::Existed);
        }
        let config = Config {
            project: project.clone(),
            ..self.template.clone()
        };
        let new = Project {
            store: SharedBeadStore::new(),
            ledger: FakeLedger::new(),
            gate: FakeGate::new(),
            forge: FakeForge::new(),
            trees: BTreeMap::new(),
            rules: RuleSet::default_set(),
            config,
            unavailable: false,
        };
        inner.insert(project.clone(), new);
        Ok(Added::New)
    }

    fn list(&self) -> Result<Vec<ProjectKey>, ProjectError> {
        Ok(self.inner.borrow().keys().cloned().collect())
    }

    fn open(
        &self,
        project: &ProjectKey,
    ) -> Result<Parts<SharedBeadStore, FakeMux, FakeLedger, FakeGate, FakeForge>, ProjectError>
    {
        let inner = self.inner.borrow();
        let Some(held) = inner.get(project) else {
            return Err(ProjectError::Unknown {
                project: project.clone(),
            });
        };
        if held.unavailable {
            return Err(ProjectError::Unavailable {
                project: project.clone(),
                reason: "the test took it away".to_owned(),
            });
        }
        Ok(Parts {
            store: held.store.clone(),
            mux: self.mux.clone(),
            ledger: held.ledger.clone(),
            gate: held.gate.clone(),
            forge: held.forge.clone(),
            rules: held.rules.clone(),
            config: held.config.clone(),
            steering: Steering::default(),
        })
    }

    fn worktrees(&self, project: &ProjectKey, arena: &ArenaName) -> Option<Box<dyn Worktrees>> {
        let mut inner = self.inner.borrow_mut();
        let trees = &mut inner.get_mut(project)?.trees;
        let here = trees.entry(arena.clone()).or_default().clone();
        Some(Box::new(here))
    }
}
