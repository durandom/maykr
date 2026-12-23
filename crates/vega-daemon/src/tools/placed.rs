//! A tool the daemon cannot install: a person puts it on the host, as an
//! app. The daemon finds it, asks it which version it is, checks it, and
//! records which version it took into use. It never works with one it did
//! not check: when what is there is no longer the version that was
//! recorded, `installed` says so.
//!
//! There is one copy of such a tool, where the person put it. So this is
//! the one kind of tool that cannot keep the version before, and cannot
//! pass the cases of the Tool contract that install: `install` answers
//! what a person must do, and `rollback` that there is nothing to go back
//! to.

use vega_core::{Call, CheckReport, Installed, Tool, ToolError, ToolVersion, Wanted};

use super::{Recipe, Site, failed};

/// Where a person puts the tool.
pub trait PlacedSource: Recipe {
    /// The command that finds the binary: it prints its path on one line,
    /// or nothing when the tool is not there.
    fn locate(&self) -> Call;

    /// What a person must do to get the tool there, or another version
    /// of it.
    fn human(&self, wanted: &Wanted) -> String;
}

/// A tool a person installs.
#[derive(Debug)]
pub struct PlacedTool<S> {
    site: Site,
    source: S,
}

impl<S: PlacedSource> PlacedTool<S> {
    pub fn new(site: Site, source: S) -> Self {
        Self { site, source }
    }

    /// The binary where the person put it, when it is there.
    pub fn located(&self) -> Result<Option<String>, ToolError> {
        let said = self
            .site
            .must("looking for the tool", &self.source.locate())?;
        let path = said.lines().find(|line| !line.trim().is_empty());
        Ok(path.filter(|path| path.starts_with('/')).map(str::to_owned))
    }

    /// The binary and the version it says it is.
    fn found(&self) -> Result<Option<(String, ToolVersion)>, ToolError> {
        let Some(binary) = self.located()? else {
            return Ok(None);
        };
        let Some(says) = self.site.says(&self.source, &binary)? else {
            return Err(failed(format!("{binary} does not say its version")));
        };
        let version = says
            .parse()
            .map_err(|error| failed(format!("{binary} says {says:?}: {error}")))?;
        Ok(Some((binary, version)))
    }
}

impl<S: PlacedSource> Tool for PlacedTool<S> {
    fn installed(&self) -> Result<Option<ToolVersion>, ToolError> {
        let Some(recorded) = self.site.active()? else {
            return Ok(None);
        };
        match self.found()? {
            Some((_, version)) if version == recorded => Ok(Some(recorded)),
            Some((_, version)) => Err(ToolError::Drifted {
                expected: recorded,
                found: version.to_string(),
            }),
            None => Err(ToolError::Drifted {
                expected: recorded,
                found: "nothing".to_owned(),
            }),
        }
    }

    /// The version that is there to be checked. With nothing there, "the
    /// newest": installing it then says what a person must do.
    fn available(&self) -> Result<Wanted, ToolError> {
        Ok(self
            .found()?
            .map_or(Wanted::Newest, |(_, version)| Wanted::Version(version)))
    }

    fn install(&mut self, wanted: &Wanted) -> Result<Installed, ToolError> {
        match (self.found()?, wanted) {
            (Some((_, version)), Wanted::Newest) => Ok(Installed::AlreadyThere(version)),
            (Some((_, version)), Wanted::Version(asked)) if version == *asked => {
                Ok(Installed::AlreadyThere(version))
            }
            _ => Ok(Installed::NotPossible {
                human: self.source.human(wanted),
            }),
        }
    }

    fn check(&self, version: &ToolVersion) -> Result<CheckReport, ToolError> {
        match self.found()? {
            Some((binary, found)) if found == *version => {
                self.site.check_binary(&self.source, &binary, version)
            }
            _ => Err(ToolError::NotInstalled {
                version: version.clone(),
            }),
        }
    }

    fn activate(&mut self, version: &ToolVersion) -> Result<(), ToolError> {
        match self.found()? {
            Some((_, found)) if found == *version => self.site.record(version),
            _ => Err(ToolError::NotInstalled {
                version: version.clone(),
            }),
        }
    }

    fn rollback(&mut self) -> Result<ToolVersion, ToolError> {
        // The version before is not on disk: the person's install
        // replaced it.
        self.site.active()?;
        Err(ToolError::NoPrevious)
    }
}
