//! The steps that put a tool on a host, on stand-ins: a shell script
//! plays the tool, a directory plays the release host, a home in a
//! throwaway directory plays the user's. Nothing is fetched from a
//! network and nothing is installed on this machine.
//!
//! The two kinds of tool the daemon can install pass the contract of the
//! Tool facade here; the kind a person installs has tests of its own.

mod scratch;

use std::cell::Cell;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

use maykr_core::{
    ArenaExec, ArenaName, Call, CheckReport, ExecError, Installed, Ran, Tool, ToolError,
    ToolVersion, Wanted,
};
use maykr_daemon::Home;
use maykr_daemon::tools::{
    Arch, ArchiveSource, ArchiveTool, Download, InstallPlan, InstallerSource, InstallerTool,
    LocalExec, Os, PlacedSource, PlacedTool, Platform, Recipe, Site, fetch_call,
};
use maykr_testkit::tool_contract::ToolBench;
use maykr_testkit::{FakeArenaExec, ran, ran_failed};
use scratch::Scratch;

const GOOD: &str = "1.1.0";
const OTHER: &str = "1.2.0";
const BAD: &str = "1.3.0-broken";

fn version(text: &str) -> ToolVersion {
    text.parse().expect("a tool version")
}

fn arena(name: &str) -> ArenaName {
    name.parse().expect("an arena name")
}

fn text(path: &Path) -> String {
    path.to_str().expect("a path in text").to_owned()
}

/// The stand-in for a tool: a script that says its version and passes or
/// fails its own test.
fn script(version: &str) -> String {
    let selftest = if version == BAD {
        "echo 'it answers nothing' >&2; exit 1"
    } else {
        "exit 0"
    };
    format!(
        "#!/bin/sh\ncase \"$1\" in\n  version) echo \"tool {version}\";;\n  selftest) {selftest};;\nesac\n"
    )
}

fn write_script(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
    fs::write(path, text).expect("a script");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("mode");
}

/// What the stand-in is: where it comes from is `base`.
#[derive(Debug, Clone)]
struct StandIn {
    base: String,
    offered: Wanted,
}

impl Recipe for StandIn {
    fn binary(&self) -> &str {
        "tool"
    }

    fn version_call(&self, binary: &str) -> Call {
        Call::new(binary, &["version"])
    }

    fn read_version(&self, said: &str) -> Option<String> {
        let mut words = said.split_whitespace();
        match (words.next(), words.next()) {
            (Some("tool"), Some(version)) => Some(version.to_owned()),
            _ => None,
        }
    }

    fn check(&self, site: &Site, binary: &str, _: &ToolVersion) -> CheckReport {
        let mut report = CheckReport::new();
        let passed = match site.run(&Call::new(binary, &["selftest"])) {
            Ok(ran) if ran.ok() => Ok(()),
            Ok(ran) => Err(ran.said()),
            Err(error) => Err(error.to_string()),
        };
        report.case("it passes its own test", passed);
        report
    }
}

fn os(platform: Platform) -> &'static str {
    match platform.os {
        Os::Linux => "linux",
        Os::MacOs => "darwin",
    }
}

fn arch(platform: Platform) -> &'static str {
    match platform.arch {
        Arch::X64 => "amd64",
        Arch::Arm64 => "arm64",
    }
}

fn archive_name(version: &str, platform: Platform) -> String {
    format!("tool_{version}_{}_{}.tar.gz", os(platform), arch(platform))
}

impl ArchiveSource for StandIn {
    fn offered(&self) -> ToolVersion {
        match &self.offered {
            Wanted::Version(version) => version.clone(),
            Wanted::Newest => version(GOOD),
        }
    }

    fn archive(&self, version: &ToolVersion, platform: Platform) -> Result<Download, String> {
        let file = archive_name(version.as_str(), platform);
        Ok(Download {
            url: format!("{}/v{version}/{file}", self.base),
            file,
        })
    }

    fn checksums(&self, version: &ToolVersion) -> String {
        format!("{}/v{version}/checksums.txt", self.base)
    }
}

impl InstallerSource for StandIn {
    fn offered(&self) -> Wanted {
        self.offered.clone()
    }

    fn plan(
        &self,
        wanted: &Wanted,
        _: Platform,
        staging: &str,
        _: Option<&str>,
    ) -> Result<InstallPlan, String> {
        let script = format!("{staging}/install.sh");
        let which = match wanted {
            Wanted::Version(version) => version.to_string(),
            Wanted::Newest => "newest".to_owned(),
        };
        Ok(InstallPlan::Run(vec![
            fetch_call(&format!("{}/install.sh", self.base), &script)?,
            Call::new("/bin/sh", &[script, which]),
        ]))
    }

    fn landed(&self, home: &str) -> String {
        format!("{home}/.local/bin/tool")
    }
}

/// An Arena whose connection a test can cut.
#[derive(Debug, Clone)]
struct Cutting {
    inner: LocalExec,
    cut: Rc<Cell<bool>>,
}

impl ArenaExec for Cutting {
    fn run(&self, arena: &ArenaName, call: &Call) -> Result<Ran, ExecError> {
        if self.cut.get() {
            return Err(ExecError::Unreachable {
                arena: arena.clone(),
                reason: "the test cut the connection".to_owned(),
            });
        }
        self.inner.run(arena, call)
    }
}

/// A throwaway host: a home for the user, a place for the tool below it,
/// and a directory that plays the release host.
struct Host {
    scratch: Scratch,
    site: Site,
    cut: Rc<Cell<bool>>,
}

impl Host {
    fn new(what: &str) -> Self {
        let scratch = Scratch::new(what);
        let cut = Rc::new(Cell::new(false));
        let exec = Cutting {
            inner: LocalExec::new(arena("ganymede"), scratch.path().join("home")),
            cut: cut.clone(),
        };
        let root = text(&scratch.path().join("home/tools/stand-in"));
        let site = Site::new(Rc::new(exec), arena("ganymede"), &root).expect("a site");
        Self { scratch, site, cut }
    }

    fn root(&self) -> PathBuf {
        PathBuf::from(self.site.root())
    }

    fn releases(&self) -> PathBuf {
        self.scratch.path().join("releases")
    }

    fn base(&self) -> String {
        format!("file://{}", text(&self.releases()))
    }

    /// Puts the archive of a version on the release host, with the file
    /// of its checksums. `says` is the version the binary in it reports.
    fn release(&self, version: &str, says: &str) -> PathBuf {
        let platform = self.site.platform().expect("this host has a platform");
        let dir = self.releases().join(format!("v{version}"));
        let build = self.scratch.path().join(format!("build-{version}"));
        write_script(&build.join("tool"), &script(says));
        // Something else in the archive, which must not be unpacked.
        fs::write(build.join("README"), "not the tool").expect("a file");
        fs::create_dir_all(&dir).expect("a directory");
        let file = archive_name(version, platform);
        let archive = dir.join(&file);
        let packed = Command::new("/usr/bin/tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(&build)
            .args(["tool", "README"])
            .status()
            .expect("tar");
        assert!(packed.success());
        let sum = self.site.sha256(&text(&archive)).expect("a checksum");
        let listed = format!("{}  other-file.tar.gz\n{sum}  {file}\n", "0".repeat(64));
        fs::write(dir.join("checksums.txt"), listed).expect("checksums");
        archive
    }

    /// Puts every version of the contract's bench on the release host.
    fn stock(&self) {
        for version in [GOOD, OTHER, BAD] {
            self.release(version, version);
        }
    }

    /// Puts the maker's installer on the release host: it copies the
    /// version asked for into the user's home, replacing what was there.
    fn installer(&self) {
        let bin = self.releases().join("bin");
        for version in [GOOD, OTHER, BAD] {
            write_script(&bin.join(format!("tool-{version}")), &script(version));
        }
        let installer = format!(
            "set -eu\nwant=$1\n[ \"$want\" = newest ] && want={OTHER}\nmkdir -p \"$HOME/.local/bin\"\ncp '{}'/tool-\"$want\" \"$HOME/.local/bin/tool\"\n",
            text(&bin)
        );
        fs::write(self.releases().join("install.sh"), installer).expect("the installer");
    }

    fn source(&self, offered: Wanted) -> StandIn {
        StandIn {
            base: self.base(),
            offered,
        }
    }

    fn archive_tool(&self) -> ArchiveTool<StandIn> {
        ArchiveTool::new(
            self.site.clone(),
            self.source(Wanted::Version(version(GOOD))),
        )
    }

    fn read(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.root().join(name)).ok()
    }

    /// What lies in the tool's directory, by name, sorted.
    fn listing(&self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(self.root()) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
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
}

struct Bench<T> {
    host: Host,
    tool: T,
}

impl<T: Tool> ToolBench for Bench<T> {
    fn tool(&mut self) -> &mut dyn Tool {
        &mut self.tool
    }

    fn good(&self) -> ToolVersion {
        version(GOOD)
    }

    fn other(&self) -> ToolVersion {
        version(OTHER)
    }

    fn bad(&self) -> ToolVersion {
        version(BAD)
    }

    fn missing(&self) -> ToolVersion {
        version("9.9.9")
    }

    fn cut_off(&mut self) {
        self.host.cut.set(true);
    }
}

fn archive_bench() -> Bench<ArchiveTool<StandIn>> {
    let host = Host::new("arch");
    host.stock();
    let tool = host.archive_tool();
    Bench { host, tool }
}

fn installer_bench() -> Bench<InstallerTool<StandIn>> {
    let host = Host::new("inst");
    host.installer();
    let tool = InstallerTool::new(host.site.clone(), host.source(Wanted::Newest));
    Bench { host, tool }
}

mod an_archive_from_a_release_host {
    maykr_testkit::tool_contract!(|| Box::new(super::archive_bench()));
}

mod the_makers_own_installer {
    maykr_testkit::tool_contract!(|| Box::new(super::installer_bench()));
}

// What lies on disk.

#[test]
fn every_version_has_a_directory_and_two_files_name_the_one_in_use_and_the_one_before() {
    let Bench { host, mut tool } = archive_bench();
    for wanted in [GOOD, OTHER] {
        tool.install(&Wanted::Version(version(wanted))).unwrap();
        tool.activate(&version(wanted)).unwrap();
    }

    assert_eq!(host.listing(), ["1.1.0", "1.2.0", "active", "before"]);
    assert_eq!(host.read("active").as_deref(), Some("1.2.0\n"));
    assert_eq!(host.read("before").as_deref(), Some("1.1.0\n"));
    // Only the tool was taken out of the archive.
    let unpacked: Vec<_> = fs::read_dir(host.root().join(GOOD))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(unpacked, ["tool"]);
    // The place is the one the daemon's home names for its tools.
    let home = Home::from_env(|name| (name == "HOME").then(|| "/home/maykrd".to_owned())).unwrap();
    assert_eq!(
        home.tools(),
        Path::new("/home/maykrd/.local/state/maykr/tools")
    );
}

#[test]
fn a_place_for_a_tool_is_an_absolute_path() {
    let exec = Rc::new(FakeArenaExec::new());
    for root in [
        "tools/mux",
        "",
        "~/tools/mux",
        "/tools/mux/",
        "/tools\n/mux",
    ] {
        assert!(
            Site::new(exec.clone(), arena("triton"), root).is_err(),
            "{root:?}"
        );
    }
    assert!(Site::new(exec, arena("triton"), "/home/builder/tools/mux").is_ok());
}

// The checksum.

#[test]
fn an_archive_whose_checksum_is_not_the_one_published_is_not_unpacked() {
    let Bench { host, mut tool } = archive_bench();
    // Somebody changed the archive after the checksums were written.
    let archive = host.release(GOOD, GOOD);
    let mut bytes = fs::read(&archive).unwrap();
    bytes.extend_from_slice(b"more");
    fs::write(&archive, bytes).unwrap();
    // host.release wrote the checksum of the unchanged archive.

    let refused = tool.install(&Wanted::Version(version(GOOD)));

    let Err(ToolError::Failed { reason }) = &refused else {
        panic!("the checksum differs: {refused:?}");
    };
    assert!(reason.contains("checksum"), "{reason}");
    assert!(reason.contains("nothing of it was unpacked"), "{reason}");
    // Nothing is left: no version, no staging directory.
    assert_eq!(host.listing(), Vec::<String>::new());
    assert_eq!(tool.installed(), Ok(None));
}

#[test]
fn an_archive_that_is_not_listed_among_the_checksums_is_not_unpacked() {
    let Bench { host, mut tool } = archive_bench();
    let listed = format!("{}  some-other-file.tar.gz\n", "0".repeat(64));
    fs::write(host.releases().join("v1.1.0/checksums.txt"), listed).unwrap();

    let refused = tool.install(&Wanted::Version(version(GOOD)));

    assert!(
        matches!(&refused, Err(ToolError::Failed { reason }) if reason.contains("no checksum is listed")),
        "{refused:?}"
    );
    assert_eq!(host.listing(), Vec::<String>::new());
}

#[test]
fn an_archive_without_its_checksums_is_not_unpacked() {
    let Bench { host, mut tool } = archive_bench();
    fs::remove_file(host.releases().join("v1.1.0/checksums.txt")).unwrap();

    let refused = tool.install(&Wanted::Version(version(GOOD)));

    assert!(
        matches!(refused, Err(ToolError::Failed { .. })),
        "{refused:?}"
    );
    assert_eq!(host.listing(), Vec::<String>::new());
}

#[test]
fn an_archive_whose_binary_says_another_version_does_not_become_that_version() {
    let Bench { host, mut tool } = archive_bench();
    // The archive of 1.1.0 holds a binary that says 1.0.9; its checksum
    // is right.
    host.release(GOOD, "1.0.9");

    let refused = tool.install(&Wanted::Version(version(GOOD)));

    assert!(
        matches!(&refused, Err(ToolError::Failed { reason }) if reason.contains("1.0.9")),
        "{refused:?}"
    );
    assert_eq!(host.listing(), Vec::<String>::new());
}

#[test]
fn a_tool_that_comes_by_version_has_no_newest() {
    let Bench { mut tool, .. } = archive_bench();
    assert!(matches!(
        tool.install(&Wanted::Newest),
        Err(ToolError::Failed { .. })
    ));
}

// What was changed past the daemon.

#[test]
fn a_binary_that_was_swapped_under_the_version_in_use_is_found_out() {
    let Bench { host, mut tool } = archive_bench();
    tool.install(&Wanted::Version(version(GOOD))).unwrap();
    tool.activate(&version(GOOD)).unwrap();

    write_script(&host.root().join(GOOD).join("tool"), &script("6.6.6"));

    assert_eq!(
        tool.installed(),
        Err(ToolError::Drifted {
            expected: version(GOOD),
            found: "6.6.6".to_owned(),
        })
    );
    // And its check says so first, and asks it nothing else.
    let report = tool.check(&version(GOOD)).expect("a report");
    assert!(!report.passed());
    assert_eq!(report.cases.len(), 1);

    fs::remove_dir_all(host.root().join(GOOD)).unwrap();
    assert_eq!(
        tool.installed(),
        Err(ToolError::Drifted {
            expected: version(GOOD),
            found: "nothing".to_owned(),
        })
    );
}

// The maker's installer.

#[test]
fn what_the_installer_left_is_copied_so_the_next_run_cannot_take_it_away() {
    let Bench { host, mut tool } = installer_bench();
    tool.install(&Wanted::Version(version(GOOD))).unwrap();
    tool.activate(&version(GOOD)).unwrap();

    // The installer replaces what it left the first time.
    let newest = tool.install(&Wanted::Newest);

    assert_eq!(newest, Ok(Installed::New(version(OTHER))));
    assert_eq!(tool.installed(), Ok(Some(version(GOOD))));
    assert!(tool.check(&version(GOOD)).unwrap().passed());
    let landed = host.scratch.path().join("home/.local/bin/tool");
    let said = Command::new(landed).arg("version").output().unwrap();
    assert_eq!(String::from_utf8_lossy(&said.stdout), "tool 1.2.0\n");
    assert_eq!(host.listing(), ["1.1.0", "1.2.0", "active"]);
}

#[test]
fn every_command_of_the_makers_installer_is_a_piece_of_its_own() {
    let mut bench = installer_bench();
    let wanted = Wanted::Version(bench.good());
    let mut pieces = 0;

    let done = loop {
        pieces += 1;
        if let Some(done) = bench.tool.install_piece(&wanted).expect("a piece") {
            break done;
        }
        assert!(!bench.host.listing().contains(&GOOD.to_owned()));
    };

    assert_eq!(done, Installed::New(bench.good()));
    // Making ready, fetching the installer, running it, taking what it left.
    assert_eq!(pieces, 4);
    assert_eq!(bench.host.listing(), [GOOD]);
    let again = bench.tool.install_piece(&wanted);
    assert_eq!(again, Ok(Some(Installed::AlreadyThere(bench.good()))));
}

#[test]
fn an_installer_that_breaks_off_leaves_nothing_and_the_next_try_begins_anew() {
    let mut bench = installer_bench();
    let wanted = Wanted::Version(bench.good());
    assert_eq!(bench.tool.install_piece(&wanted), Ok(None));
    assert_eq!(bench.tool.install_piece(&wanted), Ok(None));
    fs::write(bench.host.releases().join("install.sh"), "exit 7\n").expect("the installer");
    let staged = bench.host.root().join(".staging-installer/install.sh");
    fs::write(staged, "exit 7\n").expect("the installer");

    let broke = bench.tool.install_piece(&wanted);

    assert!(broke.is_err(), "{broke:?}");
    assert_eq!(bench.host.listing(), [] as [&str; 0]);
    bench.host.installer();
    let done = bench.tool.install(&wanted);
    assert_eq!(done, Ok(Installed::New(bench.good())));
}

#[test]
fn an_installer_that_left_another_version_than_asked_for_has_failed() {
    let host = Host::new("inst");
    host.installer();
    // An installer that knows only the newest.
    let always = format!(
        "mkdir -p \"$HOME/.local/bin\"\ncp '{}'/bin/tool-{OTHER} \"$HOME/.local/bin/tool\"\n",
        text(&host.releases())
    );
    fs::write(host.releases().join("install.sh"), always).unwrap();
    let mut tool = InstallerTool::new(host.site.clone(), host.source(Wanted::Newest));

    let refused = tool.install(&Wanted::Version(version(GOOD)));

    assert!(
        matches!(&refused, Err(ToolError::Failed { reason }) if reason.contains("1.2.0")),
        "{refused:?}"
    );
    assert_eq!(host.listing(), Vec::<String>::new());
}

// A tool a person installs.

/// The stand-in as an app a person puts into a directory.
#[derive(Debug, Clone)]
struct App {
    recipe: StandIn,
    dir: String,
}

impl Recipe for App {
    fn binary(&self) -> &str {
        self.recipe.binary()
    }
    fn version_call(&self, binary: &str) -> Call {
        self.recipe.version_call(binary)
    }
    fn read_version(&self, said: &str) -> Option<String> {
        self.recipe.read_version(said)
    }
    fn check(&self, site: &Site, binary: &str, version: &ToolVersion) -> CheckReport {
        self.recipe.check(site, binary, version)
    }
}

impl PlacedSource for App {
    fn locate(&self) -> Call {
        let find = r#"if [ -d "$1" ]; then find "$1" -type f -name tool | head -n 1; fi"#;
        Call::sh(find, &[&self.dir])
    }

    fn human(&self, wanted: &Wanted) -> String {
        format!("Install {wanted} of the app into {}.", self.dir)
    }
}

/// A host, the place a person puts the app, and the tool over it.
fn placed() -> (Host, PathBuf, PlacedTool<App>) {
    let host = Host::new("app");
    let app = host.scratch.path().join("Applications/Stand In.app");
    let source = App {
        recipe: host.source(Wanted::Newest),
        dir: text(&app),
    };
    let tool = PlacedTool::new(host.site.clone(), source);
    (host, app.join("Contents/Helpers/tool"), tool)
}

#[test]
fn a_tool_a_person_installs_is_never_installed_by_the_daemon() {
    let (host, binary, mut tool) = placed();

    // Nothing is there.
    assert_eq!(tool.installed(), Ok(None));
    assert_eq!(tool.available(), Ok(Wanted::Newest));
    let Ok(Installed::NotPossible { human }) = tool.install(&Wanted::Newest) else {
        panic!("the daemon cannot install it");
    };
    assert!(human.contains("Stand In.app"), "{human}");
    assert_eq!(
        tool.check(&version(GOOD)),
        Err(ToolError::NotInstalled {
            version: version(GOOD)
        })
    );
    assert!(!binary.exists());
    assert_eq!(host.listing(), Vec::<String>::new());
}

#[test]
fn what_a_person_installed_is_found_checked_and_recorded() {
    let (host, binary, mut tool) = placed();
    write_script(&binary, &script(GOOD));

    assert_eq!(tool.available(), Ok(Wanted::Version(version(GOOD))));
    assert_eq!(
        tool.install(&Wanted::Version(version(GOOD))),
        Ok(Installed::AlreadyThere(version(GOOD)))
    );
    // Another version than the one there: a person must.
    assert!(matches!(
        tool.install(&Wanted::Version(version(OTHER))),
        Ok(Installed::NotPossible { .. })
    ));
    // Found is not in use: nothing was checked yet.
    assert_eq!(tool.installed(), Ok(None));
    assert!(tool.check(&version(GOOD)).unwrap().passed());

    assert_eq!(tool.activate(&version(GOOD)), Ok(()));

    assert_eq!(tool.installed(), Ok(Some(version(GOOD))));
    // Only the record lies in the daemon's place; the app stays where it is.
    assert_eq!(host.listing(), ["active"]);
    assert_eq!(
        tool.activate(&version(OTHER)),
        Err(ToolError::NotInstalled {
            version: version(OTHER)
        })
    );
}

#[test]
fn an_app_that_changed_itself_is_not_the_version_that_was_taken_into_use() {
    let (host, binary, mut tool) = placed();
    write_script(&binary, &script(GOOD));
    tool.activate(&version(GOOD)).unwrap();

    // The app updates itself.
    write_script(&binary, &script(BAD));

    assert_eq!(
        tool.installed(),
        Err(ToolError::Drifted {
            expected: version(GOOD),
            found: BAD.to_owned(),
        })
    );
    // What is there now can be checked, and fails.
    assert_eq!(tool.available(), Ok(Wanted::Version(version(BAD))));
    assert!(!tool.check(&version(BAD)).unwrap().passed());
    // There is no version before on disk to go back to.
    assert_eq!(tool.rollback(), Err(ToolError::NoPrevious));

    // A good one is put there and taken into use: the record moves on.
    write_script(&binary, &script(OTHER));
    tool.activate(&version(OTHER)).unwrap();
    assert_eq!(tool.installed(), Ok(Some(version(OTHER))));
    assert_eq!(host.read("before").as_deref(), Some("1.1.0\n"));

    fs::remove_file(&binary).unwrap();
    assert_eq!(
        tool.installed(),
        Err(ToolError::Drifted {
            expected: version(OTHER),
            found: "nothing".to_owned(),
        })
    );
}

// A command on this host.

#[test]
fn a_command_on_this_host_is_given_an_environment_built_from_nothing() {
    assert!(std::env::var_os("PATH").is_some());
    let scratch = Scratch::new("exec");
    let home = scratch.path().join("home");
    let exec = LocalExec::new(arena("ganymede"), &home);

    let call = Call::new("/usr/bin/env", &[] as &[&str]).env("TOOL_METRICS", "off");
    let ran = exec.run(&arena("ganymede"), &call).expect("it runs");

    let mut given: Vec<&str> = ran.stdout.lines().collect();
    given.sort_unstable();
    assert_eq!(
        given,
        [
            format!("HOME={}", home.display()),
            "PATH=/usr/bin:/bin".to_owned(),
            "TOOL_METRICS=off".to_owned(),
        ]
    );
}

#[test]
fn a_command_on_this_host_gives_its_exit_code_its_output_and_takes_its_input() {
    let scratch = Scratch::new("exec");
    let exec = LocalExec::new(arena("ganymede"), scratch.path().join("home"));
    let here = arena("ganymede");

    let call = Call::sh("cat; echo \"to $1\" >&2; exit 7", &["the error stream"]).stdin("typed");
    let ran = exec.run(&here, &call).expect("it runs");
    assert_eq!(ran.code, Some(7));
    assert_eq!(ran.stdout, "typed");
    assert_eq!(ran.stderr, "to the error stream\n");

    // A program that is not there is an answer, as a shell would give it.
    let missing = exec.run(&here, &Call::new("/nowhere/tool", &[] as &[&str]));
    assert_eq!(missing.expect("the host was reached").code, Some(127));
    // Another Arena is not this host; a command that does not come back
    // is given up on.
    let elsewhere = exec.run(
        &arena("triton"),
        &Call::new("/usr/bin/true", &[] as &[&str]),
    );
    assert!(matches!(elsewhere, Err(ExecError::Unreachable { .. })));
    let hasty = exec.with_patience(Duration::from_millis(100));
    let hangs = hasty.run(&here, &Call::new("/bin/sleep", &["30"]));
    assert!(
        matches!(&hangs, Err(ExecError::Unreachable { reason, .. }) if reason.contains("no answer")),
        "{hangs:?}"
    );
}

// On another host: the commands, and no connection.

/// The text of the script of a call to the shell; nothing for another
/// program.
fn script_of(call: &Call) -> &str {
    if call.program == "/bin/sh" {
        call.args.get(1).map_or("", String::as_str)
    } else {
        ""
    }
}

/// Answers the steps of an install as a Linux host on ARM would.
fn linux_arm(_: &ArenaName, call: &Call) -> Ran {
    let script = script_of(call);
    let arg = |n: usize| call.args.get(2 + n).map_or("", String::as_str);
    if call.program == "curl" {
        return ran("");
    }
    if call.program.ends_with("/tool") {
        return ran("tool 1.1.0\n");
    }
    if script.starts_with("uname") {
        return ran("Linux\naarch64\n");
    }
    if script.starts_with("test -d") {
        return ran_failed(1, "");
    }
    if script.starts_with("cat") && arg(1).ends_with("/checksums") {
        return ran(&format!(
            "{}  tool_1.1.0_linux_arm64.tar.gz\n",
            "ab".repeat(32)
        ));
    }
    if script.contains("sha256sum") {
        return ran(&format!("{}  {}\n", "ab".repeat(32), arg(1)));
    }
    ran("")
}

#[test]
fn on_another_arena_every_step_is_a_command_for_that_arena() {
    let exec = FakeArenaExec::new();
    exec.answering(linux_arm);
    let root = "/home/builder/.local/share/maykr/tools/stand-in";
    let site = Site::new(Rc::new(exec.clone()), arena("triton"), root).unwrap();
    let source = StandIn {
        base: "https://releases.example/stand-in".to_owned(),
        offered: Wanted::Version(version(GOOD)),
    };
    let mut tool = ArchiveTool::new(site, source);

    let installed = tool.install(&Wanted::Version(version(GOOD)));

    assert_eq!(installed, Ok(Installed::New(version(GOOD))));
    let calls = exec.calls();
    assert!(calls.iter().all(|(at, _)| *at == arena("triton")));
    // What was fetched is the archive for that host, not for this one.
    let fetched: Vec<&str> = calls
        .iter()
        .filter(|(_, call)| call.program == "curl")
        .map(|(_, call)| call.args.last().map_or("", String::as_str))
        .collect();
    assert_eq!(
        fetched,
        [
            "https://releases.example/stand-in/v1.1.0/tool_1.1.0_linux_arm64.tar.gz",
            "https://releases.example/stand-in/v1.1.0/checksums.txt",
        ]
    );
    // Every path is one in the place of the tool on that Arena, and goes
    // in as an argument: no text of a script holds one.
    let staging = format!("{root}/.staging-1.1.0");
    for (_, call) in &calls {
        if call.program == "/bin/sh" {
            assert!(!script_of(call).contains("/home/builder"), "{call:?}");
        }
    }
    let moved = calls
        .iter()
        .find(|(_, call)| script_of(call).contains("mv \"$1\" \"$2\""));
    let moved = &moved.expect("the version is moved to its place").1;
    assert_eq!(
        moved.args[3..],
        [format!("{staging}/out"), format!("{root}/1.1.0")]
    );
    let asked = calls
        .iter()
        .find(|(_, call)| call.program.ends_with("/tool"));
    assert_eq!(
        asked.expect("the binary is asked").1.program,
        format!("{staging}/out/tool")
    );

    // Taking it into use is one command there too.
    let before = exec.calls().len();
    exec.answering(|_, _| ran(""));
    tool.activate(&version(GOOD)).unwrap();
    let switch = &exec.calls()[before].1;
    assert_eq!(switch.args[3..], [root, "1.1.0", "dir"]);
}

#[test]
fn an_arena_that_cannot_be_reached_is_a_tool_that_cannot_be_asked() {
    let exec = FakeArenaExec::new();
    exec.make_unreachable(&arena("triton"));
    let site = Site::new(
        Rc::new(exec.clone()),
        arena("triton"),
        "/home/builder/tools/x",
    )
    .unwrap();
    let source = StandIn {
        base: "https://releases.example/stand-in".to_owned(),
        offered: Wanted::Version(version(GOOD)),
    };
    let mut tool = ArchiveTool::new(site, source);

    assert!(matches!(
        tool.installed(),
        Err(ToolError::Unavailable { .. })
    ));
    assert!(matches!(
        tool.install(&Wanted::Version(version(GOOD))),
        Err(ToolError::Unavailable { .. })
    ));
    assert_eq!(exec.calls().len(), 0);
}

#[test]
fn a_checksum_that_differs_on_another_arena_stops_before_anything_is_unpacked() {
    let exec = FakeArenaExec::new();
    exec.answering(|at, call| {
        if script_of(call).contains("sha256sum") {
            return ran(&format!("{}  x\n", "cd".repeat(32)));
        }
        linux_arm(at, call)
    });
    let site = Site::new(
        Rc::new(exec.clone()),
        arena("triton"),
        "/home/builder/tools/x",
    )
    .unwrap();
    let source = StandIn {
        base: "https://releases.example/stand-in".to_owned(),
        offered: Wanted::Version(version(GOOD)),
    };
    let mut tool = ArchiveTool::new(site, source);

    let refused = tool.install(&Wanted::Version(version(GOOD)));

    assert!(
        matches!(&refused, Err(ToolError::Failed { reason }) if reason.contains("checksum")),
        "{refused:?}"
    );
    let calls = exec.calls();
    assert!(
        !calls
            .iter()
            .any(|(_, call)| script_of(call).contains("tar -xzf"))
    );
    assert!(
        !calls
            .iter()
            .any(|(_, call)| script_of(call).contains("mv \"$1\" \"$2\""))
    );
    // The staging directory is removed.
    let last = &calls.last().expect("a last call").1;
    assert!(script_of(last).starts_with("rm -rf"), "{last:?}");
}
