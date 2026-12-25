//! What a checkout says of itself, read with the real `git`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use maykr_client::checkout::Checkout;

/// A directory of the test, removed with it.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("maykr-checkout-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // The path as git says it: a temporary directory may be a link.
        Self(dir.canonicalize().unwrap())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn git(dir: &Path, args: &[&str]) {
    let done = Command::new("git")
        .current_dir(dir)
        // Nothing of the user's own git reaches the test.
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(args)
        .output()
        .unwrap();
    assert!(
        done.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&done.stderr)
    );
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_checkout_says_its_name_its_remote_its_main_line_and_how_it_may_be_checked() {
    let scratch = Scratch::new("full");
    let top = scratch.0.join("Widget");
    fs::create_dir_all(top.join("scripts")).unwrap();
    fs::create_dir_all(top.join("src/deep")).unwrap();
    git(&top, &["init", "--quiet"]);
    git(
        &top,
        &[
            "remote",
            "add",
            "origin",
            "git@forge.example:acme/widget.git",
        ],
    );
    let head = [
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/trunk",
    ];
    git(&top, &head);
    fs::write(top.join("scripts/check.sh"), "true\n").unwrap();
    fs::write(top.join("Cargo.toml"), "").unwrap();
    // A directory of that name is no sign.
    fs::create_dir_all(top.join("Makefile")).unwrap();

    // Asked from anywhere inside it.
    let found = Checkout::of(&top.join("src/deep")).expect("a checkout");

    assert_eq!(found.name.as_deref(), Some("Widget"));
    assert_eq!(
        found.remote.as_deref(),
        Some("git@forge.example:acme/widget.git")
    );
    assert_eq!(found.base.as_deref(), Some("trunk"));
    assert_eq!(found.signs, ["scripts/check.sh", "Cargo.toml"]);
}

#[test]
#[ignore = "full check: needs the real git"]
fn a_checkout_without_a_remote_says_only_its_name_and_a_plain_directory_is_none() {
    let scratch = Scratch::new("bare");
    let top = scratch.0.join("alone");
    fs::create_dir_all(&top).unwrap();
    assert_eq!(Checkout::of(&top), None);

    git(&top, &["init", "--quiet"]);
    let found = Checkout::of(&top).expect("a checkout");
    let alone = Checkout {
        name: Some("alone".to_owned()),
        ..Checkout::default()
    };
    assert_eq!(found, alone);
}
