//! A tool whose maker ships an installer of its own that works in the
//! home of the user who runs it.
//!
//! The installer decides where the tool lands, and may replace what was
//! there. So what it left is copied into the directory of the version the
//! binary says it is, and that copy is what the daemon checks and uses:
//! the version before stays on disk whatever the next run of the
//! installer does to its own place.

use vega_core::{Call, CheckReport, Installed, Tool, ToolError, ToolVersion, Wanted};

use super::{Platform, Recipe, Site, failed};

/// What a recipe says must be run to install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallPlan {
    /// These commands, in order; each must end well.
    Run(Vec<Call>),
    /// The daemon cannot install the tool on this platform; a person
    /// must, and this is what they do.
    NotPossible { human: String },
}

/// How the maker's installer is run.
pub trait InstallerSource: Recipe {
    /// What could be installed: a version when the adapter names one,
    /// else the newest.
    fn offered(&self) -> Wanted;

    /// The commands that install. `staging` is an empty directory for
    /// what they fetch; `in_use` is the binary of the version in use,
    /// when there is one: a tool may be asked to update itself.
    fn plan(
        &self,
        wanted: &Wanted,
        platform: Platform,
        staging: &str,
        in_use: Option<&str>,
    ) -> Result<InstallPlan, String>;

    /// Where the installer leaves the binary, in the home of the user.
    fn landed(&self, home: &str) -> String;
}

/// Copies what the installer left, following a link, into the directory
/// that is to become the version's.
const TAKE: &str = r#"set -eu
mkdir -p "$2"
cp -L "$1" "$2/$3"
chmod 0755 "$2/$3""#;

/// A tool that its maker's installer puts into the user's home.
#[derive(Debug)]
pub struct InstallerTool<S> {
    site: Site,
    source: S,
}

impl<S: InstallerSource> InstallerTool<S> {
    pub fn new(site: Site, source: S) -> Self {
        Self { site, source }
    }

    pub fn site(&self) -> &Site {
        &self.site
    }

    fn run_installer(&self, wanted: &Wanted, staging: &str) -> Result<Installed, ToolError> {
        let platform = self.site.platform()?;
        // The binary in use, when it is what was taken into use.
        let in_use = match self.site.in_use(&self.source) {
            Ok(Some(version)) => Some(self.site.binary(&self.source, &version)),
            Ok(None) | Err(ToolError::Drifted { .. }) => None,
            Err(error) => return Err(error),
        };
        let plan = self
            .source
            .plan(wanted, platform, staging, in_use.as_deref())
            .map_err(failed)?;
        let calls = match plan {
            InstallPlan::Run(calls) => calls,
            InstallPlan::NotPossible { human } => return Ok(Installed::NotPossible { human }),
        };
        for call in &calls {
            self.site.must("the installer", call)?;
        }

        let landed = self.source.landed(&self.site.home()?);
        let out = format!("{staging}/out");
        let take = Call::sh(TAKE, &[landed.as_str(), out.as_str(), self.source.binary()]);
        self.site.must("copying what the installer left", &take)?;
        let binary = format!("{out}/{}", self.source.binary());
        let Some(says) = self.site.says(&self.source, &binary)? else {
            return Err(failed(format!(
                "what the installer left at {landed} does not say its version"
            )));
        };
        let version: ToolVersion = says.parse().map_err(|error| {
            failed(format!(
                "what the installer left at {landed} says {says:?}: {error}"
            ))
        })?;
        if let Wanted::Version(asked) = wanted
            && *asked != version
        {
            return Err(failed(format!(
                "version {asked} was asked for and the installer left {version}"
            )));
        }
        if self.site.has(&version)? {
            return Ok(Installed::AlreadyThere(version));
        }
        self.site.admit(&out, &version)?;
        Ok(Installed::New(version))
    }
}

impl<S: InstallerSource> Tool for InstallerTool<S> {
    fn installed(&self) -> Result<Option<ToolVersion>, ToolError> {
        self.site.in_use(&self.source)
    }

    fn available(&self) -> Result<Wanted, ToolError> {
        // Asked, so that a place that cannot be reached says so here too.
        self.site.active()?;
        Ok(self.source.offered())
    }

    fn install(&mut self, wanted: &Wanted) -> Result<Installed, ToolError> {
        if let Wanted::Version(version) = wanted
            && self.site.has(version)?
        {
            return Ok(Installed::AlreadyThere(version.clone()));
        }
        let staging = self.site.stage("installer")?;
        let done = self.run_installer(wanted, &staging);
        self.site.discard(&staging);
        done
    }

    fn check(&self, version: &ToolVersion) -> Result<CheckReport, ToolError> {
        self.site.check(&self.source, version)
    }

    fn activate(&mut self, version: &ToolVersion) -> Result<(), ToolError> {
        self.site.activate(version)
    }

    fn rollback(&mut self) -> Result<ToolVersion, ToolError> {
        self.site.rollback()
    }
}
