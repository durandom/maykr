//! The harness of one Arena: the daemon's own host, or another one.

use std::path::Path;

use maykr_core::harness::{Ask, Plan};
use maykr_core::harness_config::{Applied, ConfigError, Drift, Host, Profile, Rendered, Trusted};
use maykr_core::{Harness, HarnessConfig, HarnessError};
use maykr_daemon::ArenaFiles;
use maykr_harness_files::host::From;

use crate::{ClaudeHarness, config, trust};

/// The harness as one Arena has it. Its program and the `PATH` of its
/// sessions are paths of that Arena. A plan is made without a look at any
/// disk; what the harness of a user trusts is read and written where the
/// user is.
#[derive(Debug, Clone)]
pub struct ArenaHarness {
    harness: ClaudeHarness,
    /// The way to the files of the Arena, when it is not this host.
    files: Option<ArenaFiles>,
}

impl ArenaHarness {
    /// The harness of an Arena that is this host.
    pub fn here(harness: ClaudeHarness) -> Self {
        Self {
            harness,
            files: None,
        }
    }

    /// The harness of an Arena that is another host.
    pub fn on(harness: ClaudeHarness, files: ArenaFiles) -> Self {
        Self {
            harness,
            files: Some(files),
        }
    }

    /// The configuration of a user on another host is looked at and not
    /// written yet: said, and never answered as "done".
    fn only_here(&self) -> Result<&ClaudeHarness, ConfigError> {
        match &self.files {
            None => Ok(&self.harness),
            Some(files) => Err(ConfigError::Refused {
                reason: format!(
                    "the configuration of a user on the arena {}, which is another host, is not written yet",
                    files.arena()
                ),
            }),
        }
    }
}

impl Harness for ArenaHarness {
    fn plan(&self, ask: &Ask) -> Result<Plan, HarnessError> {
        self.harness.plan(ask)
    }
}

impl HarnessConfig for ArenaHarness {
    fn render(&self, ask: &Ask) -> Result<Rendered, ConfigError> {
        self.harness.render(ask)
    }

    fn drift(&self, profile: &Profile, host: &Host) -> Result<Vec<Drift>, ConfigError> {
        match &self.files {
            None => self.harness.drift(profile, host),
            Some(files) => config::drift(From::There(files), profile, host),
        }
    }

    fn apply(&self, profile: &Profile, host: &Host) -> Result<Applied, ConfigError> {
        self.only_here()?.apply(profile, host)
    }

    fn trust(&self, host: &Host, dir: &Path) -> Result<Trusted, ConfigError> {
        match &self.files {
            None => self.harness.trust(host, dir),
            Some(files) => trust::trust_on(files, &trust::state_file(host), dir, &host.home),
        }
    }
}
