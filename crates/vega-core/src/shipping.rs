//! The Shipping facade: where a copy of the work goes that must outlive
//! the daemon's host.
//!
//! A copy is a directory of files, whole and never changed again once it
//! was made. It is named by its Project and by a name of its own, which
//! says when it was made: the names of the copies of a Project sort by
//! age. A target holds what was shipped to it until it is told to remove
//! it, and it never takes a part of a copy for a copy.

use std::path::Path;

use thiserror::Error;

use crate::ProjectKey;

/// Why a target did not do what it was asked.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ShipError {
    /// The target could not be asked. Nothing is known of what it holds.
    #[error("the backup target {target} cannot be reached: {reason}")]
    Unreachable { target: String, reason: String },

    /// The target holds no copy of that name.
    #[error("the backup target holds no copy {name} of project {project}")]
    NoCopy { project: ProjectKey, name: String },

    /// The step failed. What lies at the target under the name is no copy.
    #[error("{reason}")]
    Failed { reason: String },
}

/// The Shipping facade. See the head of this file.
///
/// It can be handed to another thread: a target that does not answer must
/// not hold up whoever waits for it.
pub trait Shipping: Send {
    /// The target, in the words the configuration names it with.
    fn target(&self) -> String;

    /// Copies the directory `from` to the target under this name. When it
    /// comes back well, the whole copy is there and was compared with
    /// `from`. Safe to repeat: a copy that is there and is the same is
    /// left as it is; another one under the same name is not overwritten.
    fn ship(&mut self, project: &ProjectKey, name: &str, from: &Path) -> Result<(), ShipError>;

    /// The names of the whole copies of a Project, oldest first.
    fn held(&self, project: &ProjectKey) -> Result<Vec<String>, ShipError>;

    /// Removes a copy. Safe to repeat.
    fn remove(&mut self, project: &ProjectKey, name: &str) -> Result<(), ShipError>;

    /// Brings a copy back into `to`, where nothing is yet.
    fn fetch(&self, project: &ProjectKey, name: &str, to: &Path) -> Result<(), ShipError>;
}

/// Whether a text can name a copy: letters, digits, dashes and
/// underscores, at most 64. It names a directory, so it holds nothing a
/// path could be built from.
pub fn is_copy_name(name: &str) -> bool {
    let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    !name.is_empty() && name.len() <= 64 && name.chars().all(allowed)
}
