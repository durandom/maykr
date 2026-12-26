//! What the files of the configuration say about the guard, and what counts
//! where they say nothing.

mod scratch;

use std::path::Path;

use maykr_core::GuardRules;
use maykr_daemon::guard_rules::{GUARD_RULES, load};
use maykr_daemon::{FilesError, Home};
use scratch::Scratch;

fn home(scratch: &Scratch) -> Home {
    let path = |name: &str| Some(scratch.path().join(name).display().to_string());
    Home::from_env(|name| match name {
        "MAYKR_CONFIG_DIR" => path("config"),
        "MAYKR_STATE_DIR" => path("state"),
        _ => None,
    })
    .unwrap()
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn rules(text: &str) -> GuardRules {
    GuardRules::parse(text).unwrap()
}

fn shipped() -> GuardRules {
    rules("packs = [\"shipped\"]\nclean = [\"target\"]\n[rules]\n\"git:x\" = \"stop\"\n")
}

#[test]
fn without_a_file_the_shipped_rules_count() {
    let scratch = Scratch::new("guard-rules");
    let home = home(&scratch);
    let widget = "widget".parse().unwrap();
    assert_eq!(load(&home, None, shipped()), Ok(shipped()));
    assert_eq!(load(&home, Some(&widget), shipped()), Ok(shipped()));

    // A file for all counts in their place, an empty one too.
    let own = "packs = [\"own\"]\n";
    for text in [own, ""] {
        write(&home.config().join(GUARD_RULES), text);
        assert_eq!(load(&home, None, shipped()), Ok(rules(text)));
        assert_eq!(load(&home, Some(&widget), shipped()), Ok(rules(text)));
    }
}

#[test]
fn the_word_of_the_project_wins() {
    let scratch = Scratch::new("guard-rules");
    let home = home(&scratch);
    let widget = "widget".parse().unwrap();
    let own = "packs = [\"more\"]\nclean = [\"dist\"]\n[rules]\n\"git:x\" = \"let\"\n\"git:y\" = \"stop\"\n";
    write(&home.project_config(&widget).join(GUARD_RULES), own);

    let expected = rules(
        "packs = [\"more\", \"shipped\"]\nclean = [\"dist\", \"target\"]\n\
         [rules]\n\"git:x\" = \"let\"\n\"git:y\" = \"stop\"\n",
    );
    assert_eq!(load(&home, Some(&widget), shipped()), Ok(expected));
    // It is the word of that Project alone.
    let gadget = "gadget".parse().unwrap();
    assert_eq!(load(&home, Some(&gadget), shipped()), Ok(shipped()));
    assert_eq!(load(&home, None, shipped()), Ok(shipped()));
}

#[test]
fn a_file_that_cannot_be_read_is_an_error_and_not_the_shipped_rules() {
    let scratch = Scratch::new("guard-rules");
    let home = home(&scratch);
    let widget = "widget".parse().unwrap();
    let (all, own) = (
        home.config().join(GUARD_RULES),
        home.project_config(&widget).join(GUARD_RULES),
    );
    for path in [&own, &all] {
        write(path, "allow = [\"rm -rf src\"]\n");
        let refused = load(&home, Some(&widget), shipped()).unwrap_err();
        let FilesError::Invalid { path: named, .. } = &refused else {
            panic!("{refused:?}");
        };
        assert_eq!(named, path);
        std::fs::remove_file(path).unwrap();
    }
    // A link that leads nowhere is no missing file: something is declared,
    // and nobody can say what it stops.
    for path in [&own, &all] {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(scratch.path().join("gone.toml"), path).unwrap();
        let refused = load(&home, Some(&widget), shipped()).unwrap_err();
        assert!(refused.to_string().contains("leads nowhere"), "{refused}");
        std::fs::remove_file(path).unwrap();
    }
    // Something is there, and it is no file.
    std::fs::create_dir_all(&all).unwrap();
    let refused = load(&home, None, shipped()).unwrap_err();
    assert!(
        matches!(refused, FilesError::Unreadable { .. }),
        "{refused:?}"
    );
}
