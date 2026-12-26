//! Old beads come into a real store: tried on a copy first, whole or in
//! pieces that the next adoption completes. That they are what they were is
//! the contract's to say.
//!
//! Some of these need a tool that fails at the right moment. A script plays
//! it: the real binary in every call but `import`.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use maykr_bead_bd::{BdStore, Tool};
use maykr_core::protocol::ADOPTED;
use maykr_core::{
    Actor, Adopted, BeadFilter, BeadId, BeadKind, BeadStore, Link, NewBead, OldBead, OldComment,
};

use crate::support::{
    Scratch, agent, all_changes, home, new_store, new_store_dir, program, project, reason, skipped,
    t, task, tool, tree,
};

fn id(text: &str) -> BeadId {
    text.parse().expect("a bead id")
}

fn old(text: &str) -> OldBead {
    OldBead::new(id(text), BeadKind::Task, format!("Old {text}"))
}

/// Four old beads with everything an old bead can say. The first two need
/// nothing of the other two.
fn backlog() -> [OldBead; 4] {
    let said = |at: u64, text: &str| OldComment {
        at: t(at),
        text: text.to_owned(),
    };
    [
        OldBead::new(id("shop-7qd"), BeadKind::Epic, "Open the shop"),
        OldBead {
            closed: true,
            parent: Some(id("shop-7qd")),
            comments: vec![said(1, "ada: Which door?"), said(2, "bob: Both.")],
            ..old("shop-7qd.1")
        },
        OldBead {
            description: "Two rows, one shown.".to_owned(),
            parent: Some(id("shop-7qd")),
            dependencies: [id("shop-7qd.1")].into(),
            labels: ["risky".to_owned()].into(),
            comments: vec![said(3, "ada: Seen.")],
            ..OldBead::new(id("shop-7qd.2"), BeadKind::Bug, "The cart loses a row")
        },
        OldBead {
            closed: true,
            dependencies: [id("shop-7qd.2")].into(),
            ..OldBead::new(id("shop-3"), BeadKind::Idea, "Sell on Sundays")
        },
    ]
}

fn made(ids: &[&str]) -> Adopted {
    Adopted {
        new: ids.iter().copied().map(id).collect(),
        ..Adopted::default()
    }
}

/// The real binary, but for `import`: there the lines given are run, and
/// what they do not end goes on to the real one. Every import is written
/// down, by the store it was made on.
fn stand_in(scratch: &Scratch, import: &str) -> (Tool, PathBuf) {
    stand_in_for("import", scratch, import)
}

/// The same for any one command.
pub fn stand_in_for(command: &str, scratch: &Scratch, lines: &str) -> (Tool, PathBuf) {
    let (script, log) = (scratch.path().join("bd"), scratch.path().join("calls"));
    let text = format!(
        "#!/bin/sh\nreal='{}'\nif [ \"$1\" = {command} ]; then\necho \"$BEADS_DIR\" >> '{}'\n{lines}\nfi\nexec \"$real\" \"$@\"\n",
        program().display(),
        log.display(),
    );
    fs::write(&script, text).expect("a script");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("its mode");
    let tool = Tool::new(&script, home()).expect("a tool");
    (tool, log)
}

#[test]
#[ignore = "full check: needs the real bd"]
fn a_store_with_adopted_beads_is_opened_anew_and_comes_back_from_a_backup() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut store = new_store();
    let here = task(&mut *store, "Made here");
    let done = store.adopt(&backlog(), t(10)).unwrap();
    assert_eq!(
        done,
        made(&["shop-7qd", "shop-7qd.1", "shop-7qd.2", "shop-3"])
    );
    let uac = agent("uac@maykr");
    let new = NewBead::new(BeadKind::Task, "New below old").parent(id("shop-7qd"));
    let child = store.create(&uac, new, t(11)).unwrap();
    store.close(&Actor::Daemon, &child, t(12)).unwrap();
    store
        .add_dependency(&uac, &here, &id("shop-7qd.2"), t(13))
        .unwrap();
    let beads = store.list(&BeadFilter::default()).unwrap();
    let changes = all_changes(&*store);
    assert_eq!(beads.len(), 6);

    let again = store.again();
    assert_eq!(again.list(&BeadFilter::default()).unwrap(), beads);
    assert_eq!(all_changes(&again), changes);

    let scratch = Scratch::new("adopted-backup");
    let backup = scratch.path().join("backup");
    store.backup(&backup).unwrap();
    let dir = scratch.path().join("restored/beads");
    let mut restored = BdStore::restore(&tool(), &dir, &project(), &backup).unwrap();
    assert_eq!(restored.list(&BeadFilter::default()).unwrap(), beads);
    assert_eq!(all_changes(&restored), changes);
    // The restored store knows them for what they are.
    let done = restored.adopt(&backlog(), t(14)).unwrap();
    assert_eq!((done.new.len(), done.there.len()), (0, 4));
}

/// The daemon has no way back from a record its adapter cannot read. So
/// what an import would write is read on a copy before.
#[test]
#[ignore = "full check: needs the real bd"]
fn an_import_that_would_make_the_journal_unreadable_never_reaches_the_store() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (scratch, dir) = new_store_dir("unreadable");
    // An import that writes its records under a name of its own.
    let import = "BEADS_ACTOR=somebody\nexport BEADS_ACTOR";
    let (tool, log) = stand_in(&scratch, import);
    let mut store = BdStore::open(&tool, &dir).unwrap();
    let here = task(&mut store, "Made here");
    let held = store.list(&BeadFilter::default()).unwrap();
    let changes = all_changes(&store);

    let said = reason(store.adopt(&backlog(), t(1)));

    assert!(said.starts_with("no old bead was written: "), "{said}");
    assert!(said.contains("was not written by maykr"), "{said}");
    let imports = fs::read_to_string(log).unwrap();
    let copy = format!("{}.next\n", dir.display());
    assert_eq!(imports, copy, "the store in use saw no import");
    // The store goes on as it was, also when it is opened anew.
    assert_eq!(all_changes(&store), changes);
    let again = BdStore::open(&tool, &dir).unwrap();
    assert_eq!(again.list(&BeadFilter::default()).unwrap(), held);
    assert_eq!(held[0].id, here);
}

/// The import in earnest is cut short after a whole piece. The first
/// answer says how far it came, and the same beads again bring the rest.
#[test]
#[ignore = "full check: needs the real bd"]
fn a_broken_off_adoption_is_finished_by_the_next() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (scratch, dir) = new_store_dir("broken-off");
    let import = "case \"$BEADS_DIR\" in *.next) ;; *)\n\
                  /usr/bin/head -n 2 | \"$real\" \"$@\" > /dev/null\n\
                  echo 'bd import: 2/4 issues committed' >&2\n\
                  echo '{\"error\":\"import failed: the power went\"}'\n\
                  exit 1;; esac";
    let (broken, _) = stand_in(&scratch, import);
    let mut store = BdStore::open(&broken, &dir).unwrap();

    let said = reason(store.adopt(&backlog(), t(1)));

    let far = "only 2 of 4 old beads came over: ";
    assert!(said.starts_with(far), "{said}");
    let why =
        "exited with 1: import failed: the power went; the same adoption again brings the rest";
    assert!(said.ends_with(why), "{said}");
    // What is there can be read at once.
    assert!(store.show(&id("shop-7qd.1")).is_ok());
    assert!(store.show(&id("shop-7qd.2")).is_err());

    let mut store = BdStore::open(&tool(), &dir).unwrap();
    let done = store.adopt(&backlog(), t(1)).unwrap();

    let rest = Adopted {
        there: vec![id("shop-7qd"), id("shop-7qd.1")],
        ..made(&["shop-7qd.2", "shop-3"])
    };
    assert_eq!(done, rest);
    // All of it is as one unbroken adoption leaves it.
    let mut whole = new_store();
    whole.adopt(&backlog(), t(1)).unwrap();
    for bead in backlog() {
        let (mut one, mut other) = (store.show(&bead.id).unwrap(), whole.show(&bead.id).unwrap());
        // The number of a comment is its place in the journal.
        for held in [&mut one, &mut other] {
            held.comments
                .iter_mut()
                .for_each(|comment| comment.seq = maykr_core::ChangeSeq(0));
        }
        assert_eq!(one, other);
    }
}

/// A tool that takes fewer beads than it was given, and fails nowhere, is
/// found out on the copy: the journal is asked, not the tool.
#[test]
#[ignore = "full check: needs the real bd"]
fn a_tool_that_leaves_beads_out_without_a_word_is_found_out_on_the_copy() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (scratch, dir) = new_store_dir("left-out-on-the-copy");
    let import = "case \"$BEADS_DIR\" in *.next)\n\
                  /usr/bin/head -n 2 | \"$real\" \"$@\"\n\
                  exit $?;; esac";
    let (quiet, log) = stand_in(&scratch, import);
    let mut store = BdStore::open(&quiet, &dir).unwrap();

    let said = reason(store.adopt(&backlog(), t(1)));

    let why = "no old bead was written: the tool did not take shop-7qd.2, and said so nowhere";
    assert!(said.starts_with(why), "{said}");
    let imports = fs::read_to_string(log).unwrap();
    let copy = format!("{}.next\n", dir.display());
    assert_eq!(imports, copy, "the store in use saw no import");
    assert_eq!(all_changes(&store), []);
}

/// The same in earnest, after the copy took them all: the answer is that of
/// an import that broke off, and never that all of them came.
#[test]
#[ignore = "full check: needs the real bd"]
fn an_import_that_leaves_beads_out_without_a_word_is_told_as_broken_off() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (scratch, dir) = new_store_dir("left-out");
    let import = "case \"$BEADS_DIR\" in *.next) ;; *)\n\
                  /usr/bin/head -n 2 | \"$real\" \"$@\"\n\
                  exit $?;; esac";
    let (quiet, _) = stand_in(&scratch, import);
    let mut store = BdStore::open(&quiet, &dir).unwrap();

    let said = reason(store.adopt(&backlog(), t(1)));

    assert_eq!(
        said,
        "only 2 of 4 old beads came over: the tool left the others out and did not say so; the \
         same adoption again brings the rest"
    );
    assert!(store.show(&id("shop-7qd.1")).is_ok());
    assert!(store.show(&id("shop-7qd.2")).is_err());
    // The next one, with a tool that takes them all, brings the rest.
    let mut store = BdStore::open(&tool(), &dir).unwrap();
    let done = store.adopt(&backlog(), t(2)).unwrap();
    assert_eq!((done.new.len(), done.there.len()), (2, 2));
}

#[test]
#[ignore = "full check: needs the real bd"]
fn an_adoption_leaves_nothing_beside_the_store() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (scratch, dir) = new_store_dir("beside");
    let mut store = BdStore::open(&tool(), &dir).unwrap();
    task(&mut store, "Made here");
    let beside = tree(scratch.path(), 1);

    // A row the tool does not take: the copy goes, and so do its locks.
    let long = OldBead {
        title: "t".repeat(501),
        ..old("shop-2")
    };
    let before = all_changes(&store);
    let said = reason(store.adopt(&[old("shop-1"), long], t(1)));
    assert!(said.starts_with("no old bead was written: "), "{said}");
    assert!(said.contains("shop-2: title must be 500"), "{said}");
    assert_eq!(all_changes(&store), before);
    assert_eq!(tree(scratch.path(), 1), beside);

    store.adopt(&[old("shop-1")], t(2)).unwrap();
    assert_eq!(tree(scratch.path(), 1), beside);

    // What a daemon left that died in a rehearsal is in nobody's way.
    let copy = scratch.path().join("beads.next");
    fs::create_dir_all(copy.join("embeddeddolt/half")).unwrap();
    fs::write(copy.join("metadata.json"), "half").unwrap();
    store.adopt(&[old("shop-3")], t(3)).unwrap();
    assert_eq!(tree(scratch.path(), 1), beside);

    // With nothing new there is nothing to try out either.
    let before = store.journal_head();
    store.adopt(&[old("shop-1"), old("shop-3")], t(4)).unwrap();
    assert_eq!(store.journal_head(), before);
}

/// The same beads again are no work for the tool: nothing is copied and
/// nothing is imported, not even to try it out.
#[test]
#[ignore = "full check: needs the real bd"]
fn an_adoption_that_brings_nothing_new_asks_the_tool_for_no_import() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let (scratch, dir) = new_store_dir("nothing-new");
    let (counting, log) = stand_in(&scratch, "");
    let mut store = BdStore::open(&counting, &dir).unwrap();
    store.adopt(&backlog(), t(1)).unwrap();
    // On the copy, and in earnest.
    let imports = fs::read_to_string(&log).unwrap();
    let both = format!("{0}.next\n{0}\n", dir.display());
    assert_eq!(imports, both);

    let done = store.adopt(&backlog(), t(2)).unwrap();

    assert_eq!((done.new.len(), done.there.len()), (0, 4));
    assert_eq!(fs::read_to_string(&log).unwrap(), imports);
}

/// An import keeps a label with a blank in front, and no later call can take
/// it off again. So the adapter asks of an old bead what it asks of others.
#[test]
#[ignore = "full check: needs the real bd"]
fn an_old_bead_the_tool_would_not_keep_as_given_is_named_and_none_comes_over() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut store = new_store();
    let untitled = OldBead {
        title: "  ".to_owned(),
        ..old("shop-2")
    };
    let labelled = |label: &str| OldBead {
        labels: ["fine".to_owned(), label.to_owned()].into(),
        ..old("shop-2")
    };
    let wrong = [
        untitled,
        labelled(""),
        labelled(" lead"),
        labelled("trail\t"),
    ];
    for bead in wrong {
        let said = reason(store.adopt(&[old("shop-1"), bead], t(1)));
        assert!(
            said.starts_with("no old bead was written: shop-2: the tool keeps no "),
            "{said}"
        );
    }
    assert_eq!(all_changes(&*store), []);
}

/// The tool reads a word with a dash in front as an option of the call. An
/// import takes such an id, and every later call on the bead goes wrong:
/// `-h` is answered with the help, and that counts as done.
#[test]
#[ignore = "full check: needs the real bd"]
fn an_old_id_the_tool_would_read_as_an_option_is_named_and_none_comes_over() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut store = new_store();
    for odd in ["-h", "--json", "-shop-1"] {
        let said = reason(store.adopt(&[old("shop-1"), old(odd)], t(1)));
        let why = "the tool reads an id with a dash in front as an option";
        assert_eq!(said, format!("no old bead was written: {odd}: {why}"));
    }
    assert_eq!(all_changes(&*store), []);
}

/// The tool counts a ring over parents and dependencies as one, and the
/// facade does not. It leaves such a link out without failing, and the
/// journal tells.
#[test]
#[ignore = "full check: needs the real bd"]
fn a_link_only_the_tool_leaves_out_is_named_too() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut store = new_store();
    let beads = [
        OldBead {
            dependencies: [id("shop-2")].into(),
            ..old("shop-1")
        },
        OldBead {
            dependencies: [id("shop-3")].into(),
            ..old("shop-2")
        },
        OldBead {
            parent: Some(id("shop-1")),
            ..old("shop-3")
        },
    ];

    let done = store.adopt(&beads, t(1)).unwrap();

    let expected = Adopted {
        dropped: vec![Link {
            from: id("shop-2"),
            to: id("shop-3"),
        }],
        ..made(&["shop-1", "shop-2", "shop-3"])
    };
    assert_eq!(done, expected);
    assert!(store.show(&id("shop-2")).unwrap().dependencies.is_empty());
    let marked = |bead: &maykr_core::Bead| bead.metadata.contains_key(ADOPTED);
    let beads = store.list(&BeadFilter::default()).unwrap();
    assert!(beads.iter().all(marked));
}
