//! A backup target that is a directory: on another disk, or, mounted, on
//! another host.
//!
//! ```text
//! <target>/.maykr-backups            the mark: somebody meant this directory
//! <target>/<project>/<copy>/         one whole copy
//! <target>/<project>/.<copy>.part    a copy on its way
//! <target>/<project>/.<copy>.gone    a copy that is being removed
//! ```
//!
//! The daemon never makes the target and never marks it. A mount that is
//! not there leaves an empty directory in its place, and a daemon that
//! made what it misses would go on for months writing its backups onto
//! the disk they are to outlive. So a target without the mark cannot be
//! reached, and a person puts the mark there once.
//!
//! A copy is written beside its place, brought to the disk, read back and
//! compared with what it was made of, and only then moved to its name in
//! one step. What a daemon that died left half written is cleared by the
//! next copy of that name.

use std::fs;
use std::io::{self, ErrorKind};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use maykr_core::{ProjectKey, ShipError, Shipping, is_copy_name};

/// The file that marks a directory as a target of backups.
pub const MARK: &str = ".maykr-backups";

/// See the head of this file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirShipping {
    root: PathBuf,
}

fn failed(reason: impl Into<String>) -> ShipError {
    ShipError::Failed {
        reason: reason.into(),
    }
}

fn named(name: &str) -> Result<(), ShipError> {
    if is_copy_name(name) {
        return Ok(());
    }
    Err(failed(format!("{name:?} names no copy")))
}

impl DirShipping {
    /// The target in this directory, an absolute path. Nothing is looked
    /// at before the target is asked something.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    fn unreachable(&self, reason: impl ToString) -> ShipError {
        ShipError::Unreachable {
            target: self.target(),
            reason: reason.to_string(),
        }
    }

    /// Whether the target is there and is one.
    pub fn reach(&self) -> Result<(), ShipError> {
        let mark = self.root.join(MARK);
        match fs::metadata(&mark) {
            Ok(meta) if meta.is_file() => Ok(()),
            Ok(_) => Err(self.unreachable(format!("{} is no file", mark.display()))),
            Err(error) if error.kind() == ErrorKind::NotFound => Err(self.unreachable(format!(
                "{} is not there: the directory is not mounted, or nobody marked it as a target",
                mark.display()
            ))),
            Err(error) => Err(self.unreachable(error)),
        }
    }

    fn dir(&self, project: &ProjectKey) -> PathBuf {
        self.root.join(project.as_str())
    }
}

/// Makes a directory and the ones above it, for their owner alone.
pub(crate) fn make_dir(dir: &Path) -> io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
}

pub(crate) fn sync_dir(dir: &Path) -> io::Result<()> {
    fs::File::open(dir)?.sync_all()
}

/// Copies the tree `from` to `to`, which must not be there yet, and brings
/// it to the disk. Only files and directories are copied: anything else in
/// a copy of the work is nothing a store wrote.
pub(crate) fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    make_dir(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let target = to.join(entry.file_name());
        if kind.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else if kind.is_file() {
            let mut source = fs::File::open(entry.path())?;
            let mut copy = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&target)?;
            io::copy(&mut source, &mut copy)?;
            copy.sync_all()?;
        } else {
            let message = format!(
                "{} is neither a file nor a directory",
                entry.path().display()
            );
            return Err(io::Error::new(ErrorKind::InvalidData, message));
        }
    }
    sync_dir(to)
}

/// Brings a tree that somebody else wrote to the disk.
pub(crate) fn sync_tree(dir: &Path) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            sync_tree(&entry.path())?;
        } else {
            fs::File::open(entry.path())?.sync_all()?;
        }
    }
    sync_dir(dir)
}

fn names(dir: &Path) -> io::Result<Vec<std::ffi::OsString>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(dir)? {
        names.push(entry?.file_name());
    }
    names.sort();
    Ok(names)
}

fn same_bytes(one: &Path, other: &Path) -> io::Result<bool> {
    use io::Read;
    let (one, other) = (fs::File::open(one)?, fs::File::open(other)?);
    if one.metadata()?.len() != other.metadata()?.len() {
        return Ok(false);
    }
    const STEP: u64 = 1 << 20;
    let (mut one, mut other) = (io::BufReader::new(one), io::BufReader::new(other));
    loop {
        let (mut left, mut right) = (Vec::new(), Vec::new());
        (&mut one).take(STEP).read_to_end(&mut left)?;
        (&mut other).take(STEP).read_to_end(&mut right)?;
        if left != right {
            return Ok(false);
        }
        if left.is_empty() {
            return Ok(true);
        }
    }
}

/// Whether two trees hold the same directories and the same files.
pub(crate) fn same_tree(one: &Path, other: &Path) -> io::Result<bool> {
    let held = names(one)?;
    if held != names(other)? {
        return Ok(false);
    }
    for name in held {
        let (left, right) = (one.join(&name), other.join(&name));
        let (dir, also) = (left.is_dir(), right.is_dir());
        let same = match (dir, also) {
            (true, true) => same_tree(&left, &right)?,
            (false, false) => same_bytes(&left, &right)?,
            _ => false,
        };
        if !same {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Removes a tree; one that is not there is removed already.
pub(crate) fn clear(dir: &Path) -> io::Result<()> {
    match fs::remove_dir_all(dir) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Takes a whole copy away: out of its name in one step first, so that
/// what is half removed is never taken for a copy.
pub(crate) fn retire(dir: &Path, name: &str) -> io::Result<()> {
    let gone = dir.join(format!(".{name}.gone"));
    clear(&gone)?;
    match fs::rename(dir.join(name), &gone) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        done => done?,
    }
    clear(&gone)
}

/// The names of the whole copies in a directory, oldest first.
pub(crate) fn copies(dir: &Path) -> io::Result<Vec<String>> {
    let held = match names(dir) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        held => held?,
    };
    Ok(held
        .into_iter()
        .filter_map(|name| name.into_string().ok())
        .filter(|name| is_copy_name(name) && dir.join(name).is_dir())
        .collect())
}

impl Shipping for DirShipping {
    fn target(&self) -> String {
        format!("dir:{}", self.root.display())
    }

    fn ship(&mut self, project: &ProjectKey, name: &str, from: &Path) -> Result<(), ShipError> {
        named(name)?;
        self.reach()?;
        let dir = self.dir(project);
        let place = dir.join(name);
        let ship = || -> io::Result<bool> {
            if place.exists() {
                return same_tree(from, &place);
            }
            make_dir(&dir)?;
            let part = dir.join(format!(".{name}.part"));
            clear(&part)?;
            copy_tree(from, &part)?;
            if !same_tree(from, &part)? {
                clear(&part)?;
                let message = "what was written there is not what was sent";
                return Err(io::Error::new(ErrorKind::InvalidData, message));
            }
            fs::rename(&part, &place)?;
            sync_dir(&dir)?;
            Ok(true)
        };
        match ship() {
            Ok(true) => Ok(()),
            Ok(false) => Err(failed(format!(
                "{} is there and is another copy",
                place.display()
            ))),
            // A mount that went away in the middle is a target that cannot
            // be reached, not a copy that failed.
            Err(error) => {
                self.reach()?;
                Err(failed(format!(
                    "{} cannot be written: {error}",
                    place.display()
                )))
            }
        }
    }

    fn held(&self, project: &ProjectKey) -> Result<Vec<String>, ShipError> {
        self.reach()?;
        copies(&self.dir(project)).map_err(|error| self.unreachable(error))
    }

    fn remove(&mut self, project: &ProjectKey, name: &str) -> Result<(), ShipError> {
        named(name)?;
        self.reach()?;
        retire(&self.dir(project), name)
            .map_err(|error| failed(format!("the copy {name} cannot be removed: {error}")))
    }

    fn fetch(&self, project: &ProjectKey, name: &str, to: &Path) -> Result<(), ShipError> {
        named(name)?;
        self.reach()?;
        let place = self.dir(project).join(name);
        if !place.is_dir() {
            return Err(ShipError::NoCopy {
                project: project.clone(),
                name: name.to_owned(),
            });
        }
        if to.exists() {
            return Err(failed(format!(
                "there is something at {} already",
                to.display()
            )));
        }
        copy_tree(&place, to)
            .map_err(|error| failed(format!("the copy {name} cannot be fetched: {error}")))
    }
}
