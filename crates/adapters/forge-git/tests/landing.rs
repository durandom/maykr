//! What the Forge contract leaves open about the landing, pinned for the
//! git adapter: what a landing puts on the main line, that the remote
//! itself guards the base, that it is made with what the git of its user
//! has and touches nobody's checkout, and that the daemon's git has nothing
//! of the host.

mod support;

use std::collections::BTreeSet;
use std::fs;
use std::time::{Duration, Instant};

use maykr_core::{BeadId, CommitId, Forge, ForgeError, Lander, MayLand, Standing};
use maykr_forge_git::{Candidate, Put};
use maykr_git_lab::Lab;
use maykr_testkit::forge_contract::ForgeBench;
use support::{BY_PERSON, ForgeLab, PERSON, bead, forge, forge_with_main_checkout, lander};

fn ready(forge: &impl Forge, bead: &BeadId, head: &CommitId, onto: &CommitId) -> MayLand {
    match forge.standing(bead, head, onto) {
        Ok(Standing::Ready(may)) => may,
        other => panic!("it may land, got: {other:?}"),
    }
}

/// Where the forge sees that a head landed.
fn seen(forge: &impl Forge, bead: &BeadId, head: &CommitId, onto: &CommitId) -> CommitId {
    match forge.standing(bead, head, onto) {
        Ok(Standing::Landed { commit }) => commit,
        other => panic!("it landed, got: {other:?}"),
    }
}

/// Lands a head as a session does and gives what the daemon sees then.
fn land(bench: &mut ForgeLab, bead: &BeadId, head: &CommitId, onto: &CommitId) -> CommitId {
    let may = ready(&bench.forge, bead, head, onto);
    assert_eq!(bench.lander.land(&may, &mut || true), Ok(Put::Done));
    seen(&bench.forge, bead, head, onto)
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_head_that_has_the_base_in_it_moves_the_main_line_forward_to_itself() {
    let mut bench = ForgeLab::new();
    let (bead, head) = bench.landing();
    let onto = bench.forge.base().unwrap();

    let commit = land(&mut bench, &bead, &head, &onto);

    assert_eq!(commit, head, "no commit is made for it");
    assert_eq!(bench.lab.tip(), head);
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_head_that_lacks_the_base_lands_as_one_merge_commit_by_whom_the_git_of_its_user_has() {
    let mut bench = ForgeLab::new();
    let (bead, head) = bench.landing();
    let onto = bench.advance();

    let commit = land(&mut bench, &bead, &head, &onto);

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
    assert_eq!(show("--format=%an <%ae>"), BY_PERSON);
    assert_eq!(show("--format=%cn <%ce>"), BY_PERSON);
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
    let commit = land(&mut bench, &bead, &head, &onto);

    let moved = bench.advance();
    // Another head lands on top, as a merge of its own.
    let (other_bead, other) = bench.other_landing();
    let second = land(&mut bench, &other_bead, &other, &moved);

    for base in [onto, moved, second.clone()] {
        assert_eq!(seen(&bench.forge, &bead, &head, &base), commit);
    }
    assert_eq!(seen(&bench.forge, &other_bead, &other, &second), second);
    assert_eq!(bench.lab.tip(), second, "nothing landed again");
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_conflict_leaves_the_remote_and_the_clone_as_they_were() {
    let bench = ForgeLab::new();
    let (bead, head) = bench.conflicting();
    let onto = bench.forge.base().unwrap();
    let remote = bench.lab.remote();
    let refs = |lab: &Lab| lab.git(&remote, &["for-each-ref"]);
    let before = refs(&bench.lab);

    let result = bench.forge.standing(&bead, &head, &onto);

    assert_eq!(result, Ok(Standing::Conflict));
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
    let bench = ForgeLab::new();
    let (bead, head) = bench.conflicting();
    let judged_on = bench.forge.base().unwrap();
    let now = bench.lab.advance();

    let result = bench.forge.standing(&bead, &head, &judged_on);

    assert_eq!(result, Err(ForgeError::BaseMoved { base: now.clone() }));
    assert_eq!(bench.lab.tip(), now);
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_head_with_no_history_in_common_with_the_base_does_not_land() {
    // An agent began anew on an empty branch. Git calls it a failure, not
    // a conflict; for the landing it is one: the head does not go onto the
    // base, and asking again changes nothing.
    let bench = ForgeLab::new();
    let head = bench
        .lab
        .orphan("maykr/sentinel/maykr-20", "b.txt", "alone\n");
    let onto = bench.forge.base().unwrap();
    let bead = "maykr-20".parse().unwrap();

    let result = bench.forge.standing(&bead, &head, &onto);

    assert_eq!(result, Ok(Standing::Conflict));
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
    let bench = ForgeLab::new();
    let onto = bench.forge.base().unwrap();
    let unknown = "1234567890123456789012345678901234567890".parse().unwrap();

    let result = bench.forge.standing(&bead("maykr-99"), &unknown, &onto);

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
fn a_landing_touches_nothing_of_the_repository_it_is_run_in() {
    let lab = Lab::new("main");
    let forge = forge_with_main_checkout(&lab);
    let main = forge.main_checkout().expect("a main checkout").to_owned();
    // Somebody works in the main checkout: a change that is not committed.
    fs::write(main.join("a.txt"), "half done\n").unwrap();
    let state = |lab: &Lab| {
        let head = lab.git(&main, &["rev-parse", "HEAD"]);
        let refs = lab.git(&main, &["for-each-ref"]);
        let objects = lab.git(&main, &["count-objects", "-v"]);
        let index = fs::read(main.join(".git/index")).unwrap();
        (head, refs, objects, index)
    };
    let onto = lab.tip();
    let head = lab.branch("maykr/sentinel/maykr-12", &onto, "l.txt", "l\n");
    let moved = lab.advance();

    let may = ready(&forge, &bead("maykr-12"), &head, &moved);
    let before = state(&lab);

    let put = lander(&lab, PERSON, &main).land(&may, &mut || true);

    assert_eq!(put, Ok(Put::Done));
    assert_eq!(state(&lab), before, "the checkout is as it was");
    let commit = seen(&forge, &may.bead, &head, &moved);
    assert_eq!(lab.tip(), commit);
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

    let lab = Lab::new("hooks");
    let mut forge = forge_with_main_checkout(&lab);
    let main = forge.main_checkout().unwrap().to_owned();
    let marker = lab.dir("a-hook-ran");
    for hook in ["post-checkout", "reference-transaction", "pre-push"] {
        let path = main.join(".git/hooks").join(hook);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let script = format!("#!/bin/sh\necho {hook} >> {}\n", marker.display());
        maykr_testkit::put_program(&path, script);
    }
    let seat = support::seat("sentinel@maykr/maykr-12");

    let tree = forge.worktree(&seat).unwrap();
    lab.commit_in(&tree.path, "w.txt", "w\n");
    // The commit of the session did run them: that is the session's git.
    assert!(marker.exists(), "the hooks are live for everybody else");
    fs::remove_file(&marker).unwrap();
    let head = forge.publish(&seat).unwrap();
    let onto = forge.base().unwrap();
    let may = ready(&forge, &bead("maykr-12"), &head, &onto);
    let put = lander(&lab, PERSON, &main).land(&may, &mut || true);
    assert_eq!(put, Ok(Put::Done));
    forge.discard(&seat).unwrap();

    assert!(!marker.exists(), "{:?}", fs::read_to_string(&marker));
    assert_eq!(lab.tip(), head);
}

#[test]
#[ignore = "full check: needs the real git"]
fn no_hook_the_user_has_configured_runs_for_a_landing() {
    let mut bench = ForgeLab::new();
    let (bead, head) = bench.landing();
    let marker = bench.lab.dir("a-hook-ran");
    let hook = bench.lab.dir("guard.sh");
    // The remote of the test is a directory, and the git there reads the
    // same configuration: what runs there is the remote's.
    let script = format!(
        "case \"$PWD\" in *maykr-land-*) echo ran >> '{}'; exit 1;; esac\n",
        marker.display()
    );
    fs::write(&hook, script).unwrap();
    // Since 2.54 git runs hooks that stand in its configuration.
    let configured = format!(
        "{PERSON}[hook \"my.own guard\"]\n\tevent = pre-push\n\tevent = reference-transaction\n\
         \tcommand = \"sh '{}'\"\n",
        hook.display()
    );
    // A merge too: it makes objects and a commit before the push.
    let onto = bench.advance();
    let may = ready(&bench.forge, &bead, &head, &onto);

    let put = lander(&bench.lab, &configured, &bench.lab.dir("")).land(&may, &mut || true);

    assert_eq!(put, Ok(Put::Done));
    assert!(!marker.exists(), "{:?}", fs::read_to_string(&marker));
    seen(&bench.forge, &bead, &head, &onto);
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_landing_leaves_no_repository_of_its_own_behind() {
    let mut bench = ForgeLab::new();
    // Those of the tests beside this one are among them, each under a name
    // of its own that is never used again.
    let mine = format!("maykr-land-{}-", std::process::id());
    let there = || -> BTreeSet<String> {
        let all = fs::read_dir(std::env::temp_dir()).unwrap();
        let names = all.map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned());
        names.filter(|name| name.starts_with(&mine)).collect()
    };
    for (bead, head) in [bench.refused(), bench.landing()] {
        let onto = bench.forge.base().unwrap();
        let may = ready(&bench.forge, &bead, &head, &onto);
        let before = there();
        let mut during = BTreeSet::new();
        let put = bench.lander.land(&may, &mut || {
            during = there();
            true
        });
        assert!(put.is_ok(), "{put:?}");
        let made: BTreeSet<_> = during.difference(&before).cloned().collect();
        assert!(!made.is_empty(), "none is seen while it lands");
        // One of them is this landing's. The others end theirs in a moment.
        let asked = Instant::now();
        while !made.is_disjoint(&there()) {
            assert!(asked.elapsed() < Duration::from_secs(30), "left: {made:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// A server that wants a login for everything, on a port of this host.
fn wants_a_login() -> std::net::SocketAddr {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let asked = lines.map_while(Result::ok);
            let _ = asked.take_while(|line| !line.is_empty()).count();
            let _ = stream.write_all(
                b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"x\"\r\n\
                  Content-Length: 0\r\nConnection: close\r\n\r\n",
            );
        }
    });
    address
}

#[test]
#[ignore = "full check: needs the real git"]
fn what_git_says_of_an_address_names_no_login_that_is_in_it() {
    let bench = ForgeLab::new();
    let (bead, head) = bench.landing();
    let onto = bench.forge.base().unwrap();
    let may = MayLand {
        remote: ELSEWHERE.to_owned(),
        ..ready(&bench.forge, &bead, &head, &onto)
    };
    let server = wants_a_login();
    // A login as the user name of an address, as some have it. No helper of
    // this host is asked.
    let configured = format!(
        "{PERSON}[credential]\n\thelper =\n\
         [url \"http://not-to-be-seen@{server}/\"]\n\tinsteadOf = https://forge.invalid/\n"
    );

    let put = lander(&bench.lab, &configured, &bench.lab.dir("")).land(&may, &mut || true);

    let Err(ForgeError::Unavailable { reason }) = put else {
        panic!("nothing can land, got: {put:?}");
    };
    assert!(reason.contains(&server.to_string()), "{reason}");
    assert!(!reason.contains("not-to-be-seen"), "{reason}");
}

/// Where a remote is that only the configuration of a user knows: what a
/// login is, for a remote that is a directory.
const ELSEWHERE: &str = "https://forge.invalid/acme/widget";

#[test]
#[ignore = "full check: needs the real git"]
fn a_landing_goes_with_what_the_git_of_its_user_has_and_says_what_git_said_without() {
    let bench = ForgeLab::new();
    let (bead, head) = bench.landing();
    let onto = bench.forge.base().unwrap();
    let may = MayLand {
        remote: ELSEWHERE.to_owned(),
        ..ready(&bench.forge, &bead, &head, &onto)
    };
    let here = bench.lab.dir("");

    // No way to the remote: nothing lands, in the words of git.
    let nowhere = format!("{PERSON}[url \"/nowhere/\"]\n\tinsteadOf = https://\n");
    let put = lander(&bench.lab, &nowhere, &here).land(&may, &mut || true);
    let Err(ForgeError::Unavailable { reason }) = put else {
        panic!("nothing can land, got: {put:?}");
    };
    assert!(reason.contains("/nowhere/"), "{reason}");
    assert_eq!(bench.lab.tip(), onto);

    let remote = bench.lab.remote();
    let way = format!(
        "{PERSON}[url \"{}\"]\n\tinsteadOf = {ELSEWHERE}\n",
        remote.display()
    );
    let put = lander(&bench.lab, &way, &here).land(&may, &mut || true);
    assert_eq!(put, Ok(Put::Done));
    assert_eq!(bench.lab.tip(), head);
}

#[test]
#[ignore = "full check: needs the real git"]
fn nothing_goes_along_with_a_landing_whatever_the_user_has_configured() {
    let bench = ForgeLab::new();
    let (bead, head) = bench.landing();
    let onto = bench.forge.base().unwrap();
    let main = bench.lab.dir("checkout");
    let (remote, path) = (bench.lab.remote(), main.to_str().unwrap());
    let remote_path = remote.to_str().unwrap();
    let root = bench.lab.dir("");
    bench.lab.git(&root, &["clone", "-q", remote_path, path]);
    // A tag of the user's own on the head, a branch nobody published.
    bench
        .lab
        .git(&main, &["tag", "-a", "-m", "mine", "mine", head.as_str()]);
    bench.lab.commit_in(&main, "mine.txt", "mine\n");
    let refs = || bench.lab.git(&remote, &["for-each-ref"]);
    let before = refs();
    let may = ready(&bench.forge, &bead, &head, &onto);
    let configured = format!("{PERSON}[push]\n\tfollowTags = true\n\tdefault = matching\n");

    let put = lander(&bench.lab, &configured, &main).land(&may, &mut || true);

    assert_eq!(put, Ok(Put::Done));
    let moved = before.replace(
        &format!("{onto} commit\trefs/heads/main"),
        &format!("{head} commit\trefs/heads/main"),
    );
    assert_ne!(moved, before);
    assert_eq!(refs(), moved, "the main line moved and nothing else");
}

#[test]
#[ignore = "full check: needs the real git"]
fn another_tree_than_the_gate_judged_is_not_put_on_the_main_line() {
    let mut bench = ForgeLab::new();
    let (bead, head) = bench.landing();
    for merge in [false, true] {
        let onto = match merge {
            true => bench.advance(),
            false => bench.forge.base().unwrap(),
        };
        let may = MayLand {
            tree: "1234567890123456789012345678901234567890".to_owned(),
            ..ready(&bench.forge, &bead, &head, &onto)
        };
        let put = bench.lander.land(&may, &mut || true);
        let Err(ForgeError::Unavailable { reason }) = put else {
            panic!("nothing can land, got: {put:?}");
        };
        assert!(reason.contains("the gate judged 1234567"), "{reason}");
        assert_eq!(bench.lab.tip(), onto);
    }
}

#[test]
#[ignore = "full check: needs the real git"]
fn what_a_remote_says_beside_a_push_it_takes_is_no_refusal() {
    use std::os::unix::fs::PermissionsExt;

    let mut bench = ForgeLab::new();
    let (bead, head) = bench.landing();
    let onto = bench.forge.base().unwrap();
    let hook = bench.lab.remote().join("hooks/update");
    fs::write(
        &hook,
        "#!/bin/sh\necho 'Bypassed rule violations for refs/heads/main:' >&2\n\
         echo '- Changes must be made through a pull request.' >&2\nexit 0\n",
    )
    .unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();

    assert_eq!(land(&mut bench, &bead, &head, &onto), head);
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_landing_from_a_clone_without_all_history_fetches_what_it_needs() {
    let bench = ForgeLab::new();
    let (bead, head) = bench.landing();
    let onto = bench.lab.advance();
    let remote = format!("file://{}", bench.lab.remote().display());
    for (name, how) in [("shallow", "--depth=1"), ("partial", "--filter=blob:none")] {
        let here = bench.lab.dir(name);
        let args = ["clone", "-q", how, &remote, here.to_str().unwrap()];
        bench.lab.git(&bench.lab.dir(""), &args);
    }
    let may = ready(&bench.forge, &bead, &head, &onto);

    // From the one it is tried and taken back, from the other it lands.
    let from = |name: &str, go: bool| {
        lander(&bench.lab, PERSON, &bench.lab.dir(name)).land(&may, &mut || go)
    };
    assert_eq!(from("shallow", false), Ok(Put::Moved));
    assert_eq!(bench.lab.tip(), onto);
    assert_eq!(from("partial", true), Ok(Put::Done));
    let landed = seen(&bench.forge, &bead, &head, &onto);
    assert_eq!(bench.lab.tip(), landed);
}
