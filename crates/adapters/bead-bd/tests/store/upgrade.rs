//! Installing `bd` and changing its version, in a home in a throwaway
//! directory: the second half of the exit test of step 10b.
//!
//! The release host is a directory. The archive of 1.4.2 in it holds the
//! real binary that `MAYKR_TEST_BD` names; it is fetched, compared with its
//! checksum and unpacked like one from the makers. There is no real
//! version after 1.4.2 that the adapter accepts, so the version after it
//! is a stand-in: a script that says another version and hands every
//! other call to the real binary.
//!
//! Nothing is fetched from a network, and nothing is installed outside
//! the throwaway directory.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::OnceLock;

use maykr_api::Projects;
use maykr_bead_bd::{
    ACCEPTED_VERSIONS, BdProjects, BdRelease, BdStore, SMOKE_CASES, StoreBackups, TOOL_NAME,
    archive_name,
};
use maykr_core::{
    ArenaName, Backup, Bead, BeadFilter, BeadStore, ChangeSeq, Shipping, Tool as _, ToolError,
    ToolName, ToolVersion, Wanted,
};
use maykr_daemon::backups::{Backups, Inline, Plan};
use maykr_daemon::tools::{ArchiveTool, LocalExec, Recipe, Site};
use maykr_daemon::{CONFIG_ENV, DirShipping, Home, STATE_ENV, TARGET_MARK};
use maykr_engine::{ManagedTool, Running, Sessions, Tools, Upgrade};
use maykr_testkit::FakeProjects;

use crate::support::{Scratch, program, project, root, skipped, task};

const REAL: &str = "1.4.2";
const NEXT: &str = "1.4.3";

fn version(text: &str) -> ToolVersion {
    text.parse().expect("a tool version")
}

fn arena() -> ArenaName {
    "ganymede".parse().expect("an arena name")
}

fn name() -> ToolName {
    TOOL_NAME.parse().expect("a tool name")
}

fn text(path: &Path) -> String {
    path.to_str().expect("a path in text").to_owned()
}

/// No session runs.
struct Quiet;

impl Sessions for Quiet {
    fn running(&self) -> Result<Vec<Running>, String> {
        Ok(Vec::new())
    }
}

/// What a stand-in cannot do.
#[derive(Debug, Clone, Copy)]
enum Broken {
    /// It fails at this command.
    Command(&'static str),
    /// It opens no store that lies in a directory of this name inside the
    /// Project: its check passes, for that is run on a store elsewhere.
    Store(&'static str),
    /// Where it should open the copy of the store it opens another one,
    /// which is whole and holds nothing.
    Elsewhere,
    /// Its clean takes beads away that were closed long ago, whatever it is
    /// told.
    Forgetful,
}

/// A script that says it is `bd` of another version and is the real
/// binary in everything else, but for what is `broken`. It writes each of
/// its calls to `log`.
fn stand_in(says: &str, broken: Option<Broken>, log: &Path) -> String {
    let real = text(&program());
    let log = text(log);
    let broken = broken.map_or_else(String::new, |broken| {
        let command = match broken {
            Broken::Elsewhere => {
                return format!(
                    "case \"$BEADS_DIR\" in */beads.next) BEADS_DIR='{log}.other/beads'; export BEADS_DIR;; esac\n"
                );
            }
            Broken::Forgetful => {
                return format!("if [ \"$1\" = gc ]; then exec '{real}' gc --force; fi\n");
            }
            Broken::Command(command) => command,
            Broken::Store(name) => return format!(
                "case \"$BEADS_DIR\" in */projects/maykr/{name}) echo 'Error: this build cannot open it' >&2; exit 1;; esac\n"
            ),
        };
        format!(
            "if [ \"$1\" = {command} ]; then echo 'Error: {command} is broken in this build' >&2; exit 1; fi\n"
        )
    });
    format!(
        "#!/bin/sh\nif [ \"$1\" = version ]; then echo 'bd version {says} (stand-in)'; exit 0; fi\necho \"$1 $BEADS_DIR\" >> '{log}'\n{broken}exec '{real}' \"$@\"\n"
    )
}

/// A daemon's home in a throwaway directory, and a directory that plays
/// the release host.
struct Bench {
    scratch: Scratch,
    site: Site,
}

impl Bench {
    fn new() -> Self {
        let scratch = Scratch::new("upgrade");
        let exec = LocalExec::new(arena(), scratch.path().join("home"));
        let root = text(&scratch.path().join("state/tools").join(TOOL_NAME));
        let site = Site::new(Rc::new(exec), arena(), &root).expect("a site");
        Self { scratch, site }
    }

    fn state(&self) -> PathBuf {
        self.scratch.path().join("state")
    }

    fn stores(&self) -> PathBuf {
        self.state().join("projects")
    }

    fn releases(&self) -> PathBuf {
        self.scratch.path().join("releases")
    }

    /// What this build of the adapter knows: the versions it accepts.
    fn release(&self, accepted: &[&str]) -> BdRelease {
        let tools = self.state().join("tools");
        BdRelease::new(tools.join(".home"), tools.join(".scratch"))
            .from_mirror(&format!("file://{}", text(&self.releases())))
            .accepting(accepted)
    }

    fn backups(&self, release: &BdRelease) -> StoreBackups {
        let backups = self.state().join("backups/work-store");
        release.backups(self.site.clone(), &self.stores(), &backups)
    }

    /// The manager of a daemon whose adapter accepts these versions.
    fn manager(&self, accepted: &[&str]) -> Tools {
        let release = self.release(accepted);
        Tools::new().with(ManagedTool {
            name: name(),
            arena: arena(),
            tool: Box::new(ArchiveTool::new(self.site.clone(), release.clone())),
            backup: Some(Box::new(self.backups(&release))),
        })
    }

    /// Puts an archive with `binary` as its `bd` on the release host,
    /// under the version given, and lists its checksum.
    fn publish(&self, version: &str, binary: &Path) {
        self.pack(
            &self.releases().join(format!("v{version}")),
            version,
            binary,
        );
    }

    /// Writes the archive and its checksum into `dir`.
    fn pack(&self, dir: &Path, version: &str, binary: &Path) {
        let platform = self.site.platform().expect("this host has a platform");
        fs::create_dir_all(dir).expect("a directory");
        let file = archive_name(version, platform);
        let archive = dir.join(&file);
        let parent = text(binary.parent().expect("a parent"));
        assert_eq!(
            binary.file_name().and_then(|name| name.to_str()),
            Some("bd")
        );
        // Packed quickly rather than small: the real binary is large.
        let pack = format!(
            "/usr/bin/tar -cf - -C '{parent}' bd | /usr/bin/gzip -1 > '{}'",
            text(&archive)
        );
        let packed = Command::new("/bin/sh").args(["-c", &pack]).status();
        assert!(packed.expect("tar").success());
        let sum = self.site.sha256(&text(&archive)).expect("a checksum");
        fs::write(dir.join("checksums.txt"), format!("{sum}  {file}\n")).expect("checksums");
    }

    /// The real binary, as the archive of the version it is. It is large:
    /// it is packed once for all tests, and each gets links to the files.
    fn publish_real(&self) {
        static PACKED: OnceLock<PathBuf> = OnceLock::new();
        let packed = PACKED.get_or_init(|| {
            let dir = root().join("real-release");
            self.pack_real(&dir);
            dir
        });
        let dir = self.releases().join(format!("v{REAL}"));
        fs::create_dir_all(&dir).expect("a directory");
        for file in fs::read_dir(packed).expect("the packed release") {
            let file = file.expect("an entry");
            fs::hard_link(file.path(), dir.join(file.file_name())).expect("a link");
        }
    }

    fn pack_real(&self, dir: &Path) {
        let real = program();
        if real.file_name().and_then(|name| name.to_str()) == Some("bd") {
            return self.pack(dir, REAL, &real);
        }
        let named = self.scratch.path().join("real/bd");
        fs::create_dir_all(named.parent().expect("a parent")).expect("a directory");
        fs::copy(&real, &named).expect("a copy of the binary");
        self.pack(dir, REAL, &named);
    }

    /// The real binary, installed and in use, as an earlier run of the
    /// daemon left it. Its check is not run again here: it takes half a
    /// minute, and the first test runs it.
    fn with_real_in_use(&self) {
        self.publish_real();
        let mut tool = ArchiveTool::new(self.site.clone(), self.release(ACCEPTED_VERSIONS));
        tool.install(&Wanted::Version(version(REAL)))
            .expect("installed");
        tool.activate(&version(REAL)).expect("in use");
    }

    /// A stand-in, as the archive of the version it says it is.
    fn publish_stand_in(&self, says: &str, broken: Option<Broken>) {
        let script = self.scratch.path().join(format!("build-{says}/bd"));
        fs::create_dir_all(script.parent().expect("a parent")).expect("a directory");
        let log = self.calls_of(says);
        fs::write(&script, stand_in(says, broken, &log)).expect("a script");
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("mode");
        self.publish(says, &script);
    }

    /// Where a stand-in writes down its calls.
    fn calls_of(&self, says: &str) -> PathBuf {
        self.scratch.path().join(format!("calls-{says}"))
    }

    /// How many calls of a stand-in went to the store of the Project in
    /// its place.
    fn calls_to_the_store(&self, says: &str) -> usize {
        let store = format!(" {}", text(&self.stores().join("maykr/beads")));
        let calls = fs::read_to_string(self.calls_of(says)).unwrap_or_default();
        calls.lines().filter(|line| line.ends_with(&store)).count()
    }

    /// The daemon's home the stores lie in.
    fn home(&self) -> Home {
        Home::from_env(|name| match name {
            CONFIG_ENV => Some(text(&self.scratch.path().join("config"))),
            STATE_ENV => Some(text(&self.state())),
            _ => None,
        })
        .expect("a home")
    }

    /// The Projects as a daemon that starts opens them, with the tool in
    /// use.
    fn projects(&self, accepted: &[&str]) -> BdProjects<FakeProjects> {
        let tool = self.release(accepted).tool_in_use(&self.site);
        let tool = tool.expect("the site answers").expect("a version in use");
        BdProjects::start(&self.home(), tool, crate::projects::rest()).expect("the projects")
    }

    /// An upgrade in the running daemon that has these Projects open.
    fn upgrade_with(&self, accepted: &[&str], projects: &BdProjects<FakeProjects>) -> Upgrade {
        let switch = projects.reopening(self.release(accepted), self.site.clone());
        let mut tools = self.manager(accepted).holding(name(), Box::new(switch));
        let mut done = tools
            .upgrade(&name(), None, &Quiet)
            .expect("the tool is managed");
        done.remove(0).outcome
    }

    /// What lies in the directory of the Project.
    fn beside_the_store(&self) -> Vec<String> {
        let entries = fs::read_dir(self.stores().join("maykr")).expect("the project");
        let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        let mut names: Vec<String> = names.filter(|name| !name.contains("lock")).collect();
        names.sort();
        names
    }

    /// The store of the one Project, opened with the tool in use.
    fn store(&self, accepted: &[&str]) -> BdStore {
        let release = self.release(accepted);
        let tool = release.tool_in_use(&self.site).expect("the site answers");
        let tool = tool.expect("a version in use");
        let dir = self.stores().join("maykr/beads");
        if dir.exists() {
            // Opening is the cheaper of the two by seconds.
            return BdStore::open(&tool, &dir).expect("the store");
        }
        BdStore::create(&tool, &dir, &project()).expect("the store")
    }

    fn beads(&self, accepted: &[&str]) -> Vec<Bead> {
        let store = self.store(accepted);
        store.list(&BeadFilter::default()).expect("the beads")
    }

    fn on_disk(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.site.root())
            .expect("the tool's directory")
            .map(|entry| {
                entry
                    .expect("an entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    fn upgrade(&self, accepted: &[&str]) -> Upgrade {
        let mut tools = self.manager(accepted);
        let mut done = tools
            .upgrade(&name(), None, &Quiet)
            .expect("the tool is managed");
        assert_eq!(done.len(), 1);
        done.remove(0).outcome
    }
}

#[test]
#[ignore = "full check: needs the real bd"]
fn a_real_upgrade_keeps_the_version_before_and_a_backup_that_restores() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let bench = Bench::new();
    bench.with_real_in_use();
    assert_eq!(bench.on_disk(), ["1.4.2", "active"]);
    // The version in use is the one the adapter was written for: there
    // is nothing to do.
    assert_eq!(
        bench.upgrade(ACCEPTED_VERSIONS),
        Upgrade::UpToDate {
            version: version(REAL)
        }
    );

    // Work, written with the tool in use.
    let mut store = bench.store(ACCEPTED_VERSIONS);
    let one = task(&mut store, "Written before the upgrade");
    let two = task(&mut store, "And a second one");
    store
        .add_label(
            &maykr_core::Actor::Slayer,
            &two,
            "risky",
            crate::support::t(1),
        )
        .unwrap();
    let before = store.list(&BeadFilter::default()).unwrap();
    assert_eq!(before.len(), 2);
    let at_the_backup = before.clone();
    drop(store);

    // The daemon has the store open, and hands out handles to it.
    let running = bench.projects(ACCEPTED_VERSIONS);
    let mut handle = running.open(&project()).unwrap().store;
    let journal = handle.changes_since(ChangeSeq(0)).unwrap();

    // The next build of the adapter accepts a version after it.
    bench.publish_stand_in(NEXT, None);
    let next = [REAL, NEXT];
    let upgraded = bench.upgrade_with(&next, &running);

    assert_eq!(
        upgraded,
        Upgrade::Upgraded {
            from: Some(version(REAL)),
            to: version(NEXT),
            backup: Some("0001".to_owned()),
        }
    );
    // The version before stays on disk, and is still what it was.
    assert_eq!(bench.on_disk(), ["1.4.2", "1.4.3", "active", "before"]);
    let release = bench.release(&next);
    let old = bench.site.binary(&release, &version(REAL));
    assert_eq!(bench.site.says(&release, &old), Ok(Some(REAL.to_owned())));
    assert_eq!(
        fs::read(&old).unwrap().len() as u64,
        fs::metadata(program()).unwrap().len()
    );
    // The work goes on with the version now in use: the store was opened
    // with it, whole, and the handle from before writes with it. Nothing
    // is left beside the store.
    assert_eq!(bench.beads(&next), before);
    let opened = bench.calls_to_the_store(NEXT);
    assert!(opened > 0, "the store was not opened with the new version");
    assert_eq!(handle.list(&BeadFilter::default()).unwrap(), before);
    assert_eq!(handle.changes_since(ChangeSeq(0)).unwrap(), journal);
    let slayer = maykr_core::Actor::Slayer;
    let at = crate::support::t(2);
    handle.add_label(&slayer, &one, "seen", at).unwrap();
    let written = bench.calls_to_the_store(NEXT);
    assert!(
        written > opened,
        "the daemon writes with the version before"
    );
    handle.remove_label(&slayer, &one, "seen", at).unwrap();
    assert_eq!(bench.beside_the_store(), ["beads"]);
    let before = bench.beads(&next);

    // The backup that was made before restores, with the version before,
    // into a place of its own, to the work as it was.
    let backups = bench.backups(&release);
    let copy = backups.dir("0001").join("maykr");
    let tool = bench.release(ACCEPTED_VERSIONS).tool_at(&old).unwrap();
    let dir = bench.scratch.path().join("restored/beads");
    let restored = BdStore::restore(&tool, &dir, &project(), &copy).unwrap();
    assert_eq!(
        restored.list(&BeadFilter::default()).unwrap(),
        at_the_backup
    );
    assert_eq!(
        restored.show(&one).unwrap().title,
        "Written before the upgrade"
    );

    // And going back takes the version before into use again, after a
    // backup of its own.
    let switch = running.reopening(release.clone(), bench.site.clone());
    let mut tools = bench.manager(&next).holding(name(), Box::new(switch));
    let calls = bench.calls_to_the_store(NEXT);
    let back = tools.rollback(&name(), None, &Quiet).unwrap().remove(0);
    assert_eq!(
        back.outcome,
        Upgrade::RolledBack {
            from: version(NEXT),
            to: version(REAL),
            backup: Some("0002".to_owned()),
        }
    );
    assert_eq!(bench.beads(ACCEPTED_VERSIONS), before);
    // The daemon went back with it. The backup before was still made, and
    // the stores compared, with the version it left.
    assert!(bench.calls_to_the_store(NEXT) > calls);
    let calls = bench.calls_to_the_store(NEXT);
    handle.add_label(&slayer, &one, "again", at).unwrap();
    assert_eq!(bench.calls_to_the_store(NEXT), calls);
    assert_eq!(bench.beside_the_store(), ["beads"]);
}

/// The version passes its check and does not open the store of the
/// Project once it is in its place: the last thing that can go wrong
/// before the version is taken into use.
#[test]
#[ignore = "full check: needs the real bd"]
fn a_version_that_does_not_open_a_real_store_leaves_the_old_version_and_the_old_store_in_use() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let bench = Bench::new();
    bench.with_real_in_use();
    let mut store = bench.store(ACCEPTED_VERSIONS);
    let one = task(&mut store, "Written before the upgrade");
    drop(store);
    let running = bench.projects(ACCEPTED_VERSIONS);
    let mut handle = running.open(&project()).unwrap().store;
    let before = handle.list(&BeadFilter::default()).unwrap();
    let journal = handle.changes_since(ChangeSeq(0)).unwrap();

    bench.publish_stand_in(NEXT, Some(Broken::Store("beads")));
    let next = [REAL, NEXT];
    let refused = bench.upgrade_with(&next, &running);

    let Upgrade::Failed {
        step: "reopen",
        reason,
    } = &refused
    else {
        panic!("the store does not open: {refused:?}");
    };
    assert!(reason.contains("project maykr"), "{reason}");
    assert!(reason.contains("this build cannot open it"), "{reason}");
    // The copy was opened with it; so it came as far as the real place.
    assert!(bench.calls_to_the_store(NEXT) > 0);
    let tool = ArchiveTool::new(bench.site.clone(), bench.release(&next));
    assert_eq!(tool.installed(), Ok(Some(version(REAL))));
    assert_eq!(bench.beside_the_store(), ["beads"]);
    assert_eq!(handle.changes_since(ChangeSeq(0)).unwrap(), journal);
    let slayer = maykr_core::Actor::Slayer;
    let at = crate::support::t(2);
    handle.add_label(&slayer, &one, "seen", at).unwrap();
    let after = bench.beads(ACCEPTED_VERSIONS);
    assert_eq!(after.len(), before.len());
    assert!(after[0].labels.iter().any(|label| label == "seen"));
}

/// A version that comes back well from opening a store, and shows other
/// work than was in it, is found out on the copy: the store itself is
/// never opened with it.
#[test]
#[ignore = "full check: needs the real bd"]
fn a_version_that_shows_other_work_when_it_opens_a_store_is_not_taken_into_use() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let bench = Bench::new();
    bench.with_real_in_use();
    task(&mut bench.store(ACCEPTED_VERSIONS), "Written before");
    let running = bench.projects(ACCEPTED_VERSIONS);
    let before = bench.beads(ACCEPTED_VERSIONS);
    let release = bench.release(ACCEPTED_VERSIONS);
    let tool = release.tool_in_use(&bench.site).unwrap().unwrap();
    let other = bench
        .scratch
        .path()
        .join(format!("calls-{NEXT}.other/beads"));
    BdStore::create(&tool, &other, &project()).unwrap();
    bench.publish_stand_in(NEXT, Some(Broken::Elsewhere));

    let refused = bench.upgrade_with(&[REAL, NEXT], &running);

    assert!(
        matches!(&refused, Upgrade::Failed { step: "reopen", reason } if reason.contains("holds other beads")),
        "{refused:?}"
    );
    assert_eq!(bench.calls_to_the_store(NEXT), 0);
    assert_eq!(bench.beads(ACCEPTED_VERSIONS), before);
    assert_eq!(bench.beside_the_store(), ["beads"]);
}

/// Before the first Project there is no store to open, and the store of
/// the first one is made with the version that was taken into use since.
#[test]
#[ignore = "full check: needs the real bd"]
fn a_project_that_is_added_after_an_upgrade_gets_its_store_from_the_new_version() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let bench = Bench::new();
    bench.with_real_in_use();
    let mut running = bench.projects(ACCEPTED_VERSIONS);
    bench.publish_stand_in(NEXT, None);
    let done = bench.upgrade_with(&[REAL, NEXT], &running);
    assert!(done.good(), "{done:?}");
    assert_eq!(bench.calls_to_the_store(NEXT), 0);
    running.add(&project()).unwrap();
    assert!(bench.calls_to_the_store(NEXT) > 0);
}

/// What an import does is the tool's to say, and old beads come in by one.
#[test]
#[ignore = "full check: needs the real bd"]
fn a_version_that_takes_no_old_beads_is_not_taken_into_use() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let bench = Bench::new();
    bench.with_real_in_use();
    bench.publish_stand_in(NEXT, Some(Broken::Command("import")));

    let refused = bench.upgrade(&[REAL, NEXT]);

    let Upgrade::CheckFailed { failed, .. } = &refused else {
        panic!("the check fails: {refused:?}");
    };
    let [case] = &failed[..] else {
        panic!("one case fails: {failed:?}");
    };
    // The journal and the backup are checked with an old bead in the store.
    assert_eq!(case.name, SMOKE_CASES[4]);
    assert_eq!(SMOKE_CASES.len(), 8);
    let why = case.failure.as_deref().unwrap_or_default();
    assert!(why.contains("import is broken in this build"), "{why}");
}

/// The clean after old beads must take away what nobody uses and nothing
/// else. A version that reads its flags in another way is found out by a bead
/// that was closed long ago.
#[test]
#[ignore = "full check: needs the real bd"]
fn a_version_whose_clean_fails_or_deletes_old_beads_is_not_taken_into_use() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    for (broken, said) in [
        (Broken::Command("gc"), "gc is broken in this build"),
        (Broken::Forgetful, "old-3"),
    ] {
        let bench = Bench::new();
        bench.with_real_in_use();
        bench.publish_stand_in(NEXT, Some(broken));
        let refused = bench.upgrade(&[REAL, NEXT]);
        let Upgrade::CheckFailed { failed, .. } = &refused else {
            panic!("the check fails: {refused:?}");
        };
        assert_eq!(failed[0].name, SMOKE_CASES[5], "{failed:?}");
        let why = failed[0].failure.as_deref().unwrap_or_default();
        assert!(why.contains(said), "{why}");
    }
}

#[test]
#[ignore = "full check: needs the real bd"]
fn a_version_that_fails_at_a_verb_the_adapter_uses_is_not_taken_into_use() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let bench = Bench::new();
    bench.with_real_in_use();

    // The version after it cannot write a comment any more.
    bench.publish_stand_in(NEXT, Some(Broken::Command("comment")));
    let next = [REAL, NEXT];
    let refused = bench.upgrade(&next);

    let Upgrade::CheckFailed {
        version: failed_version,
        failed,
        in_use,
    } = &refused
    else {
        panic!("the check fails: {refused:?}");
    };
    assert_eq!(*failed_version, version(NEXT));
    assert_eq!(*in_use, Some(version(REAL)));
    // The case before the broken verb passed; the one with it is named,
    // with what the tool said.
    let names: Vec<&str> = failed.iter().map(|case| case.name.as_str()).collect();
    assert_eq!(names, [SMOKE_CASES[1]]);
    let why = failed[0].failure.as_deref().unwrap_or_default();
    assert!(why.contains("comment is broken in this build"), "{why}");

    // It lies on disk and is not in use, and no backup was made for a
    // change that did not happen.
    assert_eq!(bench.on_disk(), ["1.4.2", "1.4.3", "active"]);
    let release = bench.release(&next);
    let tool = ArchiveTool::new(bench.site.clone(), release.clone());
    assert_eq!(tool.installed(), Ok(Some(version(REAL))));
    assert_eq!(tool.available(), Ok(Wanted::Version(version(NEXT))));
    assert!(!bench.backups(&release).dir("0001").exists());
    // The check left nothing behind.
    let scratch = bench.state().join("tools/.scratch");
    assert_eq!(fs::read_dir(&scratch).map_or(0, Iterator::count), 0);
}

#[test]
#[ignore = "full check: needs the real bd"]
fn a_backup_is_refused_unless_it_restores_to_the_work_it_was_made_of() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let bench = Bench::new();
    bench.with_real_in_use();
    let mut store = bench.store(ACCEPTED_VERSIONS);
    task(&mut store, "Written before the backup");
    let release = bench.release(ACCEPTED_VERSIONS);
    let mut backups = bench.backups(&release);

    let taken = backups.take().unwrap();
    assert_eq!(taken, "0001");
    assert_eq!(backups.verify(&taken), Ok(()));
    // The test restore left nothing behind.
    let scratch = bench.state().join("tools/.scratch");
    let left = fs::read_dir(&scratch).map_or(0, Iterator::count);
    assert_eq!(left, 0);

    // The work moved on: the copy is no longer the work.
    task(&mut store, "Written after the backup");
    assert!(backups.verify(&taken).is_err());
    // A name that is no backup, and one that leads elsewhere.
    for no_backup in ["0009", "", "../projects", "0001/maykr"] {
        assert!(backups.verify(no_backup).is_err(), "{no_backup:?}");
    }
}

/// The whole way of a backup with a real store: made and proven on the
/// daemon's rhythm, shipped to a directory, and the Project brought back
/// from there after its store and every copy on this host are gone.
#[test]
#[ignore = "full check: needs the real bd"]
fn a_store_that_is_lost_with_the_host_comes_back_from_the_target_as_it_was() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let bench = Bench::new();
    bench.with_real_in_use();
    let mut store = bench.store(ACCEPTED_VERSIONS);
    let slayer = maykr_core::Actor::Slayer;
    let one = task(&mut store, "Written before the backup");
    let two = task(&mut store, "And a second one");
    let t = crate::support::t;
    store.add_label(&slayer, &two, "risky", t(1)).unwrap();
    store.add_dependency(&slayer, &two, &one, t(2)).unwrap();
    store.comment(&slayer, &one, None, "A word.", t(3)).unwrap();
    store.close(&slayer, &one, t(4)).unwrap();
    let beads = store.list(&BeadFilter::default()).unwrap();
    let journal = store.changes_since(ChangeSeq(0)).unwrap();
    assert!(beads.len() == 2 && journal.len() >= 6);
    drop(store);

    let mount = bench.scratch.path().join("mount");
    fs::create_dir_all(&mount).unwrap();
    fs::write(mount.join(TARGET_MARK), "").unwrap();
    let release = bench.release(ACCEPTED_VERSIONS);
    let kept = bench.state().join("backups");
    let copies = bench.backups(&release);
    let mut backups = Backups::new(&kept, Plan::default(), Box::new(copies))
        .shipping(Box::new(Inline::new(Box::new(DirShipping::new(&mount)))));
    let now = t(100);
    while backups.turn(now, &[project()]).is_some() {}
    assert_eq!(backups.untold(), []);
    let shipped = backups.record().projects[&project()].shipped.clone();
    let name = shipped.expect("it was shipped").name;

    // The host is gone, with the store and what was kept beside it.
    fs::remove_dir_all(bench.stores()).unwrap();
    fs::remove_dir_all(&kept).unwrap();

    let back = bench.scratch.path().join("back");
    let target = DirShipping::new(&mount);
    assert_eq!(
        target.held(&project()).unwrap(),
        std::slice::from_ref(&name)
    );
    target.fetch(&project(), &name, &back).unwrap();
    let tool = release.tool_in_use(&bench.site).unwrap().unwrap();
    let dir = bench.stores().join("maykr/beads");
    BdStore::restore(&tool, &dir, &project(), &back).unwrap();

    let store = bench.store(ACCEPTED_VERSIONS);
    assert_eq!(store.list(&BeadFilter::default()).unwrap(), beads);
    assert_eq!(store.changes_since(ChangeSeq(0)).unwrap(), journal);
}

/// With `MAYKR_TEST_BD_OLD` naming a real `bd` of an older version, one the
/// adapter does not accept.
#[test]
#[ignore = "full check: needs the real bd"]
fn a_real_older_version_is_neither_installed_under_another_name_nor_passes_the_check() {
    let Ok(old) = std::env::var("MAYKR_TEST_BD_OLD") else {
        return maykr_testkit::not_run(&"MAYKR_TEST_BD_OLD names no older version");
    };
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let bench = Bench::new();
    let old = PathBuf::from(old);
    let release = bench.release(ACCEPTED_VERSIONS);
    let says = Command::new(&old)
        .arg("version")
        .env_clear()
        .env("HOME", bench.scratch.path().join("home"))
        .env("BD_DISABLE_METRICS", "1")
        .output()
        .expect("the older binary runs");
    let says = release
        .read_version(&String::from_utf8_lossy(&says.stdout))
        .expect("it says its version");
    assert!(!ACCEPTED_VERSIONS.contains(&says.as_str()));
    let mut tool = ArchiveTool::new(bench.site.clone(), release);

    // Somebody put it on the release host as the version the adapter
    // wants, with a checksum that fits: the binary itself gives it away.
    bench.publish(REAL, &old);
    let refused = tool.install(&Wanted::Version(version(REAL)));
    assert!(
        matches!(&refused, Err(ToolError::Failed { reason }) if reason.contains(&says)),
        "{refused:?}"
    );
    assert_eq!(bench.on_disk(), Vec::<String>::new());

    // Under its own version it is installed, and fails the check at the
    // first case: the adapter works with no version it was not tested
    // against.
    bench.publish(&says, &old);
    tool.install(&Wanted::Version(version(&says))).unwrap();
    let report = tool.check(&version(&says)).unwrap();
    assert!(!report.passed());
    let failed = report.failures();
    assert_eq!(failed[0].name, SMOKE_CASES[0]);
    let why = failed[0].failure.as_deref().unwrap_or_default();
    assert!(why.contains("works with no other version"), "{why}");
}
