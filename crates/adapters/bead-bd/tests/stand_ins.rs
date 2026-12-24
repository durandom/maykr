//! How the adapter takes a tool that is not the one it expects, or that
//! does not answer. Small scripts stand in for `bd` (`fixtures`), so these
//! tests need no `bd`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use maykr_bead_bd::{ACCEPTED_VERSIONS, BdStore, StoreError, Tool};
use maykr_core::ProjectKey;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// A directory that goes when it is dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("maykr-bead-stand-in-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        Self(dir)
    }

    /// What looks like a store to the adapter before it asks the tool.
    fn store(&self) -> PathBuf {
        let dir = self.0.join("beads");
        std::fs::create_dir_all(dir.join("embeddeddolt/maykr")).unwrap();
        std::fs::write(dir.join("metadata.json"), r#"{"dolt_database":"maykr"}"#).unwrap();
        dir
    }

    fn tool(&self, name: &str) -> Tool {
        Tool::new(fixture(name), self.0.join("home")).expect("a tool")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn project() -> ProjectKey {
    "maykr".parse().expect("a project key")
}

#[test]
fn the_adapter_accepts_one_version() {
    assert_eq!(ACCEPTED_VERSIONS, ["1.4.2"]);
}

#[test]
fn a_tool_of_another_version_is_refused_before_it_is_asked_anything_else() {
    let scratch = Scratch::new("version");
    let tool = scratch.tool("other-version");
    assert_eq!(tool.version().as_deref(), Ok("1.3.4"));
    let store = scratch.store();
    let new = scratch.0.join("new/beads");
    let backup = scratch.0.join("backup");
    std::fs::create_dir(&backup).unwrap();

    for refused in [
        BdStore::open(&tool, &store),
        BdStore::create(&tool, &store, &project()),
        BdStore::create(&tool, &new, &project()),
        BdStore::restore(&tool, &new, &project(), &backup),
    ] {
        let Err(StoreError::Version {
            found, accepted, ..
        }) = &refused
        else {
            panic!("{refused:?}");
        };
        assert_eq!((found.as_str(), accepted.as_str()), ("1.3.4", "1.4.2"));
        let said = refused.unwrap_err().to_string();
        assert!(
            said.ends_with(
                "is bd 1.3.4; this adapter accepts 1.4.2 and works with no other version"
            ),
            "{said}"
        );
    }

    // The stand-in leaves a mark when it is asked for more than its version.
    assert!(!tool.home().join("asked").exists());
    assert!(!new.exists());
}

#[test]
fn a_tool_that_does_not_answer_is_given_up_on() {
    let scratch = Scratch::new("hangs");
    let tool = scratch.tool("hangs").patience(Duration::from_millis(300));
    let started = Instant::now();

    let refused = BdStore::open(&tool, &scratch.store());

    assert!(started.elapsed() < Duration::from_secs(10));
    let Err(StoreError::Tool { reason }) = &refused else {
        panic!("{refused:?}");
    };
    assert!(
        reason.ends_with("hangs version gave no answer within 300ms"),
        "{reason}"
    );
}

#[test]
fn a_tool_that_cannot_be_run_or_fails_says_why() {
    let scratch = Scratch::new("fails");

    let missing = Tool::new(scratch.0.join("no-such-tool"), scratch.0.join("home")).unwrap();
    let refused = BdStore::open(&missing, &scratch.store());
    let Err(StoreError::Tool { reason }) = &refused else {
        panic!("{refused:?}");
    };
    assert!(reason.contains("no-such-tool cannot be run"), "{reason}");

    let refused = BdStore::open(&scratch.tool("fails"), &scratch.store());
    let Err(StoreError::Tool { reason }) = &refused else {
        panic!("{refused:?}");
    };
    assert!(
        reason.ends_with("fails events exited with 1: the engine is on fire"),
        "{reason}"
    );
}

#[test]
fn an_answer_nobody_can_read_opens_no_store() {
    let scratch = Scratch::new("garbles");

    let refused = BdStore::open(&scratch.tool("garbles"), &scratch.store());

    let Err(StoreError::Unreadable { reason, .. }) = &refused else {
        panic!("{refused:?}");
    };
    assert!(
        reason.starts_with("the line after record 0 is no record"),
        "{reason}"
    );
}
