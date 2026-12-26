//! The old tool makes the file for the caller. A script plays it: what it
//! was asked, where it ran, and what it did to its file.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

use maykr_old_store::{HOW, export};

/// A directory of this test, with an old store and a tool.
struct Shop(PathBuf);

impl Shop {
    /// The tool does this. `$out` is the file it was told to write.
    fn new(does: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("maykr-export-{}-{n}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        fs::create_dir_all(dir.join("shop")).expect("a directory");
        let shop = Self(dir.canonicalize().expect("its path"));
        let here = shop.0.display();
        let script = format!(
            "#!/bin/sh\necho \"$PWD|$*|${{BEADS_DIR:-none}}\" >> '{here}/calls'\nout=$5\n\
             ls -ld \"$(dirname \"$out\")\" | cut -c1-10 > '{here}/mode'\n{does}\n"
        );
        fs::write(shop.tool(), script).unwrap();
        fs::set_permissions(shop.tool(), fs::Permissions::from_mode(0o755)).unwrap();
        shop
    }

    fn dir(&self) -> PathBuf {
        self.0.join("shop")
    }

    fn tool(&self) -> PathBuf {
        self.0.join("tool")
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap_or_default()
    }

    /// The file the tool was told to write.
    fn file(&self) -> PathBuf {
        let calls = self.read("calls");
        let words = calls.trim().split('|').nth(1).expect("a call");
        PathBuf::from(words.split(' ').nth(4).expect("a file"))
    }
}

impl Drop for Shop {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const BEAD: &str = r#"{"_type":"issue","id":"shop-1","title":"Say hello","issue_type":"task","status":"open","created_at":"2026-01-02T08:00:00Z","updated_at":"2026-01-02T08:00:00Z"}"#;

#[test]
fn the_tool_is_asked_as_a_person_is_told_to_ask_it_and_its_file_goes() {
    let shop = Shop::new(&format!("echo '{BEAD}' > \"$out\"\necho 'Exported 1' >&2"));

    let backlog = export(&shop.dir(), Some(&shop.tool())).expect("the old beads");

    assert_eq!(backlog.beads.len(), 1);
    assert_eq!(backlog.beads[0].id.as_str(), "shop-1");
    let file = shop.file();
    let words = format!("--readonly export --include-infra -o {}", file.display());
    assert!(HOW.contains(&words.replace(file.to_str().unwrap(), "<file>")));
    let call = format!("{}|{words}|none\n", shop.dir().display());
    assert_eq!(shop.read("calls"), call);
    // For the caller alone, and not in the checkout.
    assert_eq!(shop.read("mode"), "drwx------\n");
    assert!(!file.starts_with(shop.dir()));
    assert!(!file.exists() && !file.parent().unwrap().exists());
}

#[test]
fn whatever_goes_wrong_is_said_with_the_way_by_hand_and_the_file_goes() {
    for (does, said) in [
        // It wrote something before it failed.
        (
            &*format!("echo '{BEAD}' > \"$out\"\necho 'Error: the store is locked' >&2\nexit 3"),
            "failed (exit status: 3): Error: the store is locked",
        ),
        ("exit 1", "it said nothing"),
        (
            "echo 'Exported 0 issues'",
            "the export is empty (Exported 0 issues)",
        ),
        (": > \"$out\"", "the export is empty"),
        ("echo no > \"$out\"", "line 1 cannot be read"),
        ("kill -KILL $$", "signal: 9"),
        ("mkdir \"$out\"", "its file cannot be read"),
    ] {
        let shop = Shop::new(does);
        let error = export(&shop.dir(), Some(&shop.tool())).unwrap_err();
        assert!(error.contains(said), "{said}: {error}");
        assert!(error.contains("Nothing was sent"), "{error}");
        assert!(error.contains(&shop.dir().display().to_string()), "{error}");
        assert!(error.ends_with(HOW), "{error}");
        let file = shop.file();
        assert!(!error.contains(file.to_str().unwrap()), "{error}");
        assert!(!file.parent().unwrap().exists());
    }
}

#[test]
fn a_tool_or_a_directory_that_is_not_there_is_said() {
    let shop = Shop::new("");
    let nowhere = Path::new("/nowhere/tool");
    let error = export(&shop.dir(), Some(nowhere)).unwrap_err();
    assert!(error.contains("`/nowhere/tool` cannot be run"), "{error}");
    let gone = shop.0.join("gone");
    let error = export(&gone, Some(&shop.tool())).unwrap_err();
    assert!(error.contains("gone could not be exported"), "{error}");
    let error = export(&shop.tool(), Some(&shop.tool())).unwrap_err();
    assert!(error.contains("no directory"), "{error}");
    assert_eq!(shop.read("calls"), "", "nothing was run");
}

/// The checkout holds no old beads, not for a moment.
#[test]
fn a_directory_for_temporary_files_inside_the_checkout_is_refused() {
    let shop = Shop::new("");
    let temp = std::env::temp_dir();
    let error = export(&temp, Some(&shop.tool())).unwrap_err();
    assert!(error.contains("name another in TMPDIR"), "{error}");
    assert_eq!(shop.read("calls"), "");
}

/// The tool of the project that is named by its place, from where the caller
/// stands and not from where the tool runs.
#[test]
fn a_tool_is_found_from_where_the_caller_is() {
    let shop = Shop::new(&format!("echo '{BEAD}' > \"$out\""));
    let name = format!("maykr-export-tool-{}", std::process::id());
    let tool = Path::new("../../../target").join(name);
    // Only where the build is in its usual place, below the repository.
    if fs::copy(shop.tool(), &tool).is_err() {
        return maykr_testkit::not_run(&"the build is not in target/");
    }
    assert!(tool.is_relative());
    let backlog = export(&shop.dir(), Some(&tool));
    fs::remove_file(&tool).expect("the copy");
    assert_eq!(backlog.expect("the old beads").beads.len(), 1);
}

/// The real tool, on a made-up store: the store stays as it was. A script
/// gives the tool a home of its own, for it writes into the one it finds.
#[test]
#[ignore = "full check: needs the real bd"]
fn the_real_tool_exports_a_made_up_store() {
    let program = std::env::var("MAYKR_TEST_BD").unwrap_or_default();
    if program == "skip" {
        return maykr_testkit::not_run(&"MAYKR_TEST_BD=skip");
    }
    let program = PathBuf::from(program);
    assert!(program.is_absolute(), "MAYKR_TEST_BD must name the tool");
    let shop = Shop::new(&format!(
        "HOME=\"$PWD/../home\" BD_DISABLE_METRICS=1 exec '{}' \"$@\"",
        program.display()
    ));
    let home = shop.0.join("home");
    fs::create_dir(&home).unwrap();
    let bd = |args: &[&str]| {
        let mut command = Command::new(&program);
        command.args(args).current_dir(shop.dir()).env_clear();
        command
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &home)
            .env("BD_DISABLE_METRICS", "1");
        let out = command.output().expect("the tool runs");
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let init = "init --non-interactive --quiet --skip-hooks --skip-agents --prefix shop";
    bd(&init.split(' ').collect::<Vec<_>>());
    bd(&["create", "Open the shop", "--type=epic", "--id=shop-1"]);
    bd(&["create", "Paint the door", "--parent=shop-1"]);
    let before = bd(&["export"]);

    let backlog = export(&shop.dir(), Some(&shop.tool())).expect("the old beads");

    let titles: Vec<&str> = backlog.beads.iter().map(|b| b.title.as_str()).collect();
    assert_eq!(titles, ["Open the shop", "Paint the door"]);
    assert_eq!(backlog.beads[1].parent.as_ref(), Some(&backlog.beads[0].id));
    assert_eq!(bd(&["export"]), before);
}
