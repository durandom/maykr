//! The instruction file of a harness, owned whole.

mod support;

use std::fs::{read_link, remove_dir, set_permissions};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;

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

    assert_eq!((&*read(&file), mode(&file)), ("Ours.\n", 0o600));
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
    // What a writer with this number left there when it was cut off: a copy
    // has the mode of the file.
    let left = format!("home/RULES.md{FIRST}.tmp.maykr.{}", std::process::id());
    let left = root.write(&left, "The");
    set_permissions(&left, PermissionsExt::from_mode(0o444)).unwrap();

    let mut before = "Theirs, from before.\n".to_owned();
    for text in ["Ours.\n", "Ours, and more.\n", ""] {
        let written = instructions::apply(&file, Some(text));
        assert_eq!(written.as_ref(), Ok(&Some(file.clone())));
        // The usual copy is the last text, this one the first.
        assert_eq!((&*read(&file), read(&backup)), (text, before));
        assert_eq!(
            (&*read(&first), mode(&first)),
            ("Theirs, from before.\n", 0o444)
        );
        // A hand writes into the file: the next write takes that away.
        before = format!("{text}By hand.\n");
        root.write("home/RULES.md", &before);
    }

    let names = ["RULES.md", "RULES.md.before-maykr", "RULES.md.maykr-bak"];
    assert_eq!(root.list("home"), names, "no half copy stays");
}

#[test]
fn a_file_that_is_as_declared_or_the_users_is_not_written() {
    let root = Root::new("same");
    let file = root.write("home/RULES.md", "Theirs.\n");
    for wanted in [Some("Theirs.\n"), None] {
        assert_eq!(instructions::apply(&file, wanted), Ok(None));
        // It is the same file, for everybody to read, and without a copy.
        assert_eq!((&*read(&file), mode(&file)), ("Theirs.\n", 0o644));
        assert_eq!(root.list("home"), ["RULES.md"]);
    }
}

#[test]
fn a_file_that_was_not_there_has_no_first_copy() {
    let root = Root::new("none");
    root.dir("home");
    let file = root.here("home/RULES.md");
    assert_eq!(instructions::apply(&file, Some("Ours.\n")), Ok(Some(file)));
    assert_eq!(root.list("home"), ["RULES.md"]);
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
