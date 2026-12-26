//! What the Forge contract leaves open about the landing, pinned for the
//! git adapter: what a landing puts on the main line, that the remote
//! itself guards the base, and that nothing of the host or of anybody's
//! checkout takes part.

mod support;

use std::fs;

use maykr_core::{Forge, ForgeError, LandingResult};
use maykr_forge_git::{Candidate, Put};
use maykr_git_lab::Lab;
use maykr_testkit::forge_contract::ForgeBench;
use support::{ForgeLab, bead, coordinator, forge, forge_with_main_checkout};

fn landed(result: Result<LandingResult, ForgeError>) -> maykr_core::CommitId {
    match result {
        Ok(LandingResult::Landed { commit }) => commit,
        other => panic!("it lands, got: {other:?}"),
    }
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_head_that_has_the_base_in_it_moves_the_main_line_forward_to_itself() {
    let mut bench = ForgeLab::new();
    let (bead, head) = bench.landing();
    let onto = bench.forge.base().unwrap();

    let commit = landed(bench.forge.land(&bead, &head, &onto));

    assert_eq!(commit, head, "no commit is made for it");
    assert_eq!(bench.lab.tip(), head);
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_head_that_lacks_the_base_lands_as_one_merge_commit_by_the_coordinator() {
    let mut bench = ForgeLab::new();
    let (bead, head) = bench.landing();
    let onto = bench.advance();

    let commit = landed(bench.forge.land(&bead, &head, &onto));

    assert_ne!(commit, head);
    assert_eq!(bench.lab.tip(), commit);
    let remote = bench.lab.remote();
    let show = |format: &str| {
        bench
            .lab
            .git(&remote, &["show", "-s", format, commit.as_str()])
    };
    // The base first, the head second.
    assert_eq!(show("--format=%P"), format!("{onto} {head}"));
    let by = coordinator();
    assert_eq!(
        show("--format=%an <%ae>"),
        format!("{} <{}>", by.name, by.email)
    );
    assert_eq!(
        show("--format=%cn <%ce>"),
        format!("{} <{}>", by.name, by.email)
    );
    assert_eq!(show("--format=%s"), format!("Land {bead}"));
    // What both sides brought is there.
    let files = bench
        .lab
        .git(&remote, &["ls-tree", "--name-only", commit.as_str()]);
    let files: Vec<&str> = files.lines().collect();
    assert!(files.contains(&"l.txt"), "{files:?}");
    assert!(
        files.iter().any(|file| file.starts_with("advance-")),
        "{files:?}"
    );
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_merged_head_asked_for_again_gives_its_merge_commit_wherever_the_main_line_is() {
    let mut bench = ForgeLab::new();
    let (bead, head) = bench.landing();
    let onto = bench.advance();
    let commit = landed(bench.forge.land(&bead, &head, &onto));

    let moved = bench.advance();
    // Another head lands on top, as a merge of its own.
    let (other_bead, other) = bench.other_landing();
    let second = landed(bench.forge.land(&other_bead, &other, &moved));

    for base in [onto, moved, second.clone()] {
        assert_eq!(landed(bench.forge.land(&bead, &head, &base)), commit);
    }
    assert_eq!(
        landed(bench.forge.land(&other_bead, &other, &second)),
        second
    );
    assert_eq!(bench.lab.tip(), second, "nothing landed again");
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_conflict_leaves_the_remote_and_the_clone_as_they_were() {
    let mut bench = ForgeLab::new();
    let (bead, head) = bench.conflicting();
    let onto = bench.forge.base().unwrap();
    let remote = bench.lab.remote();
    let refs = |lab: &Lab| lab.git(&remote, &["for-each-ref"]);
    let before = refs(&bench.lab);

    let result = bench.forge.land(&bead, &head, &onto);

    assert_eq!(result, Ok(LandingResult::Conflict));
    assert_eq!(refs(&bench.lab), before, "no branch of the remote moved");
    assert_eq!(bench.lab.tip(), onto);
    // The clone says the same without a landing: the file both changed.
    let candidate = bench.forge.repo().candidate(&head, &onto).unwrap();
    assert_eq!(
        candidate,
        Candidate::Conflict {
            paths: vec!["a.txt".to_owned()]
        }
    );
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_base_that_moved_is_said_before_anything_is_tried_on_the_old_one() {
    // The verdict was for a base the head does not go onto, and the main
    // line has moved on since. What the head would do on the old base is
    // nobody's question any more: the base moved, and that is the answer.
    let mut bench = ForgeLab::new();
    let (bead, head) = bench.conflicting();
    let judged_on = bench.forge.base().unwrap();
    let now = bench.lab.advance();

    let result = bench.forge.land(&bead, &head, &judged_on);

    assert_eq!(result, Err(ForgeError::BaseMoved { base: now.clone() }));
    assert_eq!(bench.lab.tip(), now);
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_head_with_no_history_in_common_with_the_base_does_not_land() {
    // An agent began anew on an empty branch. Git calls it a failure, not
    // a conflict; for the landing it is one: the head does not go onto the
    // base, and asking again changes nothing.
    let mut bench = ForgeLab::new();
    let head = bench
        .lab
        .orphan("maykr/sentinel/maykr-20", "b.txt", "alone\n");
    let onto = bench.forge.base().unwrap();
    let bead = "maykr-20".parse().unwrap();

    let result = bench.forge.land(&bead, &head, &onto);

    assert_eq!(result, Ok(LandingResult::Conflict));
    assert_eq!(bench.lab.tip(), onto);
    let candidate = bench.forge.repo().candidate(&head, &onto).unwrap();
    assert_eq!(candidate, Candidate::Conflict { paths: Vec::new() });
}

#[test]
#[ignore = "full check: needs the real git"]
fn the_remote_itself_takes_a_commit_only_on_the_base_it_was_made_for() {
    // The landing looks at the base and then pushes. Somebody lands in
    // between: the push names the base it expects, and the remote says no.
    let mut bench = ForgeLab::new();
    let (_, head) = bench.landing();
    let onto = bench.forge.base().unwrap();
    bench.forge.repo().fetch().unwrap();
    let moved = bench.advance();

    let put = bench.forge.repo().put_on_base(&head, &onto);

    assert_eq!(put, Ok(Put::Moved));
    assert_eq!(
        bench.lab.tip(),
        moved,
        "what landed in between is still there"
    );
    // On the base it was made for, the remote takes it.
    let topic = bench.lab.branch("topic", &moved, "t.txt", "t\n");
    bench.forge.repo().fetch().unwrap();
    assert_eq!(
        bench.forge.repo().put_on_base(&topic, &moved),
        Ok(Put::Done)
    );
    assert_eq!(bench.lab.tip(), topic);
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_refusal_of_the_remote_names_what_the_remote_said() {
    let bench = ForgeLab::new();
    let (_, head) = bench.refused();
    let onto = bench.forge.base().unwrap();
    bench.forge.repo().fetch().unwrap();

    let put = bench.forge.repo().put_on_base(&head, &onto).unwrap();

    let Put::Refused { reason } = put else {
        panic!("the remote refuses it, got: {put:?}");
    };
    assert!(
        reason.contains("the ruleset of the main line refuses"),
        "{reason}"
    );
    assert_eq!(bench.lab.tip(), onto);
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_head_that_was_never_published_does_not_land_and_the_reason_says_so() {
    let mut bench = ForgeLab::new();
    let onto = bench.forge.base().unwrap();
    let unknown = "1234567890123456789012345678901234567890".parse().unwrap();

    let result = bench.forge.land(&bead("maykr-99"), &unknown, &onto);

    match result {
        Err(ForgeError::Unavailable { reason }) => {
            assert!(reason.contains("not published"), "{reason}");
        }
        other => panic!("nothing can land, got: {other:?}"),
    }
    assert_eq!(bench.lab.tip(), onto);
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_landing_touches_no_main_checkout() {
    let lab = Lab::new("main");
    let mut forge = forge_with_main_checkout(&lab);
    let main = forge.main_checkout().expect("a main checkout").to_owned();
    // Somebody works in the main checkout: a change that is not committed.
    fs::write(main.join("a.txt"), "half done\n").unwrap();
    let state = |lab: &Lab| {
        let head = lab.git(&main, &["rev-parse", "HEAD"]);
        let branch = lab.git(&main, &["rev-parse", "refs/heads/main"]);
        (head, branch, lab.git(&main, &["status", "--porcelain"]))
    };
    let before = state(&lab);
    let onto = lab.tip();
    let head = lab.branch("maykr/sentinel/maykr-12", &onto, "l.txt", "l\n");
    let moved = lab.advance();

    let commit = landed(forge.land(&bead("maykr-12"), &head, &moved));

    assert_eq!(lab.tip(), commit);
    assert_eq!(state(&lab), before, "the main checkout is as it was");
    assert_eq!(
        fs::read_to_string(main.join("a.txt")).unwrap(),
        "half done\n"
    );
}

#[test]
#[ignore = "full check: needs the real git"]
fn no_git_of_the_adapter_reads_what_the_host_configures() {
    let lab = Lab::new("clean");
    let forge = forge(&lab);
    let repo = forge.repo();

    // Whatever the account that runs the test has configured for itself or
    // for the whole machine: none of it is read.
    let scopes = repo.done(&["config", "--list", "--show-scope"]).unwrap();
    for line in scopes.stdout.lines() {
        let scope = line.split_whitespace().next().unwrap_or_default();
        assert!(
            matches!(scope, "local" | "command" | "worktree"),
            "a setting from outside the clone: {line}"
        );
    }
    // And nothing of the environment the test runs in gets through.
    let names: Vec<String> = repo
        .git()
        .environment()
        .into_iter()
        .map(|(name, _)| name.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names,
        [
            "PATH",
            "HOME",
            "XDG_CONFIG_HOME",
            "GIT_CONFIG_NOSYSTEM",
            "GIT_CONFIG_SYSTEM",
            "GIT_CONFIG_GLOBAL",
            "GIT_TERMINAL_PROMPT",
            "LC_ALL",
            "GIT_COMMITTER_NAME",
            "GIT_COMMITTER_EMAIL"
        ]
    );
    // git is told who writes, down to the reflog of a new worktree. Else
    // it makes an address from the full name of the host, and waits for
    // the resolver when that does not answer.
    let writes = repo.done(&["var", "GIT_COMMITTER_IDENT"]).unwrap();
    assert!(
        writes.text().starts_with("maykr <maykr@localhost> "),
        "{}",
        writes.text()
    );
    let home = lab.home();
    let ran = repo.done(&["var", "GIT_CONFIG_GLOBAL"]);
    assert!(ran.is_err() || ran.unwrap().text() == "/dev/null");
    assert!(
        fs::read_dir(&home).unwrap().next().is_none(),
        "the home stays empty"
    );
}

#[test]
#[ignore = "full check: needs the real git"]
fn no_hook_of_the_clone_runs_for_what_the_adapter_does() {
    use maykr_core::Worktrees;
    use std::os::unix::fs::PermissionsExt;

    let lab = Lab::new("hooks");
    let mut forge = forge_with_main_checkout(&lab);
    let main = forge.main_checkout().unwrap().to_owned();
    let marker = lab.dir("a-hook-ran");
    for hook in ["post-checkout", "reference-transaction", "pre-push"] {
        let path = main.join(".git/hooks").join(hook);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let script = format!("#!/bin/sh\necho {hook} >> {}\n", marker.display());
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let seat = support::seat("sentinel@maykr/maykr-12");

    let tree = forge.worktree(&seat).unwrap();
    lab.commit_in(&tree.path, "w.txt", "w\n");
    // The commit of the session did run them: that is the session's git.
    assert!(marker.exists(), "the hooks are live for everybody else");
    fs::remove_file(&marker).unwrap();
    let head = forge.publish(&seat).unwrap();
    let onto = forge.base().unwrap();
    forge.land(&bead("maykr-12"), &head, &onto).unwrap();
    forge.discard(&seat).unwrap();

    assert!(!marker.exists(), "{:?}", fs::read_to_string(&marker));
    assert_eq!(lab.tip(), head);
}
