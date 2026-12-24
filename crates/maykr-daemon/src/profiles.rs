//! The declared configuration of a harness, read from the configuration
//! tree of the daemon's home: one file per layer.
//!
//! ```text
//! <config>/harness/<harness>.toml                              global
//! <config>/projects/<project>/harness/<harness>.toml           Project
//! <config>/projects/<project>/harness/<harness>/<role>.toml    Role
//! ```
//!
//! A layer without a file declares nothing. The format of a file is that
//! of `maykr_core::harness_config::Profile::parse`: every key is marked
//! managed, fleeting or secret, and a secret has no value.
//!
//! The adapter of a harness ships the global layer to start from: it
//! knows the keys of its harness.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use maykr_core::harness_config::{Layers, Profile};
use maykr_core::{ProjectKey, RoleName};

use crate::{FilesError, Home};

/// The directory of the profiles, in the configuration tree and in the
/// configuration of a Project.
pub const HARNESS: &str = "harness";

/// Whether a text can name a harness: it names files, so it is lowercase
/// letters, digits and dashes, and starts with none of the last.
pub fn is_harness_name(name: &str) -> bool {
    let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    !name.is_empty() && !name.starts_with('-') && name.chars().all(allowed)
}

/// The file of the global layer of a harness.
pub fn global_file(home: &Home, harness: &str) -> PathBuf {
    home.config().join(HARNESS).join(format!("{harness}.toml"))
}

fn layer(path: &Path) -> Result<Profile, FilesError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Profile::default()),
        Err(error) => {
            return Err(FilesError::Unreadable {
                path: path.to_owned(),
                reason: error.to_string(),
            });
        }
    };
    Profile::parse(&text).map_err(|error| FilesError::Invalid {
        path: path.to_owned(),
        reason: error.to_string(),
    })
}

/// The global layer of a harness: what is declared for every host. `None`:
/// its file is not there.
pub fn global(home: &Home, harness: &str) -> Result<Option<Profile>, FilesError> {
    let path = global_file(home, harness);
    if !path.exists() {
        return Ok(None);
    }
    layer(&path).map(Some)
}

/// The three layers of the configuration of `harness` for the Sessions of
/// one role of one Project.
pub fn layers(
    home: &Home,
    project: &ProjectKey,
    role: &RoleName,
    harness: &str,
) -> Result<Layers, FilesError> {
    let of_project = home.project_config(project).join(HARNESS);
    if !is_harness_name(harness) {
        return Err(FilesError::Invalid {
            path: of_project,
            reason: format!("{harness:?} is not the name of a harness"),
        });
    }
    Ok(Layers {
        global: layer(&global_file(home, harness))?,
        project: layer(&of_project.join(format!("{harness}.toml")))?,
        role: layer(&of_project.join(harness).join(format!("{role}.toml")))?,
    })
}
