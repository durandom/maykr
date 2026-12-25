//! What the tests of this crate share.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// A shell script in the place of the tool, in this directory.
///
/// Another process writes it: while a file is open for writing anywhere,
/// Linux does not start it, and a test beside this one may start a program
/// at any moment and hand it every open file for an instant.
pub fn stand_in(dir: &Path, body: &str) -> PathBuf {
    let path = dir.join("tool");
    let mut writer = Command::new("/bin/sh")
        .args(["-c", "cat > \"$1\" && chmod 0755 \"$1\"", "sh"])
        .arg(&path)
        .stdin(Stdio::piped())
        .spawn()
        .expect("a shell");
    let mut input = writer.stdin.take().expect("its input");
    write!(input, "#!/bin/sh\n{body}\n").expect("a script");
    drop(input);
    assert!(writer.wait().expect("a shell").success(), "a script");
    path
}
