//! The Tool facade: what maykr needs from whatever puts a tool an adapter
//! drives on a host, checks it and takes it into use. And the Backup
//! facade: the copy of the work that is made before the tool that holds
//! the work is changed.
//!
//! A tool is a program of somebody else's: the work store's tool, the
//! mux's, the harness. The daemon puts every one of them where it is
//! needed itself, each version in a directory of its own, and asks each
//! the same three questions: which version is there, can it be installed,
//! does it pass its check. Nobody pins a version from outside.

use std::fmt;

use thiserror::Error;

use crate::ParseError;
use crate::text::check_slug;

/// The most bytes the version of a tool may have.
const VERSION_MAX: usize = 64;

text_newtype!(
    /// The name of a tool, by what it is for: `work-store`, `mux`,
    /// `harness`. A slug.
    ToolName,
    "tool name",
    check_slug
);

text_newtype!(
    /// The version of a tool, as the tool itself says it: letters, digits,
    /// dots, dashes, underscores and plus signs, starting with a letter or
    /// a digit, at most 64 bytes. It names a directory, so it holds
    /// nothing a path could be built from.
    ToolVersion,
    "tool version",
    check_version
);

fn check_version(what: &'static str, text: &str) -> Result<(), ParseError> {
    let Some(first) = text.chars().next() else {
        return Err(ParseError::Empty { what });
    };
    if !first.is_ascii_alphanumeric() {
        return Err(ParseError::BadChar { what, found: first });
    }
    let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+');
    if let Some(found) = text.chars().find(|c| !allowed(*c)) {
        return Err(ParseError::BadChar { what, found });
    }
    if text.len() > VERSION_MAX {
        return Err(ParseError::TooLong {
            what,
            max: VERSION_MAX,
        });
    }
    Ok(())
}

/// Which version could be had.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wanted {
    /// This one.
    Version(ToolVersion),
    /// Where the tool comes from says only "the newest". Which version
    /// that is, is known once it is on disk.
    Newest,
}

impl fmt::Display for Wanted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Version(version) => write!(f, "{version}"),
            Self::Newest => f.write_str("the newest"),
        }
    }
}

/// What `install` found or did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Installed {
    /// The version is on disk now, in a directory of its own. Nothing was
    /// taken into use.
    New(ToolVersion),
    /// The version was on disk already. Nothing was done.
    AlreadyThere(ToolVersion),
    /// The daemon cannot install this tool here. `human` says what a
    /// person must do. Nothing was done.
    NotPossible { human: String },
}

/// One case of a check: what was tried, and why it failed when it did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckCase {
    pub name: String,
    pub failure: Option<String>,
}

/// What the check of one version of a tool found, case by case.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CheckReport {
    pub cases: Vec<CheckCase>,
}

impl CheckReport {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records one case.
    pub fn case(&mut self, name: &str, result: Result<(), String>) -> &mut Self {
        self.cases.push(CheckCase {
            name: name.to_owned(),
            failure: result.err(),
        });
        self
    }

    /// Whether the version may be taken into use: every case passed, and
    /// there was at least one. A check that tried nothing proves nothing.
    pub fn passed(&self) -> bool {
        !self.cases.is_empty() && self.cases.iter().all(|case| case.failure.is_none())
    }

    /// The cases that failed.
    pub fn failures(&self) -> Vec<CheckCase> {
        let failed = self.cases.iter().filter(|case| case.failure.is_some());
        failed.cloned().collect()
    }
}

/// Why a tool did not do what it was asked.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ToolError {
    /// The place the tool lives in could not be asked. Nothing is known
    /// and nothing was changed there.
    #[error("the tool cannot be asked: {reason}")]
    Unavailable { reason: String },

    /// The version is not on disk.
    #[error("version {version} is not installed")]
    NotInstalled { version: ToolVersion },

    /// There is no version before the one in use to go back to.
    #[error("there is no version before this one to go back to")]
    NoPrevious,

    /// What lies where the version in use should be is something else: it
    /// was changed past the daemon. It is not what was checked.
    #[error("version {expected} was taken into use, and what is there says {found:?}")]
    Drifted {
        expected: ToolVersion,
        found: String,
    },

    /// A step failed. Nothing was taken into use.
    #[error("{reason}")]
    Failed { reason: String },
}

/// The Tool facade: one tool on one host.
///
/// Every version lives in a directory of its own, and at most one of them
/// is in use. The facade holds no policy: whether a version may be taken
/// into use is decided before `activate` is called. What it guards is the
/// disk: installing changes nothing that is in use, and no verb removes a
/// version.
pub trait Tool {
    /// The version in use, or none. It is what the tool there says of
    /// itself, not what its directory is called.
    fn installed(&self) -> Result<Option<ToolVersion>, ToolError>;

    /// The version that could be installed.
    fn available(&self) -> Result<Wanted, ToolError>;

    /// Puts a version on disk, in a directory of its own, and says which.
    /// Nothing is taken into use. Safe to repeat.
    fn install(&mut self, wanted: &Wanted) -> Result<Installed, ToolError>;

    /// The same in pieces, for a daemon others wait for: does one piece of
    /// it and gives what `install` gives with the last one, `None` while
    /// there is more to do. After an error, or for another version, the
    /// next call begins anew. Where nothing says otherwise there is one
    /// piece.
    fn install_piece(&mut self, wanted: &Wanted) -> Result<Option<Installed>, ToolError> {
        self.install(wanted).map(Some)
    }

    /// Runs the tool's acceptance check on a version that is on disk. It
    /// works in a throwaway place and takes nothing into use.
    fn check(&self, version: &ToolVersion) -> Result<CheckReport, ToolError>;

    /// Takes a version that is on disk into use. The one that was in use
    /// stays on disk and becomes the one to go back to. Activating the
    /// version in use changes nothing.
    fn activate(&mut self, version: &ToolVersion) -> Result<(), ToolError>;

    /// Takes the version before the one in use into use again, and says
    /// which. The two change places: the one left stays on disk.
    fn rollback(&mut self) -> Result<ToolVersion, ToolError>;
}

/// Why a backup could not be made or did not prove good.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BackupError {
    /// The copy could not be made. Whether a part of one lies there is not
    /// known; it is no backup.
    #[error("the backup could not be made: {reason}")]
    Failed { reason: String },

    /// The copy was restored into a throwaway place and is not the work:
    /// it is no backup.
    #[error("the backup {backup} does not restore to the work it was made of: {reason}")]
    NotRestorable { backup: String, reason: String },
}

/// The Backup facade: a copy of the work, proven by restoring it.
///
/// The work lives on one host. Before the tool that holds it is changed,
/// the daemon copies it and restores the copy once, into a place that is
/// thrown away, to see that it holds what the work holds.
pub trait Backup {
    /// Copies the work as it is now and gives the name of the copy.
    fn take(&mut self) -> Result<String, BackupError>;

    /// The same in pieces, for a daemon others wait for: does one piece of
    /// it and gives the name of the copy with the last one, `None` while
    /// there is more to do. After an error the next call begins anew. The
    /// caller sees to it that the work is not written to from the first
    /// piece on. Where nothing says otherwise there is one piece.
    fn take_piece(&mut self) -> Result<Option<String>, BackupError> {
        self.take().map(Some)
    }

    /// Restores the copy into a throwaway place and compares it with the
    /// work. Only a copy that restores to the same work is a backup.
    fn verify(&self, backup: &str) -> Result<(), BackupError>;
}
