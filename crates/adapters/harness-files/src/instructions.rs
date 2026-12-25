//! The standing instructions a harness reads for every use of it: one file
//! of a host that is owned whole. It is as declared, or it is replaced.

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use maykr_core::harness_config::{ConfigError, Differs, Drift};

use crate::host::{From, not_written, replace, with_suffix};

/// What the copy of the file is called that the first write leaves beside
/// it. Nothing replaces it.
pub const FIRST: &str = ".before-maykr";

/// How the file stands against the declared text. `None`: as declared; or
/// no text is declared, and the file is the user's: nobody looks at it.
pub fn drift(
    from: From<'_>,
    file: &Path,
    wanted: Option<&str>,
) -> Result<Option<Drift>, ConfigError> {
    let Some(wanted) = wanted else {
        return Ok(None);
    };
    let found = from.text(file)?;
    if found.as_deref() == Some(wanted) {
        return Ok(None);
    }
    // The texts are not put into a report: the file is the user's own
    // until it is replaced.
    let lines = |text: &str| format!("a text of {} lines", text.lines().count());
    let how = match found {
        None => Differs::Missing,
        Some(found) => Differs::Changed {
            wanted: lines(wanted),
            found: lines(&found),
        },
    };
    Ok(Some(Drift {
        file: file.to_owned(),
        key: "instructions".to_owned(),
        how,
    }))
}

/// Puts the declared text in place of the file, unless it is there. Gives
/// the file when it was written. What it held before stays beside it until
/// the next time (`host::BACKUP`), and what the first of all writes found
/// there stays for good (`FIRST`).
pub fn apply(file: &Path, wanted: Option<&str>) -> Result<Option<PathBuf>, ConfigError> {
    let differs = drift(From::Here, file, wanted)?;
    let (Some(text), Some(_)) = (wanted, differs) else {
        return Ok(None);
    };
    // First of all: replacing takes the copy from last time away.
    keep_first(file)?;
    replace(file, text, true)?;
    Ok(Some(file.to_owned()))
}

/// Copies the file to `<file>.before-maykr`, unless that is there or there
/// is no file.
fn keep_first(file: &Path) -> Result<(), ConfigError> {
    let first = with_suffix(file, FIRST);
    let kept = || fs::metadata(&first).is_ok_and(|there| there.is_file());
    if kept() || !file.exists() {
        return Ok(());
    }
    let new = with_suffix(&first, &format!(".tmp.maykr.{}", std::process::id()));
    let _ = fs::remove_file(&new);
    // The name is given to a whole copy, and only while nothing has it:
    // renaming would replace what another writer has just kept.
    let copied = fs::copy(file, &new)
        .and_then(|_| File::open(&new)?.sync_all())
        .and_then(|()| fs::hard_link(&new, &first));
    let _ = fs::remove_file(&new);
    match copied {
        Err(error) if !kept() => Err(not_written(&first, error)),
        _ => Ok(()),
    }
}
