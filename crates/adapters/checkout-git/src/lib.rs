//! The Checkouts facade on plain git: one look at a path on an Arena.
//!
//! The look is one fixed script for the shell of the Arena (`look.sh`).
//! The path goes in as an argument and is never part of its text. The
//! script asks git for names, reads a few files of an old store, and asks
//! the remote for its main line from outside the repository. It writes
//! nothing, and it runs no program of the repository: no hook, no alias,
//! no script, and no setting of the repository names a program for what it
//! asks. What it prints is read here.
//!
//! The same look serves the daemon, for a path the Slayer names in the
//! HUD, and the CLI, for the directory `maykr onboard` is run in.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use maykr_core::checkout::{
    BaseFrom, Checkout, Checkouts, Layout, LookError, OldStore, Remote, SIGNS,
};
use maykr_core::{ArenaExec, ArenaName, Call, ExecError, Ran};

/// The look itself.
const SCRIPT: &str = include_str!("look.sh");

/// The git of the Arena: the one its `PATH` finds.
const GIT: &str = "git";

/// How many seconds a remote may take to say what its main line is. The
/// daemon waits for a look, and a checkout that came from a clone knows
/// the main line without asking.
const PATIENCE: u32 = 5;

/// See the head of this file.
#[derive(Debug, Clone)]
pub struct GitCheckouts<E> {
    exec: E,
    git: String,
    patience: u32,
    env: Vec<(String, String)>,
}

impl<E: ArenaExec> GitCheckouts<E> {
    /// Looks through `exec`, with the git the Arena's `PATH` finds.
    pub fn new(exec: E) -> Self {
        Self {
            exec,
            git: GIT.to_owned(),
            patience: PATIENCE,
            env: Vec::new(),
        }
    }

    /// The same, with another git: a name for the `PATH`, or a path.
    #[must_use]
    pub fn with_program(mut self, git: impl Into<String>) -> Self {
        self.git = git.into();
        self
    }

    /// The same, with another limit for the answer of a remote, in seconds.
    #[must_use]
    pub fn with_patience(mut self, seconds: u32) -> Self {
        self.patience = seconds;
        self
    }

    /// The same, with one more variable for everything the look runs.
    #[must_use]
    pub fn with_env(mut self, name: &str, value: &str) -> Self {
        self.env.push((name.to_owned(), value.to_owned()));
        self
    }

    fn call(&self, path: &str) -> Call {
        let patience = self.patience.to_string();
        let mut args = vec![path, &self.git, &patience];
        args.extend(SIGNS);
        let call = Call::sh(SCRIPT, &args);
        let with = |call: Call, (name, value): &(String, String)| call.env(name, value);
        self.env.iter().fold(call, with)
    }
}

fn unreachable(arena: &ArenaName, reason: String) -> LookError {
    LookError::Unreachable {
        arena: arena.clone(),
        reason,
    }
}

impl<E: ArenaExec> Checkouts for GitCheckouts<E> {
    fn look(&self, arena: &ArenaName, path: &str) -> Result<Checkout, LookError> {
        // Every line of the answer is one fact: a path over two lines
        // would be read as two.
        if path.contains(['\n', '\r']) {
            let reason = "a path with a line break in it is not looked at".to_owned();
            return Err(LookError::Nothing { reason });
        }
        let ran = match self.exec.run(arena, &self.call(path)) {
            Ok(ran) => ran,
            Err(ExecError::Unreachable { reason, .. } | ExecError::BrokeOff { reason, .. }) => {
                return Err(unreachable(arena, reason));
            }
        };
        if !ran.ok() {
            let code = ran
                .code
                .map_or_else(|| "a signal".to_owned(), |code| code.to_string());
            let said = ran.stderr.trim();
            return Err(unreachable(
                arena,
                format!("the look at {path} ended with {code}: {said}"),
            ));
        }
        read(arena, &ran.stdout)
    }
}

/// Of a repository with such a name in it no fact can be told from another.
fn unreadable(path: &str) -> LookError {
    LookError::Nothing {
        reason: format!(
            "a name or an address of the repository at {path} has a line break or another \
             character in it that cannot be shown: nothing is opened for it"
        ),
    }
}

/// Why a path holds nothing to onboard, by the word the look said.
fn refusal(arena: &ArenaName, word: &str, path: &str, said: Option<&str>) -> Option<LookError> {
    Some(match word {
        "absolute" => LookError::not_absolute(path),
        "missing" => LookError::missing(arena, path),
        "directory" => LookError::no_directory(arena, path),
        "repository" => {
            // That it is no repository is what the sentence says already.
            let said = said.filter(|said| !said.contains("not a git repository"));
            LookError::no_repository(arena, path, said)
        }
        "lines" => unreadable(path),
        "elsewhere" => LookError::Nothing {
            reason: format!(
                "the repository at {path} on the arena {arena} puts its files in another \
                 directory (`core.worktree`): name a clone that has its files beside it"
            ),
        },
        "git" => LookError::Nothing {
            reason: format!("no `git` is found on the arena {arena}: a look needs one"),
        },
        _ => return None,
    })
}

/// Reads what the look printed on `arena`.
///
/// An answer that says something else than the script can say is not
/// taken for a checkout: the Arena answered, and not what was asked.
pub fn read(arena: &ArenaName, answer: &str) -> Result<Checkout, LookError> {
    let odd = |line: &str| unreachable(arena, format!("the look answered {line:?}"));
    let mut found = Checkout::default();
    let (mut path, mut layout, mut no, mut said) = (None, None, None, None);
    let (mut old, mut prefix, mut beads) = (None, None, None);
    for line in answer.lines() {
        let (word, value) = line.split_once('\t').ok_or_else(|| odd(line))?;
        let text = || Some(value.to_owned());
        match word {
            "path" => path = text(),
            "no" => no = text(),
            "said" => said = text(),
            "layout" => {
                layout = Some(match value {
                    "plain" => Layout::Plain,
                    "worktree" => Layout::Worktree,
                    "lone_worktree" => Layout::LoneWorktree,
                    "bare_with_worktrees" => Layout::BareWithWorktrees,
                    "bare" => Layout::Bare,
                    _ => return Err(odd(line)),
                });
            }
            "top" => found.top = Some(PathBuf::from(value)),
            "name" => found.name = text(),
            "remote" => {
                let (name, url) = value.split_once('\t').ok_or_else(|| odd(line))?;
                found.remotes.push(Remote {
                    name: name.to_owned(),
                    url: url.to_owned(),
                });
            }
            "head" => (found.base, found.base_from) = (text(), BaseFrom::Checkout),
            "says" => (found.base, found.base_from) = (text(), BaseFrom::Remote),
            "sign" => found.signs.push(value.to_owned()),
            "old" => old = Some(PathBuf::from(value)),
            "prefix" => prefix = text(),
            "beads" => beads = Some(value.parse::<u32>().map_err(|_| odd(line))?),
            _ => return Err(odd(line)),
        }
    }
    if let Some(word) = no {
        let path = path.unwrap_or_default();
        let refused = refusal(arena, &word, &path, said.as_deref());
        return Err(refused.unwrap_or_else(|| odd(&format!("no\t{word}"))));
    }
    // What was no text is shown as something else than it is, and nothing
    // could work in a directory of that name.
    if answer.contains(char::REPLACEMENT_CHARACTER) {
        return Err(unreadable(&path.unwrap_or_default()));
    }
    let Some(layout) = layout else {
        return Err(odd(answer.trim_end()));
    };
    found.layout = layout;
    found.old = old.map(|dir| OldStore { dir, prefix, beads });
    Ok(found)
}

/// Runs a command on this host as the process itself: in its environment,
/// with its rights, and with nothing to read. For a client that looks at
/// the directory it is run in; the daemon looks through the way to its
/// Arena.
#[derive(Debug, Clone, Copy, Default)]
struct ThisHost;

impl ArenaExec for ThisHost {
    fn run(&self, arena: &ArenaName, call: &Call) -> Result<Ran, ExecError> {
        let mut command = Command::new(&call.program);
        command
            .args(&call.args)
            .envs(&call.env)
            .stdin(Stdio::null());
        let output = command.output().map_err(|error| ExecError::Unreachable {
            arena: arena.clone(),
            reason: format!("{} cannot be run: {error}", call.program),
        })?;
        Ok(Ran {
            code: output.status.code(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }
}

/// The checkout a directory of this host lies in, looked at as the
/// process itself. `None`: it lies in none, or nothing can look.
pub fn here(dir: &Path) -> Option<Checkout> {
    let arena: ArenaName = "here".parse().ok()?;
    GitCheckouts::new(ThisHost).look(&arena, dir.to_str()?).ok()
}
