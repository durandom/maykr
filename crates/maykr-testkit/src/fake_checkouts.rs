//! The Checkouts facade in memory: repositories a test says there are, on
//! Arenas a test names, and a look that answers from them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use maykr_core::ArenaName;
use maykr_core::checkout::{
    BaseFrom, Checkout, Checkouts, DEFAULT_BASE, Layout, LookError, OldStore, Remote, SIGNS,
};

/// The name of the directory a bare repository lies in that has its
/// worktrees beside it.
const BARE: &str = ".bare";

/// The old store of a made-up repository.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MadeOld {
    /// It lies in the bare directory, and not beside it.
    pub in_bare: bool,
    pub prefix: Option<String>,
    pub beads: Option<u32>,
}

/// A repository as a test describes it. Every path is one below the home
/// of the Arena's user.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Made {
    /// Where it lies: the top of a clone, the directory around a `.bare`,
    /// or the bare repository itself.
    pub dir: String,
    /// `Plain`, `BareWithWorktrees` or `Bare`: how it lies there.
    pub layout: Layout,
    /// Its linked worktrees.
    pub worktrees: Vec<String>,
    /// Its remotes, each with its address, in their order.
    pub remotes: Vec<(String, String)>,
    /// The main line of the remote that is proposed, as the checkout
    /// knows it.
    pub head: Option<String>,
    /// What that remote says its main line is, when it is asked. A
    /// bench that needs a remote that answers puts its own address there.
    pub remote_says: Option<String>,
    /// Which files it holds in its top directory; with a `.bare`, in the
    /// worktree of its main line.
    pub signs: Vec<String>,
    pub old: Option<MadeOld>,
}

#[derive(Debug, Default)]
struct Ground {
    homes: BTreeMap<ArenaName, PathBuf>,
    made: Vec<(ArenaName, Made)>,
    /// Directories that hold no repository, and files.
    dirs: BTreeSet<(ArenaName, PathBuf)>,
    files: BTreeSet<(ArenaName, PathBuf)>,
    away: BTreeMap<ArenaName, String>,
    looks: u32,
}

/// See the head of this file. A clone is a second handle to the same.
#[derive(Debug, Clone, Default)]
pub struct FakeCheckouts {
    ground: Arc<Mutex<Ground>>,
}

impl FakeCheckouts {
    pub fn new() -> Self {
        Self::default()
    }

    fn held(&self) -> MutexGuard<'_, Ground> {
        self.ground.lock().expect("no test died with it in hand")
    }

    /// An Arena, with the home of its user.
    pub fn arena(&self, arena: &ArenaName, home: impl Into<PathBuf>) {
        let mut ground = self.held();
        ground.homes.insert(arena.clone(), home.into());
    }

    /// The home of an Arena's user.
    pub fn home(&self, arena: &ArenaName) -> PathBuf {
        let ground = self.held();
        let home = ground.homes.get(arena);
        home.cloned()
            .unwrap_or_else(|| panic!("the fake has no arena {arena}"))
    }

    /// A repository on an Arena.
    pub fn make(&self, arena: &ArenaName, made: Made) {
        self.held().made.push((arena.clone(), made));
    }

    /// A directory below the home that holds no repository.
    pub fn dir(&self, arena: &ArenaName, below: &str) {
        let path = self.home(arena).join(below);
        self.held().dirs.insert((arena.clone(), path));
    }

    /// A file below the home.
    pub fn file(&self, arena: &ArenaName, below: &str) {
        let path = self.home(arena).join(below);
        self.held().files.insert((arena.clone(), path));
    }

    /// The Arena cannot be asked from now on; `None`: it can again.
    pub fn away(&self, arena: &ArenaName, why: Option<&str>) {
        let mut ground = self.held();
        match why {
            Some(why) => ground.away.insert(arena.clone(), why.to_owned()),
            None => ground.away.remove(arena),
        };
    }

    /// How often it was looked.
    pub fn looks(&self) -> u32 {
        self.held().looks
    }

    /// Everything the fake holds, as a text: a look changes none of it.
    pub fn ground(&self) -> String {
        let ground = self.held();
        format!("{:?} {:?} {:?}", ground.made, ground.dirs, ground.files)
    }
}

/// What a look at `path` finds in one repository, when the path lies in it.
fn found(home: &Path, made: &Made, path: &Path) -> Option<Checkout> {
    let dir = home.join(&made.dir);
    let name = |dir: &Path| {
        let name = dir.file_name().and_then(|name| name.to_str());
        name.map(str::to_owned)
    };
    let in_tree = made.worktrees.iter().map(|tree| home.join(tree));
    let in_tree = in_tree.clone().find(|tree| path.starts_with(tree));
    let (layout, top) = match (made.layout, &in_tree) {
        (Layout::Plain | Layout::Worktree | Layout::LoneWorktree, Some(_)) => {
            (Layout::Worktree, Some(dir.clone()))
        }
        (Layout::Plain | Layout::Worktree | Layout::LoneWorktree, None)
            if path.starts_with(&dir) =>
        {
            (Layout::Plain, Some(dir.clone()))
        }
        // A `.bare` alone has no files either.
        (Layout::BareWithWorktrees, _) if made.worktrees.is_empty() && path.starts_with(&dir) => {
            (Layout::Bare, None)
        }
        (Layout::BareWithWorktrees, _) if in_tree.is_some() || path == dir => {
            (Layout::BareWithWorktrees, Some(dir.clone()))
        }
        (Layout::BareWithWorktrees, _) if path.starts_with(dir.join(BARE)) => {
            (Layout::BareWithWorktrees, Some(dir.clone()))
        }
        // A worktree of a bare repository has no main checkout.
        (Layout::Bare, Some(tree)) => (Layout::LoneWorktree, Some(tree.clone())),
        (Layout::Bare, None) if path.starts_with(&dir) => (Layout::Bare, None),
        _ => return None,
    };
    let remotes = made.remotes.iter().map(|(name, url)| Remote {
        name: name.clone(),
        url: url.clone(),
    });
    let (base, base_from) = match (&made.head, &made.remote_says) {
        _ if made.remotes.is_empty() => (None, BaseFrom::Nobody),
        (Some(head), _) => (Some(head.clone()), BaseFrom::Checkout),
        (None, Some(says)) => (Some(says.clone()), BaseFrom::Remote),
        (None, None) => (None, BaseFrom::Nobody),
    };
    // In the order they are looked for, whatever order the test named.
    let in_order = || {
        let held = SIGNS
            .iter()
            .filter(|sign| made.signs.iter().any(|has| has == **sign));
        held.map(|sign| (*sign).to_owned())
    };
    let signs: Vec<String> = match layout {
        Layout::Bare => Vec::new(),
        Layout::BareWithWorktrees => {
            let main = base.as_deref().unwrap_or(DEFAULT_BASE);
            let main = format!("{}/{main}", made.dir);
            if made.worktrees.contains(&main) {
                in_order().collect()
            } else {
                Vec::new()
            }
        }
        Layout::Plain | Layout::Worktree | Layout::LoneWorktree => in_order().collect(),
    };
    let old = made.old.as_ref().map(|old| OldStore {
        dir: if old.in_bare {
            dir.join(BARE)
        } else {
            dir.clone()
        },
        prefix: old.prefix.clone(),
        beads: old.beads,
    });
    Some(Checkout {
        layout,
        name: name(top.as_deref().unwrap_or(&dir)),
        top,
        remotes: remotes.collect(),
        base,
        base_from,
        signs,
        old,
    })
}

impl Checkouts for FakeCheckouts {
    fn look(&self, arena: &ArenaName, path: &str) -> Result<Checkout, LookError> {
        let mut ground = self.held();
        ground.looks += 1;
        if let Some(reason) = ground.away.get(arena) {
            return Err(LookError::Unreachable {
                arena: arena.clone(),
                reason: reason.clone(),
            });
        }
        let Some(home) = ground.homes.get(arena) else {
            return Err(LookError::Unreachable {
                arena: arena.clone(),
                reason: "the fake has no such arena".to_owned(),
            });
        };
        let named = match path.strip_prefix('~') {
            Some("") => home.clone(),
            Some(rest) if rest.starts_with('/') => home.join(rest.trim_start_matches('/')),
            _ if path.starts_with('/') => PathBuf::from(path),
            _ => return Err(LookError::not_absolute(path)),
        };
        let shown = named.display().to_string();
        let here = |(on, _): &&(ArenaName, Made)| on == arena;
        let repositories = ground.made.iter().filter(here);
        let mut looked = repositories.filter_map(|(_, made)| found(home, made, &named));
        if let Some(checkout) = looked.next() {
            return Ok(checkout);
        }
        let key = (arena.clone(), named.clone());
        if ground.files.contains(&key) {
            return Err(LookError::no_directory(arena, &shown));
        }
        let below = |held: &PathBuf| held.starts_with(&named);
        let known = ground.dirs.contains(&key)
            || named == *home
            || ground
                .made
                .iter()
                .any(|(on, made)| on == arena && below(&home.join(&made.dir)));
        if known {
            return Err(LookError::no_repository(arena, &shown, None));
        }
        Err(LookError::missing(arena, &shown))
    }
}

/// The bench of the fake for the contract in `checkouts_contract`.
#[derive(Debug)]
pub struct FakeCheckoutsBench {
    checkouts: FakeCheckouts,
    arena: ArenaName,
    away: ArenaName,
    remotes: u32,
}

impl FakeCheckoutsBench {
    pub fn new() -> Self {
        let name = |text: &str| text.parse::<ArenaName>().expect("an arena");
        let (arena, away) = (name("near"), name("far"));
        let checkouts = FakeCheckouts::new();
        checkouts.arena(&arena, "/home/tester");
        checkouts.arena(&away, "/home/tester");
        checkouts.away(&away, Some("the test cut it off"));
        Self {
            checkouts,
            arena,
            away,
            remotes: 0,
        }
    }
}

impl Default for FakeCheckoutsBench {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::checkouts_contract::CheckoutsBench for FakeCheckoutsBench {
    fn checkouts(&self) -> &dyn Checkouts {
        &self.checkouts
    }

    fn arena(&self) -> ArenaName {
        self.arena.clone()
    }

    fn away(&self) -> ArenaName {
        self.away.clone()
    }

    fn home(&self) -> PathBuf {
        self.checkouts.home(&self.arena)
    }

    fn remote(&mut self, _says: Option<&str>) -> String {
        self.remotes += 1;
        format!("git@forge.example:acme/made-{}.git", self.remotes)
    }

    fn make(&mut self, made: &Made) {
        self.checkouts.make(&self.arena, made.clone());
    }

    fn dir(&mut self, below: &str) {
        self.checkouts.dir(&self.arena, below);
    }

    fn file(&mut self, below: &str) {
        self.checkouts.file(&self.arena, below);
    }

    fn ground(&self) -> String {
        self.checkouts.ground()
    }
}
