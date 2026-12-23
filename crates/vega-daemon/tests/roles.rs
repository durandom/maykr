//! What a role file says beyond the Arena: the prompt, the harness, what
//! the role may do. And the three role files vega ships.

mod scratch;

use std::path::Path;

use scratch::Scratch;
use vega_core::ProjectKey;
use vega_core::harness::{May, Mode};
use vega_core::rule::SeatScope;
use vega_daemon::files::{self, DEFAULT_ROLES, FilesError};
use vega_daemon::{CONFIG_ENV, Home, STATE_ENV};

fn home(scratch: &Scratch) -> Home {
    let config = scratch.path().join("config").display().to_string();
    let state = scratch.path().join("state").display().to_string();
    Home::from_env(|name| match name {
        CONFIG_ENV => Some(config.clone()),
        STATE_ENV => Some(state.clone()),
        _ => None,
    })
    .expect("a home")
}

fn project() -> ProjectKey {
    "vega".parse().expect("a project key")
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
    std::fs::write(path, text).expect("a file");
}

const LIMITS: &str = "cap = 3\nreceipt_deadline = 60\nlease = 3600\nmax_starts = 3\n";

/// A home whose Project has the limits and the role files given.
fn with_roles(scratch: &Scratch, roles: &[(&str, &str)]) -> Home {
    let home = home(scratch);
    let dir = home.project_config(&project());
    write(&dir.join("limits.toml"), LIMITS);
    for (name, text) in roles {
        write(&dir.join(format!("roles/{name}.toml")), text);
    }
    home
}

#[test]
fn a_role_file_says_what_the_role_is_told_what_runs_it_and_what_it_may_do() {
    let scratch = Scratch::new("roles");
    let file = r#"
arena = "triton"
scope = "bead"
claims = true
needs = ["build", "gpu"]
may = ["read", "shell"]
prompt = """
You are the test's role.
Do one thing.
"""

[harness]
name = "some-agent"
model = "large"
mode = "interactive"
"#;
    let home = with_roles(&scratch, &[("sentinel", file)]);

    let files = files::load(&home, &project()).unwrap();

    let name = "sentinel".parse().unwrap();
    let engine = &files.config.roles[&name];
    assert_eq!((engine.scope, engine.claims), (SeatScope::Bead, true));
    let setup = &files.setups[&name];
    assert_eq!(setup.prompt, "You are the test's role.\nDo one thing.\n");
    assert_eq!(setup.needs, ["build", "gpu"]);
    assert_eq!(setup.may, [May::Read, May::Shell]);
    assert_eq!(setup.harness, "some-agent");
    assert_eq!(setup.model.as_deref(), Some("large"));
    assert_eq!(setup.mode, Mode::Interactive);
}

#[test]
fn the_mode_is_cli_and_the_role_may_nothing_unless_the_file_says_so() {
    let scratch = Scratch::new("roles");
    let file = "arena = \"ganymede\"\nscope = \"project\"\nprompt = \"Coordinate.\"\n\n\
                [harness]\nname = \"some-agent\"\n";
    let home = with_roles(&scratch, &[("uac", file)]);

    let files = files::load(&home, &project()).unwrap();

    let setup = &files.setups[&"uac".parse().unwrap()];
    assert_eq!(setup.mode, Mode::Cli);
    assert_eq!(
        (setup.may.len(), setup.needs.len(), &setup.model),
        (0, 0, &None)
    );
}

#[test]
fn a_role_without_a_prompt_and_a_harness_is_one_no_session_can_be_started_for() {
    let scratch = Scratch::new("roles");
    let bare = "arena = \"ganymede\"\nscope = \"project\"\n";
    let home = with_roles(&scratch, &[("uac", bare)]);

    let files = files::load(&home, &project()).unwrap();

    // The engine knows the role; nothing says how to run it.
    assert!(files.config.roles.contains_key(&"uac".parse().unwrap()));
    assert!(files.setups.is_empty());
}

#[test]
fn half_a_setup_a_wrong_word_or_an_empty_prompt_refuses_the_configuration() {
    let head = "arena = \"ganymede\"\nscope = \"project\"\n";
    let harness = "\n[harness]\nname = \"some-agent\"\n";
    for (bad, said) in [
        (format!("{head}prompt = \"Coordinate.\"\n"), "harness"),
        (format!("{head}{harness}"), "prompt"),
        (format!("{head}prompt = \"  \\n\"\n{harness}"), "prompt"),
        (
            format!("{head}prompt = \"x\"\nmay = [\"everything\"]\n{harness}"),
            "everything",
        ),
        (
            format!("{head}prompt = \"x\"\n{harness}mode = \"print\"\n"),
            "print",
        ),
        (
            format!("{head}prompt = \"x\"\n{harness}login = \"me\"\n"),
            "login",
        ),
        (
            format!("{head}prompt = \"x\"\n\n[harness]\nmode = \"cli\"\n"),
            "name",
        ),
    ] {
        let scratch = Scratch::new("roles");
        let home = with_roles(&scratch, &[("uac", &bad)]);
        let refused = files::load(&home, &project()).unwrap_err();
        let FilesError::Invalid { path, reason } = &refused else {
            panic!("{bad}: {refused:?}");
        };
        assert!(path.ends_with("roles/uac.toml"), "{path:?}");
        assert!(reason.contains(said), "{bad}: {reason}");
    }
}

#[test]
fn vega_ships_a_role_file_for_pm_uac_and_sentinel_that_the_daemon_loads() {
    let names: Vec<&str> = DEFAULT_ROLES.iter().map(|(name, _)| *name).collect();
    assert_eq!(names, ["pm", "sentinel", "uac"]);
    let scratch = Scratch::new("roles");
    let home = with_roles(&scratch, DEFAULT_ROLES);

    let files = files::load(&home, &project()).unwrap();

    assert_eq!(files.setups.len(), 3);
    for (name, setup) in &files.setups {
        let prompt = &setup.prompt;
        // Short, and written for a reader who knows nothing else: how the
        // work comes, how it goes back, and what is never done.
        assert!(prompt.lines().count() <= 40, "{name}: too long to be read");
        assert!(prompt.lines().all(|line| line.len() <= 100), "{name}");
        for must in ["`vega brief`", "vega report", "Never", "counts as crashed"] {
            assert!(prompt.contains(must), "{name} does not say {must:?}");
        }
        assert_eq!(setup.mode, Mode::Cli, "{name}");
        assert!(!setup.harness.is_empty(), "{name}");
    }
    let role = |name: &str| name.parse().unwrap();
    // Only the Sentinel claims a bead and changes files.
    assert!(files.config.roles[&role("sentinel")].claims);
    assert!(files.setups[&role("sentinel")].may.contains(&May::Write));
    for coordinating in ["pm", "uac"] {
        assert!(!files.config.roles[&role(coordinating)].claims);
        let may = &files.setups[&role(coordinating)].may;
        assert!(!may.contains(&May::Write) && !may.contains(&May::Shell));
    }
}

#[test]
fn every_command_a_shipped_prompt_names_is_one_the_cli_has() {
    // The words after `vega` in the prompts. A prompt that names a command
    // nobody has sends its reader into a wall.
    let known = [
        "brief", "show", "report", "ask", "post", "notify", "briefing", "ready", "list", "create",
        "assign", "land", "update",
    ];
    for (name, text) in DEFAULT_ROLES {
        for (at, _) in text.match_indices("`vega ") {
            let rest = &text[at + 6..];
            let word: String = rest.chars().take_while(char::is_ascii_lowercase).collect();
            assert!(known.contains(&word.as_str()), "{name}: `vega {word}`");
        }
    }
}
