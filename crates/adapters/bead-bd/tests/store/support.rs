//! Stores for the tests, each in a directory of its own below the system's
//! temporary directory, driven by the `bd` binary that `MAYKR_TEST_BD` names.
//!
//! No test names a binary through the `PATH`, a store through the
//! environment or a home other than its own: the `bd` and the stores of the
//! account that runs the tests are never asked, let alone changed.

use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};

use maykr_bead_bd::{BdStore, Tool};
use maykr_core::ProjectKey;

/// Names the `bd` binary the tests run, by its absolute path. Set to
/// `skip`, the tests that need one are not run.
pub const SWITCH: &str = "MAYKR_TEST_BD";

/// Why the tests against `bd` are not run, if they are not.
pub fn skipped() -> Option<String> {
    let wanted = std::env::var(SWITCH).unwrap_or_default();
    (wanted == "skip").then(|| format!("{SWITCH}=skip"))
}

/// The binary under test.
pub fn program() -> PathBuf {
    let wanted = std::env::var(SWITCH).unwrap_or_default();
    let program = PathBuf::from(&wanted);
    assert!(
        program.is_absolute(),
        "{SWITCH} must name the bd binary to test with by its absolute path (it is {wanted:?}); \
         set {SWITCH}=skip to leave these tests out"
    );
    program
}

/// The directory of this test process. Whatever an earlier one left
/// behind an hour ago or longer is cleared away.
pub fn root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let temp = std::env::temp_dir();
        let old = |path: &Path| {
            let changed = path.metadata().and_then(|held| held.modified());
            let age = changed.map(|at| SystemTime::now().duration_since(at));
            matches!(age, Ok(Ok(age)) if age > Duration::from_secs(3600))
        };
        for entry in std::fs::read_dir(&temp).into_iter().flatten().flatten() {
            let name = entry.file_name();
            if name.to_string_lossy().starts_with("maykr-bead-bd-") && old(&entry.path()) {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
        let root = temp.join(format!("maykr-bead-bd-{}", std::process::id()));
        std::fs::create_dir_all(&root).expect("a directory for the tests");
        // Without links in it: macOS keeps its temporary directory behind one.
        root.canonicalize().expect("the directory of the tests")
    })
}

/// A new directory of this test process that goes when it is dropped.
#[derive(Debug)]
pub struct Scratch(PathBuf);

impl Scratch {
    pub fn new(name: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = root().join(format!("{n}-{name}"));
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        Self(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The home of the tool for all tests of this process, as one daemon has
/// one for all its Projects.
pub fn home() -> PathBuf {
    root().join("home")
}

pub fn tool() -> Tool {
    Tool::new(program(), home()).expect("a tool")
}

/// A tool that is not there, for what is refused before the tool is asked.
pub fn no_tool() -> Tool {
    Tool::new("/nowhere/bd", home()).expect("a tool")
}

pub fn project() -> ProjectKey {
    "maykr".parse().expect("a project key")
}

/// A store that was created and never written to. Creating one takes
/// seconds, copying it does not.
fn template() -> &'static Path {
    static TEMPLATE: OnceLock<PathBuf> = OnceLock::new();
    TEMPLATE.get_or_init(|| {
        let dir = root().join("template").join("beads");
        BdStore::create(&tool(), &dir, &project()).expect("a new store");
        dir
    })
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("a directory");
    for entry in std::fs::read_dir(from).expect("a directory to copy") {
        let entry = entry.expect("an entry");
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).expect("a copied file");
        }
    }
}

/// A store with the directory it lies in. The directory goes with it.
#[derive(Debug)]
pub struct Scratched {
    store: BdStore,
    /// Held for its end: it takes the directory with it.
    _scratch: Scratch,
}

impl Scratched {
    /// Opens the same store again, as a daemon does that was started anew.
    pub fn again(&self) -> BdStore {
        BdStore::open(&tool(), self.store.dir()).expect("the store, opened again")
    }
}

impl Deref for Scratched {
    type Target = BdStore;

    fn deref(&self) -> &BdStore {
        &self.store
    }
}

impl DerefMut for Scratched {
    fn deref_mut(&mut self) -> &mut BdStore {
        &mut self.store
    }
}

/// Puts a new, empty store that nobody has opened into `dir`.
pub fn put_new_store(dir: &Path) {
    copy(template(), dir);
}

/// The directory of a new, empty store that nobody has opened, in a
/// scratch directory of the name given.
pub fn new_store_dir(name: &str) -> (Scratch, PathBuf) {
    let scratch = Scratch::new(name);
    let dir = scratch.path().join("beads");
    put_new_store(&dir);
    (scratch, dir)
}

/// A new, empty store.
pub fn new_store() -> Scratched {
    let (scratch, dir) = new_store_dir("store");
    let store = BdStore::open(&tool(), &dir).expect("a store");
    Scratched {
        store,
        _scratch: scratch,
    }
}

/// Runs `bd` on a store as somebody who goes around the adapter would:
/// with an actor of their own choosing, and without the adapter's
/// settings for the journal.
pub fn around(dir: &Path, actor: &str, args: &[&str]) -> String {
    let home = home();
    std::fs::create_dir_all(home.join("tmp")).expect("the home of the tool");
    let output = Command::new(program())
        .args(args)
        .current_dir(&home)
        .env_clear()
        .env("HOME", &home)
        .env("TMPDIR", home.join("tmp"))
        .env("BD_DISABLE_METRICS", "1")
        .env("BD_NON_INTERACTIVE", "1")
        .env("BEADS_ACTOR", actor)
        .env("BEADS_DIR", dir)
        .output()
        .expect("bd, run around the adapter");
    assert!(
        output.status.success(),
        "bd {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Every file and directory below `dir`, as paths from it, sorted.
pub fn tree(dir: &Path, depth: usize) -> Vec<String> {
    fn walk(base: &Path, dir: &Path, depth: usize, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = path.strip_prefix(base).expect("a path below the base");
            found.push(name.to_string_lossy().into_owned());
            if depth > 1 && path.is_dir() {
                walk(base, &path, depth - 1, found);
            }
        }
    }
    let mut found = Vec::new();
    walk(dir, dir, depth, &mut found);
    found.sort();
    found
}

// What the tests share to say things briefly.

use maykr_core::{Actor, BeadId, BeadKind, BeadStore, Change, ChangeKind, ChangeSeq, NewBead};
use maykr_core::{SeatAddress, Timestamp};

pub const SENTINEL: &str = "sentinel@maykr/maykr-12";

/// A time some seconds after a fixed start.
pub const fn t(seconds: u64) -> Timestamp {
    Timestamp::from_unix_millis(1_798_000_000_000 + seconds * 1000)
}

pub fn seat(text: &str) -> SeatAddress {
    text.parse().expect("a seat address")
}

/// An agent in a seat, without a session.
pub fn agent(text: &str) -> Actor {
    Actor::Seat {
        seat: seat(text),
        session: None,
    }
}

/// Creates a task as the Slayer.
pub fn task(store: &mut dyn BeadStore, title: &str) -> BeadId {
    let new = NewBead::new(BeadKind::Task, title);
    store.create(&Actor::Slayer, new, t(0)).expect("create")
}

pub fn all_changes(store: &dyn BeadStore) -> Vec<Change> {
    store.changes_since(ChangeSeq(0)).expect("changes")
}

/// What the changes after the cursor did, without who and when.
pub fn done_after(store: &dyn BeadStore, cursor: ChangeSeq) -> Vec<ChangeKind> {
    let changes = store.changes_since(cursor).expect("changes");
    changes.into_iter().map(|change| change.what).collect()
}

/// The number of the latest change.
pub fn cursor(store: &dyn BeadStore) -> ChangeSeq {
    all_changes(store).last().map_or(ChangeSeq(0), |c| c.seq)
}

/// What an error says when the store is "not available".
pub fn reason<T: std::fmt::Debug>(result: Result<T, maykr_core::BeadError>) -> String {
    match result {
        Err(maykr_core::BeadError::Unavailable { reason }) => reason,
        other => panic!("expected \"not available\", got {other:?}"),
    }
}
