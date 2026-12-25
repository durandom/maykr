//! The declared configuration of a harness in the daemon's tree: one file
//! per layer, and the layers of a role laid over one another.

mod scratch;

use std::path::Path;

use maykr_core::ProjectKey;
use maykr_core::harness_config::{Key, Kind, Profile, Setting, Value};
use maykr_daemon::allowed::Known;
use maykr_daemon::files::{self, FilesError};
use maykr_daemon::profiles;
use maykr_daemon::{CONFIG_ENV, Home, STATE_ENV};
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

fn key(text: &str) -> Key {
    text.parse().expect("a key")
}

fn managed(text: &str) -> Setting {
    Setting::Managed(Value::String(text.to_owned()))
}

#[test]
fn the_three_layers_of_a_role_are_three_files_and_the_narrower_wins() {
    let scratch = Scratch::new("profiles");
    let home = home(&scratch);
    let config = home.config();
    write(
        &config.join("harness/some-agent.toml"),
        "instructions = \"Write English.\"\nsecret = [\"login\"]\n\
         [managed]\nupdates = \"off\"\nlevel = \"global\"\n[fleeting]\ntheme = \"dark\"\n",
    );
    let of_project = home.project_config(&project()).join("harness");
    write(
        &of_project.join("some-agent.toml"),
        "instructions = \"Run the check.\"\n[managed]\nlevel = \"project\"\n",
    );
    write(
        &of_project.join("some-agent/sentinel.toml"),
        "[managed]\nlevel = \"role\"\n",
    );

    let role = "sentinel".parse().unwrap();
    let layers = profiles::layers(&home, &project(), &role, "some-agent").unwrap();
    let all = layers.effective().unwrap();

    assert_eq!(all.get(&key("level")), Some(&managed("role")));
    assert_eq!(all.get(&key("updates")), Some(&managed("off")));
    assert_eq!(
        all.get(&key("theme")).map(Setting::kind),
        Some(Kind::Fleeting)
    );
    assert_eq!(all.get(&key("login")), Some(&Setting::Secret));
    assert_eq!(all.instructions(), "Write English.\n\nRun the check.\n");
    // Another role of the Project has the Project's layer, not this one's.
    let uac = "uac".parse().unwrap();
    let other = profiles::layers(&home, &project(), &uac, "some-agent").unwrap();
    assert_eq!(
        other.effective().unwrap().get(&key("level")),
        Some(&managed("project"))
    );
}

#[test]
fn a_layer_without_a_file_declares_nothing() {
    let scratch = Scratch::new("profiles");
    let home = home(&scratch);
    let role = "sentinel".parse().unwrap();

    let layers = profiles::layers(&home, &project(), &role, "some-agent").unwrap();

    assert_eq!(layers.effective().unwrap(), Profile::default());
}

#[test]
fn a_profile_with_a_problem_refuses_the_configuration_and_names_the_file() {
    let scratch = Scratch::new("profiles");
    let home = home(&scratch);
    let file = home.config().join("harness/some-agent.toml");
    write(&file, "[secret]\nlogin = \"hunter\"\n");
    let role = "sentinel".parse().unwrap();

    let refused = profiles::layers(&home, &project(), &role, "some-agent").unwrap_err();

    let FilesError::Invalid { path, reason } = &refused else {
        panic!("{refused:?}");
    };
    assert_eq!(path, &file);
    assert!(reason.contains("secret"), "{reason}");
    assert!(!refused.to_string().contains("hunter"), "{refused}");
}

#[test]
fn the_role_of_a_project_is_set_up_with_the_layers_of_its_harness() {
    let scratch = Scratch::new("profiles");
    let home = home(&scratch);
    let dir = home.project_config(&project());
    write(
        &dir.join("limits.toml"),
        "cap = 3\nreceipt_deadline = 60\nlease = 3600\nmax_starts = 3\n",
    );
    write(
        &dir.join("roles/uac.toml"),
        "arena = \"ganymede\"\nscope = \"project\"\nprompt = \"Coordinate.\"\n\n\
         [harness]\nname = \"some-agent\"\n",
    );
    write(
        &home.config().join("harness/some-agent.toml"),
        "[managed]\nupdates = \"off\"\n",
    );
    write(
        &dir.join("harness/some-agent/uac.toml"),
        "[managed]\nlevel = \"role\"\n",
    );

    let known = [Known {
        name: "some-agent".to_owned(),
        several: false,
    }];
    let files = files::load(&home, &project(), &known).unwrap();

    let profile = &files.setups[&"uac".parse().unwrap()].profiles["some-agent"];
    assert_eq!(profile.get(&key("updates")), Some(&managed("off")));
    assert_eq!(profile.get(&key("level")), Some(&managed("role")));

    // Layers that cannot lie over one another refuse the configuration.
    write(
        &dir.join("harness/some-agent.toml"),
        "[managed]\n\"updates.channel\" = \"stable\"\n",
    );
    let refused = files::load(&home, &project(), &known).unwrap_err();
    assert!(refused.to_string().contains("updates.channel"), "{refused}");
}
