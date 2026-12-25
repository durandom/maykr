//! A seat the Slayer took by hand: the token of its session, one file per
//! terminal of the mux, beside the Slayer's login and for the user alone.
//!
//! ```text
//! <XDG_CONFIG_HOME or ~/.config>/maykr-cli/seats/<terminal>     mode 0600
//! ```
//!
//! While the file of a terminal is there, every command in that terminal
//! goes with its token and none with the Slayer's login, a dead token
//! included: `maykr seat leave` removes it.
//!
//! The file is picked by the name of the terminal alone, and that name is
//! what the environment says: a program started elsewhere may carry the
//! name of a terminal it does not run in. That fails to the safe side.
//! With the file, a caller is the seat, and a seat may do less than the
//! Slayer; without it, nothing is different from before.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::login;

/// The directory of the files, below the CLI's own.
pub const DIR: &str = "seats";

/// The longest name of a terminal that is taken for one.
const LONGEST: usize = 128;

/// Where the tokens of the seats are kept, from what the environment
/// says. `None` when there is no home directory to keep them in.
pub fn dir(var: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let login = login::path(var)?;
    Some(login.parent()?.join(DIR))
}

/// Whether a name of a terminal can be the name of its file. It comes
/// from the environment: it must name one file in the directory of the
/// seats and nothing else. A mux names a terminal with letters, digits
/// and a few signs, the colon among them. A dot is none of them: the
/// file is written beside its place first, under its name and `.new`.
pub fn is_name(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_:".contains(c);
    !name.is_empty() && name.len() <= LONGEST && name.chars().all(plain)
}

/// Whether a seat was taken in the terminal of this file: something is at
/// its place, be it a file that cannot be used. Where it cannot be said,
/// one was.
pub fn is_taken(file: &Path) -> bool {
    match fs::symlink_metadata(file) {
        Ok(_) => true,
        // Nothing is there, or the directory of the seats is none.
        Err(error) => !matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory),
    }
}

/// The token of the seat. A file that holds none is no way back to the
/// Slayer's login: it is an error, as a file others can read is.
pub fn read(file: &Path) -> Result<String, String> {
    match login::read(file)? {
        Some(token) => Ok(token),
        None => Err(format!("{} holds no token", file.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_of_a_terminal_is_the_name_of_one_file_in_the_directory_or_no_name() {
        for name in [
            "terminal:1",
            "block:0a1b2c3d-0000-4000-8000-00000000abcd",
            "a_b",
        ] {
            assert!(is_name(name), "{name}");
        }
        let long = "a".repeat(LONGEST + 1);
        let none = [
            "", ".", "..", ".hidden", "a.new", "a/b", "../a", "/a", "a b", "a\nb", "a\0", "ä",
        ];
        for name in none.into_iter().chain([long.as_str()]) {
            assert!(!is_name(name), "{name:?}");
        }
    }

    #[test]
    fn a_seat_was_taken_where_something_is_at_its_place_or_nobody_can_say() {
        let name = format!("maykr-client-seat-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("seats")).expect("a directory");
        let file = dir.join("seats/terminal:1");

        // Nothing is there, or the directory of the seats is a file.
        assert!(!is_taken(&file));
        assert!(!is_taken(&dir.join("none/terminal:1")));
        fs::write(dir.join("in-the-way"), "").expect("a file");
        assert!(!is_taken(&dir.join("in-the-way/terminal:1")));
        // Something is there, be it nothing a token can be read from.
        fs::create_dir(&file).expect("a directory in its place");
        assert!(is_taken(&file));
        // The way there leads in a circle: it cannot be said. One was.
        std::os::unix::fs::symlink("circle", dir.join("circle")).expect("a link");
        assert!(is_taken(&dir.join("circle/terminal:1")));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_seats_are_kept_beside_the_login() {
        let config = |name: &str| (name == "XDG_CONFIG_HOME").then(|| "/home/me/.cfg".to_owned());
        let wanted = Path::new("/home/me/.cfg/maykr-cli/seats");
        assert_eq!(dir(config).as_deref(), Some(wanted));
        assert_eq!(dir(|_| None), None);
    }
}
