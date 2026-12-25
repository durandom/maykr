//! The instruction file of a harness, owned whole.

mod support;

use std::fs::{create_dir, read_link, remove_dir, set_permissions};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;
use std::sync::Barrier;
use std::time::Duration;

use maykr_core::harness_config::{ConfigError, Differs};
use maykr_harness_files::host::{BACKUP, From, with_suffix};
use maykr_harness_files::instructions::{self, FIRST};
use support::{Root, mode, read};

/// The file as this host's own and as that of another one.
fn both(root: &Root) -> [(From<'_>, PathBuf); 2] {
    let name = "home/RULES.md";
    [
        (From::Here, root.here(name)),
        (From::There(&root.files), root.there(name)),
    ]
}

#[test]
fn an_instruction_file_is_as_declared_or_its_drift_is_told_without_its_text() {
    let root = Root::new("drift");
    root.dir("home");
    let wanted = "Write English.\nBe brief.\n";
    let how = |from, file: &PathBuf| {
        let drift = instructions::drift(from, file, Some(wanted)).unwrap();
        drift.map(|drift| {
            assert_eq!((&drift.file, &*drift.key), (file, "instructions"));
            drift.how
        })
    };

    for (from, file) in both(&root) {
        assert_eq!(how(from, &file), Some(Differs::Missing));
    }
    root.write("home/RULES.md", "The secret plan of the user.\n");
    for (from, file) in both(&root) {
        let lines = |count: usize| format!("a text of {count} lines");
        let changed = Differs::Changed {
            wanted: lines(2),
            found: lines(1),
        };
        assert_eq!(how(from, &file), Some(changed));
    }
    // Whole means every byte.
    root.write("home/RULES.md", wanted.trim_end());
    for (from, file) in both(&root) {
        assert!(how(from, &file).is_some());
    }
    root.write("home/RULES.md", wanted);
    for (from, file) in both(&root) {
        assert_eq!(how(from, &file), None);
    }
}

#[test]
fn without_a_declared_text_the_file_is_the_users_and_nobody_looks_at_it() {
    let root = Root::new("theirs");
    // It could not even be read.
    root.dir("home/RULES.md");
    for (from, file) in both(&root) {
        assert_eq!(instructions::drift(from, &file, None), Ok(None));
        assert!(instructions::drift(from, &file, Some("Ours.")).is_err());
    }
}

#[test]
fn an_empty_text_is_a_declared_one() {
    let root = Root::new("empty");
    root.dir("home");
    let how = |from, file: &PathBuf| instructions::drift(from, file, Some("")).unwrap();
    for (from, file) in both(&root) {
        assert_eq!(
            how(from, &file).map(|drift| drift.how),
            Some(Differs::Missing)
        );
    }
    root.write("home/RULES.md", "Theirs.\n");
    for (from, file) in both(&root) {
        assert!(how(from, &file).is_some());
    }
    root.write("home/RULES.md", "");
    for (from, file) in both(&root) {
        assert_eq!(how(from, &file), None);
    }
}

#[test]
fn a_declared_text_takes_the_whole_file_and_what_was_there_stays_beside_it() {
    let root = Root::new("write");
    let file = root.write("home/RULES.md", "Theirs.\n");

    instructions::apply(&file, Some("Ours.\n")).unwrap();

    assert_eq!((&*read(&file), mode(&file)), ("Ours.\n", 0o644));
    let beside = ["RULES.md.before-maykr", "RULES.md.maykr-bak"];
    for name in beside {
        assert_eq!(read(&root.here(&format!("home/{name}"))), "Theirs.\n");
    }
    assert_eq!(root.list("home"), ["RULES.md", beside[0], beside[1]]);
    let after = instructions::drift(From::Here, &file, Some("Ours.\n"));
    assert_eq!(after, Ok(None));
}

#[test]
fn what_the_first_write_found_is_kept_for_good() {
    let root = Root::new("first");
    // As a tool that sets up homes leaves it: nobody may write into it.
    let file = root.write("home/RULES.md", "Theirs, from before.\n");
    set_permissions(&file, PermissionsExt::from_mode(0o444)).unwrap();
    let (first, backup) = (with_suffix(&file, FIRST), with_suffix(&file, BACKUP));

    let mut before = "Theirs, from before.\n".to_owned();
    for text in ["Ours.\n", "Ours, and more.\n", ""] {
        let written = instructions::apply(&file, Some(text));
        assert_eq!(written.as_ref(), Ok(&Some(file.clone())));
        // The usual copy is the last text, this one the first.
        assert_eq!((&*read(&file), read(&backup)), (text, before));
        assert_eq!(mode(&file), 0o444, "it stays locked");
        assert_eq!(
            (&*read(&first), mode(&first)),
            ("Theirs, from before.\n", 0o444)
        );
        // A hand unlocks the file and writes into it: the next write takes
        // that away.
        set_permissions(&file, PermissionsExt::from_mode(0o644)).unwrap();
        before = format!("{text}By hand.\n");
        root.write("home/RULES.md", &before);
        set_permissions(&file, PermissionsExt::from_mode(0o444)).unwrap();
    }

    let names = ["RULES.md", "RULES.md.before-maykr", "RULES.md.maykr-bak"];
    assert_eq!(root.list("home"), names, "no half copy stays");
}

#[test]
fn a_file_that_is_as_declared_or_the_users_is_not_written() {
    let root = Root::new("same");
    let file = root.write("home/RULES.md", "Theirs.\n");
    // Another writer is not waited for: there is nothing to do.
    root.dir("home/RULES.md.lock");
    for wanted in [Some("Theirs.\n"), None] {
        assert_eq!(instructions::apply(&file, wanted), Ok(None));
        // It is the same file, for everybody to read, and without a copy.
        assert_eq!((&*read(&file), mode(&file)), ("Theirs.\n", 0o644));
        assert_eq!(root.list("home"), ["RULES.md", "RULES.md.lock"]);
    }
}

/// A copy with this name never holds a text of ours.
#[test]
fn where_there_was_no_file_the_first_copy_is_empty_and_stays_so() {
    let root = Root::new("none");
    root.dir("home");
    let file = root.here("home/RULES.md");
    let first = with_suffix(&file, FIRST);
    for text in ["Ours.\n", "Ours, and more.\n", ""] {
        let written = instructions::apply(&file, Some(text));
        assert_eq!(written.as_ref(), Ok(&Some(file.clone())));
        assert_eq!((&*read(&file), &*read(&first)), (text, ""));
        // Nor one that a hand made out of ours.
        root.write("home/RULES.md", format!("{text}By hand.\n"));
    }
    let names = ["RULES.md", "RULES.md.before-maykr", "RULES.md.maykr-bak"];
    assert_eq!(root.list("home"), names);
}

#[test]
fn a_link_is_replaced_by_a_file_and_what_it_leads_to_stays() {
    let root = Root::new("link");
    let theirs = root.write("away/theirs.md", "Theirs.\n");
    root.dir("home");
    let file = root.here("home/RULES.md");
    symlink(&theirs, &file).unwrap();

    instructions::apply(&file, Some("Ours.\n")).unwrap();

    assert!(read_link(&file).is_err(), "it is a file of its own");
    assert_eq!(read(&file), "Ours.\n");
    assert_eq!(read(&with_suffix(&file, FIRST)), "Theirs.\n");
    assert_eq!(root.list("away"), ["theirs.md"]);
    assert_eq!(read(&theirs), "Theirs.\n");
}

/// Two harnesses may read one file, the second by a link to it.
#[test]
fn a_link_to_a_file_that_was_taken_over_keeps_what_that_file_held_first() {
    let root = Root::new("link-to-ours");
    let one = root.write("one/RULES.md", "Theirs.\n");
    root.dir("two");
    let two = root.here("two/RULES.md");
    symlink("../one/RULES.md", &two).unwrap();
    instructions::apply(&one, Some("Ours.\n")).unwrap();
    // It shows the text of ours, and is as declared.
    assert_eq!(instructions::apply(&two, Some("Ours.\n")), Ok(None));

    instructions::apply(&two, Some("Ours, for the second.\n")).unwrap();

    assert_eq!(read(&two), "Ours, for the second.\n");
    assert_eq!(read(&with_suffix(&two, FIRST)), "Theirs.\n");
    assert_eq!(read(&with_suffix(&two, BACKUP)), "Ours.\n");
    assert_eq!(read(&one), "Ours.\n");
}

/// Nobody can say what it held, so nothing could be kept of it.
#[test]
fn a_link_that_leads_nowhere_is_no_missing_file_and_stays() {
    let root = Root::new("nowhere");
    root.dir("home");
    symlink("../away/theirs.md", root.here("home/RULES.md")).unwrap();
    for (from, file) in both(&root) {
        let refused = instructions::drift(from, &file, Some("Ours.\n")).unwrap_err();
        assert!(
            matches!(&refused, ConfigError::Unreadable { path, .. } if *path == file),
            "{refused:?}"
        );
        assert!(refused.to_string().contains("leads nowhere"), "{refused}");
    }
    let file = root.here("home/RULES.md");
    assert!(instructions::apply(&file, Some("Ours.\n")).is_err());
    assert_eq!(
        read_link(&file).unwrap(),
        PathBuf::from("../away/theirs.md")
    );
    assert_eq!(root.list("home"), ["RULES.md"]);
}

/// The copy is of what the first write replaced, and not of what stood
/// there when one was tried.
#[test]
fn a_write_that_fails_has_kept_nothing_for_good() {
    let root = Root::new("failed");
    let file = root.write("home/RULES.md", "Theirs.\n");
    // The usual copy cannot be made.
    root.write("home/RULES.md.maykr-bak/theirs", "theirs");
    let refused = instructions::apply(&file, Some("Ours.\n")).unwrap_err();
    assert!(
        matches!(refused, ConfigError::NotWritten { .. }),
        "{refused:?}"
    );
    assert_eq!(read(&file), "Theirs.\n");
    assert_eq!(root.list("home"), ["RULES.md", "RULES.md.maykr-bak"]);

    // They go on writing, and what is in the way is taken away.
    root.write("home/RULES.md", "Theirs, and more.\n");
    std::fs::remove_dir_all(with_suffix(&file, BACKUP)).unwrap();
    for text in ["Ours.\n", "Ours, and more.\n"] {
        instructions::apply(&file, Some(text)).unwrap();
        assert_eq!(read(&with_suffix(&file, FIRST)), "Theirs, and more.\n");
    }
}

/// A person can lock a file against every program (`chflags uchg`). What
/// is tried then leaves nothing that is locked the same way.
#[cfg(target_os = "macos")]
#[test]
fn a_file_locked_against_changes_stays_and_no_locked_copy_is_left() {
    let root = Root::new("immutable");
    let file = root.write("home/RULES.md", "Theirs.\n");
    let flag = |word: &str| {
        let mut chflags = std::process::Command::new("chflags");
        assert!(chflags.arg(word).arg(&file).status().unwrap().success());
    };
    flag("uchg");
    let refused = instructions::apply(&file, Some("Ours.\n"));
    let left = root.list("home");
    flag("nouchg");
    assert!(
        matches!(refused, Err(ConfigError::NotWritten { .. })),
        "{refused:?}"
    );
    assert_eq!(read(&file), "Theirs.\n");
    assert_eq!(left, ["RULES.md", "RULES.md.maykr-bak"]);

    // Once it is open again nothing stands in the way.
    instructions::apply(&file, Some("Ours.\n")).unwrap();
    assert_eq!(read(&with_suffix(&file, FIRST)), "Theirs.\n");
}

#[test]
fn whoever_waited_for_another_writer_looks_again() {
    let root = Root::new("turns");
    let file = root.write("home/RULES.md", "By hand.\n");
    root.write("home/RULES.md.before-maykr", "Theirs.\n");
    let lock = with_suffix(&file, ".lock");
    create_dir(&lock).unwrap();
    let start = Barrier::new(2);

    let written = std::thread::scope(|scope| {
        let ours = scope.spawn(|| {
            start.wait();
            instructions::apply(&file, Some("Ours.\n"))
        });
        start.wait();
        std::thread::sleep(Duration::from_millis(200));
        // The other one has the lock, and does the same just now.
        root.write("home/RULES.md.maykr-bak", "By hand.\n");
        root.write("home/RULES.md", "Ours.\n");
        remove_dir(&lock).unwrap();
        ours.join().unwrap()
    });

    // Nothing is left to write. A second time would have taken away the
    // copy of what the hand wrote.
    assert_eq!(written, Ok(None));
    assert_eq!(read(&with_suffix(&file, BACKUP)), "By hand.\n");
    assert_eq!(read(&file), "Ours.\n");
}

#[test]
fn writers_at_the_same_moment_keep_what_was_there_before_all_of_them() {
    let root = Root::new("many");
    let file = root.write("home/RULES.md", "Theirs.\n");
    let start = Barrier::new(4);
    std::thread::scope(|scope| {
        for nth in 0..4 {
            let (start, file) = (&start, &file);
            scope.spawn(move || {
                start.wait();
                for round in 0..3 {
                    let text = format!("Ours, {nth} in round {round}.\n");
                    let written = instructions::apply(file, Some(&text));
                    assert_eq!(written, Ok(Some(file.clone())));
                }
            });
        }
    });
    assert_eq!(read(&with_suffix(&file, FIRST)), "Theirs.\n");
    let names = ["RULES.md", "RULES.md.before-maykr", "RULES.md.maykr-bak"];
    assert_eq!(root.list("home"), names);
}

#[test]
fn without_a_first_copy_the_file_is_not_replaced() {
    let root = Root::new("no-first");
    let file = root.write("home/RULES.md", "Theirs.\n");
    let backup = root.write("home/RULES.md.maykr-bak", "Older.\n");
    let first = with_suffix(&file, FIRST);
    // Something else has the name of the copy.
    let refused = || {
        let refused = instructions::apply(&file, Some("Ours.\n")).unwrap_err();
        assert!(
            matches!(&refused, ConfigError::NotWritten { path, .. } if *path == first),
            "{refused:?}"
        );
        // The copy from last time is there too.
        assert_eq!((&*read(&file), &*read(&backup)), ("Theirs.\n", "Older.\n"));
        assert_eq!(root.list("home").len(), 3, "{:?}", root.list("home"));
    };

    root.dir("home/RULES.md.before-maykr");
    refused();
    remove_dir(&first).unwrap();
    // A link that leads nowhere.
    symlink(root.here("away"), &first).unwrap();
    refused();
    assert_eq!(read_link(&first).unwrap(), root.here("away"));

    // One that somebody put elsewhere and linked is a copy.
    root.write("away", "The first.\n");
    instructions::apply(&file, Some("Ours.\n")).unwrap();
    assert_eq!((&*read(&file), &*read(&first)), ("Ours.\n", "The first.\n"));
}
