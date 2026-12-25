//! A file of a host is read here or there, and replaced here in one step.

mod support;

use std::fs::{File, read_link, set_permissions};
use std::io::Read;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Barrier;
use std::sync::mpsc::channel;
use std::thread::{sleep, spawn};
use std::time::{Duration, SystemTime};

use maykr_core::harness_config::ConfigError;
use maykr_harness_files::host::{
    BACKUP, From, Lock, changed, replace, rewrite, set_up, with_suffix,
};
use maykr_harness_files::instructions;
use maykr_harness_files::json_text::Change;
use serde_json::json;
use support::{Root, mode, read};

#[test]
fn a_file_is_replaced_whole_and_one_that_is_made_is_its_owners_alone() {
    let root = Root::new("replace");
    let old = "old, and longer than the new text";
    let file = root.write("home/settings", old);
    let mut reader = File::open(&file).unwrap();

    replace(&file, "new", false).unwrap();

    assert_eq!(read(&file), "new");
    assert_eq!(root.list("home"), ["settings"], "nothing stays beside it");
    // Who had it open reads the old text to its end.
    let mut seen = String::new();
    reader.read_to_string(&mut seen).unwrap();
    assert_eq!(seen, old);

    let made = root.here("home/made");
    replace(&made, "new", false).unwrap();
    assert_eq!((&*read(&made), mode(&made)), ("new", 0o600));
}

/// Nobody is told of a mode that changes, so none does: a file others may
/// read stays one, and so does one that nobody may write into.
#[test]
fn who_may_do_what_with_a_file_stays_when_it_is_written() {
    let root = Root::new("mode");
    root.dir("home");
    let link = root.here("home/linked");
    symlink("../away/linked", &link).unwrap();
    for bits in [0o600, 0o640, 0o644, 0o444, 0o755] {
        let made = |name: &str| {
            let _ = std::fs::remove_file(root.here(name));
            let file = root.write(name, "theirs");
            set_permissions(&file, PermissionsExt::from_mode(bits)).unwrap();
            file
        };
        let (whole, shared) = (made("home/whole"), made("home/shared"));
        let led = made("away/linked");

        replace(&whole, "ours", true).unwrap();
        rewrite(&shared, true, |text| add("ours", text)).unwrap();
        rewrite(&link, true, |text| add("ours", text)).unwrap();

        assert_eq!((&*read(&whole), mode(&whole)), ("ours", bits));
        for file in [&shared, &led] {
            assert_eq!((&*read(file), mode(file)), ("theirs ours", bits));
        }
        for file in [&whole, &shared, &link] {
            let kept = with_suffix(file, BACKUP);
            assert_eq!((&*read(&kept), mode(&kept)), ("theirs", bits));
        }
    }
}

/// What is new belongs to whoever writes. In the home of another user, with
/// `sudo` or in a directory everybody may write into, that one could not
/// write the file any more. `/tmp` is such a directory on every host.
#[test]
fn nothing_is_put_where_another_user_owns_what_is_there() {
    let root = Root::new("owner");
    let shared = PathBuf::from("/tmp").canonicalize().unwrap();
    let owner = |path: &PathBuf| std::fs::metadata(path).unwrap().uid();
    if owner(&shared) == owner(&root.dir("home")) {
        // The tests run as the user it belongs to: nobody else is there.
        return;
    }
    let name = format!("maykr-files-owner-{}", std::process::id());
    let file = shared.join(&name);

    let refused = [
        replace(&file, "ours", false),
        replace(&file, "ours", true),
        rewrite(&file, true, |text| add("ours", text)).map(|_| ()),
        instructions::apply(&file, Some("Ours.\n")).map(|_| ()),
    ];

    let entries = std::fs::read_dir(&shared).unwrap();
    let left = entries
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.display().to_string().contains(&name));
    let left: Vec<PathBuf> = left.collect();
    for path in &left {
        let _ = std::fs::remove_file(path);
    }
    assert!(left.is_empty(), "{left:?}");
    for refused in refused {
        let refused = refused.unwrap_err();
        let said = refused.to_string();
        assert!(matches!(refused, ConfigError::NotWritten { .. }), "{said}");
        assert!(said.contains("another user"), "{said}");
    }

    // A link of ours is ours, wherever it leads: a file of ours takes its
    // place, as with every other one.
    let link = root.here("home/RULES.md");
    symlink("/etc/hosts", &link).unwrap();
    assert_eq!(replace(&link, "ours", false), Ok(()));
    assert_eq!(read(&link), "ours");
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

/// Adds a word to what the file holds, as a change of ours.
fn add(word: &str, text: Option<&str>) -> Result<(Option<String>, String), ConfigError> {
    let found = text.unwrap_or("(nothing)").to_owned();
    Ok((Some(format!("{found} {word}")), found))
}

#[test]
fn a_file_that_others_write_too_is_changed_from_what_it_holds() {
    let root = Root::new("rewrite");
    let file = root.write("home/settings", "theirs");
    let kept = with_suffix(&file, BACKUP);

    assert_eq!(
        rewrite(&file, true, |text| add("ours", text)),
        Ok("theirs".to_owned())
    );
    assert_eq!((&*read(&file), &*read(&kept)), ("theirs ours", "theirs"));
    assert_eq!(root.list("home"), ["settings", "settings.maykr-bak"]);

    // Without a copy, and where there is no file yet and so none to keep.
    let other = root.here("home/other");
    for (backup, found) in [(true, "(nothing)"), (false, "(nothing) ours")] {
        let said = rewrite(&other, backup, |text| add("ours", text));
        assert_eq!(said, Ok(found.to_owned()));
    }
    assert_eq!(read(&other), "(nothing) ours ours");
    assert_eq!(root.list("home").len(), 3);
}

#[test]
fn a_file_that_a_change_leaves_as_it_is_or_refuses_is_not_touched() {
    let root = Root::new("rewrite-not");
    let file = root.write("home/settings", "theirs");
    let refuse = |_: Option<&str>| {
        let path = PathBuf::from("/why");
        let reason = "ours to say".to_owned();
        Err::<(Option<String>, ()), _>(ConfigError::Unreadable { path, reason })
    };

    assert_eq!(rewrite(&file, true, |_| Ok((None, 7))), Ok(7));
    let same = |text: Option<&str>| Ok((text.map(str::to_owned), 8));
    assert_eq!(rewrite(&file, true, same), Ok(8));
    let refused = rewrite(&file, true, refuse).unwrap_err();

    assert!(refused.to_string().contains("ours to say"), "{refused}");
    // It is the same file, for everybody to read, and without a copy.
    assert_eq!((&*read(&file), mode(&file)), ("theirs", 0o644));
    assert_eq!(root.list("home"), ["settings"]);
}

/// Somebody would have to write into a pipe for it to be read: whoever asks
/// for its text would wait for that without an end.
#[test]
fn what_is_no_file_is_not_read() {
    let root = Root::new("no-file");
    root.dir("home/dir");
    let made = Command::new("mkfifo").arg(root.here("home/pipe")).status();
    assert!(made.unwrap().success());
    symlink("pipe", root.here("home/link")).unwrap();
    for (from, at) in [
        (From::Here, Root::here as fn(&Root, &str) -> _),
        (From::There(&root.files), Root::there),
    ] {
        for name in ["home/dir", "home/pipe", "home/link"] {
            let refused = from.text(&at(&root, name)).unwrap_err();
            let said = refused.to_string();
            assert!(said.contains("it is no file"), "{name}: {said}");
        }
    }
    let written = rewrite(&root.here("home/pipe"), true, |text| add("ours", text));
    assert!(written.is_err());
    assert_eq!(root.list("home"), ["dir", "link", "pipe"]);
}

/// "Not set up" is said of a harness nobody has. Where something else has
/// the name of its directory, or nobody may look, that is what is said.
#[test]
fn a_directory_that_is_not_there_is_told_from_one_that_cannot_be_used() {
    let root = Root::new("no-dir");
    root.write("home/file", "theirs");
    root.dir("shut/dir");
    symlink("nowhere", root.here("home/link")).unwrap();
    let shut = |bits| set_permissions(root.here("shut"), PermissionsExt::from_mode(bits)).unwrap();
    shut(0o000);
    // Nobody is kept out who is root.
    let is_root = std::fs::read_dir(root.here("shut")).is_ok();
    let cases = [
        ("home/none", true, "it is not there"),
        ("home/file", false, "it is no directory"),
        ("home/link", false, "it is a link that leads nowhere"),
        ("home/file/deeper", false, "directory"),
        ("shut/dir", false, "denied"),
    ];
    let looked: Vec<_> = (cases.iter())
        .map(|(name, _, _)| root.here(name))
        .map(|dir| (From::Here.lacks(&dir), set_up(From::Here, &dir)))
        .collect();
    shut(0o755);

    for ((name, nothing, says), (lacks, refused)) in cases.into_iter().zip(looked) {
        if is_root && name.starts_with("shut") {
            continue;
        }
        assert_eq!(lacks == Ok(true), nothing, "{name}: {lacks:?}");
        let refused = refused.unwrap_err().to_string();
        assert!(refused.contains(says), "{name}: {refused}");
        // A person sets a harness up where nothing is. Who may not look
        // does not know that.
        let sets_up = refused.contains("not been set up");
        assert_eq!(sets_up, !refused.contains("denied"), "{name}: {refused}");
    }
}

/// Those of one process have the same number.
#[test]
fn writers_at_the_same_moment_each_put_a_whole_file_in_place() {
    let root = Root::new("many");
    let file = root.write("home/settings", "theirs");
    let start = Barrier::new(4);
    std::thread::scope(|scope| {
        for nth in 0..4 {
            let (start, file) = (&start, &file);
            scope.spawn(move || {
                start.wait();
                for round in 0..5 {
                    let text = format!("ours, {nth} in round {round}");
                    assert_eq!(replace(file, &text, true), Ok(()));
                    assert!(read(file).starts_with("ours, "));
                }
            });
        }
    });
    assert_eq!(root.list("home"), ["settings", "settings.maykr-bak"]);
}

#[test]
fn what_another_program_writes_while_a_change_is_worked_out_is_in_the_result() {
    let root = Root::new("rewrite-race");
    let file = root.here("home/settings");
    // It writes so often, and each time after we have read. The first time
    // there may be no file.
    for (before, times, wins) in [
        (Some("one"), 1, true),
        (None, 1, true),
        (Some("one"), 2, true),
        (Some("one"), 3, false),
    ] {
        let _ = std::fs::remove_dir_all(root.dir("home"));
        root.dir("home");
        if let Some(before) = before {
            root.write("home/settings", before);
        }
        let mut asked = 0;
        let said = rewrite(&file, true, |text| {
            asked += 1;
            if asked <= times {
                root.write("home/settings", format!("theirs {asked}"));
            }
            add("ours", text)
        });

        let theirs = format!("theirs {times}");
        if wins {
            assert_eq!(said, Ok(theirs.clone()));
            assert_eq!(read(&file), format!("{theirs} ours"));
            assert_eq!(read(&with_suffix(&file, BACKUP)), theirs);
        } else {
            let said = said.unwrap_err().to_string();
            assert!(said.contains("keeps writing it"), "{said}");
            assert_eq!(read(&file), theirs);
        }
        assert_eq!(root.list("home"), ["settings", "settings.maykr-bak"]);
    }
}

#[test]
fn a_link_to_a_file_that_others_write_too_stays_and_that_file_is_changed() {
    let root = Root::new("rewrite-link");
    let theirs = root.write("away/theirs", "theirs");
    root.dir("home");
    let file = root.here("home/settings");
    symlink("../away/theirs", &file).unwrap();

    rewrite(&file, true, |text| add("ours", text)).unwrap();

    assert_eq!(read_link(&file).unwrap(), PathBuf::from("../away/theirs"));
    assert_eq!(read(&theirs), "theirs ours");
    // What it held lies where the harness has its files, and nothing is
    // left where the link leads.
    assert_eq!(read(&with_suffix(&file, BACKUP)), "theirs");
    assert_eq!(root.list("away"), ["theirs"]);

    // One that leads nowhere is no missing file.
    std::fs::remove_file(&theirs).unwrap();
    let refused = rewrite(&file, true, |text| add("ours", text)).unwrap_err();
    assert!(refused.to_string().contains("leads nowhere"), "{refused}");
    assert_eq!(root.list("away"), [""; 0]);
    assert_eq!(read_link(&file).unwrap(), PathBuf::from("../away/theirs"));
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
        assert_eq!(from.lacks(&at("home/none")), Ok(true));
        assert_eq!(from.lacks(&at("home/dir")), Ok(false));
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
