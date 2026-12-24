//! The daemon's home: where it is, that tests can put it elsewhere, and
//! that it never is a home of vega 1.0.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use maykr_core::ProjectKey;
use maykr_daemon::{CONFIG_ENV, Home, HomeError, STATE_ENV};

fn env<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
    let vars: BTreeMap<&str, &str> = vars.iter().copied().collect();
    move |name| vars.get(name).map(|value| (*value).to_owned())
}

fn project() -> ProjectKey {
    "maykr".parse().expect("a project key")
}

#[test]
fn the_home_is_two_trees_below_the_home_directory() {
    let home = Home::from_env(env(&[("HOME", "/home/slayer")])).unwrap();
    assert_eq!(home.config(), Path::new("/home/slayer/.config/maykr"));
    assert_eq!(home.state(), Path::new("/home/slayer/.local/state/maykr"));
}

#[test]
fn each_project_has_a_directory_in_both_trees() {
    let home = Home::from_env(env(&[("HOME", "/home/slayer")])).unwrap();
    assert_eq!(
        home.project_config(&project()),
        Path::new("/home/slayer/.config/maykr/projects/maykr")
    );
    assert_eq!(
        home.project_state(&project()),
        Path::new("/home/slayer/.local/state/maykr/projects/maykr")
    );
    assert_eq!(
        home.socket(),
        Path::new("/home/slayer/.local/state/maykr/maykrd.sock")
    );
}

#[test]
fn the_environment_puts_each_tree_elsewhere() {
    let vars = [
        ("HOME", "/home/slayer"),
        (CONFIG_ENV, "/tmp/t1/config"),
        (STATE_ENV, "/tmp/t1/state"),
    ];
    let home = Home::from_env(env(&vars)).unwrap();
    assert_eq!(home.config(), Path::new("/tmp/t1/config"));
    assert_eq!(home.state(), Path::new("/tmp/t1/state"));
    // One alone, and without any home directory at all.
    let home = Home::from_env(env(&[
        ("HOME", "/home/slayer"),
        (STATE_ENV, "/tmp/t1/state"),
    ]));
    assert_eq!(
        home.unwrap().config(),
        Path::new("/home/slayer/.config/maykr")
    );
    let vars = [(CONFIG_ENV, "/tmp/t1/config"), (STATE_ENV, "/tmp/t1/state")];
    assert!(Home::from_env(env(&vars)).is_ok());
    // An empty variable is no variable.
    let home = Home::from_env(env(&[("HOME", "/home/slayer"), (CONFIG_ENV, "")]));
    assert_eq!(
        home.unwrap().config(),
        Path::new("/home/slayer/.config/maykr")
    );
}

#[test]
fn without_a_home_directory_and_without_an_override_there_is_no_home() {
    assert_eq!(
        Home::from_env(env(&[])),
        Err(HomeError::NoHome { var: CONFIG_ENV })
    );
    assert_eq!(
        Home::from_env(env(&[(CONFIG_ENV, "/tmp/t1/config")])),
        Err(HomeError::NoHome { var: STATE_ENV })
    );
    assert!(Home::from_env(env(&[("HOME", "")])).is_err());
}

#[test]
fn a_relative_path_is_refused() {
    let vars = [("HOME", "/home/slayer"), (CONFIG_ENV, "config")];
    let relative = HomeError::Relative {
        var: CONFIG_ENV,
        path: PathBuf::from("config"),
    };
    assert_eq!(Home::from_env(env(&vars)), Err(relative));
}

#[test]
fn the_home_is_never_a_home_of_vega_1() {
    // The defaults are not.
    let home = Home::from_env(env(&[("HOME", "/home/slayer")])).unwrap();
    let old = [
        "/home/slayer/.config/vega",
        "/home/slayer/.local/state/vega",
        "/home/slayer/.local/share/vega",
    ];
    for old in old {
        for tree in [home.config(), home.state()] {
            assert!(!tree.starts_with(old), "{tree:?} lies in {old}");
        }
        // And no override leads into one, or below one.
        for path in [old.to_owned(), format!("{old}/v2"), format!("{old}/")] {
            for var in [CONFIG_ENV, STATE_ENV] {
                let vars = [("HOME", "/home/slayer"), (var, path.as_str())];
                let refused = Home::from_env(env(&vars));
                assert!(
                    matches!(refused, Err(HomeError::OldHome { .. })),
                    "{var}={path}: {refused:?}"
                );
            }
        }
    }
    // A sibling whose name merely starts alike is fine.
    let vars = [
        ("HOME", "/home/slayer"),
        (CONFIG_ENV, "/home/slayer/.config/vega-next"),
    ];
    assert!(Home::from_env(env(&vars)).is_ok());
}
