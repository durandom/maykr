//! The files of a Session on an Arena that is not the daemon's own host.
//!
//! Every step is a command run through `maykr_core::ArenaExec`, as with the
//! tools: the daemon's own disk is never read or written for it. A text
//! goes in on the standard input of the command and never as an argument,
//! since a command line can be read by every user of a host. What is
//! written is its owner's alone, and is there whole or not at all.

use std::path::Path;
use std::rc::Rc;

use maykr_api::FILE_CALL;
use maykr_bounded::Job;
use maykr_core::{ArenaExec, ArenaName, Call, Ran};

use crate::tools::{Recipe, new_enough};

/// The files of one Arena, reached through its commands.
#[derive(Clone)]
pub struct ArenaFiles {
    exec: Rc<dyn ArenaExec>,
    arena: ArenaName,
}

impl std::fmt::Debug for ArenaFiles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ArenaFiles")
            .field("arena", &self.arena)
            .finish_non_exhaustive()
    }
}

/// `$1` is the directory. One that is there is closed again.
const PRIVATE_DIR: &str = r#"set -eu
umask 077
mkdir -p "$1"
chmod 700 "$1""#;

/// `$1` is the file, `$2` how many bytes it must have. The new file is
/// written beside its place and moved there in one step. A connection that
/// breaks off looks like the end of the text to `cat`: the bytes are
/// counted, and half a text is never moved into place.
const WRITE: &str = r#"set -eu
umask 077
new="$1.new.$$"
trap 'rm -f "$new"' EXIT
rm -f "$new"
cat > "$new"
if [ "$(wc -c < "$new" | tr -d ' ')" != "$2" ]; then
    echo "the text did not arrive whole" >&2
    exit 1
fi
mv -f "$new" "$1""#;

/// `$1` is the program, `$2` the link to it.
const LINK: &str = r#"set -eu
new="$2.new.$$"
rm -f "$new"
ln -s "$1" "$new"
mv -f "$new" "$2""#;

const REMOVE: &str = r#"rm -rf "$1""#;

/// `$1` is the file, `$2` where its copy goes. Says so when there was one.
const COPY: &str = r#"set -eu
umask 077
rm -f "$2"
if [ -f "$1" ]; then
    cp -p "$1" "$2"
    echo copied
fi"#;

/// Says with its exit code when there is no such file. A link that leads
/// nowhere is something else: nobody can say what it held. And whoever read
/// from a pipe would wait until somebody writes into it.
const READ: &str = r#"if [ ! -e "$1" ]; then
    if [ ! -L "$1" ]; then exit 3; fi
    echo "it is a link that leads nowhere" >&2
    exit 1
fi
if [ ! -f "$1" ]; then
    echo "it is no file" >&2
    exit 1
fi
cat "$1""#;

const IS_DIR: &str = r#"test -d "$1""#;

const REMOVE_FILES: &str = r#"rm -f "$@""#;

/// Prints what is no program anybody may run, one line each: its place in
/// the list, from 1.
const PROGRAMS: &str = r#"at=0
for program in "$@"; do
    at=$((at + 1))
    if [ ! -f "$program" ] || [ ! -x "$program" ]; then echo "$at"; fi
done"#;

/// A path as a command gets it.
fn text(path: &Path) -> Result<&str, String> {
    match path.to_str() {
        Some(text) if path.is_absolute() => Ok(text),
        _ => Err(format!(
            "{} is not an absolute path in text",
            path.display()
        )),
    }
}

impl ArenaFiles {
    pub fn new(exec: Rc<dyn ArenaExec>, arena: ArenaName) -> Self {
        Self { exec, arena }
    }

    pub fn arena(&self) -> &ArenaName {
        &self.arena
    }

    /// Asks a program there whether its version will do, in as little time.
    /// `Err` is what is wrong.
    pub fn new_enough(&self, recipe: &dyn Recipe, program: &str) -> Result<String, String> {
        let _short = Job::begin(FILE_CALL);
        new_enough(&*self.exec, &self.arena, recipe, program)
    }

    /// Runs a command and gives what came of it. An error is an Arena that
    /// was not reached.
    pub fn run(&self, call: &Call) -> Result<Ran, String> {
        // None of them does more than move a few small files.
        let _short = Job::begin(FILE_CALL);
        let ran = self.exec.run(&self.arena, call);
        ran.map_err(|error| error.to_string())
    }

    /// Runs a command that must end well, and gives what it wrote. `what`
    /// says in plain words what the step is, for the error.
    pub fn must(&self, what: &str, call: &Call) -> Result<String, String> {
        let ran = self.run(call)?;
        if ran.ok() {
            return Ok(ran.stdout);
        }
        let arena = &self.arena;
        Err(format!(
            "{what} failed on the arena {arena}: {}",
            ran.said()
        ))
    }

    /// Makes a directory only its owner enters, and those above it that
    /// are not there.
    pub fn private_dir(&self, dir: &Path) -> Result<(), String> {
        let what = format!("making the directory {}", dir.display());
        self.must(&what, &Call::sh(PRIVATE_DIR, &[text(dir)?]))?;
        Ok(())
    }

    /// Writes a file only its owner reads, in one step, into a directory
    /// that is there. A file that is there is replaced.
    pub fn write_private(&self, path: &Path, content: &str) -> Result<(), String> {
        let what = format!("writing {}", path.display());
        let bytes = content.len().to_string();
        let call = Call::sh(WRITE, &[text(path)?, &bytes]).stdin(content);
        self.must(&what, &call)?;
        Ok(())
    }

    /// Makes `link` a link to `program`, in one step.
    pub fn link(&self, program: &Path, link: &Path) -> Result<(), String> {
        let what = format!("linking {}", link.display());
        self.must(&what, &Call::sh(LINK, &[text(program)?, text(link)?]))?;
        Ok(())
    }

    /// Removes a directory with everything in it. One that is not there is
    /// fine.
    pub fn remove_dir(&self, dir: &Path) -> Result<(), String> {
        let what = format!("removing {}", dir.display());
        self.must(&what, &Call::sh(REMOVE, &[text(dir)?]))?;
        Ok(())
    }

    /// Copies a file with its mode, and says whether there was one. What it
    /// holds stays on the Arena. A copy from before is gone either way.
    pub fn copy_private(&self, path: &Path, to: &Path) -> Result<bool, String> {
        let what = format!("copying {}", path.display());
        let said = self.must(&what, &Call::sh(COPY, &[text(path)?, text(to)?]))?;
        Ok(!said.is_empty())
    }

    /// What a file holds. `None`: it is not there. A link that leads nowhere
    /// is an error. No error repeats what came of the file: that is on the
    /// standard output, and may be a login.
    pub fn read(&self, path: &Path) -> Result<Option<String>, String> {
        let ran = self.run(&Call::sh(READ, &[text(path)?]))?;
        match ran.code {
            Some(0) => Ok(Some(ran.stdout)),
            Some(3) => Ok(None),
            _ if !ran.stderr.trim().is_empty() => Err(ran.said()),
            Some(code) => Err(format!("reading it ended with exit code {code}")),
            None => Err("reading it was ended by a signal".to_owned()),
        }
    }

    /// Whether a directory is there.
    pub fn is_dir(&self, path: &Path) -> Result<bool, String> {
        Ok(self.run(&Call::sh(IS_DIR, &[text(path)?]))?.ok())
    }

    /// Moves a file onto another, in one step.
    pub fn rename(&self, from: &Path, to: &Path) -> Result<(), String> {
        let what = format!("moving {}", from.display());
        self.must(&what, &Call::new("mv", &["-f", text(from)?, text(to)?]))?;
        Ok(())
    }

    /// Removes files. Those that are not there are fine.
    pub fn remove_files(&self, paths: &[&Path]) -> Result<(), String> {
        let mut words = Vec::new();
        for path in paths {
            words.push(text(path)?);
        }
        self.must("removing files", &Call::sh(REMOVE_FILES, &words))?;
        Ok(())
    }

    /// Those of `programs` that are no program on the Arena, in their
    /// order.
    pub fn lacking<'p>(&self, programs: &[&'p Path]) -> Result<Vec<&'p Path>, String> {
        let mut words = Vec::new();
        for program in programs {
            words.push(text(program)?);
        }
        let said = self.must("looking for the programs", &Call::sh(PROGRAMS, &words))?;
        let mut lacking = Vec::new();
        for line in said.lines() {
            let at: usize = line.trim().parse().unwrap_or(0);
            match at.checked_sub(1).and_then(|at| programs.get(at)) {
                Some(program) => lacking.push(*program),
                None => return Err(format!("looking for the programs gave {line:?}")),
            }
        }
        Ok(lacking)
    }
}
