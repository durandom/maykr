//! What the tests of this crate share: a throwaway directory that plays the
//! root of a host. The same files are looked at as this host's own and as
//! those of another one, which only commands reach.

#![allow(dead_code)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};

use maykr_core::ArenaName;
use maykr_daemon::ArenaFiles;
use maykr_daemon::tools::LocalExec;
use maykr_testkit::FarArena;

/// The root of a host, removed when the value is dropped.
pub struct Root {
    real: PathBuf,
    pub far: FarArena,
    /// The way to its files when it is another host.
    pub files: ArenaFiles,
}

impl Root {
    pub fn new(what: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let nth = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("maykr-files-{}-{nth}-{what}", std::process::id());
        let real = std::env::temp_dir().join(&name);
        let _ = std::fs::remove_dir_all(&real);
        std::fs::create_dir_all(&real).expect("a throwaway directory");
        let real = real.canonicalize().expect("a real path");
        let arena: ArenaName = "triton".parse().expect("the name of an arena");
        let exec = LocalExec::new(arena.clone(), real.join("home"));
        let far = FarArena::new(Rc::new(exec), &real, &format!("/{name}"));
        let files = ArenaFiles::new(Rc::new(far.clone()), arena);
        Self { real, far, files }
    }

    /// A path of the host as this one names it.
    pub fn here(&self, name: &str) -> PathBuf {
        self.real.join(name)
    }

    /// The same path as the other host names it.
    pub fn there(&self, name: &str) -> PathBuf {
        self.far.path(name)
    }

    /// Makes a directory and those above it.
    pub fn dir(&self, name: &str) -> PathBuf {
        let dir = self.here(name);
        std::fs::create_dir_all(&dir).expect("a directory");
        dir
    }

    /// Writes a file everybody may read.
    pub fn write(&self, name: &str, text: impl AsRef<[u8]>) -> PathBuf {
        let file = self.here(name);
        std::fs::create_dir_all(file.parent().expect("a directory")).expect("a directory");
        std::fs::write(&file, text).expect("a file");
        std::fs::set_permissions(&file, PermissionsExt::from_mode(0o644)).expect("its mode");
        file
    }

    /// What lies in a directory, by name.
    pub fn list(&self, name: &str) -> Vec<String> {
        let entries = std::fs::read_dir(self.here(name)).expect("a directory");
        let names = entries.map(|entry| entry.expect("an entry").file_name());
        let mut names: Vec<String> = names
            .map(|name| name.into_string().expect("a name in text"))
            .collect();
        names.sort();
        names
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.real);
    }
}

pub fn read(file: &Path) -> String {
    std::fs::read_to_string(file).unwrap_or_else(|error| panic!("{file:?}: {error}"))
}

/// Who may do what with a file.
pub fn mode(file: &Path) -> u32 {
    let meta = std::fs::metadata(file).expect("the file is there");
    meta.permissions().mode() & 0o777
}
