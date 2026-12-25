//! The instruction file of a harness, owned whole.

mod support;

use std::path::PathBuf;

use maykr_core::harness_config::Differs;
use maykr_harness_files::host::From;
use maykr_harness_files::instructions;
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
        let drift = instructions::drift(from, file, wanted).unwrap();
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
        assert_eq!(instructions::drift(from, &file, ""), Ok(None));
        assert!(instructions::drift(from, &file, "Ours.").is_err());
    }
}

#[test]
fn a_declared_text_takes_the_whole_file_and_what_was_there_stays_beside_it() {
    let root = Root::new("write");
    let file = root.write("home/RULES.md", "Theirs.\n");

    instructions::write(&file, "Ours.\n").unwrap();

    assert_eq!((&*read(&file), mode(&file)), ("Ours.\n", 0o600));
    assert_eq!(read(&root.here("home/RULES.md.maykr-bak")), "Theirs.\n");
    assert_eq!(root.list("home"), ["RULES.md", "RULES.md.maykr-bak"]);
    let after = instructions::drift(From::Here, &file, "Ours.\n");
    assert_eq!(after, Ok(None));
}
