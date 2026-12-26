//! The old store of a project: the beads its tool kept before the project
//! came to maykr.
//!
//! maykr does not open that store, and the daemon runs none of its tools. The
//! tool exports the beads into a file, and this crate reads the file into
//! maykr's own types. It is the only place that knows what an export looks
//! like, and `mapping` says what becomes of an old bead. For a caller who
//! names where the store is, `export` has the tool make the file.

mod export;
mod mapping;

use std::fs;
use std::path::Path;

use maykr_core::Backlog;

pub use export::export;
pub use mapping::read;

/// How the file is made, for whoever is asked for it.
pub const HOW: &str = "Make the file where the old store is: `bd --readonly export \
                       --include-infra -o <file>`. Keep it outside the checkout: it holds every \
                       old bead.";

/// The directory of an old store in a checkout.
const STORE: &str = ".beads";

/// Whether the checkout a directory lies in has an old store. A worktree
/// has none of its own: the store is in the main checkout.
pub fn is_there(dir: &Path) -> bool {
    for dir in dir.ancestors() {
        if dir.join(STORE).is_dir() {
            return true;
        }
        if dir.join(".git").exists() {
            return false;
        }
    }
    false
}

/// Reads the beads out of a file the old tool exported.
pub fn read_file(path: &Path) -> Result<Backlog, String> {
    let file = path.display();
    let text = fs::read_to_string(path)
        .map_err(|error| format!("{file} cannot be read: {error}. {HOW}"))?;
    read(&text).map_err(|error| format!("{file}, {error}"))
}
