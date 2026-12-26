//! `wt` as a tool the daemon manages: found where a person put it, asked
//! for its version, checked for the commands and flags the adapter uses,
//! and recorded. Nothing is installed.
//!
//! The stand-ins are scripts in a throwaway directory. The last two tests
//! ask the `wt` of this machine for its version and its help, in a
//! throwaway home and in no repository; `MAYKR_TEST_WT=skip` leaves them out.

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use maykr_core::{ArenaName, Installed, Tool, ToolError, ToolName, ToolVersion, Wanted};
use maykr_daemon::tools::{LocalExec, Site};
use maykr_engine::{ManagedTool, Running, Sessions, Tools, Upgrade};
use maykr_git_lab::Scratch;
use maykr_worktree_wt::{TOOL_NAME, USED, WtRelease, WtTool};

fn version(text: &str) -> ToolVersion {
    text.parse().expect("a tool version")
}

fn arena() -> ArenaName {
    "triton".parse().expect("an arena name")
}

fn text(path: &Path) -> String {
    path.to_str().expect("a path in text").to_owned()
}

/// A script that says it is `wt` of a version and prints a help that names
/// every command and flag the adapter uses, but the words in `without`.
fn stand_in(says: &str, without: &[&str]) -> String {
    let mut words: Vec<&str> = USED
        .iter()
        .flat_map(|(_, flags)| flags.iter().copied())
        .collect();
    words.retain(|word| !without.contains(word));
    let help: Vec<String> = words.iter().map(|word| format!("      {word}")).collect();
    format!(
        "#!/bin/sh\nif [ \"$1\" = --version ]; then echo 'wt v{says}'; exit 0; fi\nfor word; do last=$word; done\nif [ \"$last\" = --help ]; then cat <<'HELP'\n{}\nHELP\nexit 0; fi\necho 'a stand-in' >&2\nexit 1\n",
        help.join("\n")
    )
}

fn write_script(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
    fs::write(path, text).expect("a script");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("mode");
}

/// A throwaway host, and the place a package manager would put `wt` on it.
struct Host {
    scratch: Scratch,
    site: Site,
}

impl Host {
    fn new(what: &str) -> Self {
        let scratch = Scratch::new(what);
        let exec = LocalExec::new(arena(), scratch.path().join("home"));
        let root = text(&scratch.path().join("home/.local/share/maykr/tools/wt"));
        let site = Site::new(Rc::new(exec), arena(), &root).expect("a site");
        Self { scratch, site }
    }

    fn place(&self) -> PathBuf {
        self.scratch.path().join("brew/bin/wt")
    }

    /// The tool, looked for in the place of this host and in the home.
    fn tool(&self) -> WtTool {
        let release = WtRelease::new().in_places(&[&text(&self.place()), "$HOME/.cargo/bin/wt"]);
        WtTool::new(self.site.clone(), release)
    }

    /// What the manager of the tools does with it when asked to upgrade.
    fn upgrade(&self) -> Upgrade {
        let name: ToolName = TOOL_NAME.parse().expect("a tool name");
        let mut tools = Tools::new().with(ManagedTool {
            name: name.clone(),
            arena: arena(),
            tool: Box::new(self.tool()),
            backup: None,
        });
        let mut done = tools
            .upgrade(&name, None, &Quiet)
            .expect("the tool is managed");
        done.remove(0).outcome
    }
}

/// No session runs.
struct Quiet;

impl Sessions for Quiet {
    fn running(&self) -> Result<Vec<Running>, String> {
        Ok(Vec::new())
    }
}

#[test]
fn the_manager_of_the_tools_takes_a_checked_wt_into_use_and_installs_none() {
    let host = Host::new("wt-managed");

    // Nothing is there: a person must install it, and nothing is written.
    let outcome = host.upgrade();
    let Upgrade::NeedsHuman { human } = &outcome else {
        panic!("a person must install it: {outcome:?}");
    };
    assert!(human.contains("brew install worktrunk"), "{human}");
    assert!(!host.place().exists());

    // A version that lacks what the adapter uses is not taken into use.
    write_script(&host.place(), &stand_in("0.40.0", &["--no-hooks"]));
    let outcome = host.upgrade();
    assert!(
        !matches!(outcome, Upgrade::Upgraded { .. } | Upgrade::UpToDate { .. }),
        "{outcome:?}"
    );
    assert_eq!(host.tool().installed(), Ok(None));

    // One that has it all is checked and recorded, where the person put it.
    write_script(&host.place(), &stand_in("0.85.1", &[]));
    let taken = Upgrade::Upgraded {
        from: None,
        to: version("0.85.1"),
        backup: None,
    };
    assert_eq!(host.upgrade(), taken);
    assert_eq!(host.tool().installed(), Ok(Some(version("0.85.1"))));
    assert_eq!(
        host.upgrade(),
        Upgrade::UpToDate {
            version: version("0.85.1")
        }
    );
}

#[test]
fn the_daemon_installs_nothing_and_says_how_a_person_installs_it() {
    let host = Host::new("wt-none");
    let mut tool = host.tool();

    assert_eq!(tool.installed(), Ok(None));
    assert_eq!(tool.available(), Ok(Wanted::Newest));
    let outcome = tool.install(&Wanted::Newest);

    let Ok(Installed::NotPossible { human }) = &outcome else {
        panic!("a person must install it: {outcome:?}");
    };
    for way in [
        "brew install worktrunk",
        "cargo install worktrunk",
        "pacman -S worktrunk",
    ] {
        assert!(human.contains(way), "{human}");
    }
    assert!(matches!(
        tool.check(&version("0.85.1")),
        Err(ToolError::NotInstalled { .. })
    ));
}

#[test]
fn the_binary_a_person_installed_is_found_checked_and_recorded() {
    let host = Host::new("wt-placed");
    write_script(&host.place(), &stand_in("0.85.1", &[]));
    // A file of that name that is no program is not the tool.
    let cargo = host.scratch.path().join("home/.cargo/bin/wt");
    fs::create_dir_all(cargo.parent().unwrap()).unwrap();
    fs::write(&cargo, "a note").unwrap();
    let mut tool = host.tool();

    assert_eq!(tool.located(), Ok(Some(text(&host.place()))));
    assert_eq!(tool.installed(), Ok(None));
    assert_eq!(tool.available(), Ok(Wanted::Version(version("0.85.1"))));
    assert_eq!(
        tool.install(&Wanted::Newest),
        Ok(Installed::AlreadyThere(version("0.85.1")))
    );
    let report = tool.check(&version("0.85.1")).expect("a report");
    assert!(report.passed(), "{:?}", report.failures());
    // One case for the version, and one for every command the adapter runs.
    assert_eq!(report.cases.len(), 1 + USED.len());

    assert_eq!(tool.activate(&version("0.85.1")), Ok(()));
    assert_eq!(tool.installed(), Ok(Some(version("0.85.1"))));

    // The package manager updates it: what is there is not what was checked.
    write_script(&host.place(), &stand_in("0.86.0", &[]));
    assert_eq!(
        tool.installed(),
        Err(ToolError::Drifted {
            expected: version("0.85.1"),
            found: "0.86.0".to_owned(),
        })
    );
    assert_eq!(tool.rollback(), Err(ToolError::NoPrevious));
}

#[test]
fn the_binary_in_the_home_of_the_arena_is_found_too() {
    let host = Host::new("wt-home");
    let cargo = host.scratch.path().join("home/.cargo/bin/wt");
    write_script(&cargo, &stand_in("0.85.1", &[]));

    let found = host.tool().located();

    assert_eq!(found, Ok(Some(text(&cargo.canonicalize().unwrap()))));
}

#[test]
fn a_version_that_lacks_a_flag_the_adapter_passes_fails_the_check() {
    let host = Host::new("wt-old");
    write_script(
        &host.place(),
        &stand_in("0.40.0", &["--foreground", "--no-cd"]),
    );
    let tool = host.tool();

    let report = tool.check(&version("0.40.0")).expect("a report");

    assert!(!report.passed());
    let failures = report.failures();
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(
        failures[0].name.starts_with("wt switch has"),
        "{failures:?}"
    );
    let reason = format!("{failures:?}");
    assert!(reason.contains("does not name --no-cd"), "{reason}");
}

/// The `wt` of this machine on a throwaway host, unless the tests against
/// it are switched off.
fn real(what: &str) -> Option<(Host, WtTool)> {
    if let Some(reason) = support::skipped() {
        maykr_testkit::not_run(&reason);
        return None;
    }
    let host = Host::new(what);
    let release = WtRelease::new().in_places(&[&text(&support::wt_program())]);
    let tool = WtTool::new(host.site.clone(), release);
    Some((host, tool))
}

#[test]
#[ignore = "full check: needs the real wt"]
fn the_tool_of_this_machine_says_a_version_the_adapter_can_read() {
    let Some((_host, tool)) = real("wt-real-version") else {
        return;
    };

    let available = tool.available();

    assert!(matches!(available, Ok(Wanted::Version(_))), "{available:?}");
}

#[test]
#[ignore = "full check: needs the real wt"]
fn the_tool_of_this_machine_has_every_command_and_flag_the_adapter_uses() {
    let Some((host, tool)) = real("wt-real-check") else {
        return;
    };
    let Ok(Wanted::Version(found)) = tool.available() else {
        panic!("wt says no version");
    };

    let report = tool.check(&found).expect("a report");

    assert!(report.passed(), "{:?}", report.failures());
    assert_eq!(report.cases.len(), 1 + USED.len());
    // Asking for help wrote nothing into the home it ran in.
    let left: Vec<_> = fs::read_dir(host.scratch.path().join("home"))
        .unwrap()
        .flatten()
        .collect();
    assert!(left.is_empty(), "{left:?}");
}
