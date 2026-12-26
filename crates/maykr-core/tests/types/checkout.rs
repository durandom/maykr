use std::path::PathBuf;

use maykr_core::checkout::{Checkout, Layout, NoKey, OldStore, Remote, repository_of};
use maykr_core::{ProjectKey, Repository};

use crate::json_round_trip;

fn remote(name: &str, url: &str) -> Remote {
    Remote {
        name: name.to_owned(),
        url: url.to_owned(),
    }
}

/// A plain clone of the repository `Widget`, with one remote.
fn widget() -> Checkout {
    Checkout {
        top: Some(PathBuf::from("/work/Widget-main")),
        name: Some("Widget-main".to_owned()),
        remotes: vec![remote("origin", "git@forge.example:acme/Widget.git")],
        ..Checkout::default()
    }
}

fn old(prefix: Option<&str>) -> OldStore {
    OldStore {
        dir: PathBuf::from("/work/Widget-main"),
        prefix: prefix.map(str::to_owned),
        beads: None,
    }
}

fn key(text: &str) -> ProjectKey {
    text.parse().expect("a key")
}

#[test]
fn the_key_is_the_name_of_the_repository_in_lowercase() {
    // Not the name of its directory: a worktree's is named after its branch.
    assert_eq!(widget().key(), Ok(key("widget")));
    // Without a remote the directory is all there is.
    let alone = Checkout {
        remotes: Vec::new(),
        ..widget()
    };
    assert_eq!(alone.key(), Ok(key("widget-main")));
}

#[test]
fn the_prefix_of_an_old_store_is_the_key_so_that_old_and_new_ids_look_alike() {
    let with = Checkout {
        old: Some(old(Some("wd"))),
        ..widget()
    };
    assert_eq!(with.key(), Ok(key("wd")));
    // A store that does not say its prefix changes nothing.
    let silent = Checkout {
        old: Some(old(None)),
        ..widget()
    };
    assert_eq!(silent.key(), Ok(key("widget")));
    // A prefix that is no key is not proposed: the name of the repository is.
    let odd = Checkout {
        old: Some(old(Some("Wd_1"))),
        ..widget()
    };
    assert_eq!(odd.key(), Ok(key("widget")));
}

#[test]
fn a_name_that_is_no_key_is_said_and_so_is_no_name() {
    let dotted = Checkout {
        remotes: vec![remote("origin", "git@forge.example:acme/widget.rs.git")],
        ..widget()
    };
    let no = NoKey {
        name: Some("widget.rs".to_owned()),
    };
    assert_eq!(dotted.key(), Err(no));
    assert_eq!(Checkout::default().key(), Err(NoKey { name: None }));
}

#[test]
fn origin_is_proposed_among_several_remotes_and_else_the_first() {
    let several = Checkout {
        remotes: vec![
            remote("fork", "git@forge.example:me/widget.git"),
            remote("origin", "git@forge.example:acme/widget.git"),
        ],
        ..widget()
    };
    assert_eq!(several.remote().map(|r| r.name.as_str()), Some("origin"));
    let none_called_origin = Checkout {
        remotes: vec![
            remote("fork", "git@forge.example:me/gadget.git"),
            remote("upstream", "git@forge.example:acme/widget.git"),
        ],
        ..widget()
    };
    let proposed = none_called_origin.remote().expect("one is proposed");
    assert_eq!(proposed.name, "fork");
    // The key goes with the remote that is proposed.
    assert_eq!(none_called_origin.key(), Ok(key("gadget")));
    assert_eq!(Checkout::default().remote(), None);
}

#[test]
fn the_repository_on_the_forge_is_read_from_every_form_of_an_address() {
    let widget: Repository = "forge.example/acme/widget".parse().unwrap();
    for address in [
        "git@forge.example:acme/widget.git",
        "https://forge.example/acme/widget.git",
        "ssh://git@forge.example:22/acme/widget",
        "https://user@forge.example/acme/widget/",
    ] {
        assert_eq!(repository_of(address).as_ref(), Some(&widget), "{address}");
    }
    // A path on the host itself names no repository on a forge.
    for local in ["/srv/git/widget.git", "./a:b", "C:\\work"] {
        assert_eq!(repository_of(local), None, "{local}");
    }
}

#[test]
fn a_checkout_goes_over_the_wire_as_it_was_found() {
    let found = Checkout {
        layout: Layout::BareWithWorktrees,
        base: Some("trunk".to_owned()),
        signs: vec!["Cargo.toml".to_owned()],
        old: Some(OldStore {
            dir: PathBuf::from("/work/Widget-main/.bare"),
            prefix: Some("wd".to_owned()),
            beads: Some(41),
        }),
        ..widget()
    };
    let json = json_round_trip(&found);
    assert!(json.contains(r#""layout":"bare_with_worktrees""#), "{json}");
    assert!(json.contains(r#""beads":41"#), "{json}");
}

#[test]
fn every_layout_has_words_a_person_reads() {
    let said: Vec<&str> = [
        Layout::Plain,
        Layout::Worktree,
        Layout::LoneWorktree,
        Layout::BareWithWorktrees,
        Layout::Bare,
    ]
    .iter()
    .map(Layout::says)
    .collect();
    assert_eq!(
        said,
        [
            "a plain clone",
            "a linked worktree: its main checkout is taken",
            "a linked worktree of a repository without a main checkout: it is taken itself",
            "a bare repository (`.bare`) with its worktrees beside it",
            "a bare repository: it has no files to work in",
        ]
    );
}
