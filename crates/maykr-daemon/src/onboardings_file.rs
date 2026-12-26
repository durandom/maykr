//! The Onboardings facade in files: one file for each onboarding session,
//! `<key>.json`, in a directory of the state tree. They are written whole
//! and for the daemon's user alone. A record goes with its session, so the
//! directory is empty whenever no repository is being onboarded.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use maykr_core::ProjectKey;
use maykr_core::onboarding::{Onboarding, Onboardings};

use crate::private;

/// The name of the directory with the records, in the state tree.
pub const ONBOARDING: &str = "onboarding";

/// See the head of this file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileOnboardings {
    dir: PathBuf,
}

impl FileOnboardings {
    /// The records in `dir`. Nothing is made until one is put.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn file(&self, key: &ProjectKey) -> PathBuf {
        self.dir.join(format!("{key}.json"))
    }
}

/// The key a file of the directory is the record of, by its name.
fn key_of(path: &Path) -> Option<ProjectKey> {
    if path.extension()? != "json" {
        return None;
    }
    path.file_stem()?.to_str()?.parse().ok()
}

fn failed(path: &Path, what: &str, error: impl ToString) -> String {
    format!("{} {what}: {}", path.display(), error.to_string())
}

impl Onboardings for FileOnboardings {
    fn list(&self) -> Result<Vec<Onboarding>, String> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(failed(&self.dir, "cannot be read", error)),
        };
        let mut found = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(key) = key_of(&path) else { continue };
            let text = match fs::read_to_string(&path) {
                Ok(text) => text,
                // It went between the look and the reading.
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(error) => return Err(failed(&path, "cannot be read", error)),
            };
            // One such file stops every opening, so it says what ends that.
            let mend = |why: String| format!("{why}. `maykr onboard close {key}` removes it");
            let record: Onboarding = serde_json::from_str(&text)
                .map_err(|error| failed(&path, "is no record of an onboarding session", error))
                .map_err(mend)?;
            if record.key != key {
                let other = format!("it is the record of {}", record.key);
                return Err(mend(failed(&path, "is refused", other)));
            }
            found.push(record);
        }
        found.sort_by(|a, b| a.key.cmp(&b.key));
        Ok(found)
    }

    fn put(&mut self, onboarding: &Onboarding) -> Result<(), String> {
        let path = self.file(&onboarding.key);
        let text = serde_json::to_string_pretty(onboarding)
            .map_err(|error| failed(&path, "cannot be written", error))?;
        private::replace(&path, text.as_bytes(), false)
            .map_err(|error| failed(&path, "cannot be written", error))
    }

    fn remove(&mut self, key: &ProjectKey) -> Result<(), String> {
        let path = self.file(key);
        match fs::remove_file(&path) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                Err(failed(&path, "cannot be removed", error))
            }
            _ => Ok(()),
        }
    }
}
