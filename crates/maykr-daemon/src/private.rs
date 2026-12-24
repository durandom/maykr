//! Files of the state tree that only the daemon reads: written whole, in
//! one step, for the daemon's user alone.

use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

/// Where the new text of a file is written before it takes the file's
/// place: beside it, in the same directory, so the move is one step.
pub fn beside(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".new");
    path.with_file_name(name)
}

/// Puts `text` in the place of the file, all of it or nothing: it is
/// written beside the file, brought to the disk and moved onto it. A
/// reader, and a daemon that comes back after it was killed, finds the old
/// text or the new one. The file is for its owner alone (mode 0600) and a
/// directory made for it too (0700).
///
/// With `to_disk` the call comes back when the disk holds the new text,
/// which is what a loss of the machine is survived by; without it the
/// system holds it, which is what a kill of the daemon is survived by.
pub fn replace(path: &Path, text: &[u8], to_disk: bool) -> io::Result<()> {
    let Some(dir) = path.parent() else {
        let message = format!("{} has no directory", path.display());
        return Err(io::Error::new(io::ErrorKind::InvalidInput, message));
    };
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    let new = beside(path);
    match fs::remove_file(&new) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&new)?;
    file.write_all(text)?;
    if to_disk {
        file.sync_all()?;
    }
    fs::rename(&new, path)?;
    if to_disk {
        // The move itself is on the disk once its directory is.
        fs::File::open(dir)?.sync_all()?;
    }
    Ok(())
}
