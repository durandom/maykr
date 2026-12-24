//! The backups on their rhythm: what is made, kept, shipped and told, and
//! that a daemon killed after any step loses no backup and takes no half
//! one for a whole one.
//!
//! The work is a text per Project, the target the fake one or a directory.
//! That a copy of a real work store restores is shown where the store is
//! (`crates/adapters`).

mod scratch;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use maykr_core::{Backup, ProjectKey, ShipError, Shipping, Timestamp};
use maykr_daemon::backups::{
    About, Backups, BeforeAnUpgrade, Carry, Copies, Courier, Done, Inline, Job, ON_ITS_WAY, Plan,
    RECORD, Record,
};
use maykr_daemon::{DirShipping, TARGET_MARK};
use maykr_testkit::shipping_contract::ShippingBench;
use maykr_testkit::{Crash, FakeShipping};
use scratch::Scratch;

const T0: u64 = 1_798_000_000_000;
const EVERY: Duration = Duration::from_secs(3600);
const PLAN: Plan = Plan {
    every: EVERY,
    keep: 3,
};

fn project(text: &str) -> ProjectKey {
    text.parse().expect("a project key")
}

fn after(span: Duration) -> Timestamp {
    Timestamp::from_unix_millis(T0 + u64::try_from(span.as_millis()).unwrap())
}

/// The work of some Projects, and a way to spoil its copies.
#[derive(Debug, Clone, Default)]
struct Work {
    held: Rc<RefCell<BTreeMap<ProjectKey, String>>>,
    broken: Rc<RefCell<BTreeSet<ProjectKey>>>,
    copied: Rc<Cell<u32>>,
    /// A copy is made in two pieces more: written, looked at, looked at.
    in_pieces: Rc<Cell<bool>>,
    /// What the copy in hand holds, and how many looks it still needs.
    looks: Option<(PathBuf, u32)>,
    /// A half written copy is a side effect the daemon may die after.
    crash: Crash,
}

impl Work {
    fn of(projects: &[&str]) -> Self {
        let work = Self::default();
        for name in projects {
            work.write(name, "begun");
        }
        work
    }

    fn write(&self, name: &str, text: &str) {
        let mut held = self.held.borrow_mut();
        held.insert(project(name), text.to_owned());
    }

    fn spoil(&self, name: &str) {
        self.broken.borrow_mut().insert(project(name));
    }

    fn mend(&self) {
        self.broken.borrow_mut().clear();
    }

    fn keys(&self) -> Vec<ProjectKey> {
        self.held.borrow().keys().cloned().collect()
    }
}

impl Copies for Work {
    fn projects(&self) -> Result<Vec<ProjectKey>, String> {
        Ok(self.keys())
    }

    fn copy(&mut self, project: &ProjectKey, to: &Path) -> Result<(), String> {
        assert!(!to.exists(), "a copy goes where nothing is");
        self.copied.set(self.copied.get() + 1);
        fs::create_dir_all(to.join("data")).unwrap();
        fs::write(to.join("data/part"), "half").unwrap();
        self.crash.effect();
        if self.broken.borrow().contains(project) {
            return Err("the copy does not restore".to_owned());
        }
        fs::write(to.join("work"), &self.held.borrow()[project]).unwrap();
        Ok(())
    }

    fn copy_piece(&mut self, project: &ProjectKey, to: &Path) -> Result<bool, String> {
        match self.looks.take() {
            Some((at, left)) if at == to => {
                if self.broken.borrow().contains(project) {
                    return Err("the copy does not restore".to_owned());
                }
                self.looks = (left > 1).then(|| (at, left - 1));
                self.crash.effect();
                Ok(left == 1)
            }
            _ => {
                self.copy(project, to)?;
                self.looks = self.in_pieces.get().then(|| (to.to_owned(), 2));
                Ok(self.looks.is_none())
            }
        }
    }
}

struct Bench {
    scratch: Scratch,
    work: Work,
    target: FakeShipping,
    plan: Plan,
}

impl Bench {
    fn new(projects: &[&str]) -> Self {
        Self {
            scratch: Scratch::new("backups"),
            work: Work::of(projects),
            target: FakeShipping::new(),
            plan: PLAN,
        }
    }

    fn dir(&self) -> PathBuf {
        self.scratch.path().join("backups")
    }

    /// The backups as a daemon that starts builds them.
    fn backups(&self) -> Backups {
        let carrier = Inline::new(Box::new(self.target.clone()));
        self.at_home().shipping(Box::new(carrier))
    }

    /// The same, with no target.
    fn at_home(&self) -> Backups {
        Backups::new(self.dir(), self.plan, Box::new(self.work.clone())).not_waiting_for_the_disk()
    }

    /// Turns until there is nothing to do. Gives how many jobs there were.
    fn settle(&self, backups: &mut Backups, now: Timestamp) -> u32 {
        for jobs in 0..100 {
            if backups.turn(now, &self.work.keys()).is_none() {
                return jobs;
            }
        }
        panic!("the backups never come to rest");
    }

    /// The names below the directory of a Project, hidden ones included.
    fn names(&self, name: &str) -> Vec<String> {
        let entries = fs::read_dir(self.dir().join(name)).into_iter().flatten();
        let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        let mut names: Vec<String> = names.collect();
        names.sort();
        names
    }

    fn at_target(&self, name: &str) -> Vec<String> {
        self.target.held(&project(name)).unwrap()
    }

    /// What a copy at the target holds.
    fn fetched(&self, name: &str, copy: &str) -> String {
        let to = self.scratch.path().join(format!("fetched-{name}-{copy}"));
        let _ = fs::remove_dir_all(&to);
        self.target.fetch(&project(name), copy, &to).unwrap();
        fs::read_to_string(to.join("work")).unwrap()
    }
}

#[test]
fn every_project_is_copied_and_shipped_one_job_per_turn_and_then_again_on_the_rhythm() {
    let b = Bench::new(&["orrery", "maykr"]);
    let mut backups = b.backups();
    // Both are due at once; a turn copies one.
    assert!(
        backups
            .turn(after(Duration::ZERO), &b.work.keys())
            .is_some()
    );
    assert_eq!(b.work.copied.get(), 1);
    b.settle(&mut backups, after(Duration::ZERO));
    assert_eq!(b.work.copied.get(), 2);
    for name in ["orrery", "maykr"] {
        let made = b.names(name);
        assert_eq!(made.len(), 1, "{made:?}");
        // Named by the time it was made, to the thousandth of a second.
        assert_eq!(made, ["20261223T042640000Z"]);
        assert_eq!(b.at_target(name), made);
        assert_eq!(b.fetched(name, &made[0]), "begun");
    }
    // Nothing more until the rhythm says so.
    let almost = EVERY - Duration::from_millis(1);
    assert_eq!(b.settle(&mut backups, after(almost)), 0);
    b.work.write("maykr", "gone on");
    b.settle(&mut backups, after(EVERY));
    assert_eq!(b.work.copied.get(), 4);
    let newest = b.at_target("maykr").pop().unwrap();
    assert_eq!(b.fetched("maykr", &newest), "gone on");
    // What is known of it says when.
    let kept = &Record::read(&b.dir()).unwrap().projects[&project("maykr")];
    assert_eq!(kept.made.as_ref().unwrap().at, after(EVERY));
    assert_eq!(kept.shipped.as_ref().unwrap().at, after(EVERY));
    assert_eq!(kept.shipped.as_ref().unwrap().name, newest);
}

#[test]
fn a_daemon_that_starts_again_keeps_to_the_rhythm() {
    let b = Bench::new(&["maykr"]);
    b.settle(&mut b.backups(), after(Duration::ZERO));
    assert_eq!(b.settle(&mut b.backups(), after(EVERY / 2)), 0);
    assert_eq!(b.work.copied.get(), 1);
    b.settle(&mut b.backups(), after(EVERY));
    assert_eq!(b.work.copied.get(), 2);
}

#[test]
fn so_many_generations_are_kept_here_and_at_the_target_and_nothing_else_is_removed_there() {
    let b = Bench::new(&["maykr"]);
    // A copy an earlier daemon brought there: this one knows nothing of it.
    let foreign = b.scratch.path().join("foreign");
    fs::create_dir_all(&foreign).unwrap();
    fs::write(foreign.join("work"), "of old").unwrap();
    let mut target = b.target.clone();
    let old = "20250101T000000000Z";
    target.ship(&project("maykr"), old, &foreign).unwrap();

    let mut backups = b.backups();
    for round in 0..5u32 {
        b.work.write("maykr", &format!("round {round}"));
        b.settle(&mut backups, after(EVERY * round));
    }

    let here = b.names("maykr");
    assert_eq!(here.len(), PLAN.keep, "{here:?}");
    let there = b.at_target("maykr");
    assert_eq!(there[0], old, "what was not shipped from here stays");
    assert_eq!(there[1..], here);
    let texts: Vec<String> = here.iter().map(|name| b.fetched("maykr", name)).collect();
    assert_eq!(texts, ["round 2", "round 3", "round 4"]);
}

#[test]
fn a_copy_that_does_not_restore_is_no_backup_and_is_told_once_and_tried_again_on_the_rhythm() {
    let b = Bench::new(&["orrery", "maykr"]);
    let mut backups = b.backups();
    b.settle(&mut backups, after(Duration::ZERO));
    let good = b.names("maykr");
    b.work.spoil("maykr");

    b.settle(&mut backups, after(EVERY));

    // Nothing of it has a name, here or there; the last good one stays,
    // and the other Project has its copy.
    assert_eq!(b.names("maykr"), good);
    assert_eq!(b.at_target("maykr"), good);
    assert_eq!(b.names("orrery").len(), 2);
    let told = backups.untold();
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].about, About::Project(project("maykr")));
    assert!(
        told[0].text.contains("does not restore"),
        "{}",
        told[0].text
    );
    assert!(
        told[0].text.contains("2026-12-23T04:26:40Z"),
        "it says when the last good one was made: {}",
        told[0].text
    );
    backups.told(&told[0]).unwrap();

    // It is not tried in a tight loop, and still failing is no news.
    let tried = b.work.copied.get();
    assert_eq!(b.settle(&mut backups, after(EVERY + EVERY / 2)), 0);
    assert_eq!(b.work.copied.get(), tried);
    b.settle(&mut backups, after(EVERY * 2));
    assert_eq!(b.work.copied.get(), tried + 2);
    assert_eq!(backups.untold(), []);
    // A daemon that starts again does not tell it again either.
    let mut backups = b.backups();
    assert_eq!(backups.untold(), []);

    // Mended, it goes on; the next failure is another one.
    b.work.mend();
    b.settle(&mut backups, after(EVERY * 3));
    assert_eq!(b.names("maykr").len(), 2);
    assert_eq!(backups.record().projects[&project("maykr")].trouble, None);
    b.work.spoil("maykr");
    b.settle(&mut backups, after(EVERY * 4));
    assert_eq!(backups.untold().len(), 1);
}

#[test]
fn a_target_that_cannot_be_reached_is_told_once_for_all_projects_and_tried_again() {
    let b = Bench::new(&["orrery", "maykr"]);
    b.target.make_unreachable();
    let mut backups = b.backups();
    b.settle(&mut backups, after(Duration::ZERO));

    // The copies are made all the same.
    assert_eq!(b.names("orrery").len(), 1);
    assert_eq!(b.names("maykr").len(), 1);
    let told = backups.untold();
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].about, About::Target);
    assert!(told[0].text.contains("cut it off"), "{}", told[0].text);
    backups.told(&told[0]).unwrap();
    b.settle(&mut backups, after(EVERY));
    assert_eq!(backups.untold(), []);

    // One Project's copy arrives: the other's may still fail, so the
    // trouble is over only when both have.
    b.target.make_reachable();
    b.settle(&mut backups, after(EVERY * 2));
    assert_eq!(backups.record().target, None);
    for name in ["orrery", "maykr"] {
        assert_eq!(b.at_target(name).last(), b.names(name).last());
    }
    b.target.make_unreachable();
    b.settle(&mut backups, after(EVERY * 3));
    assert_eq!(backups.untold().len(), 1, "a new failure is news");
}

#[test]
fn a_copy_that_did_not_arrive_is_sent_again_on_the_rhythm_though_no_newer_one_can_be_made() {
    let b = Bench::new(&["maykr"]);
    b.target.make_unreachable();
    let mut backups = b.backups();
    b.settle(&mut backups, after(Duration::ZERO));
    b.target.make_reachable();
    b.work.spoil("maykr");
    b.settle(&mut backups, after(EVERY / 2));
    assert_eq!(b.at_target("maykr"), Vec::<String>::new(), "not before");
    b.settle(&mut backups, after(EVERY));
    assert_eq!(b.at_target("maykr"), b.names("maykr"));
    assert_eq!(b.at_target("maykr").len(), 1);
}

#[test]
fn without_a_target_the_copies_are_made_and_nothing_is_wrong() {
    let b = Bench::new(&["maykr"]);
    let mut backups = b.at_home();
    b.settle(&mut backups, after(Duration::ZERO));
    assert_eq!(b.names("maykr").len(), 1);
    assert_eq!(backups.untold(), []);
    assert_eq!(backups.record().projects[&project("maykr")].shipped, None);
}

#[test]
fn a_record_nobody_can_read_is_put_aside_and_told_and_the_backups_go_on() {
    let b = Bench::new(&["maykr"]);
    fs::create_dir_all(b.dir()).unwrap();
    fs::write(b.dir().join(RECORD), "{ no record").unwrap();
    let mut backups = b.backups();
    b.settle(&mut backups, after(Duration::ZERO));
    assert_eq!(b.at_target("maykr").len(), 1);
    let told = backups.untold();
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].about, About::News);
    let aside = b.dir().join(format!("{RECORD}.unreadable"));
    assert_eq!(fs::read_to_string(aside).unwrap(), "{ no record");
}

// A target that hangs.

/// A target that answers nothing until it is let go.
struct Hangs {
    inner: FakeShipping,
    gate: mpsc::Receiver<()>,
}

impl Shipping for Hangs {
    fn target(&self) -> String {
        "a mount that hangs".to_owned()
    }
    fn ship(&mut self, project: &ProjectKey, name: &str, from: &Path) -> Result<(), ShipError> {
        let _ = self.gate.recv();
        self.inner.ship(project, name, from)
    }
    fn held(&self, project: &ProjectKey) -> Result<Vec<String>, ShipError> {
        self.inner.held(project)
    }
    fn remove(&mut self, project: &ProjectKey, name: &str) -> Result<(), ShipError> {
        self.inner.remove(project, name)
    }
    fn fetch(&self, project: &ProjectKey, name: &str, to: &Path) -> Result<(), ShipError> {
        self.inner.fetch(project, name, to)
    }
}

#[test]
fn a_target_that_hangs_holds_up_nobody_and_is_reported_after_a_while_once() {
    let b = Bench::new(&["maykr"]);
    let (let_go, gate) = mpsc::channel();
    let hangs = Hangs {
        inner: b.target.clone(),
        gate,
    };
    let courier = Courier::new(Box::new(hangs));
    let mut backups = b.at_home().shipping(Box::new(courier));
    // These would never come back if the core did the shipping.
    b.settle(&mut backups, after(Duration::ZERO));
    assert_eq!(b.names("maykr").len(), 1);
    assert_eq!(backups.untold(), []);
    b.settle(&mut backups, after(ON_ITS_WAY));
    let told = backups.untold();
    assert_eq!(told.len(), 1, "{told:?}");
    backups.told(&told[0]).unwrap();
    b.settle(&mut backups, after(EVERY));
    assert_eq!(b.names("maykr").len(), 2, "copies are made meanwhile");
    assert_eq!(backups.untold(), []);

    // It answers after all.
    drop(let_go);
    let keys = b.work.keys();
    for _ in 0..500 {
        backups.turn(after(EVERY), &keys);
        if b.at_target("maykr").len() == 2 && backups.record().target.is_none() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the copies never arrived: {:?}", backups.record());
}

// In pieces.

#[test]
fn a_copy_is_made_one_piece_per_turn_and_has_a_name_only_after_the_last() {
    let b = Bench::new(&["argent", "maykr"]);
    b.work.in_pieces.set(true);
    let mut backups = b.at_home();
    let at = |ms| after(Duration::from_millis(ms));
    let keys = b.work.keys();
    let first = backups.turn(at(0), &keys).unwrap();
    assert!(first.contains("argent: a backup is being made"), "{first}");
    // The work goes on meanwhile, and the other Project waits its turn.
    b.work.write("argent", "newer");
    assert!(b.names("argent").iter().all(|name| name.starts_with('.')));
    let second = backups.turn(at(1), &keys).unwrap();
    assert!(second.contains("argent"), "{second}");
    assert_eq!(b.work.copied.get(), 1);
    let third = backups.turn(at(2), &keys).unwrap();
    assert!(third.contains("was made and restored once"), "{third}");
    let made = b.names("argent");
    assert_eq!(made, ["20261223T042640000Z"], "named by when it began");
    let held = fs::read_to_string(b.dir().join("argent").join(&made[0]).join("work"));
    assert_eq!(
        held.unwrap(),
        "begun",
        "the work as it was at the first piece"
    );
    // Then the other one, in as many pieces, and nothing more.
    assert_eq!(b.settle(&mut backups, at(3)), 3);
    assert_eq!(b.work.copied.get(), 2);
}

#[test]
fn a_copy_that_fails_in_a_later_piece_is_no_backup_and_leaves_nothing() {
    let b = Bench::new(&["maykr"]);
    b.work.in_pieces.set(true);
    let mut backups = b.at_home();
    backups.turn(after(Duration::ZERO), &b.work.keys());
    b.work.spoil("maykr");
    b.settle(&mut backups, after(Duration::ZERO));
    assert_eq!(b.names("maykr"), Vec::<String>::new());
    assert_eq!(backups.untold().len(), 1);
    b.work.mend();
    b.settle(&mut backups, after(EVERY));
    assert_eq!(b.names("maykr").len(), 1);
}

#[test]
fn before_an_upgrade_the_copies_are_made_in_pieces_too_and_a_half_made_one_is_not_used() {
    let b = Bench::new(&["orrery", "maykr"]);
    b.work.in_pieces.set(true);
    let backups = Rc::new(RefCell::new(b.backups()));
    // One on the rhythm is half made when the upgrade comes.
    let keys = b.work.keys();
    backups.borrow_mut().turn(after(Duration::ZERO), &keys);
    b.work.write("orrery", "newer");
    let mut before = BeforeAnUpgrade::new(Rc::clone(&backups));
    let mut pieces = 1;
    let name = loop {
        backups
            .borrow_mut()
            .at(after(Duration::from_millis(pieces)));
        match before.take_piece().unwrap() {
            Some(name) => break name,
            None => pieces += 1,
        }
        assert!(pieces < 50, "it never ends");
    };
    // Three for each copy and one for each that arrives.
    assert_eq!(pieces, 8);
    assert_eq!(before.verify(&name), Ok(()));
    let there = b.at_target("orrery");
    assert_eq!(there.len(), 1, "{there:?}");
    assert_eq!(b.fetched("orrery", &there[0]), "newer");
    assert_eq!(b.names("orrery"), there, "nothing half made is left");
}

/// A target that never says it is done.
struct Silent;

impl Carry for Silent {
    fn target(&self) -> String {
        "nowhere".to_owned()
    }
    fn start(&mut self, _: Job) {}
    fn done(&mut self, _: Duration) -> Option<Done> {
        None
    }
}

#[test]
fn an_upgrade_looks_after_the_copy_on_its_way_piece_by_piece_and_not_for_ever() {
    let b = Bench::new(&["maykr"]);
    let mut backups = b.at_home().shipping(Box::new(Silent));
    backups.at(after(Duration::ZERO));
    let mut pieces = 0;
    let refused = loop {
        match backups.make_all_piece() {
            Ok(None) => pieces += 1,
            Ok(Some(name)) => panic!("{name} never arrived"),
            Err(reason) => break reason,
        }
    };
    assert!(refused.contains("did not answer within"), "{refused}");
    assert!(pieces > 100, "it waited for the target in {pieces} pieces");
}

// Before an upgrade.

#[test]
fn before_an_upgrade_every_project_is_copied_and_shipped_at_once() {
    let b = Bench::new(&["orrery", "maykr"]);
    let backups = Rc::new(RefCell::new(b.backups()));
    b.settle(&mut backups.borrow_mut(), after(Duration::ZERO));
    b.work.write("maykr", "just now");
    backups.borrow_mut().at(after(Duration::from_secs(60)));
    let mut before = BeforeAnUpgrade::new(Rc::clone(&backups));

    let name = before.take().unwrap();

    assert_eq!(before.verify(&name), Ok(()));
    assert!(before.verify("another").is_err());
    let newest = b.at_target("maykr").pop().unwrap();
    assert!(name.contains(&newest), "{name}");
    assert_eq!(b.fetched("maykr", &newest), "just now");
    assert_eq!(b.at_target("orrery").len(), 2);
}

#[test]
fn without_a_copy_at_the_target_or_with_one_that_fails_there_is_no_backup_before_an_upgrade() {
    let b = Bench::new(&["orrery", "maykr"]);
    let backups = Rc::new(RefCell::new(b.backups()));
    backups.borrow_mut().at(after(Duration::ZERO));
    let mut before = BeforeAnUpgrade::new(Rc::clone(&backups));
    b.target.make_unreachable();
    let refused = before.take().unwrap_err().to_string();
    assert!(refused.contains("cut it off"), "{refused}");
    b.target.make_reachable();
    b.work.spoil("maykr");
    let refused = before.take().unwrap_err().to_string();
    assert!(refused.contains("does not restore"), "{refused}");
    // Both are recorded like every other failure.
    assert!(!backups.borrow().untold().is_empty());
}

// A daemon that is killed.

/// Carries inline, and counts every change of the target as a side effect
/// the daemon may die after.
struct Counted {
    target: FakeShipping,
    crash: Crash,
    done: Option<Done>,
}

impl Carry for Counted {
    fn target(&self) -> String {
        self.target.target()
    }
    fn start(&mut self, job: Job) {
        let crash = self.crash.clone();
        self.done = Some(job.carry(&mut self.target, &mut || crash.effect()));
    }
    fn done(&mut self, _: Duration) -> Option<Done> {
        self.done.take()
    }
}

/// Four rounds of backups with two Projects, the daemon killed after the
/// `n`-th side effect and started again, and one round after that. Gives
/// the bench, whether the kill came, and how many side effects the four
/// rounds had.
fn rounds(n: Option<u64>, in_pieces: bool) -> (Bench, bool, u64) {
    let b = Bench::new(&["orrery", "maykr"]);
    b.work.in_pieces.set(in_pieces);
    let crash = b.work.crash.clone();
    let build = || {
        let counted = crash.clone();
        let carrier = Counted {
            target: b.target.clone(),
            crash: crash.clone(),
            done: None,
        };
        b.at_home()
            .shipping(Box::new(carrier))
            .telling(Rc::new(move || counted.effect()))
    };
    let mut backups = build();
    if let Some(n) = n {
        crash.after(n);
    }
    let mut killed = false;
    let mut effects = 0;
    for round in 0..5u32 {
        if round == 4 {
            // The kill came by now. What it left behind, one copy too many
            // or a half one, is put right by the next round.
            effects = crash.effects();
            crash.disarm();
        }
        b.work.write("maykr", &format!("round {round}"));
        // Once a round the daemon is killed at most: after it, on.
        while Crash::catch(|| b.settle(&mut backups, after(EVERY * round))).is_err() {
            killed = true;
            backups = build();
        }
    }
    (b, killed, effects)
}

#[test]
fn a_daemon_killed_after_any_step_takes_no_half_copy_for_a_backup_and_goes_on() {
    killed_after_any_step(false);
}

#[test]
fn a_daemon_killed_between_two_pieces_of_a_copy_begins_it_anew() {
    killed_after_any_step(true);
}

fn killed_after_any_step(in_pieces: bool) {
    let (_, killed, effects) = rounds(None, in_pieces);
    assert!(!killed && effects > 20, "{effects} side effects");
    for n in 1..=effects {
        let (b, killed, _) = rounds(Some(n), in_pieces);
        assert!(killed, "the kill after step {n} never came");
        let record = Record::read(&b.dir()).unwrap();
        for name in ["orrery", "maykr"] {
            let here = b.names(name);
            assert_eq!(here.len(), PLAN.keep, "step {n}, {name}: {here:?}");
            for copy in &here {
                // Whole: the file that is written last is in it.
                let held = fs::read_to_string(b.dir().join(name).join(copy).join("work"));
                assert!(held.is_ok(), "step {n}: {name}/{copy} is half a copy");
            }
            let there = b.at_target(name);
            let known = &record.projects[&project(name)];
            assert_eq!(
                known.at_target.iter().cloned().collect::<Vec<_>>(),
                there,
                "step {n}, {name}: the record knows what is at the target"
            );
            assert!(there.len() <= PLAN.keep, "step {n}, {name}: {there:?}");
            // The newest is there and holds the newest work.
            assert_eq!(there.last(), here.last(), "step {n}, {name}");
            assert_eq!(
                known.shipped.as_ref().map(|c| &c.name),
                there.last(),
                "step {n}, {name}"
            );
        }
        let newest = b.at_target("maykr").pop().unwrap();
        assert_eq!(b.fetched("maykr", &newest), "round 4", "step {n}");
        // One more than the ten there are to make, when it died in one.
        assert!(b.work.copied.get() <= 11, "step {n}: copies in a loop");
    }
}

// The target that is a directory.

struct DirBench {
    scratch: Scratch,
    target: DirShipping,
}

fn dir_bench() -> Box<DirBench> {
    let scratch = Scratch::new("ship");
    let root = scratch.path().join("mount");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join(TARGET_MARK), "").unwrap();
    Box::new(DirBench {
        target: DirShipping::new(root),
        scratch,
    })
}

impl ShippingBench for DirBench {
    fn target(&mut self) -> &mut dyn Shipping {
        &mut self.target
    }

    /// The mount goes away: what is left is the empty directory it was
    /// mounted on.
    fn cut_off(&mut self) {
        let root = self.scratch.path().join("mount");
        fs::rename(&root, self.scratch.path().join("elsewhere")).unwrap();
        fs::create_dir_all(&root).unwrap();
    }
}

mod directory {
    use super::dir_bench;
    maykr_testkit::shipping_contract!(dir_bench);
}

#[test]
fn a_directory_that_nobody_marked_is_no_target_and_nothing_is_written_there() {
    let mut bench = dir_bench();
    let from = bench.scratch.path().join("made");
    fs::create_dir_all(&from).unwrap();
    bench.cut_off();
    let ship = bench
        .target
        .ship(&project("maykr"), "20261224T101500000Z", &from);
    let Err(ShipError::Unreachable { reason, .. }) = ship else {
        panic!("shipped to a directory nobody marked: {ship:?}");
    };
    assert!(reason.contains(TARGET_MARK), "{reason}");
    let mount = bench.scratch.path().join("mount");
    assert_eq!(fs::read_dir(&mount).unwrap().count(), 0);
    // One that is not there at all is not made.
    fs::remove_dir(&mount).unwrap();
    assert!(bench.target.held(&project("maykr")).is_err());
    assert!(!mount.exists());
}

#[test]
fn what_a_daemon_that_died_left_at_the_target_is_no_copy_and_is_in_nobodys_way() {
    let mut bench = dir_bench();
    let maykr = project("maykr");
    let name = "20261224T101500000Z";
    let there = bench.scratch.path().join("mount/maykr");
    for left in [format!(".{name}.part"), format!(".{name}.gone")] {
        fs::create_dir_all(there.join(&left)).unwrap();
        fs::write(there.join(&left).join("work"), "ha").unwrap();
    }
    assert_eq!(bench.target.held(&maykr), Ok(Vec::new()));
    let from = bench.scratch.path().join("made");
    fs::create_dir_all(&from).unwrap();
    fs::write(from.join("work"), "whole").unwrap();
    bench.target.ship(&maykr, name, &from).unwrap();
    assert_eq!(bench.target.held(&maykr).unwrap(), [name]);
    assert_eq!(
        fs::read_to_string(there.join(name).join("work")).unwrap(),
        "whole"
    );
    bench.target.remove(&maykr, name).unwrap();
    assert_eq!(fs::read_dir(&there).unwrap().count(), 0);
}
