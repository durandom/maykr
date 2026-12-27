//! While the browser runs another build is put in its place. The browser
//! says so, and goes on.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use maykr_core::Timestamp;
use maykr_hud::{Again, Newer};
use ratatui::crossterm::event::KeyCode;

use super::mission;

/// A file that goes away with the test.
struct Installed(PathBuf);

impl Installed {
    fn new(what: &str) -> Self {
        let name = format!("maykr-newer-{what}-{}", std::process::id());
        let installed = Self(std::env::temp_dir().join(name));
        installed.put("one");
        installed
    }

    /// As an installation does it: beside it, then in its place.
    fn put(&self, text: &str) {
        let new = self.0.with_extension("new");
        fs::write(&new, text).unwrap();
        mode(&new, 0o755);
        fs::rename(&new, &self.0).unwrap();
    }
}

impl Drop for Installed {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn at(seconds: u64) -> Timestamp {
    Timestamp::from_unix_millis(1_000_000 + seconds * 1000)
}

/// What the looks of so many seconds say in the end.
fn looks(newer: &mut Newer, seconds: std::ops::Range<u64>) -> bool {
    seconds.map(|n| newer.look(at(n))).last().unwrap()
}

#[test]
fn another_program_in_the_same_place_is_seen_within_seconds() {
    let file = Installed::new("seen");
    let mut newer = Newer::new(file.0.clone(), Again::ByItself);
    assert!(!looks(&mut newer, 0..20));
    file.put("two");
    assert!(looks(&mut newer, 20..26));
    // It is so until the browser ends.
    assert!(looks(&mut newer, 26..60));
}

#[test]
fn what_is_gone_or_cannot_be_run_yet_is_no_new_version() {
    let file = Installed::new("half");
    let mut newer = Newer::new(file.0.clone(), Again::ByItself);
    fs::remove_file(&file.0).unwrap();
    assert!(!looks(&mut newer, 0..10));
    fs::write(&file.0, "half of i").unwrap();
    mode(&file.0, 0o644);
    assert!(!looks(&mut newer, 10..20));
    mode(&file.0, 0o755);
    assert!(looks(&mut newer, 20..30));
}

/// A copy over the old file grows for a while.
#[test]
fn a_file_that_still_changes_is_waited_for() {
    let file = Installed::new("grows");
    let mut newer = Newer::new(file.0.clone(), Again::ByItself);
    let mut text = "a new one".to_owned();
    for n in 0..10 {
        text.push('+');
        fs::write(&file.0, &text).unwrap();
        assert!(!newer.look(at(n * 3)), "look {n}");
    }
    assert!(looks(&mut newer, 30..36));
}

#[test]
fn the_browser_says_so_on_every_view_and_goes_on() {
    const NEW: &str = "a new version is there: q starts it";
    let mut m = mission();
    assert!(!m.desk.screen().contains("new version"));
    m.desk.hud.newer(Again::ByItself);
    for view in ["p", "b", "w", "i", "v", "S"] {
        let screen = m.desk.press(view);
        assert!(screen.contains(NEW), "{view}:\n{screen}");
    }
    assert!(!m.desk.hud.over(), "it never ends by itself");
    // What says how fresh the view is stays, and on a narrow screen, too.
    m.desk.press("b");
    m.desk.size = (80, 24);
    let screen = m.desk.screen();
    assert!(screen.contains(NEW), "{screen}");
    m.desk.key(KeyCode::Char('q'));
    assert!(m.desk.hud.over());
}

#[test]
fn one_that_was_started_by_hand_is_told_to_be_started_by_hand() {
    let mut m = mission();
    m.desk.hud.newer(Again::ByHand);
    let screen = m.desk.screen();
    assert!(
        screen.contains("a new version is there: quit and start again"),
        "{screen}"
    );
}
