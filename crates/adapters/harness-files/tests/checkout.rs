//! Where a directory lies, asked on this host and on another one, and the
//! file a harness keeps its trust in, replaced there.

mod support;

use std::fs::File;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use maykr_core::harness_config::ConfigError;
use maykr_core::{ArenaExec, ArenaName, Call, ExecError, Ran};
use maykr_daemon::ArenaFiles;
use maykr_harness_files::checkout::{Found, Spot, look, put};
use maykr_testkit::FarArena;
use support::{Root, mode, read};

/// A repository with a directory, a submodule and two worktrees beside it,
/// a directory in no repository, and two links. `named` is how the host
/// names a path of its own.
fn repositories(root: &Root, named: impl Fn(&str) -> PathBuf) {
    root.dir("src/app/docs");
    root.dir("src/app/.git/worktrees/fix");
    root.dir("src/app/.git/worktrees/near");
    root.write(
        "src/app/vendor/lib/.git",
        "gitdir: ../../.git/modules/lib\n",
    );
    let gitdir = named("src/app/.git/worktrees/fix");
    root.write("trees/fix/.git", format!("gitdir: {}\n", gitdir.display()));
    // As git writes it with `worktree.useRelativePaths`.
    root.write(
        "trees/near/.git",
        "gitdir: ../../src/app/.git/worktrees/near\n",
    );
    root.dir("trees/fix/deep");
    root.dir("plain/deep");
    symlink(root.here("plain"), root.here("link")).unwrap();
    root.dir("home/agent");
    symlink(root.here("home/agent"), root.here("account")).unwrap();
}

/// A directory, the one it is when its links are followed, the top of its
/// working tree, and the main checkout when it is a worktree.
const LIES: [(&str, &str, &str, Option<&str>); 8] = [
    ("plain/deep", "plain/deep", "plain/deep", None),
    ("link/deep", "plain/deep", "plain/deep", None),
    ("src/app", "src/app", "src/app", None),
    ("src/app/docs", "src/app/docs", "src/app", None),
    (
        "src/app/vendor/lib",
        "src/app/vendor/lib",
        "src/app/vendor/lib",
        None,
    ),
    (
        "trees/fix/deep",
        "trees/fix/deep",
        "trees/fix",
        Some("src/app"),
    ),
    ("trees/near", "trees/near", "trees/near", Some("src/app")),
    ("none", "none", "none", None),
];

fn expected(
    named: impl Fn(&str) -> PathBuf,
    (_, dir, top, main): (&str, &str, &str, Option<&str>),
) -> Spot {
    Spot {
        dir: named(dir),
        top: named(top),
        main: main.map(&named),
        home: named("home/agent"),
    }
}

#[test]
fn a_directory_of_this_host_lies_in_its_working_tree_and_a_worktree_in_its_main_checkout() {
    let root = Root::new("here");
    let named = |name: &str| root.here(name);
    repositories(&root, named);
    for lies in LIES {
        let spot = Spot::here(&named(lies.0), &named("account"));
        assert_eq!(spot, expected(named, lies), "{}", lies.0);
    }
}

#[test]
fn a_directory_of_another_host_lies_where_that_host_says() {
    let root = Root::new("there");
    let named = |name: &str| root.there(name);
    repositories(&root, named);
    root.write("home/agent/state", "{}");
    // Whether the file is there or not, the answer says where the
    // directory lies: a harness may want to make the file.
    for (state, there) in [("home/agent/state", true), ("home/agent/none", false)] {
        for lies in LIES {
            let asked = look(
                &root.files,
                &named(state),
                &named(lies.0),
                &named("account"),
            );
            let (spot, found) = asked.unwrap();
            assert_eq!(spot, expected(named, lies), "{}", lies.0);
            assert_eq!(found.is_some(), there, "{state}");
        }
    }
    assert!(!root.far.leaked());
}

/// Looks at a file of the other host, for a directory in no repository.
fn found(root: &Root, name: &str) -> Found {
    let dir = root.there("");
    let asked = look(&root.files, &root.there(name), &dir, &dir);
    asked.unwrap().1.expect("the file is there")
}

/// A login a file may hold. No test shows it.
const LOGIN: &str = "a-login-of-the-test";

#[test]
fn a_file_there_is_replaced_only_while_it_holds_what_was_found() {
    let root = Root::new("put");
    // Longer than one byte of a length can say.
    let old = format!("{LOGIN} \u{e9} {}\n\n", "x".repeat(70_000));
    let file = root.write("home/state", &old);
    let there = root.there("home/state");

    let looked = found(&root, "home/state");
    assert!(looked.text == old && looked.whole());
    let new = format!("{LOGIN}, and more\n");
    assert_eq!(put(&root.files, &there, &looked, &new), Ok(true));

    assert!(read(&file) == new);
    assert_eq!(mode(&file), 0o600);
    // Since then it holds something else: that is not written over.
    assert_eq!(put(&root.files, &there, &looked, "ours"), Ok(false));
    assert!(read(&file) == new);
    assert_eq!(root.list("home"), ["state"], "neither lock nor half a file");
    // The text travels beside the command, where nobody else reads it.
    let calls = root.far.calls();
    assert!(calls.iter().any(|call| call.stdin.is_some()));
    for call in calls {
        assert!(!format!("{:?}{:?}", call.args, call.env).contains(LOGIN));
    }
}

/// A connection that breaks off after half of what it brings.
struct BreaksOff(FarArena);

impl ArenaExec for BreaksOff {
    fn run(&self, arena: &ArenaName, call: &Call) -> Result<Ran, ExecError> {
        let mut call = call.clone();
        call.stdin = call.stdin.map(|text| text[..text.len() / 2].to_owned());
        self.0.run(arena, &call)
    }
}

#[test]
fn half_a_text_is_never_put_in_place() {
    let root = Root::new("half");
    let file = root.write("home/state", "theirs");
    let looked = found(&root, "home/state");
    let files = ArenaFiles::new(
        Rc::new(BreaksOff(root.far.clone())),
        root.files.arena().clone(),
    );

    let broken = put(&files, &root.there("home/state"), &looked, "ours");

    let said = broken.unwrap_err().to_string();
    assert!(said.contains("did not arrive whole"), "{said}");
    assert_eq!(read(&file), "theirs");
    assert_eq!(root.list("home"), ["state"]);
}

#[test]
fn a_lock_there_that_was_left_behind_is_taken_over() {
    let root = Root::new("old-lock");
    let file = root.write("home/state", "theirs");
    let looked = found(&root, "home/state");
    let lock = File::open(root.dir("home/state.lock")).unwrap();
    let long_ago = SystemTime::now() - Duration::from_secs(150);
    lock.set_modified(long_ago).unwrap();

    let there = root.there("home/state");
    assert_eq!(put(&root.files, &there, &looked, "ours"), Ok(true));

    assert_eq!(read(&file), "ours");
    assert_eq!(root.list("home"), ["state"]);
}

#[test]
fn a_text_that_did_not_arrive_byte_for_byte_is_not_sent_back() {
    let root = Root::new("whole");
    // A byte that is no text arrives as another character.
    let bytes = b"{\"a\": \"\xff\"}";
    let file = root.write("home/state", bytes);
    let looked = found(&root, "home/state");
    let calls = root.far.calls().len();

    assert!(!looked.whole());
    let there = root.there("home/state");
    assert_eq!(put(&root.files, &there, &looked, "{}"), Ok(false));

    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    assert_eq!(root.far.calls().len(), calls, "nothing was asked for it");
}

#[test]
fn a_host_that_does_not_answer_and_a_path_it_cannot_know_are_errors() {
    let root = Root::new("errors");
    root.write("home/state", "{}");
    let (state, home) = (root.there("home/state"), root.there("home"));
    let looked = found(&root, "home/state");
    let calls = root.far.calls().len();
    // Relative to what? No host is asked.
    let work = Path::new("work");
    for (file, dir, home) in [
        (work, &*home, &*home),
        (&state, work, &home),
        (&state, &home, work),
    ] {
        let refused = look(&root.files, file, dir, home).err();
        assert!(
            matches!(refused, Some(ConfigError::Refused { .. })),
            "{refused:?}"
        );
    }
    let refused = put(&root.files, work, &looked, "ours");
    assert!(matches!(refused, Err(ConfigError::Refused { .. })));
    assert_eq!(root.far.calls().len(), calls);

    // What stands there is no file that can be read.
    root.dir("home/dir");
    let missing = look(&root.files, &root.there("home/dir"), &home, &home);
    assert!(missing.unwrap().1.is_none());

    root.far.away(true);
    let away = look(&root.files, &state, &home, &home).err();
    assert!(matches!(away, Some(ConfigError::Unreadable { .. })));
    let away = put(&root.files, &state, &looked, "ours");
    assert!(matches!(away, Err(ConfigError::NotWritten { .. })));
}
