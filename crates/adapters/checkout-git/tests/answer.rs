//! What the look's answer says, line by line. No tool is run here.

use std::path::PathBuf;

use maykr_checkout_git::{GitCheckouts, read};
use maykr_core::checkout::{BaseFrom, Checkouts, Layout, LookError};
use maykr_core::{ArenaName, Call, Ran};
use maykr_testkit::FakeArenaExec;

fn arena() -> ArenaName {
    "near".parse().expect("an arena")
}

fn lines(lines: &[&str]) -> String {
    lines.iter().map(|line| format!("{line}\n")).collect()
}

fn nothing(answer: &[&str]) -> String {
    match read(&arena(), &lines(answer)) {
        Err(LookError::Nothing { reason }) => reason,
        other => panic!("{answer:?} must hold nothing to onboard, got {other:?}"),
    }
}

#[test]
fn every_line_of_an_answer_is_read() {
    let answer = lines(&[
        "path\t/home/tester/work/gadget/feature",
        "layout\tbare_with_worktrees",
        "top\t/home/tester/work/gadget",
        "name\tgadget",
        "remote\tfork\thttps://forge.example/me/gadget.git",
        "remote\torigin\tgit@forge.example:acme/gadget.git",
        "head\ttrunk",
        "sign\tscripts/check.sh",
        "sign\tCargo.toml",
        "old\t/home/tester/work/gadget/.bare",
        "prefix\tgd",
        "beads\t41",
    ]);

    let found = read(&arena(), &answer).expect("a checkout");

    assert_eq!(found.layout, Layout::BareWithWorktrees);
    assert_eq!(found.top, Some(PathBuf::from("/home/tester/work/gadget")));
    assert_eq!(found.name.as_deref(), Some("gadget"));
    let remotes: Vec<_> = found.remotes.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(remotes, ["fork", "origin"]);
    assert_eq!(found.remotes[1].url, "git@forge.example:acme/gadget.git");
    assert_eq!(found.base.as_deref(), Some("trunk"));
    assert_eq!(found.base_from, BaseFrom::Checkout);
    assert_eq!(found.signs, ["scripts/check.sh", "Cargo.toml"]);
    let old = found.old.expect("an old store");
    assert_eq!(old.dir, PathBuf::from("/home/tester/work/gadget/.bare"));
    assert_eq!((old.prefix.as_deref(), old.beads), (Some("gd"), Some(41)));
}

#[test]
fn the_least_answer_is_a_bare_repository_that_says_nothing_else() {
    let answer = lines(&["path\t/srv/widget.git", "layout\tbare", "name\twidget.git"]);

    let found = read(&arena(), &answer).expect("a checkout");

    assert_eq!((found.layout, found.top), (Layout::Bare, None));
    assert_eq!((found.base, found.base_from), (None, BaseFrom::Nobody));
    assert_eq!((found.remotes.len(), found.old), (0, None));
}

#[test]
fn what_the_remote_said_is_told_apart_from_what_the_checkout_knows() {
    let answer = lines(&[
        "path\t/work/widget",
        "layout\tplain",
        "top\t/work/widget",
        "name\twidget",
        "remote\torigin\t/srv/widget.git",
        "says\tstable",
    ]);

    let found = read(&arena(), &answer).expect("a checkout");

    assert_eq!(found.base.as_deref(), Some("stable"));
    assert_eq!(found.base_from, BaseFrom::Remote);
}

#[test]
fn an_address_keeps_every_tab_it_has() {
    let answer = lines(&[
        "path\t/work/widget",
        "layout\tplain",
        "remote\torigin\t/srv/odd\tname.git",
    ]);

    let found = read(&arena(), &answer).expect("a checkout");

    assert_eq!(found.remotes[0].url, "/srv/odd\tname.git");
}

#[test]
fn what_is_no_checkout_says_why_in_plain_words() {
    let absolute = nothing(&["no\tabsolute"]);
    assert!(absolute.contains("no absolute path"), "{absolute}");
    let missing = nothing(&["path\t/work/none", "no\tmissing"]);
    assert_eq!(missing, "there is no /work/none on the arena near");
    let directory = nothing(&["path\t/work/a.txt", "no\tdirectory"]);
    assert!(directory.contains("/work/a.txt on the arena near is no directory"));
    let git = nothing(&["path\t/work", "no\tgit"]);
    assert!(git.contains("no `git`"), "{git}");
    assert!(git.contains("near"), "{git}");
}

#[test]
fn what_git_said_of_a_directory_is_passed_on_unless_it_says_the_obvious() {
    let obvious = "said\tfatal: not a git repository (or any of the parent directories): .git";
    let plain = nothing(&["path\t/work", "no\trepository", obvious]);
    assert!(
        plain.contains("/work on the arena near is no git checkout:"),
        "{plain}"
    );
    assert!(!plain.contains("fatal"), "{plain}");
    let owner = "said\tfatal: detected dubious ownership in repository at '/work'";
    let dubious = nothing(&["path\t/work", "no\trepository", owner]);
    assert!(
        dubious.contains("(fatal: detected dubious ownership"),
        "{dubious}"
    );
}

#[test]
fn an_answer_that_cannot_be_read_is_not_taken_for_a_checkout() {
    for odd in [
        lines(&[]),
        lines(&["path\t/work/widget"]),
        lines(&["path\t/work/widget", "layout\tsideways"]),
        lines(&["path\t/work/widget", "layout\tplain", "beads\tmany"]),
        lines(&["path\t/work/widget", "layout\tplain", "surprise\tyes"]),
        lines(&["path\t/work/widget", "layout\tplain", "remote\torigin"]),
        lines(&["path\t/work/widget", "no\tidea"]),
    ] {
        let got = read(&arena(), &odd);
        assert!(
            matches!(got, Err(LookError::Unreachable { .. })),
            "{odd:?}: {got:?}"
        );
    }
}

/// What the look hands the Arena, with what the Arena then answers.
fn asked(path: &str, answer: Ran) -> (Call, Result<(), LookError>) {
    let exec = FakeArenaExec::new();
    exec.answering(move |_, _| answer.clone());
    let looked = GitCheckouts::new(exec.clone()).look(&arena(), path);
    let calls = exec.calls();
    assert_eq!(calls.len(), 1, "one command is one look");
    let (on, call) = calls.into_iter().next().expect("one");
    assert_eq!(on, arena());
    (call, looked.map(|_| ()))
}

fn ran(code: i32, stdout: &str, stderr: &str) -> Ran {
    Ran {
        code: Some(code),
        stdout: stdout.to_owned(),
        stderr: stderr.to_owned(),
    }
}

#[test]
fn the_path_is_an_argument_and_never_part_of_the_script() {
    let path = "/work/it's $(here) `now`; rm -rf ~";
    let (call, _) = asked(path, ran(0, "no\tmissing\n", ""));

    assert_eq!(call.program, "/bin/sh");
    let script = &call.args[1];
    assert!(!script.contains("rm -rf"), "the script is fixed");
    assert!(call.args.contains(&path.to_owned()), "{:?}", call.args);
    // The files that say how it is checked come from the core's list.
    for sign in maykr_core::checkout::SIGNS {
        assert!(call.args.contains(&(*sign).to_owned()), "{sign}");
    }
    assert_eq!(call.stdin, None);
}

#[test]
fn a_look_that_broke_off_or_never_ran_is_unreachable_and_says_why() {
    let (_, failed) = asked("/work", ran(3, "path\t/work\n", "sh: cd: no\n"));
    match failed {
        Err(LookError::Unreachable { arena: on, reason }) => {
            assert_eq!(on, arena());
            assert!(reason.contains("sh: cd: no"), "{reason}");
        }
        other => panic!("{other:?}"),
    }
    let exec = FakeArenaExec::new();
    exec.make_unreachable(&arena());
    let failed = GitCheckouts::new(exec).look(&arena(), "/work");
    match failed {
        Err(LookError::Unreachable { reason, .. }) => {
            assert!(reason.contains("off the network"), "{reason}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_path_with_a_line_break_is_refused_before_anything_is_asked() {
    let exec = FakeArenaExec::new();
    let looked = GitCheckouts::new(exec.clone()).look(&arena(), "/work/a\nb");
    assert!(
        matches!(looked, Err(LookError::Nothing { .. })),
        "{looked:?}"
    );
    assert_eq!(exec.calls().len(), 0);
}

#[test]
fn a_repository_whose_facts_cannot_be_told_apart_or_shown_is_refused() {
    let path = "path\t/home/tester/work/widget";
    let said = nothing(&[path, "no\tlines"]);
    assert!(
        said.contains("/home/tester/work/widget has a line break"),
        "{said}"
    );
    // A name that is no text would be another directory by the time a
    // session is opened in it.
    let odd = "top\t/home/tester/work/wid\u{fffd}get";
    assert_eq!(nothing(&[path, "layout\tplain", odd]), said);
    let said = nothing(&[path, "no\telsewhere"]);
    assert!(
        said.contains("puts its files in another directory"),
        "{said}"
    );
}
