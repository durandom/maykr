//! Installing `claude` and checking it, without a network, without an
//! account and without an install on this machine.
//!
//! A stand-in plays the makers' install script, from a directory that
//! plays their host; it leaves a stand-in for the program in a home in a
//! throwaway directory, as a launcher that is a link to the binary of a
//! version. The real script and the real update command were never run
//! by these tests.
//!
//! `VEGA_TEST_HARNESS=<absolute path>` names a real program to run the
//! check against (`--version` and `--help`, in a throwaway home). Without
//! it that one test is left out.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use vega_core::{ArenaName, Tool, ToolName, ToolVersion};
use vega_daemon::tools::{InstallerTool, LocalExec, Site};
use vega_engine::{ManagedTool, Running, Sessions, Tools, Upgrade};
use vega_harness_claude::provision::{ClaudeRelease, NAMED_IN_HELP, TOOL_NAME};

fn version(text: &str) -> ToolVersion {
    text.parse().expect("a tool version")
}

fn arena() -> ArenaName {
    "triton".parse().expect("an arena name")
}

fn name() -> ToolName {
    TOOL_NAME.parse().expect("a tool name")
}

fn text(path: &Path) -> String {
    path.to_str().expect("a path in text").to_owned()
}

/// A directory that goes when it is dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(what: &str) -> Self {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("vh-{what}-{}-{n}", std::process::id()));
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

/// A script that plays the program of one version. Its help names what
/// `names` holds. Its `update` leaves the version `next` behind the
/// launcher, as the real one leaves the newest, and writes down whether
/// the background update was switched off for it.
fn stand_in(says: &str, names: &[&str], mirror: &Path, next: &str) -> String {
    let help: String = names
        .iter()
        .map(|name| format!("  {name} <value>   What it does.\n"))
        .collect();
    let mirror = text(mirror);
    format!(
        r#"#!/bin/sh
case "$1" in
  --version) echo '{says} (Claude Code)';;
  --help) cat <<'HELP'
Usage: claude [options] [command] [prompt]
{help}HELP
  ;;
  update)
    printf '%s\n' "${{DISABLE_AUTOUPDATER:-unset}} ${{DISABLE_UPDATES:-unset}}" > "$HOME/update-env"
    mkdir -p "$HOME/.local/share/claude/versions"
    cp '{mirror}/claude-{next}' "$HOME/.local/share/claude/versions/{next}"
    ln -sf "$HOME/.local/share/claude/versions/{next}" "$HOME/.local/bin/claude"
    ;;
  *) echo 'a stand-in' >&2; exit 1;;
esac
"#
    )
}

/// A throwaway host with the home of an Arena's user in it.
struct Host {
    scratch: Scratch,
    site: Site,
}

impl Host {
    fn new(what: &str) -> Self {
        let scratch = Scratch::new(what);
        let exec = LocalExec::new(arena(), scratch.path().join("home"));
        let root = text(&scratch.path().join("home/.local/share/vega2/tools/claude"));
        let site = Site::new(Rc::new(exec), arena(), &root).expect("a site");
        Self { scratch, site }
    }

    fn home(&self) -> PathBuf {
        self.scratch.path().join("home")
    }

    fn mirror(&self) -> PathBuf {
        self.scratch.path().join("mirror")
    }

    /// Puts a version of the stand-in on the mirror.
    fn publish(&self, says: &str, names: &[&str], next: &str) {
        let path = self.mirror().join(format!("claude-{says}"));
        fs::create_dir_all(self.mirror()).expect("a directory");
        fs::write(&path, stand_in(says, names, &self.mirror(), next)).expect("a script");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("mode");
    }

    /// Puts a stand-in for the makers' script on the mirror: it installs
    /// the version given as the real one does, as a launcher that is a
    /// link into a directory of versions.
    fn release(&self, installs: &str) -> ClaudeRelease {
        let script = format!(
            r#"set -eu
printf '%s\n' "args:$* update:${{DISABLE_AUTOUPDATER:-unset}}" >> "$HOME/installer-calls"
mkdir -p "$HOME/.local/bin" "$HOME/.local/share/claude/versions"
cp '{mirror}/claude-{installs}' "$HOME/.local/share/claude/versions/{installs}"
ln -sf "$HOME/.local/share/claude/versions/{installs}" "$HOME/.local/bin/claude"
"#,
            mirror = text(&self.mirror())
        );
        fs::create_dir_all(self.mirror()).expect("a directory");
        fs::write(self.mirror().join("install.sh"), script).expect("the script");
        ClaudeRelease::new().from_mirror(&format!("file://{}/install.sh", text(&self.mirror())))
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

    fn upgrade(&self, release: &ClaudeRelease) -> Upgrade {
        let mut tools = Tools::new().with(ManagedTool {
            name: name(),
            arena: arena(),
            tool: Box::new(InstallerTool::new(self.site.clone(), release.clone())),
            backup: None,
        });
        let mut done = tools
            .upgrade(&name(), None, &Quiet)
            .expect("the tool is managed");
        done.remove(0).outcome
    }
}

#[test]
fn the_script_installs_for_the_user_and_the_update_command_brings_the_next_version() {
    let host = Host::new("install");
    host.publish("2.1.100", NAMED_IN_HELP, "2.1.101");
    host.publish("2.1.101", NAMED_IN_HELP, "2.1.101");
    let release = host.release("2.1.100");

    let first = host.upgrade(&release);

    assert_eq!(
        first,
        Upgrade::Upgraded {
            from: None,
            to: version("2.1.100"),
            backup: None,
        }
    );
    // The script was run once, without an argument, with the background
    // update switched off.
    let calls = fs::read_to_string(host.home().join("installer-calls")).unwrap();
    assert_eq!(calls, "args: update:1\n");
    // What a session is started with is a file of its own, not the link
    // the next update moves.
    assert_eq!(host.on_disk(), ["2.1.100", "active"]);
    let copy = PathBuf::from(host.site.binary(&release, &version("2.1.100")));
    assert!(copy.symlink_metadata().unwrap().file_type().is_file());
    assert!(host.home().join(".local/bin/claude").is_symlink());

    // The makers publish the next version. A version is in use now, so
    // the program's own update command is run, not the script again.
    let second = host.upgrade(&release);

    assert_eq!(
        second,
        Upgrade::Upgraded {
            from: Some(version("2.1.100")),
            to: version("2.1.101"),
            backup: None,
        }
    );
    assert_eq!(
        fs::read_to_string(host.home().join("installer-calls")).unwrap(),
        calls
    );
    // The background update was off for it; updates as such were not.
    let env = fs::read_to_string(host.home().join("update-env")).unwrap();
    assert_eq!(env, "1 unset\n");
    // The version before stays on disk, and is still that version.
    assert_eq!(host.on_disk(), ["2.1.100", "2.1.101", "active", "before"]);
    assert_eq!(
        host.site.says(&release, &text(&copy)),
        Ok(Some("2.1.100".to_owned()))
    );
    let mut tool = InstallerTool::new(host.site.clone(), release);
    assert_eq!(tool.rollback(), Ok(version("2.1.100")));
}

#[test]
fn a_version_that_lost_an_option_a_session_is_started_with_is_not_taken_into_use() {
    let host = Host::new("lost");
    host.publish("2.1.100", NAMED_IN_HELP, "2.1.101");
    // The next version has no `--strict-mcp-config` any more.
    let fewer: Vec<&str> = NAMED_IN_HELP
        .iter()
        .copied()
        .filter(|name| *name != "--strict-mcp-config")
        .collect();
    host.publish("2.1.101", &fewer, "2.1.101");
    let release = host.release("2.1.100");
    assert!(host.upgrade(&release).good());

    let refused = host.upgrade(&release);

    let Upgrade::CheckFailed {
        version: failed_version,
        failed,
        in_use,
    } = &refused
    else {
        panic!("the check fails: {refused:?}");
    };
    assert_eq!(*failed_version, version("2.1.101"));
    assert_eq!(*in_use, Some(version("2.1.100")));
    let why = failed[0].failure.as_deref().unwrap_or_default();
    assert_eq!(why, "the help text does not name --strict-mcp-config");
    // On disk, not in use: a session still starts with the version before,
    // although the launcher in the user's home already is the new one.
    assert_eq!(host.on_disk(), ["2.1.100", "2.1.101", "active"]);
    let tool = InstallerTool::new(host.site.clone(), release.clone());
    assert_eq!(tool.installed(), Ok(Some(version("2.1.100"))));
    let launcher = text(&host.home().join(".local/bin/claude"));
    assert_eq!(
        host.site.says(&release, &launcher),
        Ok(Some("2.1.101".to_owned()))
    );
}

#[test]
fn the_check_passes_on_a_real_program_when_one_is_named() {
    let Ok(real) = std::env::var("VEGA_TEST_HARNESS") else {
        return;
    };
    assert!(Path::new(&real).is_absolute(), "VEGA_TEST_HARNESS={real:?}");
    let host = Host::new("real");
    let release = ClaudeRelease::new();

    let says = host.site.says(&release, &real).unwrap();
    let says = says.expect("it says its version");
    let report = host
        .site
        .check_binary(&release, &real, &version(&says))
        .unwrap();

    assert!(report.passed(), "{:?}", report.failures());
    assert_eq!(report.cases.len(), 2);
    // It was asked two things, and wrote nothing into the home it was given.
    let left = fs::read_dir(host.home()).map_or(0, Iterator::count);
    assert_eq!(left, 0, "it wrote into its home");
}
