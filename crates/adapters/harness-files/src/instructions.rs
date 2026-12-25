//! The standing instructions a harness reads for every use of it: one file
//! of a host that is owned whole. It is as declared, or it is replaced.

use std::path::Path;

use maykr_core::harness_config::{ConfigError, Differs, Drift};

use crate::host::{From, replace};

/// How the file stands against the declared text. `None`: as declared; or
/// none is declared, and the file is the user's.
pub fn drift(from: From<'_>, file: &Path, wanted: &str) -> Result<Option<Drift>, ConfigError> {
    if wanted.is_empty() {
        return Ok(None);
    }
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

/// Puts the declared text in place of the file. What it held before stays
/// beside it (`host::BACKUP`).
pub fn write(file: &Path, text: &str) -> Result<(), ConfigError> {
    replace(file, text, true)
}
