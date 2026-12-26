//! The guard's tool as a tool the daemon manages: placed from its release by
//! checksum, asked for its version, and taken into use only when it is a
//! guard.
//!
//! Nothing is fetched here. The archives are made by the tests, from scripts
//! in the place of the tool, and once from the tool itself
//! (`MAYKR_TEST_DCG`, see `support`).

mod support;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;

use maykr_core::{ArenaName, Tool, ToolName, ToolVersion};
use maykr_daemon::tools::{
    LocalExec, Origin, Platform, Release, ReleaseFile, ReleaseTool, Site, is_sha256,
};
use maykr_engine::{ManagedTool, Running, Sessions, Tools, Upgrade};
use maykr_git_lab::Scratch;
use maykr_guard_dcg::provision::{DcgRelease, TOOL_NAME, release};
use support::{skipped, stand_in, tool};

const PLATFORMS: [&str; 4] = ["linux-arm64", "linux-x64", "macos-arm64", "macos-x64"];

fn version(text: &str) -> ToolVersion {
    text.parse().expect("a tool version")
}

fn arena() -> ArenaName {
    "second".parse().expect("an arena name")
}

fn text(path: &Path) -> &str {
    path.to_str().expect("a path in text")
}

/// The archive of a release for one platform.
fn file(release: &Release, platform: &str) -> ReleaseFile {
    let platform = Platform::from_name(platform).expect("a platform");
    let mut files = release.files.iter();
    let found = files.find(|(known, _)| *known == platform);
    found.expect("an archive for the platform").1.clone()
}

#[test]
fn the_release_names_an_archive_and_a_checksum_for_every_platform() {
    let release = release();
    let files: Vec<ReleaseFile> = PLATFORMS.map(|name| file(&release, name)).to_vec();
    for (at, file) in files.iter().enumerate() {
        assert!(is_sha256(&file.sha256), "{file:?}");
        assert!(file.file.ends_with(".tar.xz"), "{file:?}");
        for other in &files[at + 1..] {
            assert_ne!(file.file, other.file);
            assert_ne!(file.sha256, other.sha256);
        }
    }
    let Origin::Address(address) = &release.from else {
        panic!("it is fetched from the release: {:?}", release.from);
    };
    assert!(address.starts_with("https://"), "{address}");
    assert!(
        address.ends_with(&format!("/v{}", release.version)),
        "{address}"
    );
}

#[test]
fn the_workflow_asks_the_version_that_is_placed() {
    // The runner has the tool for these tests by a step of its own.
    let workflow = include_str!("../../../../.github/workflows/check.yml");
    let release = release();
    let archive = file(&release, "linux-x64");
    let Origin::Address(address) = &release.from else {
        panic!("it is fetched from the release: {:?}", release.from);
    };
    for part in [address, &archive.file, &archive.sha256, support::TOOL_ENV] {
        assert!(workflow.contains(part), "{part} is not in the workflow");
    }
}

/// A host with a directory for archives, and the tool's place on it.
struct Host {
    scratch: Scratch,
    site: Site,
}

impl Host {
    fn new(what: &str) -> Self {
        let scratch = Scratch::new(what);
        std::fs::create_dir(scratch.path().join("releases")).expect("a directory");
        let exec = LocalExec::new(arena(), scratch.path().join("home"));
        let root = scratch.path().join("home/tools/dcg");
        let site = Site::new(Rc::new(exec), arena(), text(&root)).expect("a site");
        Self { scratch, site }
    }

    /// Packs a program as the release does, and names it as this version.
    fn packed(&self, program: &Path, says: &str) -> Release {
        let build = self.scratch.path().join("build");
        let _ = std::fs::remove_dir_all(&build);
        std::fs::create_dir(&build).expect("a directory");
        std::fs::copy(program, build.join("dcg")).expect("the program");
        let archive = self.scratch.path().join("releases/dcg.tar");
        let packed = Command::new("/usr/bin/tar")
            .args(["-cf", text(&archive), "-C", text(&build), "dcg"])
            .status()
            .expect("tar");
        assert!(packed.success());
        let sha256 = self.site.sha256(text(&archive)).expect("its checksum");
        let file = ReleaseFile {
            file: "dcg.tar".to_owned(),
            sha256,
        };
        Release {
            version: version(says),
            from: Origin::Directory(self.scratch.path().join("releases")),
            files: vec![(self.site.platform().expect("a platform"), file)],
        }
    }

    fn tool(&self, release: Release) -> ReleaseTool<DcgRelease> {
        ReleaseTool::new(self.site.clone(), DcgRelease, TOOL_NAME, Some(release))
    }

    /// What the manager of the tools does with it when asked to upgrade.
    fn upgrade(&self, release: Release) -> Upgrade {
        let name: ToolName = TOOL_NAME.parse().expect("a tool name");
        let mut tools = Tools::new().with(ManagedTool {
            name: name.clone(),
            arena: arena(),
            tool: Box::new(self.tool(release)),
            backup: None,
        });
        let done = tools.upgrade(&name, None, &Quiet);
        done.expect("the tool is managed").remove(0).outcome
    }

    fn in_use(&self) -> Option<ToolVersion> {
        self.tool(release()).installed().expect("it can be asked")
    }

    fn binary(&self, version: &str) -> PathBuf {
        self.scratch
            .path()
            .join("home/tools/dcg")
            .join(version)
            .join("dcg")
    }
}

/// No session runs.
struct Quiet;

impl Sessions for Quiet {
    fn running(&self) -> Result<Vec<Running>, String> {
        Ok(Vec::new())
    }
}

/// A script that says it is this version, and stops `git reset --hard` when
/// it is a guard.
fn script(host: &Host, says: &str, guards: bool) -> PathBuf {
    let stops = if guards {
        r#""decision":"deny","rule_id":"core.git:reset-hard","reason":"It is gone."}'; exit 1"#
    } else {
        r#""decision":"allow"}'"#
    };
    let body = format!(
        r#"if [ "$1" = --version ]; then echo '{says}'; echo 'a banner' >&2; exit 0; fi
read -r command
printf '%s' '{{"schema_version":1,"dcg_version":"{says}","command":"'"$command"'",'
case $command in
'git status') echo '"decision":"allow"}}';;
*) echo '{stops};;
esac"#
    );
    stand_in(host.scratch.path(), &body)
}

#[test]
fn only_a_version_that_is_a_guard_is_taken_into_use() {
    let host = Host::new("guard-managed");
    // Its version is right, and it lets everything go.
    let blind = host.packed(&script(&host, "0.18.1", false), "0.18.1");
    let outcome = host.upgrade(blind);
    assert!(!matches!(outcome, Upgrade::Upgraded { .. }), "{outcome:?}");
    assert!(
        format!("{outcome:?}").contains("lets `git reset --hard` go"),
        "{outcome:?}"
    );
    assert_eq!(host.in_use(), None);

    // It is one, and nobody has looked at what it lets go.
    let newer = host.packed(&script(&host, "0.19.0", true), "0.19.0");
    let outcome = host.upgrade(newer);
    assert!(!matches!(outcome, Upgrade::Upgraded { .. }), "{outcome:?}");
    assert!(
        format!("{outcome:?}").contains("not of version 0.18.1"),
        "{outcome:?}"
    );
    assert_eq!(host.in_use(), None);

    let host = Host::new("guard-managed-guard");
    let guard = host.packed(&script(&host, "0.18.1", true), "0.18.1");
    let taken = Upgrade::Upgraded {
        from: None,
        to: version("0.18.1"),
        backup: None,
    };
    assert_eq!(host.upgrade(guard), taken);
    assert_eq!(host.in_use(), Some(version("0.18.1")));
    assert!(host.binary("0.18.1").is_file());
}

#[test]
fn an_archive_with_another_checksum_places_nothing() {
    let host = Host::new("guard-checksum");
    let mut guard = host.packed(&script(&host, "0.18.1", true), "0.18.1");
    guard.files[0].1.sha256 = "0".repeat(64);
    let outcome = host.upgrade(guard);
    assert!(!matches!(outcome, Upgrade::Upgraded { .. }), "{outcome:?}");
    assert!(format!("{outcome:?}").contains("checksum"), "{outcome:?}");
    assert_eq!(host.in_use(), None);
    assert!(!host.binary("0.18.1").exists());
}

#[test]
fn an_older_version_than_the_rules_need_is_not_taken_into_use() {
    let host = Host::new("guard-old");
    let old = host.packed(&script(&host, "0.16.0", true), "0.16.0");
    let outcome = host.upgrade(old);
    assert!(!matches!(outcome, Upgrade::Upgraded { .. }), "{outcome:?}");
    assert!(format!("{outcome:?}").contains("too old"), "{outcome:?}");
    assert_eq!(host.in_use(), None);
}

#[test]
#[ignore = "full check: needs the real dcg"]
fn the_tool_itself_passes_the_check_and_is_taken_into_use() {
    if let Some(reason) = skipped() {
        return maykr_testkit::not_run(&reason);
    }
    let host = Host::new("guard-real-managed");
    // It lies where an install puts it: the version is the one maykr names,
    // or these tests ran for another.
    let version = release().version;
    let binary = host.binary(version.as_str());
    std::fs::create_dir_all(binary.parent().expect("a parent")).expect("a directory");
    std::os::unix::fs::symlink(tool().expect("the tool"), &binary).expect("a link");

    let taken = Upgrade::Upgraded {
        from: None,
        to: version.clone(),
        backup: None,
    };
    assert_eq!(host.upgrade(release()), taken);
    assert_eq!(host.in_use(), Some(version));
}
