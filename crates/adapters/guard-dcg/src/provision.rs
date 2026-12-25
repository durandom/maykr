//! The guard's tool as a tool the daemon manages: which version, where it
//! comes from, and what must hold before it is taken into use.
//!
//! The version stands here and in no configuration. The rules of the tool
//! change with every version, and what this one lets go and stops was looked
//! at command by command (`tests/table.txt`). Another version comes with
//! another look at the table, and with a change of this file. Until then its
//! answers are none, so it does not pass the check here either.

use maykr_core::{Call, CheckReport, ToolVersion};
use maykr_daemon::tools::{
    Minimum, Origin, Platform, Recipe, Release, ReleaseFile, ReleaseTool, Site,
};

use crate::there::{TRIAL, judged};

/// The name of the tool, as the daemon and its configuration have it.
pub const TOOL_NAME: &str = "dcg";

/// The version the table was asked with, and the only one that is asked.
pub(crate) const VERSION: &str = "0.18.1";

/// Where its archives lie.
const ADDRESS: &str =
    "https://github.com/Dicklesworthstone/destructive_command_guard/releases/download/v0.18.1";

/// The archive for each platform, with the checksum its makers publish.
const FILES: [(&str, &str, &str); 4] = [
    (
        "linux-arm64",
        "dcg-aarch64-unknown-linux-gnu.tar.xz",
        "37f5d83efbcc270bf6d9cf6619a2fce2cfd76c1af7121c5bec75f6bfd8c7733b",
    ),
    (
        "linux-x64",
        "dcg-x86_64-unknown-linux-musl.tar.xz",
        "ef067df4607f3abfd2da467a28048b8da6a91790f4ad9b51b9f95c14a70ad53a",
    ),
    (
        "macos-arm64",
        "dcg-aarch64-apple-darwin.tar.xz",
        "352f2413806c1361b8859f90d4d851fd23bf90001f32a1c49a23dc33ec1f02ab",
    ),
    (
        "macos-x64",
        "dcg-x86_64-apple-darwin.tar.xz",
        "8f5ce3d72d6c8205ba29341867bf203fe23d6d1f47a796b6af9ffa3ba9968068",
    ),
];

/// The release maykr places on an Arena. The Arena fetches it, and nothing
/// of an archive with another checksum is placed.
pub fn release() -> Release {
    let files = FILES.iter().map(|(platform, file, sha256)| {
        let platform = Platform::from_name(platform).expect("a platform maykr knows");
        let file = ReleaseFile {
            file: (*file).to_owned(),
            sha256: (*sha256).to_owned(),
        };
        (platform, file)
    });
    Release {
        version: VERSION.parse().expect("a version"),
        from: Origin::Address(ADDRESS.to_owned()),
        files: files.collect(),
    }
}

/// The tool on one Arena.
pub type DcgTool = ReleaseTool<DcgRelease>;

/// The tool on the Arena of `site`, placed from its release.
pub fn dcg_tool(site: Site) -> DcgTool {
    ReleaseTool::new(site, DcgRelease, TOOL_NAME, Some(release()))
}

/// What the tool is: one program, which says its version and must be a
/// guard.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DcgRelease;

impl Recipe for DcgRelease {
    fn binary(&self) -> &str {
        TOOL_NAME
    }

    fn minimum(&self) -> Option<Minimum> {
        // An older one takes the name of a group it does not have in
        // silence, and stops nothing of it.
        Some(Minimum {
            version: VERSION,
            needed_for: "the rules maykr ships",
        })
    }

    fn version_call(&self, binary: &str) -> Call {
        Call::new(binary, &["--version"])
    }

    fn read_version(&self, said: &str) -> Option<String> {
        // One word. The rest of what it says goes to the other stream.
        let mut words = said.split_whitespace();
        let version = words.next()?;
        let digit = version.starts_with(|c: char| c.is_ascii_digit());
        (digit && words.next().is_none()).then(|| version.to_owned())
    }

    fn check(&self, site: &Site, binary: &str, _: &ToolVersion) -> CheckReport {
        let mut report = CheckReport::new();
        let mut run = |call: &Call| site.run(call).map_err(|error| error.to_string());
        for (command, may_run) in TRIAL {
            let name = if may_run {
                format!("it lets `{command}` go")
            } else {
                format!("it stops `{command}`")
            };
            report.case(&name, judged(binary, command, may_run, &mut run));
        }
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_is_the_one_word_it_prints() {
        for (said, version) in [
            ("0.18.1\n", Some("0.18.1")),
            ("1.0.0-rc.1", Some("1.0.0-rc.1")),
            ("", None),
            ("dcg 0.18.1", None),
            ("0.18.1 (abc)", None),
            ("unknown", None),
        ] {
            assert_eq!(
                DcgRelease.read_version(said).as_deref(),
                version,
                "{said:?}"
            );
        }
    }
}
