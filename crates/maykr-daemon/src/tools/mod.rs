//! Where a tool an adapter drives lives on a host, and the steps that put
//! it there: fetch, compare the checksum, unpack, ask the binary which
//! version it is, switch.
//!
//! ```text
//! <tools>/<name>/
//!     <version>/      one directory per version, never changed once it is there
//!     active          the version in use
//!     before          the version that was in use before it
//! ```
//!
//! Every step is a command run through `maykr_core::ArenaExec`, so the
//! same code installs a tool in the daemon's own home and, over a
//! connection to another host, in the home of an Arena's user. Nothing
//! here knows a tool by name: what a tool is, where it comes from and how
//! it is checked is a recipe of its adapter.
//!
//! Four kinds of tool are built from the steps:
//!
//! - `ArchiveTool`: an archive per platform and a file of checksums on a
//!   release host;
//! - `ReleaseTool`: an archive per platform whose checksum the Slayer wrote
//!   into the configuration, in a directory of the daemon's host or on a
//!   release host;
//! - `InstallerTool`: the maker's own installer, run in the user's home;
//!   what it left is then copied into a version's directory;
//! - `PlacedTool`: a tool a person installs. It is found, checked and
//!   recorded, never installed.
//!
//! The commands need what every host has: `sh`, `uname`, `tar`, `awk`,
//! `mv`, `curl`, `base64`, and `sha256sum` or `shasum`.
//!
//! # In pieces
//!
//! Whoever asks the daemon something waits for the command in hand, so no
//! command here may take longer than any other (`maykr_api::ONE_CALL`), and
//! no job longer than `maykr_api::JOB`. An install does not fit into that. It
//! is done in pieces (`Tool::install_piece`), each a job of its own: an
//! archive is sent in parts, a download goes on where it was, and of a
//! maker's installer every command is a piece. That installer itself is one
//! command and cannot be cut: one that takes longer has failed, and the
//! version before stays in use.
//!
//! # A path that stays
//!
//! Where sessions run a tool by a path the configuration names, that path
//! must not change with the version. A `Site` with a stable path keeps a
//! link beside the tools, `<tools>/use/<name>`, on the directory of the
//! version in use. A switch moves the link first and the pointer behind it,
//! each in one step. Killed in between, the link names a version that
//! passed its check, `in_use` says that the two differ, and the next
//! upgrade brings them together.

mod archive;
mod installer;
mod local;
mod placed;
mod release;

use std::fmt;
use std::rc::Rc;

use maykr_core::{ArenaExec, ArenaName, Call, CheckReport, Ran, ToolError, ToolVersion};

pub use archive::{ArchiveSource, ArchiveTool, Download, expected_sum, fetch_call};
pub use installer::{InstallPlan, InstallerSource, InstallerTool};
pub use local::LocalExec;
pub use placed::{AtPath, PlacedSource, PlacedTool};
pub use release::{Origin, Release, ReleaseFile, ReleaseTool};

/// The file that names the version in use.
const ACTIVE: &str = "active";

/// The file that names the version that was in use before.
const BEFORE: &str = "before";

/// The operating system of a host, as far as a tool's maker tells them
/// apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Linux,
    MacOs,
}

/// The processor of a host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arch {
    X64,
    Arm64,
}

/// What a host is, for choosing a download.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Platform {
    pub os: Os,
    pub arch: Arch,
}

/// The names of the platforms, as a configuration writes them.
const PLATFORMS: [(&str, Platform); 4] = {
    const fn on(os: Os, arch: Arch) -> Platform {
        Platform { os, arch }
    }
    [
        ("linux-x64", on(Os::Linux, Arch::X64)),
        ("linux-arm64", on(Os::Linux, Arch::Arm64)),
        ("macos-x64", on(Os::MacOs, Arch::X64)),
        ("macos-arm64", on(Os::MacOs, Arch::Arm64)),
    ]
};

impl fmt::Display for Platform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let named = PLATFORMS.iter().find(|(_, platform)| platform == self);
        f.write_str(named.map_or("unknown", |(name, _)| name))
    }
}

impl Platform {
    /// The platform of a name in a configuration.
    pub fn from_name(name: &str) -> Result<Self, String> {
        let named = PLATFORMS.iter().find(|(known, _)| *known == name);
        named.map(|(_, platform)| *platform).ok_or_else(|| {
            let known: Vec<&str> = PLATFORMS.iter().map(|(name, _)| *name).collect();
            format!("{name:?} is no platform: it is one of {}", known.join(", "))
        })
    }

    /// Reads what `uname -s` and `uname -m` said. Anything maykr was not
    /// built for is refused by name: a download for the wrong platform is
    /// never guessed.
    pub fn from_uname(system: &str, machine: &str) -> Result<Self, String> {
        let os = match system.trim() {
            "Linux" => Os::Linux,
            "Darwin" => Os::MacOs,
            other => return Err(format!("no tool is installed on the system {other:?}")),
        };
        let arch = match machine.trim() {
            "x86_64" | "amd64" => Arch::X64,
            "arm64" | "aarch64" => Arch::Arm64,
            other => return Err(format!("no tool is installed on the processor {other:?}")),
        };
        Ok(Self { os, arch })
    }
}

/// The oldest version of a tool an adapter works with, and what is missing
/// below it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Minimum {
    /// Numbers with dots between them.
    pub version: &'static str,
    /// What the older ones lack, to stand behind "it is needed for".
    pub needed_for: &'static str,
}

/// The leading numbers of a version: `2.39.5-apple` is 2, 39, 5.
fn numbers(version: &str) -> Vec<u64> {
    let end = version.find(|c: char| !c.is_ascii_digit() && c != '.');
    let plain = &version[..end.unwrap_or(version.len())];
    plain
        .split('.')
        .map_while(|part| part.parse().ok())
        .collect()
}

impl Minimum {
    /// Whether a version is not older. A version that starts with no
    /// number is not known to be new enough, and does not pass.
    pub fn met_by(&self, version: &str) -> Result<(), String> {
        let (found, least) = (numbers(version), numbers(self.version));
        if found.is_empty() {
            return Err(format!(
                "whether {version:?} is {} or newer cannot be told, and that is needed for {}",
                self.version, self.needed_for
            ));
        }
        let length = found.len().max(least.len());
        let padded = |numbers: &[u64]| {
            let mut numbers = numbers.to_vec();
            numbers.resize(length, 0);
            numbers
        };
        if padded(&found) >= padded(&least) {
            return Ok(());
        }
        Err(format!(
            "version {version} is too old: {} or newer is needed for {}",
            self.version, self.needed_for
        ))
    }
}

/// How a recipe says what a tool is. The steps here know no tool by name.
pub trait Recipe {
    /// The file of the tool inside the directory of a version.
    fn binary(&self) -> &str;

    /// Every program that belongs to the tool, `binary` first. More than
    /// one only for a tool that is placed from a `Release`.
    fn files(&self) -> Vec<&str> {
        vec![self.binary()]
    }

    /// The oldest version that does what maykr needs of the tool. Below it
    /// no check passes.
    fn minimum(&self) -> Option<Minimum> {
        None
    }

    /// The command that asks a binary which version it is.
    fn version_call(&self, binary: &str) -> Call;

    /// Reads the version out of what the binary wrote.
    fn read_version(&self, said: &str) -> Option<String>;

    /// The acceptance check of the adapter on the binary of one version.
    /// The first case, that the binary says this version, was run before
    /// this is called.
    fn check(&self, site: &Site, binary: &str, version: &ToolVersion) -> CheckReport;
}

/// One tool's place on one Arena, and the way to run commands there.
#[derive(Clone)]
pub struct Site {
    exec: Rc<dyn ArenaExec>,
    arena: ArenaName,
    root: String,
    /// The link on the directory of the version in use, when there is one.
    stable: Option<String>,
}

impl std::fmt::Debug for Site {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Site")
            .field("arena", &self.arena)
            .field("root", &self.root)
            .field("stable", &self.stable)
            .finish_non_exhaustive()
    }
}

const POINTER: &str = r#"if [ -f "$1" ]; then cat "$1"; fi"#;

const HAS: &str = r#"test -d "$1""#;

const STAGE: &str = r#"set -eu
rm -rf "$1"
mkdir -p "$1""#;

/// Moves a staged directory to its place. `mv` of a directory onto a
/// name on the same file system is one step: a version is there whole or
/// not at all. When the place is taken, the staged one is dropped.
const ADMIT: &str = r#"set -eu
if [ -e "$2" ]; then rm -rf "$1"; exit 0; fi
mv "$1" "$2""#;

const DISCARD: &str = r#"rm -rf "$1""#;

/// Puts the link `$stable` on the directory `$1`, in one step: a new link
/// is moved onto the old one. `mv` must not follow the old one into the
/// directory it names; GNU and BSD say that with different letters.
macro_rules! point {
    () => {
        r#"set -eu
point() {
    if [ -z "$stable" ]; then return 0; fi
    mkdir -p "${stable%/*}"
    rm -f "$stable.new"
    ln -s "$1" "$stable.new"
    mv -fT "$stable.new" "$stable" 2>/dev/null || mv -fh "$stable.new" "$stable"
}
"#
    };
}

/// `$1` is the tool's directory, `$2` the version, `$3` is `dir` when the
/// version must be a directory there, `$4` the stable path or nothing. Each
/// pointer is written beside its place and moved onto it, so a reader sees
/// the old one or the new one.
const ACTIVATE: &str = concat!(
    point!(),
    r#"root=$1; version=$2; stable=${4-}
if [ "$3" = dir ] && [ ! -d "$root/$version" ]; then exit 3; fi
mkdir -p "$root"
old=
if [ -f "$root/active" ]; then old=$(cat "$root/active"); fi
point "$root/$version"
if [ "$old" = "$version" ]; then exit 0; fi
if [ -n "$old" ]; then
    printf '%s\n' "$old" > "$root/before.new"
    mv "$root/before.new" "$root/before"
fi
printf '%s\n' "$version" > "$root/active.new"
mv "$root/active.new" "$root/active""#
);

/// The two pointers change places. Prints the version in use afterwards.
const ROLLBACK: &str = concat!(
    point!(),
    r#"root=$1; stable=${2-}
if [ ! -f "$root/before" ]; then exit 3; fi
back=$(cat "$root/before")
if [ ! -d "$root/$back" ]; then exit 4; fi
now=$(cat "$root/active")
point "$root/$back"
printf '%s\n' "$back" > "$root/active.new"
mv "$root/active.new" "$root/active"
printf '%s\n' "$now" > "$root/before.new"
mv "$root/before.new" "$root/before"
printf '%s\n' "$back""#
);

const LINKED: &str = r#"if [ -L "$1" ]; then readlink "$1"; fi"#;

const UNAME: &str = "uname -s; uname -m";

const HOME: &str = r#"printf '%s\n' "$HOME""#;

const SHA256: &str =
    r#"if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1"; else shasum -a 256 "$1"; fi"#;

fn failed(reason: impl Into<String>) -> ToolError {
    ToolError::Failed {
        reason: reason.into(),
    }
}

impl Site {
    /// The place of one tool: `root` is its directory on the Arena, an
    /// absolute path there (`<tools>/<name>`).
    pub fn new(exec: Rc<dyn ArenaExec>, arena: ArenaName, root: &str) -> Result<Self, ToolError> {
        let plain = root.starts_with('/') && !root.contains(['\n', '\0']) && !root.ends_with('/');
        if !plain {
            return Err(failed(format!(
                "{root:?} is no place for a tool: it must be an absolute path without a slash at its end"
            )));
        }
        Ok(Self {
            exec,
            arena,
            root: root.to_owned(),
            stable: None,
        })
    }

    /// The same place, with a link at `path` on the directory of the
    /// version in use. The path lies outside the tool's own directory.
    pub fn with_stable(mut self, path: &str) -> Result<Self, ToolError> {
        let plain = path.starts_with('/') && !path.contains(['\n', '\0']) && !path.ends_with('/');
        if !plain || path.starts_with(&format!("{}/", self.root)) || path == self.root {
            return Err(failed(format!(
                "{path:?} is no stable path for a tool: it must be an absolute path outside {}",
                self.root
            )));
        }
        self.stable = Some(path.to_owned());
        Ok(self)
    }

    pub fn arena(&self) -> &ArenaName {
        &self.arena
    }

    /// The tool's directory on the Arena.
    pub fn root(&self) -> &str {
        &self.root
    }

    /// The directory of a version.
    pub fn dir(&self, version: &ToolVersion) -> String {
        format!("{}/{version}", self.root)
    }

    /// Runs a command on the Arena. An Arena that cannot be reached is
    /// "cannot be asked"; a command that ran and failed is an answer.
    pub fn run(&self, call: &Call) -> Result<Ran, ToolError> {
        self.exec
            .run(&self.arena, call)
            .map_err(|error| ToolError::Unavailable {
                reason: error.to_string(),
            })
    }

    /// Runs a command that must end well, and gives what it wrote. `what`
    /// says in plain words what the step is, for the error.
    pub fn must(&self, what: &str, call: &Call) -> Result<String, ToolError> {
        Self::ended_well(what, self.run(call)?)
    }

    fn ended_well(what: &str, ran: Ran) -> Result<String, ToolError> {
        if ran.ok() {
            return Ok(ran.stdout);
        }
        let code = ran
            .code
            .map_or_else(|| "a signal".to_owned(), |code| format!("exit code {code}"));
        Err(failed(format!("{what} failed with {code}: {}", ran.said())))
    }

    /// What the host is.
    pub fn platform(&self) -> Result<Platform, ToolError> {
        let said = self.must(
            "asking the host what it is",
            &Call::sh(UNAME, &[] as &[&str]),
        )?;
        let mut lines = said.lines();
        let (system, machine) = (
            lines.next().unwrap_or_default(),
            lines.next().unwrap_or_default(),
        );
        Platform::from_uname(system, machine).map_err(failed)
    }

    /// The home directory of the Arena's user.
    pub fn home(&self) -> Result<String, ToolError> {
        let said = self.must(
            "asking for the home directory",
            &Call::sh(HOME, &[] as &[&str]),
        )?;
        let home = said.trim_end_matches('\n');
        if !home.starts_with('/') || home.contains('\n') {
            return Err(failed(format!("the home directory is {home:?}")));
        }
        Ok(home.to_owned())
    }

    fn pointer(&self, name: &str) -> Result<Option<ToolVersion>, ToolError> {
        let file = format!("{}/{name}", self.root);
        let said = self.must(
            "reading which version is in use",
            &Call::sh(POINTER, &[file]),
        )?;
        let text = said.trim();
        if text.is_empty() {
            return Ok(None);
        }
        let version = text
            .parse()
            .map_err(|error| failed(format!("{}/{name} holds no version: {error}", self.root)))?;
        Ok(Some(version))
    }

    /// The version in use, as the pointer names it. Whether what lies
    /// there is that version is for the caller to ask.
    pub fn active(&self) -> Result<Option<ToolVersion>, ToolError> {
        self.pointer(ACTIVE)
    }

    /// The version that was in use before.
    pub fn before(&self) -> Result<Option<ToolVersion>, ToolError> {
        self.pointer(BEFORE)
    }

    /// Whether a version has its directory.
    pub fn has(&self, version: &ToolVersion) -> Result<bool, ToolError> {
        let ran = self.run(&Call::sh(HAS, &[self.dir(version)]))?;
        match ran.code {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err(failed(format!(
                "looking for version {version} failed: {}",
                ran.said()
            ))),
        }
    }

    fn staging(&self, label: &str) -> String {
        format!("{}/.staging-{label}", self.root)
    }

    /// A new, empty directory beside the versions, for what is fetched
    /// and unpacked before it is a version. What an earlier try left
    /// under the same label is removed.
    pub fn stage(&self, label: &str) -> Result<String, ToolError> {
        let staging = self.staging(label);
        self.must("making a staging directory", &Call::sh(STAGE, &[&staging]))?;
        Ok(staging)
    }

    /// Makes a staged directory the directory of a version, in one step.
    pub fn admit(&self, staged: &str, version: &ToolVersion) -> Result<(), ToolError> {
        let call = Call::sh(ADMIT, &[staged.to_owned(), self.dir(version)]);
        self.must("moving the version to its place", &call)?;
        Ok(())
    }

    /// Removes a staging directory. Best effort: what is left is removed
    /// by the next `stage` under the same label.
    pub fn discard(&self, staging: &str) {
        let _ = self.run(&Call::sh(DISCARD, &[staging]));
    }

    /// The words for a script that ends with the stable path, when there is
    /// one.
    fn with_link<'a>(&'a self, words: &[&'a str]) -> Vec<&'a str> {
        let mut words = words.to_vec();
        words.extend(self.stable.as_deref());
        words
    }

    fn point_at(&self, version: &ToolVersion, must_be_dir: bool) -> Result<(), ToolError> {
        let dir = if must_be_dir { "dir" } else { "any" };
        let call = Call::sh(
            ACTIVATE,
            &self.with_link(&[self.root.as_str(), version.as_str(), dir]),
        );
        let ran = self.run(&call)?;
        match ran.code {
            Some(0) => Ok(()),
            Some(3) => Err(ToolError::NotInstalled {
                version: version.clone(),
            }),
            _ => Err(failed(format!(
                "taking version {version} into use failed: {}",
                ran.said()
            ))),
        }
    }

    /// Takes a version that has its directory into use. The one in use
    /// becomes the one before.
    pub fn activate(&self, version: &ToolVersion) -> Result<(), ToolError> {
        self.point_at(version, true)
    }

    /// Records a version as the one in use, for a tool whose versions
    /// have no directory here because a person installs it elsewhere.
    pub fn record(&self, version: &ToolVersion) -> Result<(), ToolError> {
        self.point_at(version, false)
    }

    /// The version in use and the one before change places.
    pub fn rollback(&self) -> Result<ToolVersion, ToolError> {
        let ran = self.run(&Call::sh(ROLLBACK, &self.with_link(&[self.root.as_str()])))?;
        match ran.code {
            Some(0) => ran
                .stdout
                .trim()
                .parse()
                .map_err(|error| failed(format!("the version before is no version: {error}"))),
            Some(3) => Err(ToolError::NoPrevious),
            Some(4) => Err(failed(
                "the version before is not on disk any more: there is nothing to go back to",
            )),
            _ => Err(failed(format!("going back failed: {}", ran.said()))),
        }
    }

    /// The sha256 of a file on the Arena, as 64 hex digits.
    pub fn sha256(&self, file: &str) -> Result<String, ToolError> {
        let said = self.must("taking the checksum", &Call::sh(SHA256, &[file]))?;
        let sum = said.split_whitespace().next().unwrap_or_default();
        if !is_sha256(sum) {
            return Err(failed(format!("the checksum of {file} is {sum:?}")));
        }
        Ok(sum.to_ascii_lowercase())
    }

    /// What a binary says its version is: `None` when it cannot be run or
    /// says nothing a recipe can read.
    pub fn says(&self, recipe: &dyn Recipe, binary: &str) -> Result<Option<String>, ToolError> {
        Ok(said(recipe, &self.run(&recipe.version_call(binary))?))
    }

    /// The binary of a version.
    pub fn binary(&self, recipe: &dyn Recipe, version: &ToolVersion) -> String {
        format!("{}/{}", self.dir(version), recipe.binary())
    }

    /// The version in use, for a tool whose versions have directories
    /// here: the pointer, held against what the binary there says.
    pub fn in_use(&self, recipe: &dyn Recipe) -> Result<Option<ToolVersion>, ToolError> {
        let Some(version) = self.active()? else {
            return Ok(None);
        };
        let found = self.says(recipe, &self.binary(recipe, &version))?;
        if found.as_deref() != Some(version.as_str()) {
            return Err(ToolError::Drifted {
                expected: version,
                found: found.unwrap_or_else(|| "nothing".to_owned()),
            });
        }
        if let Some(stable) = &self.stable {
            let call = Call::sh(LINKED, &[stable]);
            let names = self.must("reading the stable path of the tool", &call)?;
            let names = names.trim_end_matches('\n');
            if names != self.dir(&version) {
                return Err(ToolError::Drifted {
                    expected: version,
                    found: format!("the link {stable} on {names:?}"),
                });
            }
        }
        Ok(Some(version))
    }

    /// The check of a version that has its directory: first that the
    /// binary there says it is that version, then the recipe's own.
    pub fn check(
        &self,
        recipe: &dyn Recipe,
        version: &ToolVersion,
    ) -> Result<CheckReport, ToolError> {
        if !self.has(version)? {
            return Err(ToolError::NotInstalled {
                version: version.clone(),
            });
        }
        self.check_binary(recipe, &self.binary(recipe, version), version)
    }

    /// The check of a binary that should be `version`.
    pub fn check_binary(
        &self,
        recipe: &dyn Recipe,
        binary: &str,
        version: &ToolVersion,
    ) -> Result<CheckReport, ToolError> {
        let mut report = CheckReport::new();
        let found = self.says(recipe, binary)?;
        let says = if found.as_deref() == Some(version.as_str()) {
            Ok(())
        } else {
            let found = found.unwrap_or_else(|| "nothing".to_owned());
            Err(format!("{binary} says {found:?}, not {version}"))
        };
        let stop = says.is_err();
        report.case("the binary says its version", says);
        if let Some(minimum) = recipe.minimum() {
            let new_enough = minimum.met_by(version.as_str());
            report.case("the version is new enough", new_enough);
        }
        // A binary that is not the version is not asked to do anything.
        if !stop {
            report
                .cases
                .extend(recipe.check(self, binary, version).cases);
        }
        Ok(report)
    }
}

fn said(recipe: &dyn Recipe, ran: &Ran) -> Option<String> {
    if ran.ok() {
        recipe.read_version(&ran.stdout)
    } else {
        None
    }
}

/// Asks a program for its version and holds it against the oldest one its
/// recipe works with: for whoever only looks. `Err` is what is wrong.
pub fn new_enough(
    exec: &dyn ArenaExec,
    arena: &ArenaName,
    recipe: &dyn Recipe,
    program: &str,
) -> Result<String, String> {
    let ran = exec.run(arena, &recipe.version_call(program));
    let ran = ran.map_err(|error| error.to_string())?;
    let version = said(recipe, &ran)
        .ok_or_else(|| "it does not say a version that can be read".to_owned())?;
    if let Some(minimum) = recipe.minimum() {
        minimum.met_by(&version)?;
    }
    Ok(version)
}

/// Whether a text is a sha256 in hex.
pub fn is_sha256(text: &str) -> bool {
    text.len() == 64 && text.chars().all(|c| c.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_platform_is_read_from_what_uname_says() {
        let p = |os, arch| Ok(Platform { os, arch });
        assert_eq!(
            Platform::from_uname("Linux", "x86_64"),
            p(Os::Linux, Arch::X64)
        );
        assert_eq!(
            Platform::from_uname("Linux\n", "aarch64\n"),
            p(Os::Linux, Arch::Arm64)
        );
        assert_eq!(
            Platform::from_uname("Darwin", "arm64"),
            p(Os::MacOs, Arch::Arm64)
        );
        assert_eq!(
            Platform::from_uname("Darwin", "x86_64"),
            p(Os::MacOs, Arch::X64)
        );
        assert_eq!(
            Platform::from_uname("Linux", "amd64"),
            p(Os::Linux, Arch::X64)
        );
    }

    #[test]
    fn a_platform_nobody_named_is_refused_and_never_guessed() {
        for (system, machine) in [
            ("FreeBSD", "amd64"),
            ("Linux", "riscv64"),
            ("Linux", "armv7l"),
            ("", "x86_64"),
            ("Linux", ""),
            ("linux", "x86_64"),
            ("MINGW64_NT-10.0", "x86_64"),
        ] {
            assert!(
                Platform::from_uname(system, machine).is_err(),
                "{system:?} {machine:?}"
            );
        }
    }

    #[test]
    fn a_platform_has_one_name_in_a_configuration() {
        for name in ["linux-x64", "linux-arm64", "macos-x64", "macos-arm64"] {
            assert_eq!(Platform::from_name(name).unwrap().to_string(), name);
        }
        for name in ["linux", "darwin-arm64", "Linux-x64", ""] {
            assert!(Platform::from_name(name).is_err(), "{name:?}");
        }
    }

    #[test]
    fn a_version_is_held_against_the_oldest_one_by_its_numbers() {
        let least = Minimum {
            version: "2.1.295",
            needed_for: "its reports",
        };
        for good in ["2.1.295", "2.1.300", "2.2", "3.0.0", "2.1.295-beta", "10.0"] {
            assert_eq!(least.met_by(good), Ok(()), "{good}");
        }
        for old in ["2.1.294", "2.1.30", "2.1", "2", "1.9.999", "beta", ""] {
            let said = least.met_by(old).expect_err(old);
            assert!(
                said.contains("2.1.295") && said.contains("its reports"),
                "{said}"
            );
        }
    }

    #[test]
    fn a_sha256_is_64_hex_digits() {
        assert!(is_sha256(&"a1".repeat(32)));
        assert!(is_sha256(&"A1".repeat(32)));
        assert!(!is_sha256(&"a1".repeat(31)));
        assert!(!is_sha256(&"g1".repeat(32)));
        assert!(!is_sha256(""));
    }
}
