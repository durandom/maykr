//! Installing `rex` and checking it, without a network and without an
//! install on this machine.
//!
//! - The Linux way runs a stand-in for the makers' install script, from a
//!   directory that plays their host, in a home in a throwaway directory.
//! - The macOS way finds a stand-in inside a directory that plays the app.
//! - Which of the two a host is, it is asked: here the answer is given by
//!   the test, so both ways run on whatever machine runs the tests.
//! - The check itself runs against the `rex` of this machine, started as a
//!   server of the test's own in a throwaway directory.
//!   `MAYKR_TEST_REX=skip` leaves that one out.
//!
//! The real install script and the real app were never run or opened by
//! these tests.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use maykr_core::{
    ArenaExec, ArenaName, Call, ExecError, Installed, Ran, Tool, ToolError, ToolName, ToolVersion,
    Wanted,
};
use maykr_daemon::tools::{LocalExec, Site};
use maykr_engine::{ManagedTool, Running, Sessions, Tools, Upgrade};
use maykr_mux_rex::{COMES_UP, RexRelease, RexTool, SMOKE_CASES, TOOL_NAME, smoke};
use maykr_testkit::{FakeArenaExec, ran, ran_failed};

fn version(text: &str) -> ToolVersion {
    text.parse().expect("a tool version")
}

fn arena(name: &str) -> ArenaName {
    name.parse().expect("an arena name")
}

fn name() -> ToolName {
    TOOL_NAME.parse().expect("a tool name")
}

fn text(path: &Path) -> String {
    path.to_str().expect("a path in text").to_owned()
}

/// A directory that goes when it is dropped. Its path is short: the
/// socket of a server lies below it.
struct Scratch(PathBuf);

impl Scratch {
    fn new(what: &str) -> Self {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("vm-{what}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("a scratch directory");
        Self(dir.canonicalize().expect("the scratch directory"))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// No session runs.
struct Quiet;

impl Sessions for Quiet {
    fn running(&self) -> Result<Vec<Running>, String> {
        Ok(Vec::new())
    }
}

/// This host, answering the question what it is as the test says.
struct As {
    inner: LocalExec,
    system: &'static str,
    machine: &'static str,
}

impl ArenaExec for As {
    fn run(&self, arena: &ArenaName, call: &Call) -> Result<Ran, ExecError> {
        if call.program == "/bin/sh" && call.args.get(1).is_some_and(|s| s.starts_with("uname")) {
            return Ok(ran(&format!("{}\n{}\n", self.system, self.machine)));
        }
        self.inner.run(arena, call)
    }
}

/// A script that says it is `rex` of a version, and is nothing else.
fn stand_in(says: &str) -> String {
    format!(
        "#!/bin/sh\nif [ \"$1\" = version ]; then echo 'rex {says}'; echo 'commit: none'; exit 0; fi\necho 'Error: a stand-in' >&2\nexit 1\n"
    )
}

fn write_script(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
    fs::write(path, text).expect("a script");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("mode");
}

/// A throwaway host that says it is `system`.
struct Host {
    scratch: Scratch,
    site: Site,
}

impl Host {
    fn new(what: &str, system: &'static str, machine: &'static str) -> Self {
        let scratch = Scratch::new(what);
        let exec = As {
            inner: LocalExec::new(arena("triton"), scratch.path().join("home")),
            system,
            machine,
        };
        let root = text(&scratch.path().join("home/.local/share/maykr/tools/rex"));
        let site = Site::new(Rc::new(exec), arena("triton"), &root).expect("a site");
        Self { scratch, site }
    }

    fn home(&self) -> PathBuf {
        self.scratch.path().join("home")
    }

    /// Puts a stand-in for the makers' script where a mirror would have
    /// it: it installs a stand-in of the version given into the user's
    /// `~/.local/bin`, and writes down how it was called.
    fn script_installing(&self, says: &str) -> String {
        let mirror = self.scratch.path().join("mirror");
        write_script(&mirror.join(format!("rex-{says}")), &stand_in(says));
        let script = format!(
            "set -eu\nprintf '%s\\n' \"$*\" >> \"$HOME/installer-args\"\nmkdir -p \"$HOME/.local/bin\"\ncp '{}/rex-{says}' \"$HOME/.local/bin/rex\"\n",
            text(&mirror)
        );
        fs::write(mirror.join("install.sh"), script).expect("the script");
        format!("file://{}/install.sh", text(&mirror))
    }

    fn on_disk(&self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(self.site.root()) else {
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

    fn manager(&self, release: &RexRelease) -> Tools {
        Tools::new().with(ManagedTool {
            name: name(),
            arena: arena("triton"),
            tool: Box::new(RexTool::new(self.site.clone(), release.clone())),
            backup: None,
        })
    }

    fn upgrade(&self, release: &RexRelease) -> Upgrade {
        let mut tools = self.manager(release);
        let mut done = tools
            .upgrade(&name(), None, &Quiet)
            .expect("the tool is managed");
        done.remove(0).outcome
    }
}

// Linux: the makers' script.

#[test]
fn on_linux_the_script_installs_for_the_user_and_each_version_gets_a_directory_of_its_own() {
    let host = Host::new("linux", "Linux", "x86_64");
    let release = RexRelease::new().from_mirror(&host.script_installing("1.0.1"));

    let first = host.upgrade(&release);

    assert_eq!(
        first,
        Upgrade::Upgraded {
            from: None,
            to: version("1.0.1"),
            backup: None,
        }
    );
    // The script was run for the user alone, on the stable channel.
    let args = fs::read_to_string(host.home().join("installer-args")).unwrap();
    assert_eq!(args, "--user --channel stable\n");
    assert_eq!(host.on_disk(), ["1.0.1", "active"]);
    // What the mux is to run is the copy in the directory of the version,
    // not what the script may replace the next time.
    let tool = RexTool::new(host.site.clone(), release.clone());
    let program = tool.program().unwrap().expect("a version in use");
    assert_eq!(program, format!("{}/1.0.1/rex", host.site.root()));

    // The makers publish the next version: the script brings it.
    let release = RexRelease::new().from_mirror(&host.script_installing("1.0.2"));
    let second = host.upgrade(&release);

    assert_eq!(
        second,
        Upgrade::Upgraded {
            from: Some(version("1.0.1")),
            to: version("1.0.2"),
            backup: None,
        }
    );
    assert_eq!(host.on_disk(), ["1.0.1", "1.0.2", "active", "before"]);
    // The version before is still what it was, and can be gone back to.
    let old = format!("{}/1.0.1/rex", host.site.root());
    assert_eq!(host.site.says(&release, &old), Ok(Some("1.0.1".to_owned())));
    let mut tool = RexTool::new(host.site.clone(), release);
    assert_eq!(tool.rollback(), Ok(version("1.0.1")));
    assert_eq!(tool.installed(), Ok(Some(version("1.0.1"))));
}

#[test]
fn a_binary_that_cannot_run_a_server_fails_the_check_and_is_not_taken_into_use() {
    let host = Host::new("linux", "Linux", "aarch64");
    // On the daemon's own host the check starts a server from the binary.
    // The stand-in says its version and can do nothing else.
    let release = RexRelease::new()
        .from_mirror(&host.script_installing("1.0.1"))
        .with_local_check(host.scratch.path().join("c"))
        .with_patience(Duration::from_millis(600));

    let refused = host.upgrade(&release);

    let Upgrade::CheckFailed {
        version: failed_version,
        failed,
        in_use,
    } = &refused
    else {
        panic!("the check fails: {refused:?}");
    };
    assert_eq!(*failed_version, version("1.0.1"));
    assert_eq!(*in_use, None);
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].name, SMOKE_CASES[0]);
    // On disk, and not in use.
    assert_eq!(host.on_disk(), ["1.0.1"]);
    let tool = RexTool::new(host.site.clone(), release);
    assert_eq!(tool.installed(), Ok(None));
    assert_eq!(tool.program(), Ok(None));
    // The check left nothing behind.
    let left = fs::read_dir(host.scratch.path().join("c")).map_or(0, Iterator::count);
    assert_eq!(left, 0);
}

// macOS: the app a person installs.

#[test]
fn on_macos_the_daemon_installs_nothing_and_says_what_a_person_must_do() {
    let host = Host::new("mac", "Darwin", "arm64");
    let app = host.scratch.path().join("Applications/Rex.app");
    let release = RexRelease::new()
        .from_mirror(&host.script_installing("1.0.1"))
        .with_app(&text(&app));

    let outcome = host.upgrade(&release);

    let Upgrade::NeedsHuman { human } = &outcome else {
        panic!("a person must install the app: {outcome:?}");
    };
    assert!(human.contains("Rex.app"), "{human}");
    // The script was not fetched and not run, and nothing was written.
    assert!(!host.home().join("installer-args").exists());
    assert!(!host.home().join(".local/bin").exists());
    assert_eq!(host.on_disk(), Vec::<String>::new());
}

#[test]
fn on_macos_the_binary_inside_the_app_is_found_checked_and_recorded() {
    let host = Host::new("mac", "Darwin", "arm64");
    let app = host.scratch.path().join("Applications/Rex.app");
    // Where it lies inside the app has a space in it.
    let inside = app.join("Contents/Helpers/Rex Server.rex/Contents/MacOS/rex");
    write_script(&inside, &stand_in("1.0.1"));
    // A file of the same name that is no program is not the tool.
    fs::create_dir_all(app.join("Contents/Resources")).unwrap();
    fs::write(app.join("Contents/Resources/rex"), "an icon").unwrap();
    let release = RexRelease::new().with_app(&text(&app));
    let mut tool = RexTool::new(host.site.clone(), release.clone());

    assert_eq!(tool.installed(), Ok(None));
    assert_eq!(tool.available(), Ok(Wanted::Version(version("1.0.1"))));
    assert!(matches!(
        tool.install(&Wanted::Version(version("1.0.2"))),
        Ok(Installed::NotPossible { .. })
    ));

    let outcome = host.upgrade(&release);

    assert_eq!(
        outcome,
        Upgrade::Upgraded {
            from: None,
            to: version("1.0.1"),
            backup: None,
        }
    );
    // Only the record is the daemon's; the app stays where the person put it.
    assert_eq!(host.on_disk(), ["active"]);
    assert_eq!(tool.program(), Ok(Some(text(&inside))));

    // The app updates itself: what is there is no longer what was checked.
    write_script(&inside, &stand_in("1.0.2"));
    assert_eq!(
        tool.installed(),
        Err(ToolError::Drifted {
            expected: version("1.0.1"),
            found: "1.0.2".to_owned(),
        })
    );
    assert!(tool.program().is_err());
    assert_eq!(tool.rollback(), Err(ToolError::NoPrevious));
}

// Another host: the commands, and no connection.

/// Answers as a Linux host would on which the script leaves `rex 1.0.1`.
fn linux_host(_: &ArenaName, call: &Call) -> Ran {
    if call.program.ends_with("/rex") {
        return ran("rex 1.0.1\ncommit: none\n");
    }
    if call.program != "/bin/sh" || !call.args[0].starts_with("-c") {
        return ran("");
    }
    let script = call.args[1].as_str();
    if script.starts_with("uname") {
        return ran("Linux\naarch64\n");
    }
    if script.starts_with("printf") {
        return ran("/home/builder\n");
    }
    if script.starts_with("test -d") {
        return ran_failed(1, "");
    }
    ran("")
}

#[test]
fn on_another_arena_the_install_is_a_row_of_commands_for_that_arena() {
    let exec = FakeArenaExec::new();
    exec.answering(linux_host);
    let root = "/home/builder/.local/share/maykr/tools/rex";
    let site = Site::new(Rc::new(exec.clone()), arena("triton"), root).unwrap();
    let mut tool = RexTool::new(site, RexRelease::new());

    let installed = tool.install(&Wanted::Newest);

    assert_eq!(installed, Ok(Installed::New(version("1.0.1"))));
    let calls = exec.calls();
    assert!(calls.iter().all(|(at, _)| *at == arena("triton")));
    let staging = format!("{root}/.staging-installer");
    // The script is fetched into the staging directory, then run from there.
    let fetch = calls.iter().find(|(_, call)| call.program == "curl");
    let fetch = &fetch.expect("the script is fetched").1;
    assert_eq!(
        fetch.args[fetch.args.len() - 4..],
        [
            "--output",
            &format!("{staging}/install.sh"),
            "--",
            "https://pkgs.superlogical.com/rex/install.sh"
        ]
    );
    let script = format!("{staging}/install.sh");
    let run = calls
        .iter()
        .find(|(_, call)| call.args.first() == Some(&script));
    assert_eq!(
        run.expect("the script is run").1.args[1..],
        ["--user", "--channel", "stable"]
    );
    // What it left in the user's home is copied, and the copy is asked.
    let copy = calls
        .iter()
        .find(|(_, call)| call.program == "/bin/sh" && call.args[1].contains("cp -L"));
    assert_eq!(
        copy.expect("what the script left is copied").1.args[3..],
        [
            "/home/builder/.local/bin/rex",
            &format!("{staging}/out"),
            "rex"
        ]
    );
    let asked = calls
        .iter()
        .find(|(_, call)| call.program.ends_with("/rex"));
    let asked = &asked.expect("the copy is asked its version").1;
    assert_eq!(asked.program, format!("{staging}/out/rex"));
    assert_eq!(asked.args, ["version"]);

    // On another host the check is the version alone.
    exec.answering(|at, call| {
        if call.program == "/bin/sh" && call.args[1].starts_with("test -d") {
            return ran("");
        }
        linux_host(at, call)
    });
    let report = tool.check(&version("1.0.1")).unwrap();
    assert!(report.passed());
    assert_eq!(report.cases.len(), 1);
}

// The check, against the tool of this machine.

/// The `rex` of this machine by its path, unless the tests against it are
/// switched off.
fn real() -> Option<PathBuf> {
    if std::env::var("MAYKR_TEST_REX").as_deref() == Ok("skip") {
        maykr_testkit::not_run(&"MAYKR_TEST_REX=skip");
        return None;
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let found = std::env::split_paths(&path)
        .map(|dir| dir.join("rex"))
        .find(|candidate| candidate.is_file());
    Some(found.expect("rex is on the PATH; set MAYKR_TEST_REX=skip to leave these tests out"))
}

#[test]
#[ignore = "full check: needs the real rex"]
fn the_check_passes_against_a_server_of_its_own_and_leaves_nothing_behind() {
    let Some(binary) = real() else {
        return;
    };
    let scratch = Scratch::new("check");

    let report = smoke(&binary, scratch.path(), COMES_UP);

    assert!(report.passed(), "{:?}", report.failures());
    let names: Vec<&str> = report.cases.iter().map(|case| case.name.as_str()).collect();
    assert_eq!(names, SMOKE_CASES);
    assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 0);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn the_check_sees_two_agents_of_a_project_share_its_session_and_one_outlive_the_other() {
    let Some(binary) = real() else {
        return;
    };
    let scratch = Scratch::new("shared");
    let shared = "two agents of a Project share its session, and stopping one leaves the other";
    assert!(SMOKE_CASES.contains(&shared), "{SMOKE_CASES:?}");
    // The last case is still that nothing of the check is left.
    assert_eq!(SMOKE_CASES.last(), Some(&"the session is stopped and gone"));

    let report = smoke(&binary, scratch.path(), COMES_UP);

    let case = report.cases.iter().find(|case| case.name == shared);
    let case = case.expect("the case was run");
    assert_eq!(case.failure, None);
}

#[test]
#[ignore = "full check: needs the real rex"]
fn the_tool_of_this_machine_says_a_version_the_adapter_can_read() {
    let Some(binary) = real() else {
        return;
    };
    let scratch = Scratch::new("version");
    let exec = LocalExec::new(arena("ganymede"), scratch.path().join("home"));
    let root = text(&scratch.path().join("tools/rex"));
    let site = Site::new(Rc::new(exec), arena("ganymede"), &root).unwrap();

    let says = site.says(&RexRelease::new(), &text(&binary)).unwrap();

    let says = says.expect("it says its version");
    assert!(says.parse::<ToolVersion>().is_ok(), "{says:?}");
    assert!(says.starts_with(|c: char| c.is_ascii_digit()), "{says:?}");
}
