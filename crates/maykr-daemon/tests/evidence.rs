//! What a Project configures about its gate and its forge is read from the
//! daemon's home, in a throwaway directory here, and from nowhere else.

mod scratch;

use std::fs;
use std::path::Path;
use std::time::Duration;

use maykr_core::ProjectKey;
use maykr_daemon::evidence::{self, FORGE, ForgeFile, GATE, GateFile};
use maykr_daemon::{CONFIG_ENV, FilesError, Home, STATE_ENV};
use scratch::Scratch;

fn home(scratch: &Scratch) -> Home {
    let config = scratch.path().join("config");
    let state = scratch.path().join("state");
    let var = |name: &str| match name {
        CONFIG_ENV => Some(config.display().to_string()),
        STATE_ENV => Some(state.display().to_string()),
        _ => None,
    };
    Home::from_env(var).expect("a home")
}

fn project() -> ProjectKey {
    "maykr".parse().expect("a project key")
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a parent")).expect("mkdir");
    fs::write(path, text).expect("write");
}

#[test]
fn the_gate_of_a_project_is_its_command_with_a_time_limit() {
    let scratch = Scratch::new("gate");
    let home = home(&scratch);
    let path = home.project_config(&project()).join(GATE);
    write(
        &path,
        "command = [\"sh\", \"scripts/check.sh\"]\ntime_limit = 1800\n",
    );

    let gate = evidence::gate(&home, &project()).unwrap();

    assert_eq!(
        gate,
        GateFile {
            command: vec!["sh".to_owned(), "scripts/check.sh".to_owned()],
            time_limit: Duration::from_secs(1800),
            evidence_bytes: evidence::DEFAULT_EVIDENCE_BYTES,
            env: Default::default(),
        }
    );

    write(
        &path,
        "command = [\"make\"]\ntime_limit = 60\nevidence_bytes = 512\n[env]\nCI = \"1\"\n",
    );
    let gate = evidence::gate(&home, &project()).unwrap();
    assert_eq!(gate.evidence_bytes, 512);
    assert_eq!(gate.env.get("CI").map(String::as_str), Some("1"));
}

#[test]
fn a_gate_file_with_a_problem_is_refused_as_a_whole() {
    let scratch = Scratch::new("gate-bad");
    let home = home(&scratch);
    let path = home.project_config(&project()).join(GATE);
    let refused = [
        "",
        "command = []\ntime_limit = 60\n",
        "command = [\"\"]\ntime_limit = 60\n",
        "command = \"sh scripts/check.sh\"\ntime_limit = 60\n",
        "command = [\"make\"]\n",
        "command = [\"make\"]\ntime_limit = 0\n",
        "command = [\"make\"]\ntime_limit = 60\nevidence_bytes = 0\n",
        "command = [\"make\"]\ntime_limit = 60\nretries = 3\n",
        "command = [\"make\"]\ntime_limit = 60\n[env]\nMAYKR_TOKEN = \"x\"\n",
    ];
    for text in refused {
        write(&path, text);
        let gate = evidence::gate(&home, &project());
        assert!(
            matches!(gate, Err(FilesError::Invalid { .. })),
            "{text:?}: {gate:?}"
        );
    }
}

/// Where the real tools of maykr's own tests are: no token is among them.
#[test]
fn a_gate_file_may_set_the_switches_of_maykrs_own_tests() {
    let scratch = Scratch::new("gate-switches");
    let home = home(&scratch);
    write(
        &home.project_config(&project()).join(GATE),
        "command = [\"make\"]\ntime_limit = 60\n[env]\nMAYKR_TEST_WT = \"/opt/tools/wt\"\n",
    );

    let gate = evidence::gate(&home, &project()).unwrap();

    let named = gate.env.get("MAYKR_TEST_WT").map(String::as_str);
    assert_eq!(named, Some("/opt/tools/wt"));
}

#[test]
fn a_gate_file_that_sets_another_variable_of_maykr_is_refused_by_its_name() {
    let scratch = Scratch::new("gate-own");
    let home = home(&scratch);
    let path = home.project_config(&project()).join(GATE);
    for name in [
        "MAYKR_TOKEN",
        "MAYKR_TOKEN_FILE",
        "MAYKR_STATE_DIR",
        "MAYKR_TEST",
    ] {
        // One that is let through stands before it and hides nothing.
        write(
            &path,
            &format!(
                "command = [\"make\"]\ntime_limit = 60\n[env]\nMAYKR_TEST_WT = \"/opt/tools/wt\"\n{name} = \"x\"\n"
            ),
        );
        match evidence::gate(&home, &project()) {
            Err(FilesError::Invalid { reason, .. }) => assert!(
                reason.starts_with(&format!("{name} is ")),
                "{name}: {reason}"
            ),
            other => panic!("{name}: {other:?}"),
        }
    }
}

#[test]
fn a_project_without_a_gate_file_has_no_gate_and_says_so() {
    let scratch = Scratch::new("gate-none");
    let home = home(&scratch);
    assert!(matches!(
        evidence::gate(&home, &project()),
        Err(FilesError::NoProject { .. })
    ));
    fs::create_dir_all(home.project_config(&project())).unwrap();

    let gate = evidence::gate(&home, &project());

    assert!(
        matches!(gate, Err(FilesError::Unreadable { .. })),
        "{gate:?}"
    );
}

#[test]
fn a_gate_file_in_the_repository_or_in_the_state_tree_is_not_read() {
    let scratch = Scratch::new("gate-planted");
    let home = home(&scratch);
    let path = home.project_config(&project()).join(GATE);
    write(&path, "command = [\"make\", \"check\"]\ntime_limit = 60\n");
    // An agent plants a gate that always passes: in a checkout, and in the
    // tree only the daemon writes.
    let planted = "command = [\"true\"]\ntime_limit = 60\n";
    write(&scratch.path().join("checkout").join(GATE), planted);
    write(&scratch.path().join("checkout/.maykr").join(GATE), planted);
    write(&home.project_state(&project()).join(GATE), planted);

    let gate = evidence::gate(&home, &project()).unwrap();

    assert_eq!(gate.command, ["make", "check"]);
}

#[test]
fn the_forge_of_a_project_is_its_remote_its_main_line_and_its_repository() {
    let scratch = Scratch::new("forge");
    let home = home(&scratch);
    let path = home.project_config(&project()).join(FORGE);
    write(
        &path,
        "remote = \"https://forge.example/slayer/maykr.git\"\nrepository = \"forge.example/slayer/maykr\"\n",
    );

    let forge = evidence::forge(&home, &project()).unwrap();

    assert_eq!(
        forge,
        ForgeFile {
            remote: "https://forge.example/slayer/maykr.git".to_owned(),
            base: "main".to_owned(),
            repository: Some("forge.example/slayer/maykr".parse().unwrap()),
            author: None,
        }
    );

    write(&path, "remote = \"/srv/git/maykr.git\"\nbase = \"trunk\"\n");
    let forge = evidence::forge(&home, &project()).unwrap();
    assert_eq!((forge.base.as_str(), forge.repository), ("trunk", None));
}

#[test]
fn a_forge_file_names_who_the_commits_of_the_sessions_are_by() {
    let scratch = Scratch::new("forge-author");
    let home = home(&scratch);
    let path = home.project_config(&project()).join(FORGE);
    write(
        &path,
        "remote = \"/srv/git/maykr.git\"\n\n[author]\nname = \"widget-factory[bot]\"\nemail = \"7+widget-factory[bot]@example.invalid\"\n",
    );

    let author = evidence::forge(&home, &project()).unwrap().author;

    let author = author.expect("an author");
    assert_eq!(author.name, "widget-factory[bot]");
    assert_eq!(author.email, "7+widget-factory[bot]@example.invalid");
}

/// A new git keeps a full stop at an end and an older one leaves it out: the
/// reason must be so for both.
#[test]
fn an_author_that_ends_with_a_full_stop_is_refused_for_what_is_so() {
    let scratch = Scratch::new("forge-author-stop");
    let home = home(&scratch);
    write(
        &home.project_config(&project()).join(FORGE),
        "remote = \"/srv/a.git\"\n[author]\nname = \"Widgets Inc.\"\nemail = \"factory@example.invalid\"\n",
    );
    let refused = evidence::forge(&home, &project()).unwrap_err().to_string();
    assert!(refused.contains("which not every git keeps"), "{refused}");
}

/// git leaves some signs out of a name without a word. What it would not
/// write as it stands is refused here.
#[test]
fn an_author_git_would_not_write_as_it_stands_is_refused() {
    let scratch = Scratch::new("forge-author-bad");
    let home = home(&scratch);
    let path = home.project_config(&project()).join(FORGE);
    for author in [
        "",
        "name = \"Factory\"\n",
        "email = \"factory@example.invalid\"\n",
        "name = \"\"\nemail = \"factory@example.invalid\"\n",
        "name = \" ., \"\nemail = \"factory@example.invalid\"\n",
        "name = \"Factory\"\nemail = \" \"\n",
        "name = \"Factory <x>\"\nemail = \"factory@example.invalid\"\n",
        "name = \"Factory\"\nemail = \"<factory@example.invalid>\"\n",
        "name = \"Fac\\ntory\"\nemail = \"factory@example.invalid\"\n",
        "name = \"Factory.\"\nemail = \"factory@example.invalid\"\n",
        "name = \"Factory\"\nemail = \"factory@example.invalid\"\nkey = \"x\"\n",
    ] {
        write(
            &path,
            &format!("remote = \"/srv/a.git\"\n[author]\n{author}"),
        );
        let forge = evidence::forge(&home, &project());
        assert!(
            matches!(forge, Err(FilesError::Invalid { .. })),
            "{author:?}: {forge:?}"
        );
    }
}

#[test]
fn a_forge_file_with_a_problem_is_refused_as_a_whole() {
    let scratch = Scratch::new("forge-bad");
    let home = home(&scratch);
    let path = home.project_config(&project()).join(FORGE);
    let refused = [
        "",
        "remote = \"\"\n",
        "base = \"main\"\n",
        "remote = \"https://forge.example/slayer/maykr.git\"\nbase = \"\"\n",
        "remote = \"https://forge.example/slayer/maykr.git\"\nrepository = \"forge.example\"\n",
        "remote = \"https://forge.example/slayer/maykr.git\"\ntoken = \"x\"\n",
        // A secret in the address would reach every clone and every log.
        "remote = \"https://user:hunter2@forge.example/slayer/maykr.git\"\n",
    ];
    for text in refused {
        write(&path, text);
        let forge = evidence::forge(&home, &project());
        assert!(
            matches!(forge, Err(FilesError::Invalid { .. })),
            "{text:?}: {forge:?}"
        );
        if let Err(error) = forge {
            assert!(!error.to_string().contains("hunter2"), "{error}");
        }
    }
}
