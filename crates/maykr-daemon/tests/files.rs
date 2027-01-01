//! The configuration of a Project is read from the daemon's home, in a
//! throwaway directory here, and from nowhere else.

mod scratch;

use std::fs;
use std::path::Path;
use std::time::Duration;

use maykr_core::ProjectKey;
use maykr_core::rule::{DEFAULT_RULES, RuleSet, SeatScope};
use maykr_daemon::files::{
    self, DEFAULT_LIMITS, DEFAULT_ROLES, LIMITS, NEW_SUMMON, NOT_ARRIVED, PROMPTS, ProjectFiles,
    ROLES, RULES,
};
use maykr_daemon::{CONFIG_ENV, FilesError, Home, STATE_ENV};
use maykr_engine::{
    DEFAULT_HOLD_DEADLINE, DEFAULT_MAX_HOPS, DEFAULT_NEW_SUMMON, DEFAULT_NOT_ARRIVED,
    DEFAULT_SILENT_AFTER,
};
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

/// What a daemon reads there. No role of these tests names a harness, so it
/// needs an adapter for none.
fn load(home: &Home) -> Result<ProjectFiles, FilesError> {
    files::load(home, &project(), &[])
}

const LIMITS_TEXT: &str = "cap = 3\nreceipt_deadline = 60\nlease = 3600\nmax_starts = 3\n";

/// A Project with limits and the three roles of the first cut.
fn configured(scratch: &Scratch) -> Home {
    let home = home(scratch);
    let dir = home.project_config(&project());
    write(&dir.join(LIMITS), LIMITS_TEXT);
    let roles = dir.join(ROLES);
    write(
        &roles.join("pm.toml"),
        "arena = \"ganymede\"\nscope = \"project\"\n",
    );
    write(
        &roles.join("uac.toml"),
        "arena = \"ganymede\"\nscope = \"project\"\n",
    );
    write(
        &roles.join("sentinel.toml"),
        "arena = \"triton\"\nscope = \"bead\"\nclaims = true\n",
    );
    home
}

#[test]
fn limits_and_roles_come_from_the_configuration_tree() {
    let scratch = Scratch::new("files");
    let home = configured(&scratch);
    let loaded = load(&home).unwrap();
    let config = loaded.config;
    assert_eq!(config.project, project());
    assert_eq!(config.cap, 3);
    assert_eq!(config.receipt_deadline, Duration::from_secs(60));
    assert_eq!(config.lease, Duration::from_secs(3600));
    assert_eq!(config.max_starts, 3);
    assert_eq!(config.max_hops, DEFAULT_MAX_HOPS);
    assert_eq!(config.hold_deadline, DEFAULT_HOLD_DEADLINE);
    assert_eq!(config.silent_after, DEFAULT_SILENT_AFTER);
    let names: Vec<&str> = config.roles.keys().map(|role| role.as_str()).collect();
    assert_eq!(names, ["pm", "sentinel", "uac"]);
    let sentinel = &config.roles[&"sentinel".parse().unwrap()];
    assert_eq!(sentinel.arena.as_str(), "triton");
    assert_eq!((sentinel.scope, sentinel.claims), (SeatScope::Bead, true));
    let uac = &config.roles[&"uac".parse().unwrap()];
    assert_eq!((uac.scope, uac.claims), (SeatScope::Project, false));
    // Without a rule file of its own a Project runs the default set.
    assert_eq!(loaded.rules, RuleSet::default_set());
}

#[test]
fn the_optional_bounds_are_read_when_they_are_there() {
    let scratch = Scratch::new("files");
    let home = configured(&scratch);
    let limits = home.project_config(&project()).join(LIMITS);
    write(
        &limits,
        &format!("{LIMITS_TEXT}max_hops = 2\nhold_deadline = 30\nsilent_after = 0\n"),
    );
    let config = load(&home).unwrap().config;
    assert_eq!(config.max_hops, 2);
    assert_eq!(config.hold_deadline, Duration::from_secs(30));
    assert_eq!(config.silent_after, Duration::ZERO, "0 turns the watch off");
}

#[test]
fn the_shipped_limits_watch_for_silent_sessions() {
    let scratch = Scratch::new("files");
    let home = configured(&scratch);
    let limits = home.project_config(&project()).join(LIMITS);
    write(&limits, DEFAULT_LIMITS);
    let config = load(&home).unwrap().config;
    assert_eq!(config.silent_after, Duration::from_secs(120));
}

#[test]
fn the_rule_file_of_the_project_is_the_one_in_the_configuration_tree() {
    let scratch = Scratch::new("files");
    let home = configured(&scratch);
    let own = DEFAULT_RULES.replace("coordinator = \"uac\"", "coordinator = \"pm\"");
    assert_ne!(own, DEFAULT_RULES, "the default set names its coordinator");
    write(&home.project_config(&project()).join(RULES), &own);
    let loaded = load(&home).unwrap();
    assert_eq!(loaded.rules.coordinator().as_str(), "pm");
}

#[test]
fn a_rule_file_anywhere_else_is_never_read() {
    // The checkout of the Project, where an agent's branch could reach,
    // and the state tree, which the daemon writes: a rule file there
    // changes nothing, and neither does a role or a limit.
    let scratch = Scratch::new("files");
    let home = configured(&scratch);
    let planted = "coordinator = \"pm\"\n";
    let checkout = scratch.path().join("checkout");
    for dir in [
        checkout.clone(),
        checkout.join(".maykr"),
        checkout.join(".maykr"),
        home.project_state(&project()),
        home.state().to_owned(),
        home.config().to_owned(),
    ] {
        write(&dir.join(RULES), planted);
        write(
            &dir.join(LIMITS),
            "cap = 99\nreceipt_deadline = 1\nlease = 1\nmax_starts = 99\n",
        );
        write(
            &dir.join(ROLES).join("root.toml"),
            "arena = \"ganymede\"\nscope = \"project\"\n",
        );
    }
    let loaded = load(&home).unwrap();
    assert_eq!(loaded.rules, RuleSet::default_set());
    assert_eq!(loaded.config.cap, 3);
    assert_eq!(loaded.config.roles.len(), 3);
}

#[test]
fn a_project_without_a_directory_or_without_limits_is_refused() {
    let scratch = Scratch::new("files");
    let home = home(&scratch);
    let none = load(&home);
    assert!(
        matches!(none, Err(FilesError::NoProject { .. })),
        "{none:?}"
    );
    fs::create_dir_all(home.project_config(&project())).unwrap();
    let no_limits = load(&home);
    assert!(
        matches!(&no_limits, Err(FilesError::Unreadable { path, .. }) if path.ends_with(LIMITS)),
        "{no_limits:?}"
    );
}

#[test]
fn a_file_with_a_problem_refuses_the_whole_configuration_and_names_the_file() {
    let cases: [(&str, &str, &str); 7] = [
        (LIMITS, "cap = \"many\"\n", LIMITS),
        (LIMITS, "cap = 3\n", LIMITS),
        (
            LIMITS,
            "cap = 3\nreceipt_deadline = 60\nlease = 3600\nmax_starts = 3\nbudget = 1\n",
            LIMITS,
        ),
        (RULES, "this is not a rule file", RULES),
        (
            "roles/sentinel.toml",
            "arena = \"triton\"\nscope = \"everywhere\"\n",
            "sentinel.toml",
        ),
        (
            "roles/sentinel.toml",
            "arena = \"triton\"\nscope = \"bead\"\nkeycards = 1\n",
            "sentinel.toml",
        ),
        (
            "roles/Not A Role.toml",
            "arena = \"triton\"\nscope = \"bead\"\n",
            "Not A Role.toml",
        ),
    ];
    for (file, text, named) in cases {
        let scratch = Scratch::new("files");
        let home = configured(&scratch);
        write(&home.project_config(&project()).join(file), text);
        let refused = load(&home);
        assert!(
            matches!(&refused, Err(FilesError::Invalid { path, .. }) if path.ends_with(named)),
            "{file}: {refused:?}"
        );
    }
    // A role with one seat for the Project has no bead to claim.
    let scratch = Scratch::new("files");
    let home = configured(&scratch);
    let role = home.project_config(&project()).join("roles/uac.toml");
    write(
        &role,
        "arena = \"ganymede\"\nscope = \"project\"\nclaims = true\n",
    );
    let refused = load(&home);
    assert!(
        matches!(refused, Err(FilesError::Invalid { .. })),
        "{refused:?}"
    );
}

#[test]
fn the_projects_are_the_directories_of_the_configuration_tree() {
    let scratch = Scratch::new("files");
    let home = home(&scratch);
    assert_eq!(files::projects(&home), Ok(Vec::new()));
    let home = configured(&scratch);
    let projects = home.projects_config();
    fs::create_dir_all(projects.join("alpha")).unwrap();
    fs::create_dir_all(projects.join("Not A Key")).unwrap();
    write(&projects.join("notes.txt"), "not a project");
    let found = files::projects(&home).unwrap();
    let names: Vec<&str> = found.iter().map(ProjectKey::as_str).collect();
    assert_eq!(names, ["alpha", "maykr"]);
}

#[test]
fn nothing_is_written_by_reading() {
    let scratch = Scratch::new("files");
    let home = configured(&scratch);
    load(&home).unwrap();
    files::projects(&home).unwrap();
    assert!(
        !home.state().exists(),
        "reading the configuration made the state tree"
    );
    assert!(!home.project_config(&project()).join(RULES).exists());
}

#[test]
fn the_prompt_for_what_did_not_arrive_is_that_of_the_project_else_of_all_else_the_shipped_one() {
    let scratch = Scratch::new("files");
    let home = configured(&scratch);
    let said = |home: &Home| load(home).unwrap().config.not_arrived;
    assert_eq!(said(&home), DEFAULT_NOT_ARRIVED.trim());

    let of_all = home.config().join(PROMPTS).join(NOT_ARRIVED);
    write(&of_all, "For all: {what}\n");
    assert_eq!(said(&home), "For all: {what}");

    let own = home.project_config(&project()).join(PROMPTS);
    write(&own.join(NOT_ARRIVED), "Here: {what}\n");
    assert_eq!(said(&home), "Here: {what}");
}

#[test]
fn a_prompt_that_does_not_say_what_did_not_arrive_is_refused() {
    let scratch = Scratch::new("files");
    let home = configured(&scratch);
    let own = home.project_config(&project()).join(PROMPTS);
    for text in ["", "Report again.\n"] {
        write(&own.join(NOT_ARRIVED), text);
        match load(&home) {
            Err(FilesError::Invalid { path, reason }) => {
                assert!(path.ends_with("prompts/not-arrived.md"), "{path:?}");
                assert!(reason.contains("{what}"), "{reason}");
            }
            other => panic!("{text:?} is no such prompt: {other:?}"),
        }
    }
}

#[test]
fn the_line_for_a_new_summon_is_that_of_the_project_else_of_all_else_the_shipped_one() {
    let scratch = Scratch::new("files");
    let home = configured(&scratch);
    let said = |home: &Home| load(home).unwrap().config.new_summon;
    assert_eq!(said(&home), DEFAULT_NEW_SUMMON.trim());

    let of_all = home.config().join(PROMPTS).join(NEW_SUMMON);
    write(&of_all, "For all: {command}\n");
    assert_eq!(said(&home), "For all: {command}");

    let own = home.project_config(&project()).join(PROMPTS);
    write(&own.join(NEW_SUMMON), "Here: {command}\n");
    assert_eq!(said(&home), "Here: {command}");
}

#[test]
fn a_line_for_a_new_summon_without_the_command_or_with_a_second_line_is_refused() {
    let scratch = Scratch::new("files");
    let home = configured(&scratch);
    let own = home.project_config(&project()).join(PROMPTS);
    for (text, why) in [
        ("", "{command}"),
        ("Fetch your brief.\n", "{command}"),
        ("Run this:\n{command}\n", "one line"),
    ] {
        write(&own.join(NEW_SUMMON), text);
        match load(&home) {
            Err(FilesError::Invalid { path, reason }) => {
                assert!(path.ends_with("prompts/new-summon.md"), "{path:?}");
                assert!(reason.contains(why), "{reason}");
            }
            other => panic!("{text:?} is no such line: {other:?}"),
        }
    }
}

#[test]
fn the_shipped_sentinel_is_told_to_push_before_it_reports() {
    let mut roles = DEFAULT_ROLES.iter();
    let (_, text) = roles.find(|(name, _)| *name == "sentinel").unwrap();
    let done = text.lines().position(|line| line.starts_with("- Done:"));
    let lines: Vec<&str> = text.lines().skip(done.unwrap()).take(2).collect();
    let said = lines.join(" ");
    let push = said.find("push your branch").unwrap();
    let report = said.find("maykr report done --head <commit>").unwrap();
    assert!(push < report, "{said}");
}
