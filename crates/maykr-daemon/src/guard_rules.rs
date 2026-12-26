//! What the guard is told about the commands of a Session, read from the
//! configuration tree of the daemon's home and from nowhere else.
//!
//! ```text
//! <config>/guard.toml                      for every Project
//! <config>/projects/<project>/guard.toml   for one, laid over that
//! ```
//!
//! Without the first file the rules maykr ships count: it is never "no
//! guard". The groups of rules and the clean directories of the two add up,
//! and for a single rule the word of the Project wins. No Arena has a say.

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use maykr_core::{GuardRules, ProjectKey};

use crate::{FilesError, Home};

/// The name of the file, in the configuration tree and in a Project's.
pub const GUARD_RULES: &str = "guard.toml";

fn read(path: PathBuf) -> Result<Option<GuardRules>, FilesError> {
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        // A link that leads nowhere is no missing file: something is declared,
        // and nobody can say what.
        Err(error) if error.kind() == ErrorKind::NotFound && path.is_symlink() => {
            let reason = "it is a link that leads nowhere".to_owned();
            return Err(FilesError::Unreadable { path, reason });
        }
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            let reason = error.to_string();
            return Err(FilesError::Unreadable { path, reason });
        }
    };
    let rules = GuardRules::parse(&text);
    rules
        .map(Some)
        .map_err(|reason| FilesError::Invalid { path, reason })
}

/// The rules for the Sessions of a Project, or, without one, those that
/// count for all. `shipped` counts where there is no file for all.
pub fn load(
    home: &Home,
    project: Option<&ProjectKey>,
    shipped: GuardRules,
) -> Result<GuardRules, FilesError> {
    let mut rules = read(home.config().join(GUARD_RULES))?.unwrap_or(shipped);
    if let Some(project) = project
        && let Some(own) = read(home.project_config(project).join(GUARD_RULES))?
    {
        rules.packs.extend(own.packs);
        rules.clean.extend(own.clean);
        rules.rules.extend(own.rules);
    }
    Ok(rules)
}
