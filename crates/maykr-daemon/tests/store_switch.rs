//! The change of the work stores to another version of their tool: all of
//! them or none, and through a kill after any step, one during the
//! recovery included.
//!
//! A store is a directory with a text and the form it is in. A version
//! brings a store into its own form, one way, and refuses a store in a
//! form that is newer than itself: what makes a lost store a lost store.
//! That a real tool opens the copy of a real store is shown where the
//! store is (`crates/adapters`).

mod scratch;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use maykr_core::{
    CheckReport, Installed, ProjectKey, Tool, ToolError, ToolName, ToolVersion, Wanted,
};
use maykr_daemon::StoreSwitch;
use maykr_daemon::store_switch::{Opener, SWITCH, recover};
use maykr_engine::{HeldWork, ManagedTool, Running, Sessions, Tools, Upgrade};
use maykr_testkit::{Crash, FakeBackup, FakeTool};
use scratch::Scratch;

const STORE: &str = "store";
const OLD: &str = "1.1";
const NEW: &str = "1.2";

fn version(text: &str) -> ToolVersion {
    text.parse().expect("a tool version")
}

fn project(text: &str) -> ProjectKey {
    text.parse().expect("a project key")
}

fn name() -> ToolName {
    "work-store".parse().expect("a tool name")
}

struct Quiet;

impl Sessions for Quiet {
    fn running(&self) -> Result<Vec<Running>, String> {
        Ok(Vec::new())
    }
}

/// The pointer to the version in use: moving it is a side effect the
/// daemon may die right after.
struct Pointer {
    tool: FakeTool,
    crash: Crash,
    stuck: bool,
}

impl Tool for Pointer {
    fn installed(&self) -> Result<Option<ToolVersion>, ToolError> {
        self.tool.installed()
    }
    fn available(&self) -> Result<Wanted, ToolError> {
        self.tool.available()
    }
    fn install(&mut self, wanted: &Wanted) -> Result<Installed, ToolError> {
        self.tool.install(wanted)
    }
    fn check(&self, version: &ToolVersion) -> Result<CheckReport, ToolError> {
        self.tool.check(version)
    }
    fn activate(&mut self, version: &ToolVersion) -> Result<(), ToolError> {
        if self.stuck {
            return Err(ToolError::Failed {
                reason: "the pointer cannot be moved".to_owned(),
            });
        }
        self.tool.activate(version)?;
        self.crash.effect();
        Ok(())
    }
    fn rollback(&mut self) -> Result<ToolVersion, ToolError> {
        let to = self.tool.rollback()?;
        self.crash.effect();
        Ok(to)
    }
}

/// Opens a store as a version does: brings it into its own form.
fn open(version: &ToolVersion, dir: &Path) -> Result<String, String> {
    let read = |name: &str| fs::read_to_string(dir.join(name)).map_err(|e| format!("{dir:?}: {e}"));
    let form = read("form")?;
    if form.as_str() > version.as_str() {
        return Err(format!("{version} cannot read a store in the form {form}"));
    }
    if form != version.as_str() {
        fs::write(dir.join("form"), version.as_str()).map_err(|error| error.to_string())?;
    }
    read("work")
}

/// How the test spoils a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spoil {
    Nothing,
    /// The copy of this Project opens with other work.
    Work(&'static str),
    /// The store of this Project does not open in its place.
    Place(&'static str),
}

/// The stores the daemon has open: which version each was opened with.
type Handles = Rc<RefCell<BTreeMap<ProjectKey, String>>>;

struct Stores {
    dir: PathBuf,
    handles: Handles,
    opened: BTreeMap<ProjectKey, String>,
    spoil: Rc<Cell<Spoil>>,
    crash: Crash,
}

impl Opener for Stores {
    fn projects(&self) -> Result<Vec<ProjectKey>, String> {
        let entries = fs::read_dir(&self.dir).map_err(|error| error.to_string())?;
        let names = entries.flatten().map(|entry| entry.file_name());
        let mut found: Vec<ProjectKey> = names
            .filter_map(|name| name.to_str()?.parse().ok())
            .collect();
        found.sort();
        Ok(found)
    }

    fn before(&self) -> Result<ToolVersion, String> {
        Ok(version(OLD))
    }

    fn try_out(
        &mut self,
        project: &ProjectKey,
        version: &ToolVersion,
        old: &Path,
        new: &Path,
    ) -> Result<(), String> {
        let mut work = open(version, new)?;
        self.crash.effect();
        if self.spoil.get()
            == Spoil::Work(if project.as_str() == "maykr" {
                "maykr"
            } else {
                ""
            })
        {
            work.push_str(" and more");
        }
        let before = fs::read_to_string(old.join("work")).map_err(|error| error.to_string())?;
        if work != before {
            return Err("the store holds other work".to_owned());
        }
        Ok(())
    }

    fn open(
        &mut self,
        project: &ProjectKey,
        version: &ToolVersion,
        dir: &Path,
    ) -> Result<(), String> {
        if self.spoil.get()
            == Spoil::Place(if project.as_str() == "maykr" {
                "maykr"
            } else {
                ""
            })
        {
            return Err("it does not open there".to_owned());
        }
        open(version, dir)?;
        self.opened.insert(project.clone(), version.to_string());
        Ok(())
    }

    fn take(&mut self, version: &ToolVersion) {
        assert!(self.opened.values().all(|with| with == version.as_str()));
        self.handles.borrow_mut().append(&mut self.opened);
    }

    fn drop_opened(&mut self) {
        self.opened.clear();
    }
}

/// Two stores on a disk, and the tool they are opened with.
struct Bench {
    scratch: Scratch,
    tool: FakeTool,
    crash: Crash,
    handles: Handles,
    spoil: Rc<Cell<Spoil>>,
    backup: FakeBackup,
}

impl Bench {
    fn new() -> Self {
        let bench = Self {
            scratch: Scratch::new("switch"),
            tool: FakeTool::new(),
            crash: Crash::new(),
            handles: Handles::default(),
            spoil: Rc::new(Cell::new(Spoil::Nothing)),
            backup: FakeBackup::new(),
        };
        let mut tool = bench.tool.clone();
        tool.offer(&version(OLD));
        tool.install(&Wanted::Version(version(OLD))).unwrap();
        tool.activate(&version(OLD)).unwrap();
        tool.offer(&version(NEW));
        for name in ["orrery", "maykr"] {
            let dir = bench.store(name);
            fs::create_dir_all(dir.join("deep")).unwrap();
            fs::write(dir.join("form"), OLD).unwrap();
            fs::write(dir.join("work"), format!("the work of {name}")).unwrap();
            fs::write(dir.join("deep/more"), name).unwrap();
        }
        bench.start();
        bench
    }

    fn dir(&self) -> PathBuf {
        self.scratch.path().join("projects")
    }

    fn store(&self, name: &str) -> PathBuf {
        self.dir().join(name).join(STORE)
    }

    fn switch(&self) -> StoreSwitch<Stores> {
        let crash = self.crash.clone();
        let stores = Stores {
            dir: self.dir(),
            handles: Rc::clone(&self.handles),
            opened: BTreeMap::new(),
            spoil: Rc::clone(&self.spoil),
            crash: self.crash.clone(),
        };
        StoreSwitch::new(self.dir(), STORE, stores).telling(Rc::new(move || crash.effect()))
    }

    fn tools(&self, stuck: bool) -> Tools {
        let tool = Pointer {
            tool: self.tool.clone(),
            crash: self.crash.clone(),
            stuck,
        };
        Tools::new()
            .with(ManagedTool {
                name: name(),
                arena: "ganymede".parse().unwrap(),
                tool: Box::new(tool),
                backup: Some(Box::new(self.backup.clone())),
            })
            .holding(name(), Box::new(self.switch()))
    }

    fn upgrade(&self, stuck: bool) -> Upgrade {
        let mut done = self.tools(stuck).upgrade(&name(), None, &Quiet).unwrap();
        done.remove(0).outcome
    }

    /// What a daemon does that starts: the change is brought to its end,
    /// then every store is opened with the version in use. Gives what the
    /// Slayer hears.
    fn start(&self) -> Vec<String> {
        let mut told = Vec::new();
        let crash = self.crash.clone();
        let in_use = self.tool.in_use();
        recover(
            &self.dir(),
            STORE,
            in_use.as_ref(),
            Rc::new(move || crash.effect()),
            &mut |text| told.push(text.to_owned()),
        )
        .unwrap();
        self.handles.borrow_mut().clear();
        for name in ["orrery", "maykr"] {
            let with = in_use.clone().unwrap();
            open(&with, &self.store(name)).unwrap_or_else(|why| panic!("{name}: {why}"));
            let mut handles = self.handles.borrow_mut();
            handles.insert(project(name), with.to_string());
        }
        told
    }

    /// The version in use fits every store and every handle, the work is
    /// whole, and nothing lies beside it.
    fn fits(&self, wanted: Option<&str>, when: &str) {
        let in_use = self.tool.in_use().unwrap().to_string();
        assert!(
            wanted.is_none_or(|wanted| wanted == in_use),
            "{when}: {in_use}"
        );
        for name in ["orrery", "maykr"] {
            let read = |file: &str| fs::read_to_string(self.store(name).join(file)).unwrap();
            assert_eq!(read("form"), in_use, "{when}, {name}");
            assert_eq!(read("work"), format!("the work of {name}"), "{when}");
            assert_eq!(read("deep/more"), name, "{when}");
            let handle = self.handles.borrow()[&project(name)].clone();
            assert_eq!(
                handle, in_use,
                "{when}: the daemon goes on with another one"
            );
            let beside = fs::read_dir(self.dir().join(name)).unwrap().count();
            assert_eq!(beside, 1, "{when}: something is left beside {name}");
        }
        assert!(
            !self.dir().join(SWITCH).exists(),
            "{when}: the mark is left"
        );
    }
}

#[test]
fn every_store_goes_over_to_the_new_version_and_the_daemon_goes_on_with_it() {
    let b = Bench::new();
    b.fits(Some(OLD), "at first");
    let done = b.upgrade(false);
    assert!(
        matches!(
            &done,
            Upgrade::Upgraded {
                backup: Some(_),
                ..
            }
        ),
        "{done:?}"
    );
    b.fits(Some(NEW), "after the upgrade");
    assert_eq!(b.start(), Vec::<String>::new(), "there is nothing to tell");
}

#[test]
fn a_change_is_done_one_store_at_a_time_and_says_when_nothing_may_be_read() {
    let b = Bench::new();
    let mut switch = b.switch();
    let new = version(NEW);
    // Both stores tried out, one per piece; then all are moved; then each
    // is opened in its place.
    let mut seen = Vec::new();
    loop {
        let last = switch.prepare_piece(Some(&new)).unwrap();
        seen.push(switch.in_between());
        if last {
            break;
        }
    }
    assert_eq!(seen, [false, false, true, true, true]);
    b.tool
        .clone()
        .install(&Wanted::Version(new.clone()))
        .unwrap();
    b.tool.clone().activate(&new).unwrap();
    switch.settle();
    assert!(!switch.in_between());
    b.fits(Some(NEW), "piece by piece");
}

#[test]
fn when_one_store_does_not_go_over_none_does_and_the_old_version_stays_in_use() {
    for spoil in [Spoil::Work("maykr"), Spoil::Place("maykr")] {
        let b = Bench::new();
        b.spoil.set(spoil);
        let done = b.upgrade(false);
        assert!(
            matches!(&done, Upgrade::Failed { step: "reopen", reason } if reason.contains("project maykr")),
            "{spoil:?}: {done:?}"
        );
        b.fits(Some(OLD), &format!("{spoil:?}"));
        // It is not stuck: put right, the next one goes through.
        b.spoil.set(Spoil::Nothing);
        assert!(b.upgrade(false).good());
        b.fits(Some(NEW), "the one after");
    }
}

#[test]
fn when_the_version_cannot_be_taken_into_use_the_stores_go_back() {
    let b = Bench::new();
    let done = b.upgrade(true);
    assert!(
        matches!(
            &done,
            Upgrade::Failed {
                step: "activate",
                ..
            }
        ),
        "{done:?}"
    );
    b.fits(Some(OLD), "the pointer is stuck");
}

#[test]
fn a_version_that_cannot_read_the_newer_form_does_not_get_the_stores_back() {
    let b = Bench::new();
    assert!(b.upgrade(false).good());
    let back = b.tools(false).rollback(&name(), None, &Quiet).unwrap();
    assert!(
        matches!(&back[0].outcome, Upgrade::Failed { step: "reopen", reason } if reason.contains("cannot read")),
        "{back:?}"
    );
    b.fits(Some(NEW), "going back was refused");
}

#[test]
fn a_change_that_was_not_brought_to_its_end_is_not_touched_by_the_next_one() {
    let b = Bench::new();
    // The version is in use, and the mark could not be removed.
    let mut switch = b.switch();
    switch.prepare(Some(&version(NEW))).unwrap();
    let mut tool = b.tool.clone();
    tool.install(&Wanted::Version(version(NEW))).unwrap();
    tool.activate(&version(NEW)).unwrap();
    drop(switch);
    // The daemon went on, and there is newer work in the store.
    let work = b.store("maykr").join("work");
    fs::write(&work, "newer work").unwrap();
    let refused = b.switch().prepare(Some(&version("1.3"))).unwrap_err();
    assert!(refused.contains("start the daemon again"), "{refused}");
    assert_eq!(b.start().len(), 1);
    // The store as it was before the change does not come back over it.
    assert_eq!(fs::read_to_string(&work).unwrap(), "newer work");
    fs::write(&work, "the work of maykr").unwrap();
    b.fits(Some(NEW), "after the start");
}

#[test]
fn a_daemon_killed_after_any_step_starts_with_stores_that_fit_the_version_in_use() {
    let counted = Bench::new();
    let before = counted.crash.effects();
    assert!(counted.upgrade(false).good());
    let steps = counted.crash.effects() - before;
    assert!(steps > 12, "{steps} steps");
    let (mut old, mut new) = (0, 0);
    for n in 1..=steps {
        // Killed after step n, and again after step m of every start.
        for m in 0..=12 {
            let b = Bench::new();
            b.crash.after(n);
            assert!(Crash::catch(|| b.upgrade(false)).is_err(), "step {n}");
            let mut told = 0;
            if m > 0 {
                b.crash.after(m);
            }
            let started = loop {
                match Crash::catch(|| b.start()) {
                    Ok(said) => break said,
                    Err(_) => told += 1,
                }
            };
            b.crash.disarm();
            let when = format!("killed after step {n}, then after step {m} of the start");
            b.fits(None, &when);
            assert!(started.len() <= 1, "{when}: {started:?}");
            if b.tool.in_use() == Some(version(NEW)) {
                new += 1;
            } else {
                old += 1;
                // And the upgrade goes through when it is asked for again.
                assert!(b.upgrade(false).good(), "{when}");
                b.fits(Some(NEW), &when);
            }
            if told == 0 && m > 0 {
                break;
            }
        }
    }
    assert!(old > 0 && new > 0, "old {old}, new {new}");
}
