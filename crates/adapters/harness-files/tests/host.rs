//! A file of a host is read here or there, and replaced here in one step.

mod support;

use std::fs::{File, set_permissions};
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::sync::mpsc::channel;
use std::thread::{sleep, spawn};
use std::time::{Duration, SystemTime};

use maykr_core::harness_config::ConfigError;
use maykr_harness_files::host::{BACKUP, From, Lock, changed, replace, set_up, with_suffix};
use maykr_harness_files::json_text::Change;
use serde_json::json;
use support::{Root, mode, read};

#[test]
fn a_file_is_replaced_whole_and_is_its_owners_alone() {
    let root = Root::new("replace");
    let old = "old, and longer than the new text";
    let file = root.write("home/settings", old);
    // What a writer with this number left there when it was cut off.
    let left = format!("home/settings.tmp.maykr.{}", std::process::id());
    root.write(&left, "half");
    let mut reader = File::open(&file).unwrap();

    replace(&file, "new", false).unwrap();

    assert_eq!((&*read(&file), mode(&file)), ("new", 0o600));
    assert_eq!(root.list("home"), ["settings"], "nothing stays beside it");
    // Who had it open reads the old text to its end.
    let mut seen = String::new();
    reader.read_to_string(&mut seen).unwrap();
    assert_eq!(seen, old);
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
fn a_file_nobody_may_write_into_is_kept_and_replaced_each_time() {
    let root = Root::new("read-only");
    // As a tool that sets up homes leaves it. The copy gets its mode.
    let file = root.write("home/settings", "first");
    set_permissions(&file, PermissionsExt::from_mode(0o444)).unwrap();
    let kept = with_suffix(&file, BACKUP);
    for (new, old) in [("second", "first"), ("third", "second")] {
        let replaced = replace(&file, new, true);
        assert_eq!(replaced, Ok(()), "{new}");
        assert_eq!((&*read(&file), &*read(&kept)), (new, old));
    }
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
fn a_text_that_does_not_hold_what_is_wanted_is_not_given() {
    let file = std::path::Path::new("/home/settings");
    let change = |value| Change {
        path: vec!["a".to_owned()],
        value,
    };
    let (text, wanted) = ("{\"b\": 1.10}", json!({"b": 1.1, "a": 2}));
    let wanted = wanted.as_object().unwrap();
    let new = changed(file, text, &[change(json!(2))], wanted);
    assert_eq!(new.as_deref(), Ok("{\"b\": 1.10, \"a\": 2}"));

    // The changes are not those that lead there.
    let refused = changed(file, text, &[change(json!(3))], wanted).unwrap_err();
    assert!(matches!(refused, ConfigError::Unreadable { .. }));
    assert!(
        refused.to_string().contains("not what was wanted"),
        "{refused}"
    );
}

#[test]
fn a_lock_is_waited_for_and_one_left_behind_is_taken_over() {
    let root = Root::new("lock");
    let file = root.write("home/state", "{}");
    let lock = with_suffix(&file, ".lock");
    std::fs::create_dir(&lock).unwrap();

    // Somebody has just made it, or was seen at it a moment ago.
    for age in [0, 5] {
        let seen = SystemTime::now() - Duration::from_secs(age);
        File::open(&lock).unwrap().set_modified(seen).unwrap();
        let held = Lock::take_within(&file, Duration::from_millis(60));
        let said = held.err().expect("the lock is held").to_string();
        assert!(said.contains("holds its lock"), "{said}");
        assert!(lock.is_dir(), "the lock of another program stays");
    }

    // Whoever made it is gone.
    let long_ago = SystemTime::now() - Duration::from_secs(11);
    File::open(&lock).unwrap().set_modified(long_ago).unwrap();
    let ours = Lock::take_within(&file, Duration::ZERO).expect("nobody holds it");
    assert!(lock.is_dir());
    assert!(Lock::take_within(&file, Duration::ZERO).is_err());
    let holder = spawn(move || {
        sleep(Duration::from_millis(200));
        drop(ours);
    });
    drop(Lock::take(&file).expect("it is given back"));
    holder.join().unwrap();
    assert_eq!(root.list("home"), ["state"]);

    // Where none can be made, nobody holds one.
    let nowhere = Lock::take(&root.here("none/state"));
    let said = nowhere.err().expect("no lock").to_string();
    assert!(!said.contains("holds its lock"), "{said}");
}

#[test]
fn a_lock_left_behind_that_nobody_can_take_away_is_given_up_on() {
    let root = Root::new("stuck-lock");
    let long_ago = SystemTime::now() - Duration::from_secs(3600);
    // A program that locks with a file, and a lock with something in it.
    for (file, theirs) in [("home/a", "home/a.lock"), ("home/b", "home/b.lock/theirs")] {
        let file = root.write(file, "{}");
        let theirs = root.write(theirs, "theirs");
        let lock = File::open(with_suffix(&file, ".lock")).unwrap();
        lock.set_modified(long_ago).unwrap();
        let (say, said) = channel();
        // Beside this thread: a wait without an end is to be seen too.
        spawn(move || {
            let held = Lock::take_within(&file, Duration::from_millis(60));
            say.send(held.err().map(|error| error.to_string()))
        });

        let said = said.recv_timeout(Duration::from_secs(10));

        let said = said.expect("it gives up").expect("the lock is held");
        assert!(said.contains("holds its lock"), "{said}");
        assert_eq!(read(&theirs), "theirs");
    }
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
        // A harness is set up where its directory is, and nowhere else.
        assert_eq!(set_up(from, &at("home/dir")), Ok(()));
        for nobody in ["home/none", "home/list"] {
            let refused = set_up(from, &at(nobody)).unwrap_err();
            let ConfigError::Unreadable { path, reason } = &refused else {
                panic!("{refused:?}");
            };
            assert_eq!(*path, at(nobody));
            assert!(reason.contains("not been set up"), "{reason}");
        }
    }
    root.far.away(true);
    let from = From::There(&root.files);
    assert!(from.text(&root.there("home/none")).is_err());
    assert!(from.is_dir(&root.there("home/none")).is_err());
    let away = set_up(from, &root.there("home/none")).unwrap_err();
    assert!(!away.to_string().contains("not been set up"), "{away}");
}
