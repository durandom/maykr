//! What a role file says: what the role needs of an Arena, the prompt,
//! the harness, what the role may do. And the three role files maykr ships.

mod scratch;

use std::path::Path;

use maykr_core::harness::May;
use maykr_core::rule::SeatScope;
use maykr_core::{ProjectKey, Tier, protocol, tier};
use maykr_daemon::arenas::ARENAS;
use maykr_daemon::files::{self, DEFAULT_ROLES, FilesError, Yolo};
use maykr_daemon::launch::{HOUSE, OPENED, told};
use maykr_daemon::{CONFIG_ENV, Home, STATE_ENV, profiles};
use maykr_engine::ModelChoice;
use scratch::Scratch;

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
    "maykr".parse().expect("a project key")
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

/// The two Arenas of the first install, the daemon's own first.
const TWO_ARENAS: &str = r#"
[[arena]]
name = "ganymede"
capabilities = ["daemon"]

[[arena]]
name = "triton"
capabilities = ["build"]
"#;

#[test]
fn a_role_file_says_what_the_role_is_told_what_runs_it_and_what_it_may_do() {
    let scratch = Scratch::new("roles");
    let file = r#"
arena = "triton"
scope = "bead"
claims = true
needs = ["build", "gpu"]
may = ["read", "shell"]
asks = true
prompt = """
You are the test's role.
Do one thing.
"""

[harness]
name = "some-agent"
model = "large"
"#;
    let home = with_roles(&scratch, &[("sentinel", file)]);

    let files = files::load(&home, &project()).unwrap();

    let name = "sentinel".parse().unwrap();
    let engine = &files.config.roles[&name];
    assert_eq!((engine.scope, engine.claims), (SeatScope::Bead, true));
    assert_eq!(engine.model, ModelChoice::Named("large".to_owned()));
    let setup = &files.setups[&name];
    assert_eq!(setup.prompt, "You are the test's role.\nDo one thing.\n");
    assert_eq!(setup.needs, ["build", "gpu"]);
    assert_eq!(setup.may, [May::Read, May::Shell]);
    assert!(setup.asks);
    assert_eq!(setup.harness, "some-agent");
}

#[test]
fn a_role_may_nothing_and_asks_nobody_unless_the_file_says_so() {
    let scratch = Scratch::new("roles");
    let file = "arena = \"ganymede\"\nscope = \"project\"\nprompt = \"Coordinate.\"\n\n\
                [harness]\nname = \"some-agent\"\n";
    let home = with_roles(&scratch, &[("uac", file)]);

    let files = files::load(&home, &project()).unwrap();

    let uac = "uac".parse().unwrap();
    let setup = &files.setups[&uac];
    assert!(!setup.asks);
    assert_eq!((setup.may.len(), setup.needs.len()), (0, 0));
    assert_eq!(files.config.roles[&uac].model, ModelChoice::Harness);
}

/// A role file that says how its role is run, with one more line.
fn with_line(more: &str) -> String {
    format!(
        "arena = \"ganymede\"\nscope = \"project\"\n{more}prompt = \"Coordinate.\"\n\n\
         [harness]\nname = \"some-agent\"\n"
    )
}

#[test]
fn a_role_file_says_which_sessions_run_in_yolo_and_none_do_without_the_line() {
    let yolo = |more: &str| {
        let scratch = Scratch::new("roles");
        let home = with_roles(&scratch, &[("uac", &with_line(more))]);
        let files = files::load(&home, &project()).unwrap();
        files.setups[&"uac".parse().unwrap()].yolo
    };

    assert_eq!(yolo(""), Yolo::Never);
    assert_eq!(yolo("yolo = \"never\"\n"), Yolo::Never);
    // Only a session the Slayer opens: the launcher holds that.
    assert_eq!(yolo("yolo = \"opened\"\n"), Yolo::Opened);
}

#[test]
fn a_role_file_with_another_word_for_yolo_is_refused() {
    // No word makes a session the daemon starts by itself run so.
    for word in ["\"always\"", "\"yes\"", "\"Opened\"", "\"\"", "true", "1"] {
        let scratch = Scratch::new("roles");
        let file = with_line(&format!("yolo = {word}\n"));
        let home = with_roles(&scratch, &[("uac", &file)]);

        let refused = files::load(&home, &project()).unwrap_err();

        let FilesError::Invalid { path, reason } = &refused else {
            panic!("{word}: {refused:?}");
        };
        assert!(path.ends_with("roles/uac.toml"), "{path:?}");
        // It names the two words there are.
        assert!(reason.contains("\"never\""), "{word}: {reason}");
        assert!(reason.contains("\"opened\""), "{word}: {reason}");
    }
    // A role nothing says how to run is read all the same.
    let scratch = Scratch::new("roles");
    let bare = "arena = \"ganymede\"\nscope = \"project\"\nyolo = \"always\"\n";
    let home = with_roles(&scratch, &[("uac", bare)]);
    assert!(files::load(&home, &project()).is_err());
}

#[test]
fn of_the_shipped_roles_only_the_uac_has_yolo_and_only_when_the_slayer_opens_it() {
    let scratch = Scratch::new("roles");
    let home = with_roles(&scratch, DEFAULT_ROLES);
    write(&home.config().join(ARENAS), TWO_ARENAS);

    let files = files::load(&home, &project()).unwrap();

    let yolo = |name: &str| files.setups[&name.parse().unwrap()].yolo;
    assert_eq!(yolo("uac"), Yolo::Opened);
    assert_eq!((yolo("pm"), yolo("sentinel")), (Yolo::Never, Yolo::Never));
    // The PM and the Sentinel have no line for it at all.
    for (name, text) in DEFAULT_ROLES {
        assert_eq!(text.contains("\nyolo"), *name == "uac", "{name}");
    }
    // In yolo the UAC has a tool for everything: its file says no longer
    // that it has none, and still that it never changes a file.
    let prompt = &files.setups[&"uac".parse().unwrap()].prompt;
    assert!(!prompt.contains("You have no tool for it"), "{prompt}");
    assert!(prompt.contains("Never change files in a repository"));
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
        // A Session is the harness's normal program: there is no mode to
        // choose any more.
        (
            format!("{head}prompt = \"x\"\n{harness}mode = \"cli\"\n"),
            "mode",
        ),
        (
            format!("{head}prompt = \"x\"\n{harness}login = \"me\"\n"),
            "login",
        ),
        (
            format!("{head}prompt = \"x\"\n\n[harness]\nmodel = \"large\"\n"),
            "name",
        ),
        // The name of a harness names files of the configuration tree.
        (
            format!("{head}prompt = \"x\"\n\n[harness]\nname = \"../agent\"\n"),
            "harness",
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

/// The role file of a coordinator whose `[harness]` says this about the
/// model.
fn on(says: &str) -> String {
    format!(
        "arena = \"some-arena\"\nscope = \"project\"\nprompt = \"Coordinate.\"\n\n\
         [harness]\nname = \"some-agent\"\n{says}"
    )
}

const TIERS: &str = "\
[tiers]
flagship = \"large\"
balanced = \"medium\"
budget = \"small\"
";

#[test]
fn a_role_names_a_model_or_a_tier_and_not_both() {
    let uac = "uac".parse().unwrap();
    for (says, model) in [
        ("tier = \"balanced\"\n", ModelChoice::Tier(Tier::Balanced)),
        (
            "model = \"special\"\n",
            ModelChoice::Named("special".to_owned()),
        ),
        ("", ModelChoice::Harness),
    ] {
        let scratch = Scratch::new("roles");
        let home = with_roles(&scratch, &[("uac", &on(says))]);
        write(&profiles::global_file(&home, "some-agent"), TIERS);
        let of_project = home.project_config(&project()).join("harness");
        let cheaper = "[tiers]\nbudget = \"tiny\"\n";
        write(&of_project.join("some-agent.toml"), cheaper);

        let files = files::load(&home, &project()).unwrap();

        let role = &files.config.roles[&uac];
        assert_eq!(role.model, model);
        // The table is there whatever the role says: a label may ask for a
        // tier. The narrower layer wins.
        let models = role.tiers.as_ref().expect("a table");
        assert_eq!(models.of(Tier::Flagship), "large");
        assert_eq!(models.of(Tier::Budget), "tiny");
    }

    for (says, said) in [
        (
            "model = \"special\"\ntier = \"balanced\"\n",
            "a model and a tier",
        ),
        ("tier = \"huge\"\n", "\"huge\" is not a tier"),
    ] {
        let scratch = Scratch::new("roles");
        let home = with_roles(&scratch, &[("uac", &on(says))]);
        write(&profiles::global_file(&home, "some-agent"), TIERS);
        let refused = files::load(&home, &project()).unwrap_err();
        let FilesError::Invalid { path, reason } = &refused else {
            panic!("{says}: {refused:?}");
        };
        assert!(path.ends_with("roles/uac.toml"), "{path:?}");
        assert!(reason.contains(said), "{says}: {reason}");
    }
}

#[test]
fn a_tier_without_a_model_refuses_the_configuration_and_prints_the_table_to_add() {
    let scratch = Scratch::new("roles");
    let home = with_roles(&scratch, &[("uac", &on("tier = \"balanced\"\n"))]);
    let file = profiles::global_file(&home, "some-agent");

    let refused = files::load(&home, &project()).unwrap_err();

    let FilesError::Invalid { path, reason } = &refused else {
        panic!("{refused:?}");
    };
    assert!(path.ends_with("roles/uac.toml"), "{path:?}");
    // Where it belongs, and who writes that file when it is not there.
    assert!(reason.contains(file.to_str().unwrap()), "{reason}");
    assert!(reason.contains("`maykrd init`"), "{reason}");
    // What it prints is all that was missing, but for the names.
    let table = &reason[reason.find("[tiers]").expect("a table")..];
    assert_eq!(table.matches("\"<model>\"").count(), 3, "{table}");
    write(&file, &table.replace("<model>", "medium"));
    let files = files::load(&home, &project()).unwrap();
    let role = &files.config.roles[&"uac".parse().unwrap()];
    assert_eq!(role.model, ModelChoice::Tier(Tier::Balanced));
}

#[test]
fn a_table_that_leaves_a_tier_out_is_refused_whatever_the_role_says() {
    for says in ["tier = \"balanced\"\n", "model = \"special\"\n", ""] {
        let scratch = Scratch::new("roles");
        let home = with_roles(&scratch, &[("uac", &on(says))]);
        let part = TIERS.replace("budget = \"small\"\n", "");
        write(&profiles::global_file(&home, "some-agent"), &part);

        let refused = files::load(&home, &project()).unwrap_err().to_string();

        // The line to add, and none that is there.
        assert!(refused.contains("budget = \"<model>\""), "{refused}");
        assert!(!refused.contains("balanced = "), "{refused}");
    }
}

#[test]
fn a_harness_without_a_table_is_fine_for_a_role_that_names_no_tier() {
    let scratch = Scratch::new("roles");
    let home = with_roles(&scratch, &[("uac", &on("model = \"special\"\n"))]);

    let files = files::load(&home, &project()).unwrap();

    assert_eq!(files.config.roles[&"uac".parse().unwrap()].tiers, None);
}

#[test]
fn a_role_runs_in_the_first_arena_that_has_everything_it_needs() {
    let scratch = Scratch::new("roles");
    let role = |needs: &str| format!("scope = \"project\"\nneeds = {needs}\n");
    let home = with_roles(
        &scratch,
        &[
            ("uac", &role("[]")),
            ("sentinel", &role("[\"build\"]")),
            ("pm", &role("[\"daemon\"]")),
        ],
    );
    write(&home.config().join(ARENAS), TWO_ARENAS);

    let files = files::load(&home, &project()).unwrap();

    let arena = |role: &str| files.config.roles[&role.parse().unwrap()].arena.to_string();
    // Nothing needed: the first Arena declared.
    assert_eq!(arena("uac"), "ganymede");
    assert_eq!(arena("sentinel"), "triton");
    assert_eq!(arena("pm"), "ganymede");
}

#[test]
fn a_role_no_arena_has_everything_for_refuses_the_configuration() {
    let scratch = Scratch::new("roles");
    let role = "scope = \"bead\"\nneeds = [\"build\", \"gpu\"]\n";
    let home = with_roles(&scratch, &[("sentinel", role)]);
    write(&home.config().join(ARENAS), TWO_ARENAS);

    let refused = files::load(&home, &project()).unwrap_err();

    let FilesError::Invalid { path, reason } = &refused else {
        panic!("{refused:?}");
    };
    assert!(path.ends_with("roles/sentinel.toml"), "{path:?}");
    // It says what is missing where, so the Slayer can declare it.
    assert!(reason.contains("gpu"), "{reason}");
    assert!(reason.contains("triton"), "{reason}");
}

#[test]
fn a_role_may_pin_its_arena_which_must_be_declared_and_have_what_it_needs() {
    let role =
        |arena: &str| format!("arena = \"{arena}\"\nscope = \"bead\"\nneeds = [\"build\"]\n");
    // The pin wins over the order of the Arenas.
    let both = "[[arena]]\nname = \"ganymede\"\ncapabilities = [\"build\"]\n\n\
                [[arena]]\nname = \"triton\"\ncapabilities = [\"build\"]\n";
    let scratch = Scratch::new("roles");
    let home = with_roles(&scratch, &[("sentinel", &role("triton"))]);
    write(&home.config().join(ARENAS), both);
    let files = files::load(&home, &project()).unwrap();
    let pinned = &files.config.roles[&"sentinel".parse().unwrap()].arena;
    assert_eq!(pinned.to_string(), "triton");

    for (arena, said) in [("proteus", "not declared"), ("ganymede", "build")] {
        let scratch = Scratch::new("roles");
        let home = with_roles(&scratch, &[("sentinel", &role(arena))]);
        write(&home.config().join(ARENAS), TWO_ARENAS);
        let refused = files::load(&home, &project()).unwrap_err();
        assert!(refused.to_string().contains(said), "{arena}: {refused}");
    }
}

#[test]
fn without_declared_arenas_a_role_must_name_its_arena() {
    let scratch = Scratch::new("roles");
    let home = with_roles(&scratch, &[("uac", "scope = \"project\"\n")]);

    let refused = files::load(&home, &project()).unwrap_err();

    assert!(refused.to_string().contains(ARENAS), "{refused}");
}

/// The shipped roles, loaded. Their harness has a model for every tier.
fn shipped() -> files::ProjectFiles {
    let scratch = Scratch::new("roles");
    let home = with_roles(&scratch, DEFAULT_ROLES);
    write(&home.config().join(ARENAS), TWO_ARENAS);
    for (role, text) in DEFAULT_ROLES {
        let file: toml::Table = text.parse().unwrap_or_else(|e| panic!("{role}: {e}"));
        let harness = file["harness"]["name"].as_str().expect("a name");
        write(&profiles::global_file(&home, harness), TIERS);
    }
    files::load(&home, &project()).unwrap()
}

#[test]
fn every_shipped_role_names_a_tier() {
    let files = shipped();

    let on = |name: &str| files.config.roles[&name.parse().unwrap()].model.clone();
    assert_eq!(on("pm"), ModelChoice::Tier(Tier::Flagship));
    assert_eq!(on("uac"), ModelChoice::Tier(Tier::Flagship));
    assert_eq!(on("sentinel"), ModelChoice::Tier(Tier::Balanced));
}

#[test]
fn the_uac_is_told_of_the_tier_labels_and_every_one_it_is_told_of_counts() {
    let (_, uac) = DEFAULT_ROLES
        .iter()
        .find(|(name, _)| *name == "uac")
        .expect("the UAC's file");
    // What a role is told to put on a bead is what the daemon reads there.
    let words = uac.split('`').flat_map(str::split_whitespace);
    let labels = words.filter(|word| word.starts_with(protocol::TIER));
    let named: Vec<Tier> = labels
        .map(|label| tier::of_label(label).expect("a tier").expect("a label"))
        .collect();
    assert_eq!(named, [Tier::Flagship, Tier::Budget]);
}

#[test]
fn maykr_ships_a_role_file_for_pm_uac_and_sentinel_that_the_daemon_loads() {
    let names: Vec<&str> = DEFAULT_ROLES.iter().map(|(name, _)| *name).collect();
    assert_eq!(names, ["pm", "sentinel", "uac"]);

    let files = shipped();

    assert_eq!(files.setups.len(), 3);
    for (name, setup) in &files.setups {
        let prompt = &setup.prompt;
        // Short, and written for a reader who knows nothing else: how the
        // work comes, how it goes back, and what is never done.
        assert!(prompt.lines().count() <= 40, "{name}: too long to be read");
        assert!(prompt.lines().all(|line| line.len() <= 100), "{name}");
        for must in [
            "`maykr brief`",
            "maykr report",
            "Report once",
            "Never",
            "counts as crashed",
            "a hint or a refusal",
        ] {
            assert!(prompt.contains(must), "{name} does not say {must:?}");
        }
        // No tool call is refused before the brief any more: nothing asks
        // before a tool call.
        for gone in ["tool call", "is refused", "Until you have fetched"] {
            assert!(!prompt.contains(gone), "{name} still says {gone:?}");
        }
        // Nobody sits at the window as a rule: what a shipped role may
        // not do is denied, not asked.
        assert!(!setup.asks, "{name}");
        assert!(!setup.harness.is_empty(), "{name}");
    }
    let role = |name: &str| name.parse().unwrap();
    // No shipped role names its Arena: what it needs decides.
    assert!(
        DEFAULT_ROLES
            .iter()
            .all(|(_, text)| !text.contains("\narena ="))
    );
    assert_eq!(files.setups[&role("sentinel")].needs, ["build"]);
    assert_eq!(
        files.config.roles[&role("sentinel")].arena.to_string(),
        "triton"
    );
    assert_eq!(
        files.config.roles[&role("uac")].arena.to_string(),
        "ganymede"
    );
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
fn a_role_is_told_what_every_session_is_told_and_then_what_its_file_says() {
    let scratch = Scratch::new("roles");
    let home = with_roles(&scratch, DEFAULT_ROLES);
    write(&home.config().join(ARENAS), TWO_ARENAS);
    let files = files::load(&home, &project()).unwrap();
    let uac = &files.setups[files.rules.coordinator()];

    let text = told(uac);

    assert_eq!(text, format!("{HOUSE}\n{}", uac.prompt));
    assert!(
        text.contains("You are the UAC of a maykr Project"),
        "{text}"
    );
}

#[test]
fn the_coordinating_role_is_told_where_it_sees_what_stands_still() {
    let uac = DEFAULT_ROLES.iter().find(|(name, _)| *name == "uac");
    let (_, uac) = uac.expect("the role file of the coordinating role");
    assert!(uac.contains("Look at `maykr waits` on every wake"));
}

#[test]
fn every_session_is_told_of_hints_on_stderr_and_that_the_chat_is_no_channel() {
    for must in [
        "never through this chat",
        "stderr",
        "`maykr:`",
        "Do what the hint says",
        "If a person types to you here",
    ] {
        assert!(HOUSE.contains(must), "the house text does not say {must:?}");
    }
    assert!(HOUSE.lines().all(|line| line.len() <= 100));
    assert!(!HOUSE.contains("tool call"), "{HOUSE}");
}

#[test]
fn every_command_a_shipped_prompt_names_is_one_the_cli_has() {
    // The words after `maykr` in the prompts. A prompt that names a command
    // nobody has sends its reader into a wall.
    let known = [
        "brief", "show", "report", "ask", "post", "notify", "briefing", "ready", "list", "create",
        "assign", "land", "update", "comment", "inbox", "seat", "waits", "label",
    ];
    let house = ("the house text", HOUSE);
    let opened = ("the first instruction of an opened session", OPENED);
    for (name, text) in DEFAULT_ROLES.iter().chain([&house, &opened]) {
        for (at, _) in text.match_indices("`maykr ") {
            let rest = &text[at + 7..];
            if rest.starts_with("--help`") {
                continue;
            }
            let word: String = rest.chars().take_while(char::is_ascii_lowercase).collect();
            assert!(known.contains(&word.as_str()), "{name}: `maykr {word}`");
        }
    }
}
