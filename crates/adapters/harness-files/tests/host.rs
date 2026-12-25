//! A file of a host is read here or there, and replaced here in one step.

mod support;

use std::fs::File;
use std::time::{Duration, SystemTime};

use maykr_core::harness_config::ConfigError;
use maykr_harness_files::host::{BACKUP, From, Lock, replace, with_suffix};
use serde_json::json;
use support::{Root, mode, read};

#[test]
fn a_file_is_replaced_whole_and_is_its_owners_alone() {
    let root = Root::new("replace");
    let file = root.write("home/settings", "old, and longer than the new text");

    replace(&file, "new", false).unwrap();

    assert_eq!((&*read(&file), mode(&file)), ("new", 0o600));
    assert_eq!(root.list("home"), ["settings"], "nothing stays beside it");
}

#[test]
fn what_a_file_held_is_kept_beside_it_when_that_is_asked_for() {
    let root = Root::new("kept");
    root.dir("home");
    let file = root.here("home/settings");
    let kept = with_suffix(&file, BACKUP);
    assert_eq!(kept, root.here("home/settings.maykr-bak"));

    // There was no file: there is nothing to keep.
    replace(&file, "first", true).unwrap();
    assert_eq!(root.list("home"), ["settings"]);

    for (new, old) in [("second", "first"), ("third", "second")] {
        replace(&file, new, true).unwrap();
        assert_eq!((&*read(&file), &*read(&kept)), (new, old));
    }
    assert_eq!(root.list("home"), ["settings", "settings.maykr-bak"]);
}

#[test]
fn a_file_that_cannot_be_replaced_stays_and_so_does_what_lies_beside_it() {
    let root = Root::new("not-replaced");
    // A directory with something in it stands where the file goes.
    root.write("home/settings/theirs", "theirs");

    let refused = replace(&root.here("home/settings"), "ours", false).unwrap_err();

    let said = refused.to_string();
    assert!(matches!(refused, ConfigError::NotWritten { .. }), "{said}");
    assert_eq!(read(&root.here("home/settings/theirs")), "theirs");
    assert_eq!(root.list("home"), ["settings"]);
}

#[test]
fn a_lock_is_waited_for_and_one_left_behind_is_taken_over() {
    let root = Root::new("lock");
    let file = root.write("home/state", "{}");
    let lock = with_suffix(&file, ".lock");
    std::fs::create_dir(&lock).unwrap();

    // Somebody has just made it.
    let held = Lock::take_within(&file, Duration::from_millis(60));
    let said = held.err().expect("the lock is held").to_string();
    assert!(said.contains("holds its lock"), "{said}");
    assert!(lock.is_dir(), "the lock of another program stays");

    // Whoever made it is gone.
    let long_ago = SystemTime::now() - Duration::from_secs(11);
    File::open(&lock).unwrap().set_modified(long_ago).unwrap();
    let ours = Lock::take_within(&file, Duration::ZERO).expect("nobody holds it");
    assert!(lock.is_dir());
    assert!(Lock::take_within(&file, Duration::ZERO).is_err());
    drop(ours);
    assert_eq!(root.list("home"), ["state"]);
}

#[test]
fn a_file_reads_the_same_here_and_on_another_host() {
    let root = Root::new("read");
    root.write("home/object", r#"{"a": 1}"#);
    root.write("home/list", "[1]");
    root.dir("home/dir");
    for (from, at) in [
        (From::Here, Root::here as fn(&Root, &str) -> _),
        (From::There(&root.files), Root::there),
    ] {
        let at = |name: &str| at(&root, name);
        assert_eq!(from.text(&at("home/list")).unwrap().unwrap(), "[1]");
        assert_eq!(from.text(&at("home/none")), Ok(None));
        assert_eq!(from.object(&at("home/none")), Ok(None));
        let object = from.object(&at("home/object")).unwrap().unwrap();
        assert_eq!(object["a"], json!(1));
        let strange = from.object(&at("home/list")).unwrap_err();
        assert!(matches!(strange, ConfigError::Unreadable { .. }));
        assert!(from.text(&at("home/dir")).is_err(), "it is no file");
        assert_eq!(from.is_dir(&at("home/dir")), Ok(true));
        assert_eq!(from.is_dir(&at("home/list")), Ok(false));
        assert_eq!(from.is_dir(&at("home/none")), Ok(false));
    }
    root.far.away(true);
    let from = From::There(&root.files);
    assert!(from.text(&root.there("home/none")).is_err());
    assert!(from.is_dir(&root.there("home/none")).is_err());
}
