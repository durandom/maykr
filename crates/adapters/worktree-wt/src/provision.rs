//! `wt` as a tool the daemon manages: found, asked for its version,
//! checked, and recorded. The daemon does not install it.
//!
//! worktrunk is installed by the package manager of the host or by
//! `cargo`, as its documentation says:
//!
//! - **macOS and Linux:** `brew install worktrunk` (Homebrew).
//! - **Arch Linux:** `pacman -S worktrunk`.
//! - **Any host with a Rust toolchain:** `cargo install worktrunk`.
//! - **conda:** `conda install -c conda-forge worktrunk`.
//! - **Windows:** `winget install max-sixty.worktrunk`.
//!
//! Its releases are archives per platform, too; an install by the daemon
//! from those (as `maykr_daemon::tools::ArchiveTool` does it, with the
//! published checksum) is not built: the names of the archives and of
//! their checksum file were not looked up without a network.
//!
//! The check asks the binary for the help of every command the adapter
//! runs, and looks for the flags the adapter passes. It touches no
//! repository and reads no configuration.

use maykr_core::{Call, CheckReport, ToolVersion, Wanted};
use maykr_daemon::tools::{PlacedSource, PlacedTool, Recipe, Site};

/// The name of the tool, as the daemon lists it.
pub const TOOL_NAME: &str = "wt";

/// The file of the tool.
const BINARY: &str = "wt";

/// Where a package manager or `cargo` puts the binary. `$HOME` is the home
/// of the Arena's user.
pub const PLACES: &[&str] = &[
    "/opt/homebrew/bin/wt",
    "/usr/local/bin/wt",
    "/home/linuxbrew/.linuxbrew/bin/wt",
    "$HOME/.cargo/bin/wt",
    "$HOME/.local/bin/wt",
    "/usr/bin/wt",
];

/// Prints the first of the places that holds a program. The places are
/// the words after the script; `$HOME` in one is the home.
const LOCATE: &str = r#"for place in "$@"; do
    case $place in '$HOME'/*) place=$HOME/${place#*/} ;; esac
    if [ -f "$place" ] && [ -x "$place" ]; then
        printf '%s\n' "$place"
        exit 0
    fi
done"#;

/// The commands the adapter runs, and the flags it passes to each: what a
/// version must have to be taken into use.
pub const USED: &[(&[&str], &[&str])] = &[
    (
        &["switch"],
        &[
            "--create",
            "--base",
            "--path",
            "--no-hooks",
            "--no-cd",
            "--format",
        ],
    ),
    (
        &["remove"],
        &[
            "--foreground",
            "--force-delete",
            "--force",
            "--no-hooks",
            "--format",
        ],
    ),
    (&["hook"], &["pre-start", "post-start"]),
    (&["hook", "post-start"], &["--foreground"]),
    (&["config", "approvals"], &["list", "add"]),
    (&["config", "approvals", "list"], &["--format"]),
    (&["config", "approvals", "add"], &["--yes"]),
];

/// Reads the version out of what `wt --version` writes: `wt v0.85.1`.
pub fn read_version(said: &str) -> Option<String> {
    let mut words = said.lines().next()?.split_whitespace();
    match (words.next(), words.next(), words.next()) {
        (Some("wt"), Some(version), None) => {
            let version = version.strip_prefix('v').unwrap_or(version);
            let plain = version.starts_with(|c: char| c.is_ascii_digit());
            plain.then(|| version.to_owned())
        }
        _ => None,
    }
}

/// Whether a help text names a flag or a command as a word of its own.
fn names(help: &str, word: &str) -> bool {
    let part = |c: char| c.is_ascii_alphanumeric() || c == '-';
    help.match_indices(word).any(|(at, _)| {
        let before = help[..at].chars().next_back();
        let after = help[at + word.len()..].chars().next();
        !before.is_some_and(part) && !after.is_some_and(part)
    })
}

/// What the daemon needs to know to find `wt` and to check a version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WtRelease {
    places: Vec<String>,
}

impl Default for WtRelease {
    fn default() -> Self {
        Self::new()
    }
}

impl WtRelease {
    pub fn new() -> Self {
        Self {
            places: PLACES.iter().map(|place| (*place).to_owned()).collect(),
        }
    }

    /// The same, looking for the binary in these places and no others.
    #[must_use]
    pub fn in_places(mut self, places: &[&str]) -> Self {
        self.places = places.iter().map(|place| (*place).to_owned()).collect();
        self
    }
}

/// A call of the binary that reads nothing of a person and paints nothing.
fn asked(binary: &str, args: &[&str]) -> Call {
    Call::new(binary, args).env("NO_COLOR", "1")
}

impl Recipe for WtRelease {
    fn binary(&self) -> &str {
        BINARY
    }

    fn version_call(&self, binary: &str) -> Call {
        asked(binary, &["--version"])
    }

    fn read_version(&self, said: &str) -> Option<String> {
        read_version(said)
    }

    fn check(&self, site: &Site, binary: &str, _: &ToolVersion) -> CheckReport {
        let mut report = CheckReport::new();
        for (command, flags) in USED {
            let mut args = command.to_vec();
            args.push("--help");
            let name = format!("wt {} has {}", command.join(" "), flags.join(", "));
            let result = match site.run(&asked(binary, &args)) {
                Err(error) => Err(error.to_string()),
                Ok(ran) if !ran.ok() => Err(format!("wt {} failed", args.join(" "))),
                Ok(ran) => {
                    let help = format!("{}\n{}", ran.stdout, ran.stderr);
                    let lacks: Vec<&str> = flags
                        .iter()
                        .copied()
                        .filter(|flag| !names(&help, flag))
                        .collect();
                    if lacks.is_empty() {
                        Ok(())
                    } else {
                        Err(format!("its help does not name {}", lacks.join(", ")))
                    }
                }
            };
            let stop = result.is_err();
            report.case(&name, result);
            if stop {
                break;
            }
        }
        report
    }
}

impl PlacedSource for WtRelease {
    fn locate(&self) -> Call {
        let places: Vec<&str> = self.places.iter().map(String::as_str).collect();
        Call::sh(LOCATE, &places)
    }

    fn human(&self, wanted: &Wanted) -> String {
        let which = match wanted {
            Wanted::Version(version) => format!("version {version} of worktrunk"),
            Wanted::Newest => "worktrunk".to_owned(),
        };
        format!(
            "The daemon does not install this tool. Install {which} on the Arena as its documentation says: `brew install worktrunk` on macOS and Linux, `pacman -S worktrunk` on Arch Linux, or `cargo install worktrunk` with a Rust toolchain. Then run the check again."
        )
    }
}

/// `wt` on one Arena: found where a person or a package manager put it,
/// checked, and recorded.
pub type WtTool = PlacedTool<WtRelease>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_is_read_from_the_one_line_wt_writes() {
        assert_eq!(read_version("wt v0.85.1\n").as_deref(), Some("0.85.1"));
        assert_eq!(read_version("wt 1.2.0").as_deref(), Some("1.2.0"));
        for other in [
            "",
            "wt",
            "wt vnext",
            "worktrunk v0.85.1",
            "wt v0.85.1 (abc)",
        ] {
            assert_eq!(read_version(other), None, "{other:?}");
        }
    }

    #[test]
    fn a_flag_is_named_only_as_a_word_of_its_own() {
        let help = "  -D, --force-delete\n  -f, --force\n      --no-hooks\n  pre-start   Run pre-start hooks\n";
        for word in ["--force-delete", "--force", "--no-hooks", "pre-start"] {
            assert!(names(help, word), "{word}");
        }
        // Part of another flag is not the flag.
        assert!(!names("      --force-delete\n", "--force"));
        assert!(!names("      --no-hooks-at-all\n", "--no-hooks"));
        assert!(!names("  post-start-all\n", "post-start"));
        assert!(!names("", "--yes"));
    }
}
