//! Opening a clone: what the adapter makes when nothing is there, what it
//! refuses, and which seats get a branch.

mod support;

use maykr_core::{WorktreeError, Worktrees};
use maykr_forge_git::{ConfigError, GitForge, plain_word};
use maykr_git_lab::Lab;
use support::{config, forge, forge_with_main_checkout, seat};

#[test]
#[ignore = "full check: needs the real git"]
fn a_clone_the_adapter_makes_has_no_main_checkout_and_knows_its_remote() {
    let lab = Lab::new("open");
    let config = config(&lab, "clone");
    assert!(!config.clone.exists());

    let mut forge = GitForge::open(config.clone()).unwrap();

    assert_eq!(forge.main_checkout(), None);
    assert_eq!(
        lab.git(&config.clone, &["rev-parse", "--is-bare-repository"]),
        "true"
    );
    assert_eq!(
        lab.git(&config.clone, &["remote", "get-url", "origin"]),
        config.remote
    );
    // The remote was not asked yet: no worktree before the first sync.
    let early = forge.worktree(&seat("sentinel@maykr/maykr-12"));
    match early {
        Err(WorktreeError::Unavailable { reason }) => assert!(reason.contains("sync first")),
        other => panic!("nothing to start from, got: {other:?}"),
    }
    forge.sync().unwrap();
    assert_eq!(
        forge
            .worktree(&seat("sentinel@maykr/maykr-12"))
            .unwrap()
            .head,
        lab.tip()
    );
    // Opened again, it is the same clone with the same worktree.
    let mut again = GitForge::open(config).unwrap();
    let tree = again.worktree(&seat("sentinel@maykr/maykr-12")).unwrap();
    assert_eq!(tree.branch, "maykr/sentinel/maykr-12");
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_clone_of_another_repository_is_refused() {
    let lab = Lab::new("other");
    let _ = forge(&lab);
    let mut config = config(&lab, "clone");
    config.remote = lab.dir("elsewhere.git").to_str().unwrap().to_owned();

    let refused = GitForge::open(config.clone());

    match refused {
        Err(ConfigError::OtherRemote { found, wanted, .. }) => {
            assert_eq!(found, lab.remote().to_str().unwrap());
            assert_eq!(wanted, config.remote);
        }
        other => panic!("another remote, got: {other:?}"),
    }
}

#[test]
#[ignore = "full check: needs the real git"]
fn worktrees_inside_the_main_checkout_are_refused() {
    let lab = Lab::new("inside");
    let made = forge_with_main_checkout(&lab);
    let main = made.main_checkout().unwrap().to_owned();
    for inside in [
        main.clone(),
        main.join("worktrees"),
        main.join(".git/maykr"),
    ] {
        let mut config = config(&lab, "clone");
        config.worktrees = inside;

        let refused = GitForge::open(config);

        assert!(
            matches!(&refused, Err(ConfigError::InMainCheckout { main: found }) if *found == main),
            "{refused:?}"
        );
    }
}

#[test]
#[ignore = "full check: needs the real git"]
fn what_cannot_be_configured_is_refused_before_anything_is_made() {
    let lab = Lab::new("config");
    let good = config(&lab, "clone");
    let refused = |change: &dyn Fn(&mut maykr_forge_git::Config)| {
        let mut config = good.clone();
        change(&mut config);
        let refused = GitForge::open(config).expect_err("it is refused");
        assert!(!good.clone.exists(), "nothing was made");
        refused
    };

    let relative = refused(&|config| config.clone = "clone".into());
    assert!(matches!(
        relative,
        ConfigError::NotAbsolute { what: "clone", .. }
    ));
    let relative = refused(&|config| config.worktrees = "trees".into());
    assert!(matches!(relative, ConfigError::NotAbsolute { .. }));
    for base in ["", "-x", "a..b", "ma in", "main.lock", "refs/heads/../x"] {
        let bad = refused(&|config| config.base = base.to_owned());
        assert!(
            matches!(bad, ConfigError::BadName { .. }),
            "{base:?}: {bad:?}"
        );
    }
    let bad = refused(&|config| config.namespace = "a/b".to_owned());
    assert!(matches!(bad, ConfigError::BadName { .. }));
    // A secret in the address of the remote would end up in the clone's
    // configuration and in every error text.
    let secret = refused(&|config| {
        config.remote = "https://user:hunter2@forge.example/o/n.git".to_owned();
    });
    assert_eq!(secret, ConfigError::CredentialInRemote);
    assert!(!secret.to_string().contains("hunter2"));
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_seat_of_the_project_and_a_seat_of_a_bead_get_branches_that_cannot_collide() {
    let lab = Lab::new("seats");
    let mut forge = forge(&lab);

    let project = forge.worktree(&seat("uac@maykr")).unwrap();
    let per_bead = forge.worktree(&seat("uac@maykr/maykr-12"));
    let sentinel = forge.worktree(&seat("sentinel@maykr/maykr-12")).unwrap();

    assert_eq!(project.branch, "maykr/uac");
    assert_eq!(sentinel.branch, "maykr/sentinel/maykr-12");
    // Git cannot hold `maykr/uac` and `maykr/uac/maykr-12` at once, and says
    // so: the second seat is refused, the first stays.
    assert!(per_bead.is_err(), "{per_bead:?}");
    assert!(!project.path.starts_with(&sentinel.path) && !sentinel.path.starts_with(&project.path));
    assert!(project.path.is_dir() && sentinel.path.is_dir());
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_bead_whose_id_is_no_branch_name_gets_no_worktree_and_no_directory() {
    let lab = Lab::new("names");
    let mut forge = forge(&lab);
    let worktrees = config(&lab, "clone").worktrees;

    for bead in [
        "..", ".", ".hidden", "a..b", "x.lock", "x~1", "a:b", "-rf", "x.",
    ] {
        let seat = seat(&format!("sentinel@maykr/{bead}"));
        for result in [
            forge.worktree(&seat).map(|_| ()),
            forge.remove(&seat),
            forge.discard(&seat),
            forge.publish(&seat).map(|_| ()),
            forge.published(&seat).map(|_| ()),
            forge.ahead(&seat).map(|_| ()),
        ] {
            assert!(
                matches!(result, Err(WorktreeError::Refused { .. })),
                "{bead}: {result:?}"
            );
        }
    }
    let made: Vec<_> = std::fs::read_dir(&worktrees).unwrap().collect();
    assert!(made.is_empty(), "{made:?}");
}

#[test]
#[ignore = "full check: needs the real git"]
fn every_plain_word_is_a_name_git_takes_for_a_branch() {
    let lab = Lab::new("words");
    let takes = |name: &str| {
        let name = format!("maykr/sentinel/{name}");
        let args = ["check-ref-format", "--branch", &name];
        lab.try_git(&lab.remote(), &args).status.success()
    };
    let plain = [
        "maykr-12",
        "vega-0h4c.106",
        "a",
        "A_b",
        "9",
        "x.y.z",
        "lock",
        "a.lockx",
    ];
    for word in plain {
        assert!(plain_word(word), "{word}");
        assert!(takes(word), "git refuses {word}");
    }
    let not_plain = [
        "", ".", "..", ".x", "x.", "a..b", "x.lock", "-x", "a b", "a/b", "a~b", "a^b", "a:b",
        "a?b", "a*b", "a[b", "a\\b", "a@{b", "ä",
    ];
    for word in not_plain {
        assert!(!plain_word(word), "{word}");
    }
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_tracked_file_that_was_changed_counts_as_work_and_an_ignored_one_does_not() {
    let lab = Lab::new("dirty");
    let mut forge = forge(&lab);
    let seat = seat("sentinel@maykr/maykr-12");
    let tree = forge.worktree(&seat).unwrap();
    lab.commit_in(&tree.path, ".gitignore", "target/\n");
    forge.publish(&seat).unwrap();
    // What a build leaves behind is no work.
    std::fs::create_dir_all(tree.path.join("target")).unwrap();
    std::fs::write(tree.path.join("target/out"), "built\n").unwrap();
    std::fs::write(tree.path.join("a.txt"), "changed\n").unwrap();

    let refused = forge.remove(&seat);

    assert_eq!(
        refused,
        Err(WorktreeError::NotPublished { seat: seat.clone() })
    );
    lab.git(&tree.path, &["checkout", "-q", "--", "a.txt"]);
    assert_eq!(forge.remove(&seat), Ok(()));
    assert!(!tree.path.exists());
}
