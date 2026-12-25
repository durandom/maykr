//! The standing instructions a harness reads for every use of it: one file
//! of a host that is owned whole. It is as declared, or it is replaced.

use std::fs;
use std::path::{Path, PathBuf};

use maykr_core::harness_config::{ConfigError, Differs, Drift};

use crate::host::{From, Lock, beside, copy, not_written, replace, with_suffix, write_new};

/// What the copy of the file is called that the first write leaves beside
/// it. Nothing replaces it, and it never holds a text of ours: where there
/// was no file it is empty.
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
    let Some(text) = wanted else {
        return Ok(None);
    };
    if drift(From::Here, file, wanted)?.is_none() {
        return Ok(None);
    }
    // Another writer of ours may be at it: after its turn the file can be
    // as declared, and writing it again would take away the copy it left.
    let _lock = Lock::take(file)?;
    if drift(From::Here, file, wanted)?.is_none() {
        return Ok(None);
    }
    let first = keep_first(file)?;
    replace(file, text, true).inspect_err(|_| {
        // Nothing was replaced, and until something is they may go on
        // writing there.
        if let Some(first) = &first {
            let _ = fs::remove_file(first);
        }
    })?;
    Ok(Some(file.to_owned()))
}

/// Copies the file to `<file>.before-maykr`, unless that is there. Gives
/// the copy when it was made just now.
fn keep_first(file: &Path) -> Result<Option<PathBuf>, ConfigError> {
    let first = with_suffix(file, FIRST);
    if first.is_file() {
        return Ok(None);
    }
    // A link may lead to a file that we have replaced already, as that of
    // another harness: what it showed before lies beside that one.
    let led = file.canonicalize().map(|led| with_suffix(&led, FIRST));
    let shown = led.ok().filter(|led| led.is_file());
    let shown = shown.as_deref().unwrap_or(file);
    let make = |new: &Path| {
        if shown.exists() {
            copy(shown, new)
        } else {
            write_new(new, b"")
        }
    };
    // Unlike a renaming, this fails where something has the name.
    let kept = beside(&first, make, |new| fs::hard_link(new, &first));
    kept.map_err(|error| not_written(&first, error))?;
    Ok(Some(first))
}
