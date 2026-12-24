//! The Slayer's login on this device: one file with the token of the
//! login, in the user's own configuration directory, for the user alone.
//!
//! ```text
//! <XDG_CONFIG_HOME or ~/.config>/vega2-cli/slayer-token     mode 0600
//! ```
//!
//! The file is the Slayer's and nobody else's. A session never comes near
//! it: where `VEGA2_TOKEN_FILE` or `VEGA2_TOKEN` is set, the CLI is run by
//! a session, uses the token it was given and does not read, write or
//! remove this file, not even when the daemon refuses the session's token.
//!
//! The directory is not the daemon's (`~/.config/vega2`): that one is kept
//! under version control, and a token must never be.

use std::fs;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// The directory of the CLI's own files, below the user's configuration
/// directory.
pub const DIR: &str = "vega2-cli";

/// The file with the token of the Slayer's login.
pub const FILE: &str = "slayer-token";

/// Where the login of this device is kept, from what the environment
/// says. `None` when there is no home directory to keep it in.
pub fn path(var: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let absolute = |text: String| {
        let path = PathBuf::from(text);
        path.is_absolute().then_some(path)
    };
    let config = var("XDG_CONFIG_HOME").and_then(absolute).or_else(|| {
        var("HOME")
            .and_then(absolute)
            .map(|home| home.join(".config"))
    })?;
    Some(config.join(DIR).join(FILE))
}

/// The token of the login, when there is one. A file that others can
/// read is refused: what is in it is no secret any more.
pub fn read(path: &Path) -> Result<Option<String>, String> {
    let held = match fs::symlink_metadata(path) {
        Ok(held) => held,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("{} cannot be read: {error}", path.display())),
    };
    if !held.is_file() {
        return Err(format!("{} is not a file", path.display()));
    }
    if held.permissions().mode() & 0o077 != 0 {
        return Err(format!(
            "{} can be read by others than you: it is not used",
            path.display()
        ));
    }
    let text = fs::read_to_string(path)
        .map_err(|error| format!("{} cannot be read: {error}", path.display()))?;
    let token = text.trim();
    Ok((!token.is_empty()).then(|| token.to_owned()))
}

/// Keeps the token, for the user alone. The file is written beside its
/// place and moved onto it: it holds the old login or the new one.
pub fn write(path: &Path, token: &str) -> Result<(), String> {
    let failed = |error: std::io::Error| format!("{} cannot be written: {error}", path.display());
    let Some(dir) = path.parent() else {
        return Err(format!("{} has no directory", path.display()));
    };
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .map_err(failed)?;
    let beside = path.with_extension("new");
    let _ = fs::remove_file(&beside);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&beside)
        .map_err(failed)?;
    file.write_all(format!("{token}\n").as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(failed)?;
    fs::rename(&beside, path).map_err(failed)
}

/// Removes the login of this device. `false`: there was none.
pub fn remove(path: &Path) -> Result<bool, String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("{} cannot be removed: {error}", path.display())),
    }
}
