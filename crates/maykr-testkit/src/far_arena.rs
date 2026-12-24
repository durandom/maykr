//! An Arena with a file system of its own, for tests on one host.
//!
//! The daemon knows the Arena by paths that begin with a prefix which is
//! not there on this host. A command that is run through the double gets
//! the directory that plays the Arena's root in place of the prefix, and
//! in what the command writes the prefix stands again. So the two mistakes
//! a daemon can make about another host both show:
//!
//! - it reads or writes a path of the Arena on its own disk: the path is
//!   not there, and cannot be made by an ordinary user;
//! - it hands the Arena a path of its own disk: the double panics.
//!
//! What it does not stand for: a connection, another user, another system.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use maykr_core::{ArenaExec, ArenaName, Call, ExecError, Ran};

/// See the head of this file.
#[derive(Clone)]
pub struct FarArena {
    inner: Rc<dyn ArenaExec>,
    /// How the daemon names the root of the Arena.
    prefix: String,
    /// The directory that plays it.
    root: String,
    state: Rc<RefCell<State>>,
}

#[derive(Default)]
struct State {
    forbidden: Vec<String>,
    calls: Vec<Call>,
    away: bool,
}

impl std::fmt::Debug for FarArena {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FarArena")
            .field("prefix", &self.prefix)
            .field("root", &self.root)
            .finish_non_exhaustive()
    }
}

fn text(path: &Path) -> String {
    path.to_str().expect("a path in text").to_owned()
}

impl FarArena {
    /// The Arena whose root is played by the directory `root` and which
    /// the daemon knows by paths below `prefix`. `inner` runs the commands
    /// on this host, with a home below `root`.
    pub fn new(inner: Rc<dyn ArenaExec>, root: &Path, prefix: &str) -> Self {
        let root = root.canonicalize().expect("the root of the arena is there");
        assert!(prefix.starts_with('/') && !prefix.ends_with('/'));
        assert!(
            !Path::new(prefix).exists(),
            "{prefix} is there on this host: it stands for no other one"
        );
        let far = Self {
            inner,
            prefix: prefix.to_owned(),
            root: text(&root),
            state: Rc::default(),
        };
        // Its real place is nothing the daemon may know.
        far.state.borrow_mut().forbidden.push(far.root.clone());
        far
    }

    /// No command may name this path of the daemon's host, or one below.
    #[must_use]
    pub fn forbid(self, path: &Path) -> Self {
        self.state.borrow_mut().forbidden.push(text(path));
        self
    }

    /// A path of the Arena, as the daemon knows it.
    pub fn path(&self, name: &str) -> PathBuf {
        PathBuf::from(format!("{}/{name}", self.prefix))
    }

    /// Where a path of the Arena really is, for a test that looks.
    pub fn real(&self, path: &Path) -> PathBuf {
        let below = path.strip_prefix(&self.prefix);
        Path::new(&self.root).join(below.expect("a path of the arena"))
    }

    /// Every command that was run, as the daemon asked for it.
    pub fn calls(&self) -> Vec<Call> {
        self.state.borrow().calls.clone()
    }

    /// Takes the Arena off the network, or brings it back.
    pub fn away(&self, away: bool) {
        self.state.borrow_mut().away = away;
    }

    /// Whether the daemon's own disk has anything under the names of the
    /// Arena.
    pub fn leaked(&self) -> bool {
        Path::new(&self.prefix).exists()
    }

    fn check(&self, call: &Call) {
        let words = std::iter::once(&call.program)
            .chain(&call.args)
            .chain(call.env.values())
            .chain(&call.stdin);
        let state = self.state.borrow();
        for word in words {
            for path in &state.forbidden {
                assert!(
                    !word.contains(path.as_str()),
                    "a command for the arena names {path}, which is not there: {word:?}"
                );
            }
        }
    }
}

impl ArenaExec for FarArena {
    fn run(&self, arena: &ArenaName, call: &Call) -> Result<Ran, ExecError> {
        if self.state.borrow().away {
            return Err(ExecError::Unreachable {
                arena: arena.clone(),
                reason: "the test took it off the network".to_owned(),
            });
        }
        self.check(call);
        self.state.borrow_mut().calls.push(call.clone());
        let there = |word: &String| word.replace(&self.prefix, &self.root);
        let mapped = Call {
            program: there(&call.program),
            args: call.args.iter().map(there).collect(),
            env: (call.env.iter())
                .map(|(name, value)| (name.clone(), there(value)))
                .collect(),
            // The content of a file stays as it is: the Arena's own
            // programs know the Arena's names.
            stdin: call.stdin.clone(),
        };
        let ran = self.inner.run(arena, &mapped)?;
        let back = |text: String| text.replace(&self.root, &self.prefix);
        Ok(Ran {
            code: ran.code,
            stdout: back(ran.stdout),
            stderr: back(ran.stderr),
        })
    }
}
