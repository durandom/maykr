//! Which checkout a directory belongs to: a harness asks about the
//! repository and not about the directory alone. And the file it keeps the
//! answers in, on another host: looked at and replaced by commands that run
//! there, as `host` does it on this one.
//!
//! What is trusted, and how a file says so, is for the adapter to know.

use std::path::{Path, PathBuf};

use maykr_core::Call;
use maykr_core::harness_config::ConfigError;
use maykr_daemon::ArenaFiles;

use crate::host::{not_written, refused, unreadable};

/// A directory a session works in, as its host sees it. Every path has
/// its links followed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spot {
    pub dir: PathBuf,
    /// The top of the working tree it lies in.
    pub top: PathBuf,
    /// The main checkout, when `top` is a worktree of a normal clone.
    pub main: Option<PathBuf>,
    /// The home of the user the session belongs to.
    pub home: PathBuf,
}

impl Spot {
    /// The spot on this host. Both paths are absolute: a relative one would
    /// be looked for where the daemon runs, and `look` refuses it.
    pub fn here(dir: &Path, home: &Path) -> Self {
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

/// The path with its links followed, as a harness keys it (`/tmp` is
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
pub fn main_checkout(top: &Path) -> Option<PathBuf> {
    let file = top.join(".git");
    // A main checkout has a directory there. What else is no file came with
    // the directory too: to read a pipe never ends.
    if !file.is_file() {
        return None;
    }
    let text = std::fs::read_to_string(file).ok()?;
    let (main, gitdir) = main_root(top, &text)?;
    gitdir.is_dir().then(|| real(&main))
}

/// The root of the main checkout and what it keeps about the worktree, as
/// the text of the worktree's `.git` names them. That text came with the
/// directory and may name any path: it counts, as for git, when what the
/// main checkout keeps is there.
fn main_root(top: &Path, text: &str) -> Option<(PathBuf, PathBuf)> {
    let named = text.lines().find_map(|line| line.strip_prefix("gitdir:"))?;
    let gitdir = top.join(named.trim());
    let worktrees = gitdir.parent()?;
    let common = worktrees.parent()?;
    if worktrees.file_name()? != "worktrees" || common.file_name()? != ".git" {
        return None;
    }
    let main = common.parent()?.to_owned();
    Some((main, gitdir))
}

/// Says where a directory lies and gives a file: `$1` is the home, `$2`
/// the directory, `$3` the file. One line each: the home and the directory
/// with their links followed, the top of the working tree, what its `.git`
/// points to, the checksum of the file; then the file. The exit code says
/// when there is no such file: the first four lines are there all the
/// same. The checksum is taken first: a file that is changed while it is
/// read is noticed when it is replaced. A name with a line end in it would
/// be read as that of another directory: it is refused.
const LOOK: &str = r#"set -eu
follow() { if [ -d "$1" ]; then (cd -P -- "$1" && pwd -P); else printf '%s\n' "$1"; fi; }
if [ "$( (follow "$1"; follow "$2") | wc -l)" -gt 2 ]; then
    echo "a line end stands in the name of a directory" >&2
    exit 1
fi
follow "$1"
dir=$(follow "$2")
printf '%s\n' "$dir"
top=$dir
while [ ! -e "$top/.git" ] && [ "$top" != / ]; do top=$(dirname -- "$top"); done
[ -e "$top/.git" ] || top=$dir
printf '%s\n' "$top"
if [ -f "$top/.git" ]; then sed -n '/^gitdir:/{p;q;}' "$top/.git" | tr -d '\n'; fi
echo
[ -f "$3" ] || exit 3
cksum < "$3"
cat "$3""#;

/// Follows the links of the main checkout `$1`, and says nothing when what
/// it keeps about the worktree, the directory `$2`, is not there. Without
/// `-P`, `cd` takes `link/..` for the directory the link lies in.
const FOLLOW: &str = r#"if [ -d "$2" ]; then cd -P -- "$1" && pwd -P; fi"#;

/// Puts the text on the standard input in place of the file `$1` in one
/// step, under the lock `host::Lock` takes on this host, when the file
/// still has the checksum `$2`. `$3` is how many bytes the text has. A
/// lock is waited for, five seconds, and one older than a minute was left
/// behind.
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

/// What a file of another host held when it was looked at. It cannot be
/// printed: such a file may hold a login.
pub struct Found {
    pub text: String,
    /// The checksum of the file there.
    sum: String,
}

impl Found {
    /// Whether the text is byte for byte what the file held. A byte that
    /// is no text comes here as another character, and a file may change
    /// while it is read: such a text cannot be sent back.
    pub fn whole(&self) -> bool {
        cksum(self.text.as_bytes()) == self.sum
    }
}

/// A path as a command there gets it.
fn text(path: &Path) -> Result<&str, ConfigError> {
    match path.to_str() {
        Some(text) if path.is_absolute() => Ok(text),
        _ => Err(refused(format!(
            "{} is not an absolute path in text",
            path.display()
        ))),
    }
}

/// Where `dir` lies on another host, and what a file there holds. `None`:
/// the file is not there. Nothing is written.
pub fn look(
    files: &ArenaFiles,
    file: &Path,
    dir: &Path,
    home: &Path,
) -> Result<(Spot, Option<Found>), ConfigError> {
    let call = Call::sh(LOOK, &[text(home)?, text(dir)?, text(file)?]);
    let ran = files.run(&call).map_err(|error| unreadable(file, error))?;
    let there = match ran.code {
        Some(0) => true,
        Some(3) => false,
        _ => return Err(unreadable(file, ran.said())),
    };
    let mut parts = ran.stdout.splitn(6, '\n');
    let mut line = || parts.next().unwrap_or_default().to_owned();
    let (home, dir, top) = (line().into(), line().into(), PathBuf::from(line()));
    let (git, sum, held) = (line(), line(), line());
    let main = match main_root(&top, &git) {
        None => None,
        Some((main, gitdir)) => {
            let call = Call::sh(FOLLOW, &[text(&main)?, text(&gitdir)?]);
            let said = files.must("following a link", &call);
            let said = said.map_err(|error| unreadable(file, error))?;
            said.strip_suffix('\n').map(PathBuf::from)
        }
    };
    let spot = Spot {
        dir,
        top,
        main,
        home,
    };
    Ok((spot, there.then_some(Found { text: held, sum })))
}

/// Puts `new` in place of a file on another host in one step and under its
/// lock. False: the file no longer holds what was found, or that did not
/// arrive whole. Nothing was written then: look again. A lock that stays
/// held is an error.
pub fn put(files: &ArenaFiles, file: &Path, found: &Found, new: &str) -> Result<bool, ConfigError> {
    if !found.whole() {
        return Ok(false);
    }
    // The text goes over beside the command: every user of a host can read
    // a command line.
    let call = Call::sh(PUT, &[text(file)?, &found.sum, &new.len().to_string()]).stdin(new);
    let ran = files.run(&call).map_err(|error| not_written(file, error))?;
    match ran.code {
        Some(0) => Ok(true),
        Some(5) => Ok(false),
        _ => Err(not_written(file, ran.said())),
    }
}

/// The checksum as `cksum` prints it (POSIX): of what arrived here, to
/// compare it with what the file holds there.
pub fn cksum(bytes: &[u8]) -> String {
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

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::thread::sleep;
    use std::time::Duration;

    use super::PUT;

    /// A connection may end while the script waits for a lock, and the text
    /// may hold a login. Not every shell cleans up when a signal ends it.
    #[test]
    fn a_replacing_that_is_ended_there_leaves_nothing_of_the_text() {
        let dir = std::env::temp_dir().join(format!("maykr-files-ended-{}", std::process::id()));
        for shell in ["/bin/sh", "/bin/dash"] {
            if !Path::new(shell).exists() {
                continue;
            }
            fs::create_dir_all(dir.join("state.lock")).unwrap();
            fs::write(dir.join("state"), "theirs").unwrap();
            fs::write(dir.join("login"), "ours").unwrap();
            let file = dir.join("state").display().to_string();
            let mut script = Command::new(shell)
                .args(["-c", PUT, "sh", &file, "1 2", "4"])
                .stdin(fs::File::open(dir.join("login")).unwrap())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let pid = script.id().to_string();
            let new = dir.join(format!("state.tmp.maykr.{pid}"));
            let written = (0..500).any(|_| {
                sleep(Duration::from_millis(20));
                fs::read_to_string(&new).is_ok_and(|text| text == "ours")
            });
            let ended = Command::new("/bin/sh")
                .args(["-c", "kill -s TERM \"$1\"", "sh", &pid])
                .status();
            let code = script.wait().unwrap();
            let left = new.exists();
            fs::remove_dir_all(&dir).unwrap();
            assert!(written && ended.unwrap().success() && !code.success());
            assert!(!left, "{shell} leaves it behind");
        }
    }
}
