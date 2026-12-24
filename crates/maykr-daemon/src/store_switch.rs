//! The work stores change over to another version of their tool, all of
//! them or none, and through a kill at any point.
//!
//! ```text
//! <projects>/<project>/<store>            the store in use
//! <projects>/<project>/<store>.next       the copy the new version opens first
//! <projects>/<project>/<store>.before     the store as it was, until the version is in use
//! <projects>/.switch.json                 a change over is under way, and to which version
//! ```
//!
//! 1. Every store is copied, the new version opens the copy, and the copy
//!    is found to hold the same work. A tool may bring a store into a form
//!    the version before cannot read: that happens to the copy alone.
//! 2. The mark is written, then the copies take the place of the stores,
//!    which stay beside them, and are opened there.
//! 3. The version is taken into use: one step, and not one of this file.
//! 4. The mark goes, and then the stores as they were.
//!
//! Steps 1 and 2 are done in pieces, one store at a time, and requests are
//! answered in between: nothing may be written into a store from the first
//! piece on, and none may be read once they are moved (`in_between`).
//!
//! So while the mark lies there, which version is in use says how it
//! ended. A daemon that starts looks at both before it opens a store
//! (`recover`): the new version in use means step 4 is left to do; the old
//! one means the stores as they were go back into their places.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use maykr_core::{ProjectKey, ToolVersion};
use maykr_engine::HeldWork;
use serde::{Deserialize, Serialize};

use crate::private;
use crate::ship_dir::{clear, copy_tree, sync_dir};

/// The name of the mark.
pub const SWITCH: &str = ".switch.json";

/// Opens the stores: what the adapter of the work store does.
pub trait Opener {
    /// The Projects that have a store.
    fn projects(&self) -> Result<Vec<ProjectKey>, String>;

    /// The version before the one in use.
    fn before(&self) -> Result<ToolVersion, String>;

    /// Opens the copy `new` of the store `old` with a version, brings it
    /// into the form of that version, and finds that both hold the same
    /// work. `old` is read with the version in use and not changed.
    fn try_out(
        &mut self,
        project: &ProjectKey,
        version: &ToolVersion,
        old: &Path,
        new: &Path,
    ) -> Result<(), String>;

    /// Opens the store in its place and holds it.
    fn open(
        &mut self,
        project: &ProjectKey,
        version: &ToolVersion,
        dir: &Path,
    ) -> Result<(), String>;

    /// The version is in use: the daemon goes on with what `open` holds,
    /// and makes the store of a new Project with this version.
    fn take(&mut self, version: &ToolVersion);

    /// Lets go of what `open` holds: the daemon goes on with what it had.
    fn drop_opened(&mut self);
}

#[derive(Serialize, Deserialize)]
struct Mark {
    to: String,
    projects: Vec<ProjectKey>,
}

/// Where the stores lie.
#[derive(Clone)]
struct Places {
    projects: PathBuf,
    /// The name of the store below its Project.
    store: String,
    step: Rc<dyn Fn()>,
}

impl Places {
    fn mark(&self) -> PathBuf {
        self.projects.join(SWITCH)
    }

    fn store(&self, project: &ProjectKey) -> PathBuf {
        self.projects.join(project.as_str()).join(&self.store)
    }

    fn beside(&self, project: &ProjectKey, what: &str) -> PathBuf {
        let name = format!("{}.{what}", self.store);
        self.projects.join(project.as_str()).join(name)
    }

    fn read(&self) -> Result<Option<Mark>, String> {
        let path = self.mark();
        let text = match fs::read(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("{} cannot be read: {error}", path.display())),
        };
        let mark = serde_json::from_slice(&text);
        mark.map(Some)
            .map_err(|error| format!("{} cannot be read: {error}", path.display()))
    }

    /// Moves a directory within its Project, on the disk when it is back.
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        fs::rename(from, to)?;
        if let Some(dir) = to.parent() {
            sync_dir(dir)?;
        }
        (self.step)();
        Ok(())
    }

    fn unmark(&self) -> io::Result<()> {
        fs::remove_file(self.mark())?;
        sync_dir(&self.projects)?;
        (self.step)();
        Ok(())
    }

    /// Clears what lies beside the stores. Only without the mark: with it
    /// the store as it was is among that.
    fn tidy(&self, projects: &[ProjectKey]) -> io::Result<()> {
        for project in projects {
            for what in ["next", "before"] {
                let dir = self.beside(project, what);
                if dir.exists() {
                    clear(&dir)?;
                    (self.step)();
                }
            }
        }
        Ok(())
    }

    /// Puts every store as it was back into its place. Where one is not
    /// kept beside, the store was never moved.
    fn put_back(&self, projects: &[ProjectKey]) -> io::Result<()> {
        for project in projects {
            let (store, before) = (self.store(project), self.beside(project, "before"));
            if !before.exists() {
                continue;
            }
            if store.exists() {
                let next = self.beside(project, "next");
                clear(&next)?;
                self.rename(&store, &next)?;
            }
            self.rename(&before, &store)?;
        }
        self.unmark()?;
        self.tidy(projects)
    }
}

/// How far a change over is, between two pieces of it.
struct Going {
    version: ToolVersion,
    projects: Vec<ProjectKey>,
    /// So many copies were tried out.
    tried: usize,
    /// The mark lies there, and the copies are in the places of the stores.
    moved: bool,
    /// So many stores were opened in their place.
    opened: usize,
}

/// See the head of this file.
pub struct StoreSwitch<O> {
    places: Places,
    opener: O,
    /// The version the stores were opened with and that is not in use yet.
    waits: Option<ToolVersion>,
    going: Option<Going>,
}

impl<O> StoreSwitch<O> {
    /// The stores of this name below `projects`, a directory per Project.
    pub fn new(projects: impl Into<PathBuf>, store: &str, opener: O) -> Self {
        Self {
            places: Places {
                projects: projects.into(),
                store: store.to_owned(),
                step: Rc::new(|| {}),
            },
            opener,
            waits: None,
            going: None,
        }
    }

    /// The same, telling `step` after every change on the disk.
    #[must_use]
    pub fn telling(mut self, step: Rc<dyn Fn()>) -> Self {
        self.places.step = step;
        self
    }
}

impl<O: Opener> StoreSwitch<O> {
    /// Begins a change over. Nothing is moved yet.
    fn set_out(&self, version: Option<&ToolVersion>) -> Result<Going, String> {
        let version = match version {
            Some(version) => version.clone(),
            None => self.opener.before()?,
        };
        // Which of the two stores of an earlier change is the right one is
        // for `recover` to say: nothing is touched here.
        if self.places.mark().exists() {
            return Err(
                "an earlier change of the stores was not brought to its end: start the daemon \
                 again, it does that first"
                    .to_owned(),
            );
        }
        Ok(Going {
            version,
            projects: self.opener.projects()?,
            tried: 0,
            moved: false,
            opened: 0,
        })
    }

    /// One piece of a change over: one store is copied and tried out, or
    /// all are moved, or one is opened in its place. Gives whether it was
    /// the last.
    fn change_over(&mut self, going: &mut Going) -> Result<bool, String> {
        let projects = &going.projects;
        let on = |project: &ProjectKey, reason: String| format!("project {project}: {reason}");
        let failed = |error: io::Error| format!("the stores cannot be moved: {error}");
        if going.tried == 0 {
            self.places.tidy(projects).map_err(failed)?;
        }
        if let Some(project) = projects.get(going.tried) {
            let (old, new) = (
                self.places.store(project),
                self.places.beside(project, "next"),
            );
            copy_tree(&old, &new)
                .map_err(|error| on(project, format!("the store cannot be copied: {error}")))?;
            (self.places.step)();
            self.opener
                .try_out(project, &going.version, &old, &new)
                .map_err(|reason| on(project, reason))?;
            going.tried += 1;
            return Ok(false);
        }
        if !going.moved {
            let mark = Mark {
                to: going.version.to_string(),
                projects: projects.clone(),
            };
            let mark = serde_json::to_vec(&mark).map_err(|error| error.to_string())?;
            private::replace(&self.places.mark(), &mark, true).map_err(failed)?;
            going.moved = true;
            (self.places.step)();
            for project in projects {
                let store = self.places.store(project);
                let moved = self
                    .places
                    .rename(&store, &self.places.beside(project, "before"))
                    .and_then(|()| {
                        let next = self.places.beside(project, "next");
                        self.places.rename(&next, &store)
                    });
                moved.map_err(failed)?;
            }
            return Ok(projects.is_empty());
        }
        if let Some(project) = projects.get(going.opened) {
            self.opener
                .open(project, &going.version, &self.places.store(project))
                .map_err(|reason| on(project, reason))?;
            going.opened += 1;
        }
        Ok(going.opened >= projects.len())
    }

    fn go_back(&mut self) -> Result<(), String> {
        self.waits = None;
        self.opener.drop_opened();
        let back = match self.places.read()? {
            Some(mark) => self.places.put_back(&mark.projects),
            // It never came to moving a store.
            None => self.places.tidy(&self.opener.projects()?),
        };
        back.map_err(|error| error.to_string())
    }
}

impl<O: Opener> HeldWork for StoreSwitch<O> {
    fn any(&self) -> Result<bool, String> {
        Ok(!self.opener.projects()?.is_empty())
    }

    fn prepare(&mut self, version: Option<&ToolVersion>) -> Result<(), String> {
        self.going = None;
        while !self.prepare_piece(version)? {}
        Ok(())
    }

    fn prepare_piece(&mut self, version: Option<&ToolVersion>) -> Result<bool, String> {
        let mut going = match self.going.take() {
            Some(going) => going,
            None => self.set_out(version)?,
        };
        let last = self
            .change_over(&mut going)
            .map_err(|reason| match self.go_back() {
                Ok(()) => reason,
                Err(also) => format!(
                    "{reason}; and the stores as they were could not be put back: {also}. The \
                     daemon does that when it is started again"
                ),
            })?;
        if last {
            self.waits = Some(going.version);
        } else {
            self.going = Some(going);
        }
        Ok(last)
    }

    fn in_between(&self) -> bool {
        self.waits.is_some() || self.going.as_ref().is_some_and(|going| going.moved)
    }

    fn settle(&mut self) {
        if let Some(version) = self.waits.take() {
            self.opener.take(&version);
        }
        // What cannot be cleared now is cleared by the next start, which
        // finds the version in use and the mark.
        if let Ok(Some(mark)) = self.places.read()
            && self.places.unmark().is_ok()
        {
            let _ = self.places.tidy(&mark.projects);
        }
    }

    fn undo(&mut self) -> Result<(), String> {
        self.go_back()
    }
}

/// Brings a change over that a daemon died in to its end, before any store
/// is opened. `in_use` is the version of the tool in use. What the Slayer
/// has to hear goes to `tell`. Safe to repeat, and through a kill.
pub fn recover(
    projects: &Path,
    store: &str,
    in_use: Option<&ToolVersion>,
    step: Rc<dyn Fn()>,
    tell: &mut dyn FnMut(&str),
) -> Result<(), String> {
    let places = Places {
        projects: projects.to_owned(),
        store: store.to_owned(),
        step,
    };
    let failed = |error: io::Error| format!("the work stores cannot be put in place: {error}");
    let Some(mark) = places.read()? else {
        // Nothing was moved. What a daemon left beside a store that died
        // while it tried a version out, or cleared up after it, goes.
        let entries = match fs::read_dir(projects) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(failed(error)),
        };
        let held: Vec<ProjectKey> = entries
            .flatten()
            .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
            .collect();
        return places.tidy(&held).map_err(failed);
    };
    if in_use.is_some_and(|version| version.as_str() == mark.to) {
        tell(&format!(
            "The tool of the work stores is at {} now, and the stores were opened with it. The \
             daemon was stopped right after that.",
            mark.to
        ));
        places.unmark().map_err(failed)?;
        return places.tidy(&mark.projects).map_err(failed);
    }
    let still = in_use.map_or_else(|| "the one before".to_owned(), ToString::to_string);
    tell(&format!(
        "The change of the tool of the work stores to {} did not come to its end: the daemon was \
         stopped in it. The tool is still {still} and the stores are as they were. Ask for the \
         upgrade again.",
        mark.to
    ));
    places.put_back(&mark.projects).map_err(failed)
}
