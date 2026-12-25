//! Where a directory lies, asked on this host and on another one, and the
//! file a harness keeps its trust in, replaced there.

mod support;

use std::fs::{File, set_permissions};
use std::io::Read;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::mpsc::channel;
use std::thread::{sleep, spawn};
use std::time::{Duration, SystemTime};

use maykr_core::harness_config::ConfigError;
use maykr_core::{ArenaExec, ArenaName, Call, ExecError, Ran};
use maykr_daemon::ArenaFiles;
use maykr_harness_files::checkout::{Found, Spot, look, put};
use maykr_testkit::FarArena;
use support::{Root, mode, read};

/// A name a shell reads as more than a name when nobody quotes it.
const ODD: &str = r#"src/-n  b\tc"$HOME'*"#;
const ODD_DEEP: &str = r#"src/-n  b\tc"$HOME'*/deep"#;

/// A repository with a directory, a submodule and two worktrees beside it,
/// one with an odd name and a worktree, a worktree of one that has no main
/// checkout and one of one that is gone, two directories that say what is
/// not so, a directory in no repository, and two links. `named` is how the
/// host names a path of its own.
fn repositories(root: &Root, named: impl Fn(&str) -> PathBuf) {
    root.dir("src/app/docs");
    root.dir("src/app/.git/worktrees/fix");
    root.dir("src/app/.git/worktrees/near");
    root.dir("src/app/.git/modules/lib");
    root.write(
        "src/app/vendor/lib/.git",
        "gitdir: ../../.git/modules/lib\n",
    );
    root.dir(ODD_DEEP);
    let odd = format!("{ODD}/.git/worktrees/odd");
    root.dir(&odd);
    root.dir("src/bare.git/worktrees/bare");
    for (tree, gitdir) in [
        ("fix", "src/app/.git/worktrees/fix"),
        ("odd", &odd),
        ("bare", "src/bare.git/worktrees/bare"),
        ("left", "src/gone/.git/worktrees/left"),
    ] {
        let gitdir = format!("gitdir: {}\n", named(gitdir).display());
        root.write(&format!("trees/{tree}/.git"), gitdir);
    }
    // A worktree of the whole host, and one of the directory above it: read
    // as a text the name leads there, and followed to what came with it.
    root.write("trees/false/.git", "gitdir: /.git/worktrees/false\n");
    root.dir("trees/came/a/.git/worktrees/x");
    root.dir("trees/came/a/b/c");
    symlink("a/b/c", root.here("trees/came/on")).unwrap();
    root.write("trees/came/.git", "gitdir: on/../../.git/worktrees/x\n");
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
const LIES: [(&str, &str, &str, Option<&str>); 15] = [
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
    (ODD_DEEP, ODD_DEEP, ODD, None),
    ("trees/odd", "trees/odd", "trees/odd", Some(ODD)),
    // What lies beside a repository without a main checkout is not its.
    ("trees/bare", "trees/bare", "trees/bare", None),
    // Nor is one that is not there: who made the directory wrote the name.
    ("trees/left", "trees/left", "trees/left", None),
    ("trees/false", "trees/false", "trees/false", None),
    (
        "trees/came",
        "trees/came",
        "trees/came",
        Some("trees/came/a"),
    ),
    ("trees/came/on/..", "trees/came/a/b", "trees/came/a", None),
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

#[test]
fn a_pipe_where_the_main_checkout_would_be_named_is_not_read() {
    let root = Root::new("pipe");
    let dir = root.dir("came");
    let made = Command::new("mkfifo").arg(dir.join(".git")).status();
    assert!(made.unwrap().success());
    let there = root.there("came");
    let asked = look(&root.files, &root.there("state"), &there, &there);
    assert_eq!(asked.unwrap().0.main, None);

    // Beside this thread: nobody ever writes into it.
    let (say, said) = channel();
    let here = dir.clone();
    spawn(move || say.send(Spot::here(&here, &here)));
    let spot = said.recv_timeout(Duration::from_secs(10));
    assert_eq!(spot.expect("an answer").main, None);
}

#[test]
fn a_directory_there_with_a_line_end_in_its_name_is_no_other_directory() {
    let root = Root::new("line-end");
    root.write("home/state", "{}");
    root.dir("work");
    root.dir("work\nx/deep");
    root.dir("work\n");
    symlink(root.here("work\nx"), root.here("link")).unwrap();
    for state in ["home/state", "home/none"] {
        for (dir, home) in [
            ("work\nx", "home"),
            ("work\nx/deep", "home"),
            ("work\n", "home"),
            ("link", "home"),
            ("work", "link"),
        ] {
            let (file, at) = (root.there(state), root.there(dir));
            let asked = look(&root.files, &file, &at, &root.there(home));
            let refused = asked.map(|(spot, _)| spot);
            assert!(
                matches!(refused, Err(ConfigError::Unreadable { .. })),
                "{dir:?}, {home}, {state}: {refused:?}"
            );
        }
    }
    // A main checkout comes alone, and with its whole name.
    root.dir("work\n/.git/worktrees/fix");
    symlink(root.here("work\n"), root.here("main")).unwrap();
    let gitdir = root.there("main/.git/worktrees/fix");
    root.write("fix/.git", format!("gitdir: {}\n", gitdir.display()));
    let (file, at) = (root.there("home/state"), root.there("fix"));
    let asked = look(&root.files, &file, &at, &root.there("home"));
    assert_eq!(asked.unwrap().0.main, Some(root.there("work\n")));
}

#[test]
fn a_directory_there_that_cannot_be_entered_is_named_in_the_error() {
    let root = Root::new("denied");
    root.write("home/state", "{}");
    let shut = root.dir("shut");
    let allow = |mode| set_permissions(&shut, PermissionsExt::from_mode(mode)).unwrap();
    allow(0o000);
    // A user whom no permission stops enters it all the same.
    let entered = std::fs::read_dir(&shut).is_ok();
    let (state, dir) = (root.there("home/state"), root.there("shut"));
    let asked = look(&root.files, &state, &dir, &root.there("home"));
    allow(0o700);
    match asked.map(|_| ()) {
        Ok(()) => assert!(entered),
        Err(error) => assert!(error.to_string().contains("shut"), "{error}"),
    }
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
    let mut reader = File::open(&file).unwrap();
    assert_eq!(put(&root.files, &there, &looked, &new), Ok(true));

    assert!(read(&file) == new);
    assert_eq!(mode(&file), 0o600);
    // Who had it open reads the old text to its end.
    let mut seen = String::new();
    reader.read_to_string(&mut seen).unwrap();
    assert!(seen == old);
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

#[test]
fn a_file_there_with_an_odd_name_is_found_and_replaced() {
    let root = Root::new("odd");
    let name = format!("{ODD}/the state");
    let file = root.write(&name, "theirs");
    let looked = found(&root, &name);
    assert!(looked.text == "theirs" && looked.whole());

    let there = root.there(&name);
    assert_eq!(put(&root.files, &there, &looked, "ours"), Ok(true));

    assert_eq!(read(&file), "ours");
    assert_eq!(root.list(ODD), ["the state"]);
}

#[test]
fn what_is_written_there_while_the_lock_is_waited_for_is_not_written_over() {
    let root = Root::new("waits");
    let file = root.write("home/state", "theirs");
    let looked = found(&root, "home/state");
    let lock = root.dir("home/state.lock");
    let theirs = file.clone();
    let holder = spawn(move || {
        sleep(Duration::from_millis(400));
        std::fs::write(theirs, "theirs, and more").unwrap();
        std::fs::remove_dir(lock).unwrap();
    });

    let there = root.there("home/state");
    assert_eq!(put(&root.files, &there, &looked, "ours"), Ok(false));

    holder.join().unwrap();
    assert_eq!(read(&file), "theirs, and more");
    assert_eq!(root.list("home"), ["state"]);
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
