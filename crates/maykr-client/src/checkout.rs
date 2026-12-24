//! What the directory a client runs in says of a repository: what
//! `maykr onboard` proposes for a Project the factory does not know yet.
//!
//! It is read with `git`, and it is a proposal: the Slayer may name every
//! part otherwise. Nothing is written, and no remote is asked.

use std::path::Path;
use std::process::Command;

/// The files in the top directory of a checkout that say how it is
/// checked, in the order they are looked for.
pub const SIGNS: &[&str] = &[
    "scripts/check.sh",
    "mise.toml",
    ".mise.toml",
    "justfile",
    "Makefile",
    "Cargo.toml",
    "package.json",
    "pyproject.toml",
    "go.mod",
];

/// What a checkout says of itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Checkout {
    /// The name of its top directory.
    pub name: Option<String>,
    /// The address of its remote `origin`.
    pub remote: Option<String>,
    /// The main line of that remote, as the checkout knows it.
    pub base: Option<String>,
    /// Which of `SIGNS` it holds.
    pub signs: Vec<String>,
}

/// One line `git` says in a directory, when it says one.
fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let said = Command::new("git").current_dir(dir).args(args).output();
    let said = said.ok().filter(|said| said.status.success())?;
    let line = String::from_utf8(said.stdout).ok()?;
    let line = line.trim();
    (!line.is_empty()).then(|| line.to_owned())
}

impl Checkout {
    /// The checkout `dir` lies in. `None`: it lies in none.
    pub fn of(dir: &Path) -> Option<Self> {
        let top = git(dir, &["rev-parse", "--show-toplevel"])?;
        let top = Path::new(&top);
        let name = top.file_name().and_then(|name| name.to_str());
        let head = git(
            top,
            &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
        );
        let base = head.and_then(|head| head.strip_prefix("origin/").map(str::to_owned));
        let signs = SIGNS.iter().filter(|sign| top.join(sign).is_file());
        Some(Self {
            name: name.map(str::to_owned),
            remote: git(top, &["remote", "get-url", "origin"]),
            base,
            signs: signs.map(|sign| (*sign).to_owned()).collect(),
        })
    }

    /// The checkout the process runs in.
    pub fn here() -> Option<Self> {
        Self::of(&std::env::current_dir().ok()?)
    }
}
