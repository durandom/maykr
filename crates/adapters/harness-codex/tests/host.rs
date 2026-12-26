//! The files of a host: what is merged into the settings key by key, what
//! is owned whole, and what is left alone. Every host here is a directory
//! below the temporary directory.

mod support;

use std::fs::{read_link, set_permissions};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use maykr_core::HarnessConfig;
use maykr_core::harness_config::{Applied, ConfigError, Differs, Drift, Host, Profile, Table};
use maykr_harness_codex::PROFILE;
use support::{SETTINGS, Scratch, harness, instructions_of, settings_of, table};

fn profile(file: &str) -> Profile {
    Profile::parse(file).expect("a profile")
}

fn shipped() -> Profile {
    profile(PROFILE)
}

/// A file beside another, with more at the end of its name.
fn beside(file: &Path, suffix: &str) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// The lock vega 1.0 takes before it writes there.
fn lock_of(host: &Host) -> PathBuf {
    beside(&settings_of(host), ".vega.lock")
}

fn read(file: &Path) -> String {
    std::fs::read_to_string(file).unwrap_or_else(|error| panic!("{file:?}: {error}"))
}

/// What lies in the directory of the harness, by name.
fn names(host: &Host) -> Vec<String> {
    let entries = std::fs::read_dir(host.home.join(".codex")).unwrap();
    let name = |entry: std::io::Result<std::fs::DirEntry>| entry.unwrap().file_name();
    let mut names: Vec<_> = entries
        .map(|entry| name(entry).into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// What the drift names, and how each differs.
fn rows(drift: &[Drift]) -> Vec<(&str, &Differs)> {
    drift.iter().map(|one| (&*one.key, &one.how)).collect()
}

/// A home with these settings.
fn host_with(scratch: &Scratch, settings: &str) -> Host {
    let host = scratch.host("home");
    std::fs::write(settings_of(&host), settings).unwrap();
    host
}

#[test]
fn a_declared_key_is_put_into_the_settings_and_no_other_byte_changes() {
    let scratch = Scratch::new("host");
    let host = host_with(&scratch, SETTINGS);
    let file = settings_of(&host);
    // One is missing, one has another value, one is as declared, and a
    // default is there with the value of a hand.
    let profile = profile(
        "[managed]\ncheck_for_update_on_startup = false\nmodel = \"gpt-6.3-astra\"\n\
         \"tui.notifications\" = false\n\
         [fleeting]\n\"tui.theme\" = \"dracula\"\n\"tui.show_tooltips\" = false\n[held]\n",
    );

    let applied = harness().apply(&profile, &host).unwrap();

    let expected = Applied {
        set: vec!["check_for_update_on_startup".into(), "model".into()],
        defaulted: vec!["tui.show_tooltips".into()],
        written: vec![file.clone()],
        ..Applied::default()
    };
    assert_eq!(applied, expected);
    let after = SETTINGS
        .replace("model = \"gpt-6.1-sol\"  ", "model = \"gpt-6.3-astra\"  ")
        .replace(
            "\"\"\"\n\n[tui]",
            "\"\"\"\ncheck_for_update_on_startup = false\n\n[tui]",
        )
        .replace("# with a tab\n", "# with a tab\nshow_tooltips = false\n");
    assert_eq!(read(&file), after);
    // What the file held before stays beside it, and no lock does.
    assert_eq!(names(&host), ["config.toml", "config.toml.maykr-bak"]);
    assert_eq!(read(&beside(&file, ".maykr-bak")), SETTINGS);
    assert!(harness().apply(&profile, &host).unwrap().is_nothing());
}

/// The file of a host with four writers, as the shipped profile sees it.
#[test]
fn the_shipped_profile_names_what_is_nobodys_and_shows_no_value_of_it() {
    let scratch = Scratch::new("host");
    let hooks = "\n[hooks.state.\"/h.json:stop:0:0\"]\ntrusted_hash = \"SECRET\"\n\
                 \n[[hooks.Stop]]\nhooks = []\n";
    let settings = format!("{SETTINGS}{hooks}");
    let host = host_with(&scratch, &settings);

    let drift = harness().drift(&shipped(), &host).unwrap();

    // One key is ours. What vega 1.0 and codex hold is no drift, and what a
    // table of servers holds is never looked at. The rest is named, a table
    // by itself, or by what is in it where somebody has a word on that.
    // The trust for a directory is a word of its own and no setting.
    let mut expected = vec![("check_for_update_on_startup", &Differs::Missing)];
    let strays = [
        "approval_policy",
        "developer_instructions",
        "hooks.Stop",
        "model",
        "model_reasoning_effort",
        "notice",
        "notify",
        "project_doc_fallback_filenames",
        "skills",
        "tool_output_token_limit",
        "tui.model_availability_nux",
        "tui.notifications",
    ];
    expected.extend(strays.map(|key| (key, &Differs::Undeclared)));
    assert_eq!(rows(&drift), expected);
    let file = settings_of(&host);
    assert!(drift.iter().all(|one| one.file == file), "{drift:?}");
    let said = format!("{drift:?}");
    for value in ["SECRET", "Be brief", "gpt-6.1-sol", "bell"] {
        assert!(!said.contains(value), "{value}: {said}");
    }
    // Looking writes nothing.
    assert_eq!(read(&file), settings);
    assert_eq!(names(&host), ["config.toml"]);

    let applied = harness().apply(&shipped(), &host).unwrap();

    assert_eq!(applied.set, ["check_for_update_on_startup"]);
    assert_eq!(applied.defaulted, [""; 0]);
    let left = harness().drift(&shipped(), &host).unwrap();
    assert!(left.iter().all(|one| one.how == Differs::Undeclared));
}

#[test]
fn a_changed_key_is_shown_with_its_values_and_a_table_or_a_list_by_its_size() {
    let scratch = Scratch::new("host");
    let host = host_with(
        &scratch,
        "a = \"SECRET?\"\nb = [\"SECRET\"]\nc = { d = \"SECRET\", e = 1 }\n",
    );
    let profile = profile("[managed]\na = \"x\"\nb = []\nc = {}\n[held]\n");

    let drift = harness().drift(&profile, &host).unwrap();

    let changed = |wanted: &str, found: &str| Differs::Changed {
        wanted: wanted.to_owned(),
        found: found.to_owned(),
    };
    assert_eq!(
        rows(&drift),
        [
            ("a", &changed("\"x\"", "\"SECRET?\"")),
            ("b", &changed("a list of 0", "a list of 1")),
            ("c", &changed("a table of 0", "a table of 2")),
        ]
    );
    let applied = harness().apply(&profile, &host).unwrap();
    assert_eq!(applied.set, ["a", "b", "c"]);
    assert_eq!(read(&settings_of(&host)), "a = \"x\"\nb = []\nc = {}\n");
}

#[test]
fn the_settings_of_a_host_that_has_none_are_made_and_a_host_without_the_harness_is_refused() {
    let scratch = Scratch::new("host");
    let host = scratch.host("home");

    let applied = harness().apply(&shipped(), &host).unwrap();

    // What somebody else holds is not made up for them, and no copy is kept
    // of a file that was not there.
    assert_eq!(applied.set, ["check_for_update_on_startup"]);
    assert_eq!(names(&host), ["config.toml"]);
    let file = settings_of(&host);
    assert_eq!(read(&file), "check_for_update_on_startup = false\n");
    let mode = std::fs::metadata(&file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600, "it may hold a login one day");
    assert_eq!(harness().drift(&shipped(), &host).unwrap(), []);

    // Where the harness was never set up, nothing is made up.
    let nobody = Host {
        home: scratch.dir("nobody"),
    };
    let mut shipped = shipped();
    shipped.set_host_text("Be brief.\n");
    for refused in [
        harness().drift(&shipped, &nobody).map(|_| ()),
        harness().apply(&shipped, &nobody).map(|_| ()),
        harness().trust(&nobody, &scratch.dir("work")).map(|_| ()),
    ] {
        let said = refused.expect_err("nobody has set it up").to_string();
        assert!(said.contains("not been set up"), "{said}");
    }
    assert_eq!(std::fs::read_dir(&nobody.home).unwrap().count(), 0);
}

/// Each of these is known before the first write, so nothing is written:
/// the text of the host neither.
#[test]
fn what_cannot_be_put_right_stops_before_anything_is_written() {
    let looks = |settings: &str, says: &str, drift_too: bool| {
        let scratch = Scratch::new("host");
        let host = host_with(&scratch, settings);
        std::fs::write(instructions_of(&host), "Mine.\n").unwrap();
        let mut profile = profile("[managed]\n\"tui.theme\" = \"dracula\"\n[held]\n");
        profile.set_host_text("Ours.\n");

        let refused = harness().apply(&profile, &host).unwrap_err();

        let ConfigError::Unreadable { path, reason } = &refused else {
            panic!("{refused:?}");
        };
        assert_eq!(path, &settings_of(&host));
        assert!(reason.contains(says), "{reason}");
        assert!(!reason.contains("SECRET"), "{reason}");
        assert_eq!(read(&settings_of(&host)), settings);
        assert_eq!(read(&instructions_of(&host)), "Mine.\n");
        assert_eq!(names(&host), ["AGENTS.md", "config.toml"]);
        let drift = harness().drift(&profile, &host);
        assert_eq!(drift.is_err(), drift_too, "{drift:?}");
    };
    // Something that is no table where one is declared.
    looks("tui = \"SECRET\"\n", "tui is there and is no table", true);
    // No TOML: the error says where, and not what stands there.
    looks("a = 1\nkey = SECRET\n", "not TOML (line 2, column 7)", true);
    // A table with lines of its own does not become a value. That it
    // differs can still be said.
    looks(
        "[tui.theme]\na = \"SECRET\"\n",
        "written into safely",
        false,
    );
}

#[test]
fn instructions_that_cannot_be_read_stop_before_anything_is_written() {
    let scratch = Scratch::new("host");
    let host = scratch.host("home");
    // Not text: nobody can say what of it differs.
    std::fs::write(instructions_of(&host), b"\xff").unwrap();
    let mut shipped = shipped();
    shipped.set_host_text("Ours.\n");

    let refused = harness().apply(&shipped, &host).unwrap_err();

    let theirs = instructions_of(&host);
    assert!(
        matches!(&refused, ConfigError::Unreadable { path, .. } if *path == theirs),
        "{refused:?}"
    );
    assert_eq!(names(&host), ["AGENTS.md"]);
}

/// The lock is known to be had before the text of the host is written.
#[test]
fn settings_that_cannot_be_locked_stop_before_anything_is_written() {
    let scratch = Scratch::new("host");
    let host = host_with(&scratch, SETTINGS);
    let dir = host.home.join(".codex");
    let mut shipped = shipped();
    shipped.set_host_text("Ours.\n");

    // Nobody can make a lock in there.
    set_permissions(&dir, PermissionsExt::from_mode(0o555)).unwrap();
    let refused = harness().apply(&shipped, &host);
    set_permissions(&dir, PermissionsExt::from_mode(0o755)).unwrap();

    // Said about the file and not about the lock.
    let refused = refused.unwrap_err();
    assert!(
        matches!(&refused, ConfigError::NotWritten { path, .. } if *path == settings_of(&host)),
        "{refused:?}"
    );
    assert_eq!(names(&host), ["config.toml"]);
}

/// vega 1.0 reads the file, works out its change and writes it back, all
/// under this lock. A change of ours in between would be lost.
#[test]
fn the_daemon_waits_for_vega_and_lays_its_keys_over_what_vega_wrote() {
    let scratch = Scratch::new("host");
    let host = host_with(&scratch, "a = 1\n");
    let released = AtomicBool::new(false);
    std::fs::create_dir(lock_of(&host)).unwrap();

    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(400));
            std::fs::write(settings_of(&host), "a = 2\n").unwrap();
            released.store(true, Ordering::SeqCst);
            std::fs::remove_dir(lock_of(&host)).unwrap();
        });
        let applied = harness().apply(&shipped(), &host).unwrap();
        assert!(released.load(Ordering::SeqCst), "it did not wait");
        assert_eq!(applied.set, ["check_for_update_on_startup"]);
    });

    let expected = "a = 2\ncheck_for_update_on_startup = false\n";
    assert_eq!(read(&settings_of(&host)), expected);
    assert!(!lock_of(&host).exists());
}

/// Until the profile says who else writes there, any key may be somebody
/// else's.
#[test]
fn without_the_table_no_settings_are_written_and_no_lock_is_needed() {
    let scratch = Scratch::new("host");
    // One of them could not even be written.
    let settings = "[tui.theme]\na = 1\n";
    let host = host_with(&scratch, settings);
    let mut profile =
        profile("[managed]\ncheck_for_update_on_startup = false\n\"tui.theme\" = \"x\"\n");
    profile.set_host_text("Ours.\n");
    std::fs::create_dir(lock_of(&host)).unwrap();

    let applied = harness().apply(&profile, &host).unwrap();

    let expected = Applied {
        written: vec![instructions_of(&host)],
        left: vec!["check_for_update_on_startup".into(), "tui.theme".into()],
        ..Applied::default()
    };
    assert_eq!(applied, expected);
    assert_eq!(read(&settings_of(&host)), settings);
    assert_eq!(read(&instructions_of(&host)), "Ours.\n");
    assert!(lock_of(&host).is_dir(), "the lock of another stays");
}

/// A host that is as declared is not touched: no lock is taken for it.
#[test]
fn nothing_to_do_needs_no_lock() {
    let scratch = Scratch::new("host");
    let host = host_with(&scratch, "check_for_update_on_startup = false # mine\n");
    std::fs::create_dir(lock_of(&host)).unwrap();

    assert!(harness().apply(&shipped(), &host).unwrap().is_nothing());
}

#[test]
fn settings_that_are_a_link_stay_one_and_the_file_it_leads_to_is_written() {
    let scratch = Scratch::new("host");
    let host = scratch.host("home");
    let theirs = scratch.dir("dotfiles").join("codex.toml");
    std::fs::write(&theirs, "a = 1\n").unwrap();
    symlink(&theirs, settings_of(&host)).unwrap();

    harness().apply(&shipped(), &host).unwrap();

    assert_eq!(read_link(settings_of(&host)).unwrap(), theirs);
    let expected = "a = 1\ncheck_for_update_on_startup = false\n";
    assert_eq!(read(&theirs), expected);

    // One that leads nowhere is no host without settings.
    std::fs::remove_file(&theirs).unwrap();
    for refused in [
        harness().drift(&shipped(), &host).map(|_| ()),
        harness().apply(&shipped(), &host).map(|_| ()),
    ] {
        let said = refused.unwrap_err().to_string();
        assert!(said.contains("leads nowhere"), "{said}");
    }
    assert!(!theirs.exists());
}

/// The program reads this file in place of `AGENTS.md`, so what is declared
/// would reach no session.
#[test]
fn an_override_of_the_instructions_is_named_and_left() {
    let scratch = Scratch::new("host");
    let host = scratch.host("home");
    let other = host.home.join(".codex/AGENTS.override.md");
    let mut shipped = shipped();
    shipped.set_host_text("Ours.\n");
    harness().apply(&shipped, &host).unwrap();
    assert_eq!(harness().drift(&shipped, &host).unwrap(), []);

    // An empty one is passed over by the program too.
    std::fs::write(&other, " \n\t\n").unwrap();
    assert_eq!(harness().drift(&shipped, &host).unwrap(), []);
    std::fs::write(&other, "SECRET\n").unwrap();
    let expected = Drift {
        file: other.clone(),
        key: "instructions".to_owned(),
        how: Differs::Undeclared,
    };
    assert_eq!(harness().drift(&shipped, &host).unwrap(), [expected]);
    assert!(harness().apply(&shipped, &host).unwrap().is_nothing());
    assert_eq!(read(&other), "SECRET\n");
    // Where no text is declared, both files are the user's.
    let without = profile(PROFILE);
    assert_eq!(harness().drift(&without, &host).unwrap(), []);
}

#[test]
fn trust_is_declared_for_no_host() {
    let scratch = Scratch::new("host");
    let host = scratch.host("home");
    let profile = profile("[managed]\nprojects = {}\n[held]\n");
    for refused in [
        harness().drift(&profile, &host).map(|_| ()),
        harness().apply(&profile, &host).map(|_| ()),
    ] {
        let Err(ConfigError::Refused { reason }) = &refused else {
            panic!("{refused:?}");
        };
        assert!(reason.contains("projects"), "{reason}");
    }
    assert_eq!(names(&host), [""; 0]);
    // The table of the tests is what the file says, whoever reads it.
    std::fs::write(settings_of(&host), "").unwrap();
    assert_eq!(table(&settings_of(&host)), Table::new());
}
