use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use maykr_api::{
    Added, ByHand, Declaration, MayOpen, OnboardParts, Parts, Placed, ProjectError, Projects,
};
use maykr_core::rule::RuleSet;
use maykr_core::steering::Steering;
use maykr_core::{ArenaName, ProjectKey, RoleName, SeatAddress, Worktrees};
use maykr_engine::Config;

use crate::{
    FakeCheckouts, FakeForge, FakeGate, FakeLedger, FakeMux, FakeOnboardings, FakeTerminals,
    FakeWorktrees, SharedBeadStore,
};

/// The Projects of a factory in memory: per Project a work store, a ledger,
/// a gate and a forge, and one mux and one set of terminals for all of
/// them.
///
/// A clone is a second handle to the same Projects. A Project that is added
/// gets the default rules and the configuration the fake was made with,
/// under its own key. Its coordinating role can be opened by hand, on one
/// harness and with its checks on. Through its handle a test reaches every
/// fake below.
#[derive(Debug, Clone)]
pub struct FakeProjects {
    inner: Rc<RefCell<BTreeMap<ProjectKey, Project>>>,
    mux: FakeMux,
    /// The terminals the daemon did not start, in every Arena.
    terminals: FakeTerminals,
    /// What a Project that is added is configured with.
    template: Config,
    /// What was declared of a Project, the first time it was.
    declared: Rc<RefCell<BTreeMap<ProjectKey, Declaration>>>,
    /// Why no Project can be added, while none can.
    no_add: Rc<RefCell<Option<String>>>,
    /// The factory has no hand on a terminal it did not start.
    no_hand: Rc<Cell<bool>>,
    /// How often the factory was asked for its hand on terminals.
    asked: Rc<Cell<u32>>,
    /// The repositories on the Arenas, for a look at a path.
    checkouts: FakeCheckouts,
    /// The records of the onboarding sessions.
    onboardings: FakeOnboardings,
    /// The Arenas an onboarding session can run in, and as what.
    onboards_in: Rc<RefCell<Vec<(ArenaName, MayOpen)>>>,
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
    /// What the Slayer may have opened, as the role files would say it.
    openings: BTreeMap<RoleName, MayOpen>,
    /// The role whose sessions act as the Slayer at the forge.
    acts_as_slayer: Option<RoleName>,
    unavailable: bool,
}

impl FakeProjects {
    /// No Project yet. `template` is the configuration every Project gets
    /// that is added; its Project key is replaced.
    pub fn new(template: Config) -> Self {
        Self {
            inner: Rc::default(),
            mux: FakeMux::new(),
            terminals: FakeTerminals::new(),
            template,
            declared: Rc::default(),
            no_add: Rc::default(),
            no_hand: Rc::default(),
            asked: Rc::default(),
            checkouts: FakeCheckouts::new(),
            onboardings: FakeOnboardings::new(),
            onboards_in: Rc::default(),
        }
    }

    /// The home of the user on every Arena an onboarding session can run
    /// in.
    pub const HOME: &'static str = "/home/tester";

    /// From now on the daemon can open onboarding sessions in this Arena,
    /// each as `may` says. The first Arena named is the one it proposes.
    /// Until one is named it opens none.
    pub fn onboards_in(&self, arena: &ArenaName, may: MayOpen) {
        self.checkouts.arena(arena, Self::HOME);
        self.onboards_in.borrow_mut().push((arena.clone(), may));
    }

    /// The repositories on the Arenas: what a look at a path finds.
    pub fn checkouts(&self) -> FakeCheckouts {
        self.checkouts.clone()
    }

    /// The records of the onboarding sessions.
    pub fn onboardings(&self) -> FakeOnboardings {
        self.onboardings.clone()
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

    /// The terminals of the factory that no daemon started: where a
    /// person may open one and take a seat from it.
    pub fn terminals(&self) -> FakeTerminals {
        self.terminals.clone()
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

    /// From now on it can be opened again.
    pub fn make_available(&self, project: &ProjectKey) {
        self.with(project, |held| held.unavailable = false);
    }

    /// Changes what the Slayer may have opened in a Project, as he would in
    /// its role files.
    pub fn configure_openings(
        &self,
        project: &ProjectKey,
        change: impl FnOnce(&mut BTreeMap<RoleName, MayOpen>),
    ) {
        self.with(project, |held| change(&mut held.openings));
    }

    /// From now on this role of the Project acts as the Slayer at the forge,
    /// as a line in its role file would say.
    pub fn act_as_slayer(&self, project: &ProjectKey, role: &RoleName) {
        self.with(project, |held| held.acts_as_slayer = Some(role.clone()));
    }

    /// From now on every session the Slayer has opened in the Project is
    /// proposed with the checks of its harness off, as a line in the role
    /// files would say.
    pub fn open_in_yolo(&self, project: &ProjectKey) {
        self.configure_openings(project, |openings| {
            openings.values_mut().for_each(|may| may.yolo = true);
        });
    }

    /// From now on the factory has no hand on a terminal it did not start,
    /// as a daemon that was given none.
    pub fn without_a_hand(&self) {
        self.no_hand.set(true);
    }

    /// How often the factory was asked for its hand on terminals it did
    /// not start, whatever it answered.
    pub fn asked_for_a_hand(&self) -> u32 {
        self.asked.get()
    }
}

impl FakeProjects {
    /// The files a declaration is for.
    pub const FILES: [&'static str; 2] = ["forge.toml", "gate.toml"];

    /// What the coordinating role of every Project is told at its start.
    pub const PROMPT: &'static str = "You coordinate the Project.";

    /// The harness the coordinating role of every Project runs on: the one
    /// this factory has.
    pub const HARNESS: &'static str = "alpha";

    /// From now on no Project can be added, for this reason; `None` ends it.
    pub fn refuse_adds(&self, reason: Option<&str>) {
        *self.no_add.borrow_mut() = reason.map(str::to_owned);
    }

    /// What was written down of a Project when it was declared.
    pub fn declared(&self, project: &ProjectKey) -> Option<Declaration> {
        self.declared.borrow().get(project).cloned()
    }
}

impl Projects for FakeProjects {
    type Store = SharedBeadStore;
    type Mux = FakeMux;
    type Ledger = FakeLedger;
    type Gate = FakeGate;
    type Forge = FakeForge;

    fn declare(
        &mut self,
        project: &ProjectKey,
        declaration: &Declaration,
    ) -> Result<Vec<Placed>, ProjectError> {
        let mut declared = self.declared.borrow_mut();
        // What is there is kept, as a file is.
        let written = !declared.contains_key(project);
        if written {
            declared.insert(project.clone(), declaration.clone());
        }
        let placed = |file: &str| Placed {
            file: file.to_owned(),
            written,
        };
        Ok(Self::FILES.map(placed).into())
    }

    fn undeclare(&mut self, project: &ProjectKey, files: &[Placed]) {
        if files.iter().any(|placed| placed.written) {
            self.declared.borrow_mut().remove(project);
        }
    }

    fn add(&mut self, project: &ProjectKey) -> Result<Added, ProjectError> {
        let mut inner = self.inner.borrow_mut();
        if inner.contains_key(project) {
            return Ok(Added::Existed);
        }
        if let Some(reason) = self.no_add.borrow().clone() {
            return Err(ProjectError::Unavailable {
                project: project.clone(),
                reason,
            });
        }
        let config = Config {
            project: project.clone(),
            ..self.template.clone()
        };
        let rules = RuleSet::default_set();
        let may = MayOpen {
            interactive: true,
            harness: Self::HARNESS.to_owned(),
            harnesses: vec![Self::HARNESS.to_owned()],
            yolo: false,
            refused: BTreeMap::new(),
        };
        let new = Project {
            store: SharedBeadStore::new(),
            ledger: FakeLedger::new(),
            gate: FakeGate::new(),
            forge: FakeForge::new(),
            trees: BTreeMap::new(),
            openings: BTreeMap::from([(rules.coordinator().clone(), may)]),
            rules,
            config,
            acts_as_slayer: None,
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

    fn by_hand(&self, project: &ProjectKey) -> Option<ByHand> {
        self.asked.set(self.asked.get() + 1);
        self.inner.borrow().get(project)?;
        if self.no_hand.get() {
            return None;
        }
        Some(ByHand {
            terminals: Box::new(self.terminals.clone()),
            prompt: Self::PROMPT.to_owned(),
        })
    }

    fn openings(&self, project: &ProjectKey) -> BTreeMap<RoleName, MayOpen> {
        let inner = self.inner.borrow();
        let held = inner.get(project);
        held.map_or_else(BTreeMap::new, |held| held.openings.clone())
    }

    fn acts_as_slayer(&self, project: &ProjectKey) -> Option<RoleName> {
        self.inner.borrow().get(project)?.acts_as_slayer.clone()
    }

    fn onboarding(&self) -> Result<OnboardParts<FakeMux>, String> {
        Ok(OnboardParts {
            mux: self.mux.clone(),
            checkouts: Box::new(self.checkouts.clone()),
            kept: Box::new(self.onboardings.clone()),
            arenas: self.onboards_in.borrow().clone(),
        })
    }

    fn branch(&self, project: &ProjectKey, seat: &SeatAddress) -> Option<String> {
        self.inner.borrow().get(project)?;
        Some(crate::branch_of(seat))
    }

    fn worktrees(&self, project: &ProjectKey, arena: &ArenaName) -> Option<Box<dyn Worktrees>> {
        let mut inner = self.inner.borrow_mut();
        let trees = &mut inner.get_mut(project)?.trees;
        let here = trees.entry(arena.clone()).or_default().clone();
        Some(Box::new(here))
    }
}
