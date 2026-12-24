//! The Projects of the factory with a real work store each:
//!
//! ```text
//! <state>/projects/<project>/beads/     the work store of the Project
//! ```
//!
//! A Project is there when its work store is: the stores found at the
//! start are opened once and kept open, and `add` creates one. Everything
//! else a Project is made of (mux, ledger, gate, forge, rules and
//! configuration) comes from the Projects this one stands in front of,
//! which is told of every Project the stores name.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::PathBuf;
use std::rc::Rc;

use vega_api::{Added, Parts, ProjectError, Projects};
use vega_core::{
    Actor, ArenaName, Bead, BeadError, BeadFilter, BeadId, BeadStore, BeadUpdate, Change,
    ChangeSeq, ClaimNumber, Fact, NewBead, ProjectKey, SeatAddress, Timestamp, Worktrees,
};
use vega_daemon::Home;

use crate::{BdStore, Tool, is_store};

/// The directory of a Project's work store, below the state of the
/// Project in the daemon's home.
pub const STORE_DIR: &str = "beads";

/// Where the work store of a Project lies.
pub fn store_dir(home: &Home, project: &ProjectKey) -> PathBuf {
    home.project_state(project).join(STORE_DIR)
}

/// A handle to the open work store of a Project. A clone is a second
/// handle to the same store: the daemon opens it once and hands one out
/// for every request.
#[derive(Debug, Clone)]
pub struct OpenStore(Rc<RefCell<BdStore>>);

impl OpenStore {
    fn new(store: BdStore) -> Self {
        Self(Rc::new(RefCell::new(store)))
    }
}

/// A store that was opened, or why it could not be.
type Held = Result<OpenStore, String>;

/// The Projects over real work stores, in front of the Projects `P` that
/// hold everything else.
#[derive(Debug)]
pub struct BdProjects<P> {
    home: Home,
    tool: Tool,
    stores: BTreeMap<ProjectKey, Held>,
    rest: P,
}

impl<P: Projects> BdProjects<P> {
    /// Opens the work store of every Project that has one in the daemon's
    /// home, and tells `rest` of each. A store that cannot be opened does
    /// not stop the others: its Project is listed, and `open` says why it
    /// is not available. Only a home whose Projects cannot be listed stops
    /// the start: which Projects there are is not guessed.
    pub fn start(home: &Home, tool: Tool, mut rest: P) -> io::Result<Self> {
        let mut stores = BTreeMap::new();
        for project in on_disk(home)? {
            let opened = BdStore::open(&tool, &store_dir(home, &project));
            let held = opened.map_err(|error| error.to_string());
            let told = held.and_then(|store| match rest.add(&project) {
                Ok(_) => Ok(OpenStore::new(store)),
                Err(error) => Err(error.to_string()),
            });
            stores.insert(project, told);
        }
        Ok(Self {
            home: home.clone(),
            tool,
            stores,
            rest,
        })
    }

    /// The Projects behind this one.
    pub const fn rest(&self) -> &P {
        &self.rest
    }
}

/// The Projects that have a work store in the daemon's home. A directory
/// whose name is no Project key, or that holds no store, is no Project.
fn on_disk(home: &Home) -> io::Result<Vec<ProjectKey>> {
    let path = home.state().join("projects");
    let entries = match fs::read_dir(&path) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            let message = format!("{} cannot be read: {error}", path.display());
            return Err(io::Error::new(error.kind(), message));
        }
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(Ok(project)) = name.to_str().map(str::parse::<ProjectKey>) else {
            continue;
        };
        if is_store(&store_dir(home, &project)) {
            found.push(project);
        }
    }
    found.sort();
    Ok(found)
}

fn unavailable(project: &ProjectKey, reason: impl ToString) -> ProjectError {
    ProjectError::Unavailable {
        project: project.clone(),
        reason: reason.to_string(),
    }
}

impl<P: Projects> Projects for BdProjects<P> {
    type Store = OpenStore;
    type Mux = P::Mux;
    type Ledger = P::Ledger;
    type Gate = P::Gate;
    type Forge = P::Forge;

    fn add(&mut self, project: &ProjectKey) -> Result<Added, ProjectError> {
        if matches!(self.stores.get(project), Some(Ok(_))) {
            // Told again: a crash between the two steps left it out.
            self.rest.add(project)?;
            return Ok(Added::Existed);
        }
        let dir = store_dir(&self.home, project);
        let was_there = is_store(&dir);
        if let Some(parent) = dir.parent() {
            fs::create_dir_all(parent).map_err(|error| unavailable(project, error))?;
        }
        // Where a crash left a store half made, this makes it whole.
        let store = BdStore::create(&self.tool, &dir, project)
            .map_err(|error| unavailable(project, error))?;
        self.stores
            .insert(project.clone(), Ok(OpenStore::new(store)));
        self.rest.add(project)?;
        Ok(if was_there {
            Added::Existed
        } else {
            Added::New
        })
    }

    fn list(&self) -> Result<Vec<ProjectKey>, ProjectError> {
        Ok(self.stores.keys().cloned().collect())
    }

    fn open(
        &self,
        project: &ProjectKey,
    ) -> Result<Parts<OpenStore, P::Mux, P::Ledger, P::Gate, P::Forge>, ProjectError> {
        let store = match self.stores.get(project) {
            None => {
                return Err(ProjectError::Unknown {
                    project: project.clone(),
                });
            }
            Some(Err(reason)) => return Err(unavailable(project, reason)),
            Some(Ok(store)) => store.clone(),
        };
        let rest = self.rest.open(project)?;
        Ok(Parts {
            store,
            mux: rest.mux,
            ledger: rest.ledger,
            gate: rest.gate,
            forge: rest.forge,
            rules: rest.rules,
            config: rest.config,
            steering: rest.steering,
        })
    }

    fn worktrees(&self, project: &ProjectKey, arena: &ArenaName) -> Option<Box<dyn Worktrees>> {
        self.rest.worktrees(project, arena)
    }
}

type Done<T = ()> = Result<T, BeadError>;

impl BeadStore for OpenStore {
    fn create(&mut self, actor: &Actor, new: NewBead, at: Timestamp) -> Done<BeadId> {
        self.0.borrow_mut().create(actor, new, at)
    }

    fn show(&self, id: &BeadId) -> Done<Bead> {
        self.0.borrow().show(id)
    }

    fn list(&self, filter: &BeadFilter) -> Done<Vec<Bead>> {
        self.0.borrow().list(filter)
    }

    fn ready(&self) -> Done<Vec<Bead>> {
        self.0.borrow().ready()
    }

    fn update(&mut self, actor: &Actor, id: &BeadId, update: BeadUpdate, at: Timestamp) -> Done {
        self.0.borrow_mut().update(actor, id, update, at)
    }

    fn comment(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        to: Option<&SeatAddress>,
        text: &str,
        at: Timestamp,
    ) -> Done {
        self.0.borrow_mut().comment(actor, id, to, text, at)
    }

    fn add_label(&mut self, actor: &Actor, id: &BeadId, label: &str, at: Timestamp) -> Done {
        self.0.borrow_mut().add_label(actor, id, label, at)
    }

    fn remove_label(&mut self, actor: &Actor, id: &BeadId, label: &str, at: Timestamp) -> Done {
        self.0.borrow_mut().remove_label(actor, id, label, at)
    }

    fn add_dependency(&mut self, actor: &Actor, id: &BeadId, on: &BeadId, at: Timestamp) -> Done {
        self.0.borrow_mut().add_dependency(actor, id, on, at)
    }

    fn remove_dependency(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        on: &BeadId,
        at: Timestamp,
    ) -> Done {
        self.0.borrow_mut().remove_dependency(actor, id, on, at)
    }

    fn assign(&mut self, actor: &Actor, id: &BeadId, seat: &SeatAddress, at: Timestamp) -> Done {
        self.0.borrow_mut().assign(actor, id, seat, at)
    }

    fn claim(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        owner: &SeatAddress,
        lease_until: Timestamp,
        at: Timestamp,
    ) -> Done<ClaimNumber> {
        self.0.borrow_mut().claim(actor, id, owner, lease_until, at)
    }

    fn renew(
        &mut self,
        actor: &Actor,
        id: &BeadId,
        claim: ClaimNumber,
        lease_until: Timestamp,
        at: Timestamp,
    ) -> Done {
        self.0.borrow_mut().renew(actor, id, claim, lease_until, at)
    }

    fn release(&mut self, actor: &Actor, id: &BeadId, claim: ClaimNumber, at: Timestamp) -> Done {
        self.0.borrow_mut().release(actor, id, claim, at)
    }

    fn close(&mut self, actor: &Actor, id: &BeadId, at: Timestamp) -> Done {
        self.0.borrow_mut().close(actor, id, at)
    }

    fn reopen(&mut self, actor: &Actor, id: &BeadId, at: Timestamp) -> Done {
        self.0.borrow_mut().reopen(actor, id, at)
    }

    fn record_fact(&mut self, actor: &Actor, id: &BeadId, fact: Fact, at: Timestamp) -> Done {
        self.0.borrow_mut().record_fact(actor, id, fact, at)
    }

    fn changes_since(&self, cursor: ChangeSeq) -> Done<Vec<Change>> {
        self.0.borrow().changes_since(cursor)
    }
}
