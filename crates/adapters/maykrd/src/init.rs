//! `maykrd init`: puts the defaults maykr ships where the configuration has
//! none yet. The configuration tree is the Slayer's: this is the one
//! command of the daemon that writes into it, it runs only when the
//! Slayer runs it, and it never changes a file that is there.

use std::fs;
use std::io::Write;
use std::path::Path;

use maykr_core::ProjectKey;
use maykr_daemon::files::{DEFAULT_ROLES, ROLES};
use maykr_daemon::{Home, profiles};
use maykr_harness_claude::{NAME as HARNESS, PROFILE};

/// Writes `text` to `path` unless something is there. Says what it did.
fn place(path: &Path, text: &str) -> Result<String, String> {
    let failed = |error: std::io::Error| format!("{} cannot be written: {error}", path.display());
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(failed)?;
    }
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(mut file) => {
            file.write_all(text.as_bytes()).map_err(failed)?;
            Ok(format!("written  {}", path.display()))
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            Ok(format!("kept     {}", path.display()))
        }
        Err(error) => Err(failed(error)),
    }
}

/// Writes the shipped configuration of the harness, and for `project` the
/// shipped role files, each only where no file is. One line per file.
pub fn init(home: &Home, project: Option<&ProjectKey>) -> Result<Vec<String>, String> {
    let mut lines = vec![place(&profiles::global_file(home, HARNESS), PROFILE)?];
    if let Some(project) = project {
        let roles = home.project_config(project).join(ROLES);
        for (role, text) in DEFAULT_ROLES {
            lines.push(place(&roles.join(format!("{role}.toml")), text)?);
        }
    }
    Ok(lines)
}
