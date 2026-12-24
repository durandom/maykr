//! How git on an Arena is checked. The daemon never installs it: every
//! system has its own way to git, and all of them need root or a package
//! manager. It is found where the configuration says, asked for its
//! version and held against the oldest one that works.

use maykr_core::{Call, CheckReport, ToolVersion};
use maykr_daemon::tools::{Minimum, Recipe, Site};

/// The name of the tool, as the daemon lists it.
pub const TOOL_NAME: &str = "git";

/// The same version as `OLDEST_GIT`, for whoever checks the tool.
pub const OLDEST: Minimum = Minimum {
    version: "2.38",
    needed_for: "landing, which merges without a working tree",
};

/// What a person does about it.
pub const HUMAN: &str =
    "install git 2.38 or newer with the system's own means, or name another one";

/// What the daemon needs to know to check git.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GitRelease;

impl Recipe for GitRelease {
    fn binary(&self) -> &str {
        TOOL_NAME
    }

    fn minimum(&self) -> Option<Minimum> {
        Some(OLDEST)
    }

    fn version_call(&self, binary: &str) -> Call {
        Call::new(binary, &["version"])
    }

    /// `git version 2.54.0 (Apple Git-157)`.
    fn read_version(&self, said: &str) -> Option<String> {
        let version = said.trim().strip_prefix("git version ")?;
        version.split_whitespace().next().map(str::to_owned)
    }

    /// Nothing beside the version.
    fn check(&self, _: &Site, _: &str, _: &ToolVersion) -> CheckReport {
        CheckReport::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::is_new_enough;

    #[test]
    fn the_tool_and_the_adapter_agree_on_the_oldest_git() {
        for said in [
            "git version 2.38.0\n",
            "git version 2.54.0 (Apple Git-157)",
            "git version 3.0",
            "git version 2.37.9",
            "git version 1.99",
            "git version 2.38.1.windows.1",
        ] {
            let version = GitRelease.read_version(said).unwrap();
            assert_eq!(
                OLDEST.met_by(&version).is_ok(),
                is_new_enough(said),
                "{said}"
            );
        }
        assert_eq!(GitRelease.read_version("no git"), None);
    }
}
