//! Folder trust: the program asks, in its window, whether the directory
//! it is started in is trusted, and waits for the answer. A Session of
//! maykr's must not wait, so the daemon gives the answer before the start.
//!
//! Read from https://code.claude.com/docs (settings, permissions,
//! worktrees), not from memory:
//!
//! - The answer is kept in the state file of the user, `~/.claude.json`,
//!   as `projects["<path>"].hasTrustDialogAccepted = true`. No flag, no
//!   variable and no settings key answers it for the terminal program.
//! - The path is the root of the repository the directory lies in; in a
//!   worktree it is the root of the main checkout; outside a repository
//!   it is the directory itself. A trusted directory covers what lies
//!   below it.
//! - Trust for the home directory is never kept.
//!
//! The writer is adapted from vega 1.0
//! (`crates/vega-herdr/src/launch.rs`, `trust_claude_in` and `set_trust`):
//! under the program's own lock, on a fresh read, it sets that one key,
//! puts the new file in place of the old one in one step and reads it
//! back. Not adapted: vega 1.0 printed the whole file anew, and here the
//! entry is put into the text and no other byte changes (`json_text`).
//! vega 1.0 saw the program (2.1.296) walk from the directory up to
//! the top of the working tree and no further, which in a worktree is the
//! worktree and not the main checkout. So both are written: the top of
//! the working tree, and for a worktree the root of its main checkout.

use std::path::{Path, PathBuf};

use maykr_core::Call;
use maykr_core::harness_config::{ConfigError, Host, Trusted};
use maykr_daemon::ArenaFiles;
use serde_json::{Map, Value, json};

use crate::host::{From, Lock, changed, object_of, read_object, replace, unreadable};
use crate::json_text::Change;

/// The state file of the program, in the home of its user.
pub const STATE: &str = ".claude.json";

pub fn state_file(host: &Host) -> PathBuf {
    host.home.join(STATE)
}

/// The path with its links followed, as the program keys it (`/tmp` is
/// `/private/tmp` on a Mac). A path that is not there stays as it is.
fn real(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_owned())
}

/// The top of the working tree `dir` lies in: the nearest directory with
/// a `.git`. Outside a repository it is `dir`.
fn toplevel(dir: &Path) -> &Path {
    let top = dir.ancestors().find(|at| at.join(".git").exists());
    top.unwrap_or(dir)
}

/// The root of the main checkout, when `top` is a worktree of a normal
/// clone: its `.git` is a file that points into `<root>/.git/worktrees/`.
fn main_checkout(top: &Path) -> Option<PathBuf> {
    // A directory cannot be read as a text: a main checkout gives none.
    let text = std::fs::read_to_string(top.join(".git")).ok()?;
    main_root(top, &text).map(|main| real(&main))
}

/// The root of the main checkout, as the text of a worktree's `.git`
/// names it.
fn main_root(top: &Path, text: &str) -> Option<PathBuf> {
    let named = text.lines().find_map(|line| line.strip_prefix("gitdir:"))?;
    let gitdir = top.join(named.trim());
    let worktrees = gitdir.parent()?;
    let common = worktrees.parent()?;
    if worktrees.file_name()? != "worktrees" || common.file_name()? != ".git" {
        return None;
    }
    common.parent().map(Path::to_owned)
}

/// Whether the state says the path is trusted. The program looks the
/// path up as it is, so nothing is done to it here either.
pub fn trusts(state: &Map<String, Value>, path: &str) -> bool {
    let project = state.get("projects").and_then(|all| all.get(path));
    project.and_then(|project| project.get("hasTrustDialogAccepted")) == Some(&json!(true))
}

/// Marks the path trusted and leaves everything else of its entry. False
/// when the state is not shaped as the program writes it.
fn set_trust(state: &mut Map<String, Value>, path: &str) -> bool {
    let projects = state.entry("projects").or_insert_with(|| json!({}));
    let Some(projects) = projects.as_object_mut() else {
        return false;
    };
    let project = projects.entry(path).or_insert_with(|| json!({}));
    let Some(project) = project.as_object_mut() else {
        return false;
    };
    project.insert("hasTrustDialogAccepted".to_owned(), json!(true));
    true
}

fn refused(reason: String) -> ConfigError {
    ConfigError::Refused { reason }
}

/// A directory a session works in, as its host sees it. Every path has
/// its links followed.
struct Spot {
    dir: PathBuf,
    /// The top of the working tree it lies in.
    top: PathBuf,
    /// The main checkout, when `top` is a worktree of a normal clone.
    main: Option<PathBuf>,
    home: PathBuf,
}

impl Spot {
    /// The spot on this host.
    fn here(dir: &Path, home: &Path) -> Self {
        let dir = real(dir);
        let top = toplevel(&dir).to_owned();
        Self {
            main: main_checkout(&top),
            home: real(home),
            dir,
            top,
        }
    }
}

/// The paths to write so that the program started at `spot` does not ask,
/// given what the state trusts already.
fn wanted(state: &Map<String, Value>, spot: &Spot) -> Result<Vec<String>, ConfigError> {
    let (dir, top, home) = (&*spot.dir, &*spot.top, &*spot.home);
    let text = |path: &Path| match path.to_str() {
        Some(text) => Ok(text.to_owned()),
        None => Err(refused(format!("{} is not text", path.display()))),
    };
    if dir == home || top == home {
        let why = "the harness keeps no trust for a home directory: a session works below it";
        return Err(refused(format!("{}: {why}", dir.display())));
    }
    let mut wanted = Vec::new();
    // The program's own walk: the directory and what lies above it, up to
    // the top of the working tree.
    let mut walk = dir.ancestors().take_while(|at| at.starts_with(top));
    let trusted = walk.try_fold(false, |any, at| Ok(any || trusts(state, &text(at)?)));
    if !trusted? {
        wanted.push(text(top)?);
    }
    if let Some(main) = spot.main.as_deref().filter(|main| *main != home) {
        let main = text(main)?;
        if !trusts(state, &main) {
            wanted.push(main);
        }
    }
    Ok(wanted)
}

/// The text of the state file with every path marked trusted. `state` is
/// what the text holds.
fn with_trust(
    file: &Path,
    text: &str,
    mut state: Map<String, Value>,
    paths: &[String],
) -> Result<String, ConfigError> {
    if !paths.iter().all(|path| set_trust(&mut state, path)) {
        let why = "its projects are not shaped as the harness writes them";
        return Err(unreadable(file, why));
    }
    let change = |path: &String| Change {
        path: ["projects", path, "hasTrustDialogAccepted"]
            .map(str::to_owned)
            .to_vec(),
        value: json!(true),
    };
    let changes: Vec<Change> = paths.iter().map(change).collect();
    changed(file, text, &changes, &state)
}

fn read(file: &Path) -> Result<Map<String, Value>, ConfigError> {
    read_object(file)?.ok_or_else(|| never_ran(file))
}

fn never_ran(file: &Path) -> ConfigError {
    let why = "it is not there: the harness has not been run and logged in by this user";
    unreadable(file, why)
}

/// Whether the program of the user of `home` would start in `dir`
/// without asking. It reads the state file and writes nothing.
pub fn is_trusted(file: &Path, dir: &Path, home: &Path) -> Result<bool, ConfigError> {
    if !dir.is_absolute() {
        return Err(refused(format!(
            "{} is not an absolute path",
            dir.display()
        )));
    }
    Ok(wanted(&read(file)?, &Spot::here(dir, home))?.is_empty())
}

/// Makes the program of the user of `home` trust `dir`. Nothing is
/// written when it does already.
pub fn trust(file: &Path, dir: &Path, home: &Path) -> Result<Trusted, ConfigError> {
    if is_trusted(file, dir, home)? {
        return Ok(Trusted::Already);
    }
    let spot = Spot::here(dir, home);
    let written = {
        // The program rewrites this file whenever it likes: look again
        // under its lock, and write what was read there.
        let _lock = Lock::take(file)?;
        let text = From::Here.text(file)?.ok_or_else(|| never_ran(file))?;
        let state = object_of(file, &text)?;
        let paths = wanted(&state, &spot)?;
        if !paths.is_empty() {
            replace(file, &with_trust(file, &text, state, &paths)?, false)?;
        }
        paths
    };
    let state = read(file)?;
    if let Some(lost) = written.iter().find(|path| !trusts(&state, path)) {
        let why = format!("the trust for {lost} was lost again: another program wrote the file");
        return Err(crate::host::not_written(file, why));
    }
    Ok(Trusted::New)
}

/// Says where a directory lies and gives the state file: `$1` is the
/// home, `$2` the directory, `$3` the state file. One line each: the home
/// and the directory with their links followed, the top of the working
/// tree, what its `.git` points to, the checksum of the state file; then
/// the state file. The checksum is taken first: a file that is changed
/// while it is read is noticed when it is replaced.
const LOOK: &str = r#"set -eu
follow() { if [ -d "$1" ]; then (cd -- "$1" && pwd -P); else printf '%s\n' "$1"; fi; }
[ -f "$3" ] || exit 3
follow "$1"
dir=$(follow "$2")
printf '%s\n' "$dir"
top=$dir
while [ ! -e "$top/.git" ] && [ "$top" != / ]; do top=$(dirname -- "$top"); done
[ -e "$top/.git" ] || top=$dir
printf '%s\n' "$top"
if [ -f "$top/.git" ]; then sed -n '/^gitdir:/{p;q;}' "$top/.git" | tr -d '\n'; fi
echo
cksum < "$3"
cat "$3""#;

/// Follows the links of the directory `$1`.
const FOLLOW: &str = r#"if [ -d "$1" ]; then cd -- "$1" && pwd -P; else printf '%s\n' "$1"; fi"#;

/// Puts the text on the standard input in place of the state file `$1` in
/// one step, under the program's own lock, when the file still has the
/// checksum `$2`. `$3` is how many bytes the text has. A lock is waited
/// for, five seconds, and one older than a minute was left behind.
const PUT: &str = r#"set -eu
umask 077
file=$1; lock=$1.lock; new=$1.tmp.maykr.$$
trap 'rm -f "$new"' EXIT
trap 'exit 1' HUP INT TERM
rm -f "$new"
cat > "$new"
if [ "$(wc -c < "$new" | tr -d ' ')" != "$3" ]; then echo "the text did not arrive whole" >&2; exit 1; fi
tries=0
until mkdir "$lock" 2>/dev/null; do
    if [ -n "$(find "$lock" -prune -mmin +1 2>/dev/null)" ] && rmdir "$lock" 2>/dev/null; then continue; fi
    tries=$((tries + 1))
    if [ "$tries" -gt 5 ]; then echo "another program holds its lock" >&2; exit 1; fi
    sleep 1
done
trap 'rm -f "$new"; rmdir "$lock"' EXIT
[ "$(cksum < "$file")" = "$2" ] || exit 5
mv -f "$new" "$file""#;

/// The checksum as `cksum` prints it (POSIX): of what arrived here, to
/// compare it with what the file holds there.
fn cksum(bytes: &[u8]) -> String {
    let mut length = bytes.len();
    let mut tail = Vec::new();
    while length > 0 {
        tail.push(length.to_le_bytes()[0]);
        length >>= 8;
    }
    let crc = bytes.iter().chain(&tail).fold(0_u32, |crc, byte| {
        (0..8).fold(crc ^ (u32::from(*byte) << 24), |crc, _| {
            (crc << 1) ^ if crc >> 31 == 1 { 0x04c1_1db7 } else { 0 }
        })
    });
    format!("{} {}", !crc, bytes.len())
}

/// How often a file that changes under the daemon's hands is tried again.
const TRIES: usize = 3;

/// As `trust`, for the user of `home` on an Arena that is not this host.
/// Every look and every change is a command run there; the state, which
/// may hold a login, travels on standard input and output and stands in no
/// argument and in no error.
pub fn trust_on(
    files: &ArenaFiles,
    file: &Path,
    dir: &Path,
    home: &Path,
) -> Result<Trusted, ConfigError> {
    let text = |path: &Path| match path.to_str() {
        Some(text) if path.is_absolute() => Ok(text.to_owned()),
        _ => Err(refused(format!(
            "{} is not an absolute path in text",
            path.display()
        ))),
    };
    let (file_text, dir, home) = (text(file)?, text(dir)?, text(home)?);
    let failed = |error: String| crate::host::not_written(file, error);
    let look = || -> Result<(Spot, String, String), ConfigError> {
        let call = Call::sh(LOOK, &[&home, &dir, &file_text]);
        let ran = files.run(&call).map_err(|error| unreadable(file, error))?;
        match ran.code {
            Some(0) => {}
            Some(3) => return Err(never_ran(file)),
            _ => return Err(unreadable(file, ran.said())),
        }
        let mut parts = ran.stdout.splitn(6, '\n');
        let mut line = || parts.next().unwrap_or_default().to_owned();
        let (home, dir, top) = (line().into(), line().into(), PathBuf::from(line()));
        let (git, sum, state) = (line(), line(), line());
        let main = match main_root(&top, &git) {
            None => None,
            Some(main) => {
                let said = files.must("following a link", &Call::sh(FOLLOW, &[text(&main)?]));
                let said = said.map_err(|error| unreadable(file, error))?;
                Some(PathBuf::from(said.trim_end_matches('\n')))
            }
        };
        let spot = Spot {
            dir,
            top,
            main,
            home,
        };
        Ok((spot, sum, state))
    };

    let mut whole = true;
    for tried in 0..TRIES {
        let (spot, sum, text) = look()?;
        let state = object_of(file, &text)?;
        let paths = wanted(&state, &spot)?;
        if paths.is_empty() {
            // Seen on a fresh read: after a change of ours, or before any.
            return Ok(if tried == 0 {
                Trusted::Already
            } else {
                Trusted::New
            });
        }
        // A byte that is no text comes here as another character, and a
        // file may change while it is read: such a text is not sent back.
        whole = cksum(text.as_bytes()) == sum;
        if !whole {
            continue;
        }
        let new = with_trust(file, &text, state, &paths)?;
        let call = Call::sh(PUT, &[&file_text, &sum, &new.len().to_string()]);
        let ran = files.run(&call.stdin(&new)).map_err(failed)?;
        if !matches!(ran.code, Some(0 | 5)) {
            return Err(failed(ran.said()));
        }
    }
    let (spot, _, text) = look()?;
    if wanted(&object_of(file, &text)?, &spot)?.is_empty() {
        return Ok(Trusted::New);
    }
    if !whole {
        let why = "what arrives of it is not byte for byte what it holds: it is not all text in \
                   UTF-8, or another program keeps writing it";
        return Err(unreadable(file, why));
    }
    Err(failed(
        "another program keeps writing the file, and the trust was lost each time".to_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;
    use crate::host::with_suffix;

    /// A throwaway directory with a home in it that the harness has run
    /// in: the state file is there.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(state: &str) -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let nth = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("v2h-trust-{}-{nth}", std::process::id());
            let path = std::env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(path.join("home")).unwrap();
            let scratch = Self(path.canonicalize().unwrap());
            fs::write(scratch.file(), state).unwrap();
            scratch
        }

        fn home(&self) -> PathBuf {
            self.0.join("home")
        }

        fn file(&self) -> PathBuf {
            self.home().join(STATE)
        }

        fn dir(&self, name: &str) -> PathBuf {
            let dir = self.0.join(name);
            fs::create_dir_all(&dir).unwrap();
            dir
        }

        fn state(&self) -> Map<String, Value> {
            read_object(&self.file()).unwrap().unwrap()
        }

        fn trust(&self, dir: &Path) -> Result<Trusted, ConfigError> {
            trust(&self.file(), dir, &self.home())
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn key(path: &Path) -> &str {
        path.to_str().unwrap()
    }

    // From vega 1.0, `trust_claude_writes_atomically_and_keeps_the_rest`.
    #[test]
    fn trust_is_written_in_one_step_and_the_rest_of_the_state_stays() {
        let scratch = Scratch::new(r#"{"b": 1, "a": {"z": 1, "y": 2}, "projects": {}}"#);
        let dir = scratch.dir("work");

        assert_eq!(scratch.trust(&dir), Ok(Trusted::New));

        let state = scratch.state();
        assert!(trusts(&state, key(&dir)));
        assert_eq!(state["b"], json!(1));
        assert_eq!(state["a"], json!({"z": 1, "y": 2}));
        // No lock, no half-written file and no copy is left behind.
        assert!(!with_suffix(&scratch.file(), ".lock").exists());
        assert_eq!(fs::read_dir(scratch.home()).unwrap().count(), 1);
        // Asked again, nothing is written.
        let before = fs::read_to_string(scratch.file()).unwrap();
        assert_eq!(scratch.trust(&dir), Ok(Trusted::Already));
        assert_eq!(fs::read_to_string(scratch.file()).unwrap(), before);
    }

    #[test]
    fn a_state_file_that_is_broken_or_strange_stays_as_it_is() {
        for strange in [
            "{broken",
            "[]",
            r#"{"projects": []}"#,
            r#"{"projects": {"X": 1}}"#,
        ] {
            let scratch = Scratch::new("{}");
            let dir = scratch.dir("work");
            let strange = strange.replace('X', key(&dir));
            fs::write(scratch.file(), &strange).unwrap();

            let refused = scratch.trust(&dir).unwrap_err();

            assert!(
                matches!(refused, ConfigError::Unreadable { .. }),
                "{refused:?}"
            );
            assert_eq!(fs::read_to_string(scratch.file()).unwrap(), strange);
            assert_eq!(fs::read_dir(scratch.home()).unwrap().count(), 1);
        }
    }

    #[test]
    fn what_the_entry_of_a_directory_held_is_kept() {
        let scratch = Scratch::new("{}");
        let dir = scratch.dir("work");
        let state = json!({"projects": {key(&dir): {
            "hasTrustDialogAccepted": false,
            "allowedTools": ["x"],
        }}});
        fs::write(scratch.file(), state.to_string()).unwrap();

        assert_eq!(scratch.trust(&dir), Ok(Trusted::New));

        let entry = &scratch.state()["projects"][key(&dir)];
        assert_eq!(entry["allowedTools"], json!(["x"]));
        assert_eq!(entry["hasTrustDialogAccepted"], json!(true));
    }

    #[test]
    fn a_user_whose_harness_never_ran_gets_no_state_file_made_up() {
        let scratch = Scratch::new("{}");
        let dir = scratch.dir("work");
        fs::remove_file(scratch.file()).unwrap();

        let refused = scratch.trust(&dir).unwrap_err();

        assert!(
            refused.to_string().contains("has not been run"),
            "{refused}"
        );
        assert!(!scratch.file().exists());
    }

    #[test]
    fn the_home_directory_and_a_path_that_is_not_absolute_are_refused() {
        let scratch = Scratch::new("{}");
        for dir in [scratch.home(), PathBuf::from("work")] {
            let refused = scratch.trust(&dir).unwrap_err();
            assert!(
                matches!(refused, ConfigError::Refused { .. }),
                "{refused:?}"
            );
        }
        assert_eq!(fs::read_to_string(scratch.file()).unwrap(), "{}");
    }

    // The values `cksum` prints on this host and the check value of POSIX.
    #[test]
    fn the_checksum_is_the_one_the_arena_prints() {
        assert_eq!(cksum(b""), "4294967295 0");
        assert_eq!(cksum(b"123456789"), "930766865 9");
        // Longer than one byte of a length can say.
        let scratch = Scratch::new(&"x".repeat(70_000));
        let printed = std::process::Command::new("cksum")
            .stdin(fs::File::open(scratch.file()).unwrap())
            .output()
            .unwrap();
        let printed = String::from_utf8(printed.stdout).unwrap();
        assert_eq!(printed.trim(), cksum("x".repeat(70_000).as_bytes()));
    }

    // From vega 1.0, `claude_walk_stops_at_the_git_toplevel`.
    #[test]
    fn trust_is_keyed_on_the_top_of_the_working_tree_and_a_parent_above_it_does_not_count() {
        let scratch = Scratch::new("{}");
        let repo = scratch.dir("src/app");
        fs::create_dir(repo.join(".git")).unwrap();
        let sub = scratch.dir("src/app/crates/core");
        // The directory above the repository is trusted: that is not the
        // repository.
        let above =
            json!({"projects": {key(&scratch.dir("src")): {"hasTrustDialogAccepted": true}}});
        fs::write(scratch.file(), above.to_string()).unwrap();

        assert_eq!(scratch.trust(&sub), Ok(Trusted::New));

        let state = scratch.state();
        assert!(trusts(&state, key(&repo)));
        assert!(!trusts(&state, key(&sub)));
        // The repository covers every directory in it.
        assert_eq!(scratch.trust(&repo), Ok(Trusted::Already));
        assert_eq!(
            scratch.trust(&scratch.dir("src/app/docs")),
            Ok(Trusted::Already)
        );
    }

    #[test]
    fn a_worktree_is_trusted_as_itself_and_as_its_main_checkout() {
        let scratch = Scratch::new("{}");
        let main = scratch.dir("src/app");
        fs::create_dir_all(main.join(".git/worktrees/fix")).unwrap();
        let worktree = scratch.dir("trees/fix");
        let gitdir = main.join(".git/worktrees/fix");
        fs::write(
            worktree.join(".git"),
            format!("gitdir: {}\n", gitdir.display()),
        )
        .unwrap();

        assert_eq!(scratch.trust(&worktree), Ok(Trusted::New));

        let state = scratch.state();
        assert!(trusts(&state, key(&worktree)));
        assert!(trusts(&state, key(&main)));
        assert_eq!(scratch.trust(&worktree), Ok(Trusted::Already));

        // A submodule's `.git` is a file too, and names no main checkout.
        let module = scratch.dir("src/app/vendor/lib");
        fs::write(module.join(".git"), "gitdir: ../../.git/modules/lib\n").unwrap();
        assert_eq!(main_checkout(&module), None);
    }

    #[test]
    fn a_lock_somebody_holds_is_waited_for_and_not_broken() {
        let scratch = Scratch::new("{}");
        let lock = with_suffix(&scratch.file(), ".lock");
        fs::create_dir(&lock).unwrap();

        let held = Lock::take_within(&scratch.file(), std::time::Duration::from_millis(120));

        assert!(matches!(held, Err(ConfigError::NotWritten { .. })));
        assert!(lock.exists(), "the lock of another program stays");
        fs::remove_dir(&lock).unwrap();
        drop(Lock::take(&scratch.file()).unwrap());
        assert!(!lock.exists());
    }
}
