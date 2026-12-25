//! Taking over the harness files of a host: what is merged key by key,
//! what is owned whole, and what is left alone. Every host here is a
//! directory below the temporary directory; the design is in `PLAN.md`
//! under step 9, and it is applied to no real home yet.

mod support;

use std::fs::{read_link, set_permissions};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use maykr_core::HarnessConfig;
use maykr_core::harness_config::{
    Applied, ConfigError, Differs, Drift, Kind, Profile, Setting, Value,
};
use maykr_harness_claude::config::{instructions_file, settings_file};
use maykr_harness_claude::trust::state_file;
use maykr_harness_claude::{BACKUP, FIRST, NAME, PROFILE};
use serde_json::{Value as Json, json};
use support::{SHARED, Scratch, harness, key, object, text};

fn profile(file: &str) -> Profile {
    Profile::parse(file).expect("a profile")
}

/// What maykr ships, declared in a profile that says something else about
/// who writes on a host.
fn shipped_in(mut other: Profile) -> Profile {
    for (key, setting) in profile(PROFILE).settings() {
        other.declare(key.clone(), setting.clone()).unwrap();
    }
    other
}

fn beside(file: &Path, suffix: &str) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn backup(file: &Path) -> PathBuf {
    beside(file, BACKUP)
}

fn read(file: &Path) -> String {
    std::fs::read_to_string(file).unwrap_or_else(|error| panic!("{file:?}: {error}"))
}

/// What lies in a directory, by name.
fn names(dir: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(dir).unwrap();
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

#[test]
fn a_managed_key_is_merged_into_the_settings_and_the_rest_of_the_file_stays() {
    let scratch = Scratch::new("takeover");
    let host = scratch.host("home");
    let file = settings_file(&host);
    let before = json!({
        "env": { "ANTHROPIC_AUTH_TOKEN": "not-a-real-login", "EDITOR": "vi" },
        "model": "opus",
        "permissions": { "allow": ["Bash(ls)"] },
    });
    std::fs::write(&file, before.to_string()).unwrap();
    let profile = profile(
        "secret = [\"env.ANTHROPIC_AUTH_TOKEN\"]\n\
         [managed]\n\"env.DISABLE_AUTOUPDATER\" = \"1\"\nhooks = {}\n[held]\n",
    );

    let applied = harness().apply(&profile, &host).unwrap();

    assert_eq!(applied.set, ["env.DISABLE_AUTOUPDATER", "hooks"]);
    assert_eq!(applied.written, std::slice::from_ref(&file));
    let after = object(&file);
    assert_eq!(
        after["env"],
        json!({
            "ANTHROPIC_AUTH_TOKEN": "not-a-real-login",
            "DISABLE_AUTOUPDATER": "1",
            "EDITOR": "vi",
        })
    );
    assert_eq!(after["hooks"], json!({}));
    assert_eq!(after["model"], before["model"]);
    assert_eq!(after["permissions"], before["permissions"]);
    // What the file held before stays beside it, and nothing else does.
    let kept: Json = serde_json::from_str(&read(&backup(&file))).unwrap();
    assert_eq!(kept, before);
    let dir = file.parent().unwrap();
    assert_eq!(std::fs::read_dir(dir).unwrap().count(), 2);
}

#[test]
fn what_nobody_declared_is_named_by_its_key_where_a_declared_table_is_looked_into() {
    let scratch = Scratch::new("takeover");
    let host = scratch.host("home");
    let found = json!({
        "env": { "ANTHROPIC_AUTH_TOKEN": "not-a-real-login", "EDITOR": "vi" },
        "hooks": { "Stop": [{ "hooks": [{ "type": "command", "command": "say done" }] }] },
        "statusLine": { "type": "command", "command": "not-a-real-login" },
    });
    std::fs::write(settings_file(&host), found.to_string()).unwrap();
    let profile = profile(
        "secret = [\"env.ANTHROPIC_AUTH_TOKEN\"]\n\
         [managed]\n\"env.DISABLE_AUTOUPDATER\" = \"1\"\nhooks = {}\n",
    );

    let drift = harness().drift(&profile, &host).unwrap();

    let hooks = Differs::Changed {
        wanted: "a table of 0".to_owned(),
        found: "a table of 1: none stays".to_owned(),
    };
    assert_eq!(
        rows(&drift),
        [
            ("env.DISABLE_AUTOUPDATER", &Differs::Missing),
            // A hook nobody declared is drift, and is not printed.
            ("hooks", &hooks),
            ("env.EDITOR", &Differs::Undeclared),
            ("statusLine", &Differs::Undeclared),
        ]
    );
    assert!(!format!("{drift:?}").contains("not-a-real-login"));
    assert!(!format!("{drift:?}").contains("say done"));

    // Something else stands where only a login would lie: nobody declared
    // that, and it may be one.
    std::fs::write(settings_file(&host), r#"{"env": "not-a-real-login"}"#).unwrap();
    let login = Profile::parse("secret = [\"env.ANTHROPIC_AUTH_TOKEN\"]\n").unwrap();
    let drift = harness().drift(&login, &host).unwrap();
    assert_eq!(rows(&drift), [("env", &Differs::Undeclared)]);
}

/// `hooks = {}` is one row, and it takes away every hook of a host. How many
/// go is said, and nothing of them.
#[test]
fn a_table_that_is_written_over_says_how_much_of_it_stays() {
    let scratch = Scratch::new("takeover");
    let host = scratch.host("home");
    let hook = |command: &str| json!({ "type": "command", "command": command });
    let found = json!({
        "hooks": {
            "PreToolUse": [
                { "matcher": "Bash", "hooks": [hook("one"), hook("two")] },
                { "matcher": "Edit", "hooks": [hook("three")] },
            ],
            "Stop": [{ "hooks": [hook("four")] }],
        },
        "statusLine": { "type": "command", "command": "theirs", "padding": 0 },
    });
    std::fs::write(settings_file(&host), found.to_string()).unwrap();
    let declared = profile(
        "[managed]\nhooks = {}\nstatusLine = { type = \"command\", command = \"ours\" }\n[held]\n",
    );

    let drift = harness().drift(&declared, &host).unwrap();

    let changed = |wanted: &str, found: &str| Differs::Changed {
        wanted: wanted.to_owned(),
        found: found.to_owned(),
    };
    assert_eq!(
        rows(&drift),
        [
            (
                "hooks",
                &changed("a table of 0", "a table of 2 with 4 entries: none stays")
            ),
            (
                "statusLine",
                &changed("a table of 2", "a table of 3: 1 stays")
            ),
        ]
    );
}

#[test]
fn the_settings_of_a_host_that_has_none_are_made_and_a_host_without_the_harness_is_refused() {
    let scratch = Scratch::new("takeover");
    let host = scratch.host("home");
    let shipped = profile(PROFILE);
    assert!(!settings_file(&host).exists());

    let applied = harness().apply(&shipped, &host).unwrap();

    // What somebody else holds is not made up for them.
    assert_eq!(applied.set, ["env.DISABLE_AUTOUPDATER"]);
    assert_eq!(applied.defaulted, [""; 0]);
    let settings = Json::Object(object(&settings_file(&host)));
    let expected = json!({ "env": { "DISABLE_AUTOUPDATER": "1" } });
    assert_eq!(settings, expected);
    assert_eq!(harness().drift(&shipped, &host).unwrap(), []);
    // No copy is kept of a file that was not there.
    assert!(!backup(&settings_file(&host)).exists());

    // Once nobody else writes there, all that is declared is made.
    let alone = shipped_in(profile("[held]\n"));
    let applied = harness().apply(&alone, &host).unwrap();
    assert_eq!(applied.set, ["hooks", "statusLine"]);
    assert_eq!(applied.defaulted, ["theme"]);
    let expected = json!({
        "env": { "DISABLE_AUTOUPDATER": "1" },
        "hooks": {},
        "statusLine": { "type": "command", "command": "maykr-statusline" },
        "theme": "dark",
    });
    assert_eq!(Json::Object(object(&settings_file(&host))), expected);
    assert_eq!(harness().drift(&alone, &host).unwrap(), []);

    // Where the harness was never set up, nothing is made up.
    let nobody = maykr_core::harness_config::Host {
        home: scratch.dir("nobody"),
    };
    for refused in [
        harness().drift(&shipped, &nobody).map(|_| ()),
        harness().apply(&shipped, &nobody).map(|_| ()),
    ] {
        let Err(ConfigError::Unreadable { path, .. }) = &refused else {
            panic!("{refused:?}");
        };
        assert!(path.ends_with(".claude"), "{path:?}");
    }
    assert_eq!(std::fs::read_dir(&nobody.home).unwrap().count(), 0);
}

#[test]
fn something_that_stands_where_a_table_is_declared_stops_the_whole_of_it() {
    let scratch = Scratch::new("takeover");
    let host = scratch.host("home");
    let file = settings_file(&host);
    std::fs::write(&file, r#"{"env": "none"}"#).unwrap();
    let profile =
        profile("[managed]\ncleanupPeriodDays = 30\n\"env.DISABLE_AUTOUPDATER\" = \"1\"\n[held]\n");

    for refused in [
        harness().drift(&profile, &host).map(|_| ()),
        harness().apply(&profile, &host).map(|_| ()),
    ] {
        let said = refused.unwrap_err().to_string();
        assert!(said.contains("env is there and is no table"), "{said}");
    }
    assert_eq!(read(&file), r#"{"env": "none"}"#);
}

#[test]
fn the_instructions_are_owned_whole_and_what_stood_there_is_kept_beside_them() {
    let scratch = Scratch::new("takeover");
    let host = scratch.host("home");
    let file = instructions_file(&host);
    std::fs::write(&file, "My own notes.\n").unwrap();
    // What a Session is told reaches no host.
    let mut profile = profile("instructions = \"Close the bead.\"\n[held]\n");
    profile.set_host_text("Write English.\n");

    let drift = harness().drift(&profile, &host).unwrap();
    // The user's own text is in no report.
    assert!(!format!("{drift:?}").contains("My own notes"), "{drift:?}");
    let applied = harness().apply(&profile, &host).unwrap();

    assert_eq!(applied.written, std::slice::from_ref(&file));
    assert_eq!(read(&file), "Write English.\n");
    assert_eq!(read(&backup(&file)), "My own notes.\n");
    // The settings were as declared: nothing was written there.
    assert!(!settings_file(&host).exists());
}

#[test]
fn a_key_the_program_keeps_in_its_state_file_is_merged_there_under_its_lock() {
    let scratch = Scratch::new("takeover");
    let host = scratch.host("home");
    let state = state_file(&host);
    let before = json!({
        "numStartups": 12,
        "oauthAccount": { "emailAddress": "nobody@example.invalid" },
        "projects": { "/work": { "hasTrustDialogAccepted": true } },
        "autoConnectIde": true,
    });
    std::fs::write(&state, before.to_string()).unwrap();
    let mut profile = profile("[held]\n");
    let off = Setting::Managed(Value::Boolean(false));
    profile.declare(key("autoConnectIde"), off).unwrap();
    profile
        .declare(key("diffTool"), Setting::Fleeting(text("terminal")))
        .unwrap();

    let drift = harness().drift(&profile, &host).unwrap();
    // Only the declared keys are looked at: the rest is the program's.
    let on = Differs::Changed {
        wanted: "false".to_owned(),
        found: "true".to_owned(),
    };
    let expected = [("autoConnectIde", &on), ("diffTool", &Differs::Missing)];
    assert_eq!(rows(&drift), expected);
    assert!(drift.iter().all(|one| one.file == state), "{drift:?}");

    let applied = harness().apply(&profile, &host).unwrap();

    assert_eq!(applied.set, ["autoConnectIde"]);
    assert_eq!(applied.defaulted, ["diffTool"]);
    assert_eq!(applied.written, std::slice::from_ref(&state));
    let after = object(&state);
    assert_eq!(after["autoConnectIde"], json!(false));
    assert_eq!(after["diffTool"], json!("terminal"));
    for kept in ["numStartups", "oauthAccount", "projects"] {
        assert_eq!(after[kept], before[kept], "{kept}");
    }
    // Nothing of it went into the settings, and the lock is gone.
    assert!(!settings_file(&host).exists());
    let mut lock = state.as_os_str().to_owned();
    lock.push(".lock");
    assert!(!std::path::Path::new(&lock).exists());
    assert!(harness().apply(&profile, &host).unwrap().is_nothing());
}

#[test]
fn a_state_file_that_is_missing_stops_before_anything_is_written() {
    let scratch = Scratch::new("takeover");
    let host = scratch.host("home");
    std::fs::remove_file(state_file(&host)).unwrap();
    let profile = profile("[managed]\nautoConnectIde = false\ncleanupPeriodDays = 30\n[held]\n");

    for refused in [
        harness().drift(&profile, &host).map(|_| ()),
        harness().apply(&profile, &host).map(|_| ()),
    ] {
        let Err(ConfigError::Unreadable { path, .. }) = &refused else {
            panic!("{refused:?}");
        };
        assert_eq!(*path, state_file(&host));
    }
    assert!(!settings_file(&host).exists(), "nothing was written");
}

#[test]
fn the_keys_of_both_files_are_named_in_one_order() {
    let scratch = Scratch::new("takeover");
    let host = scratch.host("home");
    let managed = "[managed]\ncopyOnSelect = false\ntheme = \"dark\"\n";
    let fleeting = "[fleeting]\ndiffTool = \"terminal\"\nmodel = \"opus\"\n";
    let profile = profile(&format!("{managed}{fleeting}[held]\n"));

    let applied = harness().apply(&profile, &host).unwrap();

    assert_eq!(applied.set, ["copyOnSelect", "theme"]);
    assert_eq!(applied.defaulted, ["diffTool", "model"]);
    assert_eq!(applied.written, [settings_file(&host), state_file(&host)]);
}

/// The program can hold the lock of its state file, or nobody can make
/// one. That is known before the first write.
#[test]
fn a_state_file_that_cannot_be_locked_stops_before_anything_is_written() {
    let scratch = Scratch::new("takeover");
    let host = scratch.host("home");
    let apply = |table: &str| {
        let keys = "[managed]\ncopyOnSelect = false\ntheme = \"dark\"\n";
        let mut profile = profile(&format!("{keys}{table}"));
        profile.set_host_text("Ours.\n");
        // Its directory is open, and the home itself is not.
        set_permissions(&host.home, PermissionsExt::from_mode(0o555)).unwrap();
        let applied = harness().apply(&profile, &host);
        set_permissions(&host.home, PermissionsExt::from_mode(0o755)).unwrap();
        applied
    };

    let ConfigError::NotWritten { path, .. } = apply("[held]\n").unwrap_err() else {
        panic!("it was read");
    };
    assert_eq!(path, state_file(&host));
    assert_eq!(names(&host.home.join(".claude")), [""; 0]);
    assert_eq!(names(&host.home), [".claude", ".claude.json"]);

    // Without the table nothing is written there, and no lock is needed.
    let applied = apply("").unwrap();
    assert_eq!(applied.left, ["copyOnSelect", "theme"]);
    assert_eq!(applied.written, [instructions_file(&host)]);
}

#[test]
fn instructions_that_cannot_be_read_stop_before_anything_is_written() {
    let scratch = Scratch::new("takeover");
    let host = scratch.host("home");
    let file = instructions_file(&host);
    // Not text: nobody can say what of it differs.
    std::fs::write(&file, b"\xff").unwrap();
    let mut profile = profile("[managed]\ncopyOnSelect = false\ntheme = \"dark\"\n[held]\n");
    profile.set_host_text("Ours.\n");

    let refused = harness().apply(&profile, &host).unwrap_err();

    assert!(
        matches!(&refused, ConfigError::Unreadable { path, .. } if *path == file),
        "{refused:?}"
    );
    assert_eq!(std::fs::read(&file).unwrap(), b"\xff");
    assert!(!settings_file(&host).exists(), "nothing was written");
    assert!(!object(&state_file(&host)).contains_key("copyOnSelect"));
}

#[test]
fn the_shipped_profile_leaves_foreign_hooks_and_the_status_line_alone() {
    let scratch = Scratch::new("takeover");
    let host = scratch.host("home");
    let file = settings_file(&host);
    std::fs::write(&file, SHARED.replace("OURS", "")).unwrap();
    let before = object(&file);
    let entries = |hooks: &Json| -> usize {
        let events = hooks.as_object().unwrap().values();
        events
            .map(|entries| entries.as_array().unwrap().len())
            .sum()
    };
    assert_eq!(entries(&before["hooks"]), 10);
    let shipped = profile(PROFILE);

    let drift = harness().drift(&shipped, &host).unwrap();

    // One key is ours to write. The others that nobody holds are the
    // person's own or the program's: named, and left.
    let (ours, theirs): (Vec<_>, Vec<_>) =
        (rows(&drift).into_iter()).partition(|(_, how)| **how != Differs::Undeclared);
    assert_eq!(ours, [("env.DISABLE_AUTOUPDATER", &Differs::Missing)]);
    let theirs: Vec<&str> = theirs.into_iter().map(|(key, _)| key).collect();
    assert_eq!(
        theirs,
        [
            "effortLevel",
            "enabledPlugins.a-language@official",
            "env.CLAUDE_CODE_PLUGIN_DIRS",
            "feedbackSurveyState",
            "model",
            "modelSettings",
            "permissions",
            "tui",
        ]
    );

    let applied = harness().apply(&shipped, &host).unwrap();

    let expected = Applied {
        set: vec!["env.DISABLE_AUTOUPDATER".to_owned()],
        written: vec![file.clone()],
        ..Applied::default()
    };
    assert_eq!(applied, expected);
    let after = object(&file);
    for (key, value) in &before {
        if key != "env" {
            assert_eq!(after.get(key), Some(value), "{key}");
        }
    }
    assert_eq!(after.len(), before.len());
}

#[test]
fn without_the_table_no_settings_file_is_written() {
    let scratch = Scratch::new("takeover");
    let host = scratch.host("home");
    // A profile from before there was such a table, as a host may have it
    // in its configuration still, with a key of the state file.
    let mut old = shipped_in(Profile::default());
    let off = Setting::Managed(Value::Boolean(false));
    old.declare(key("copyOnSelect"), off).unwrap();
    old.set_host_text("Write English.\n");
    let left = [
        "copyOnSelect",
        "env.DISABLE_AUTOUPDATER",
        "hooks",
        "statusLine",
        "theme",
    ];
    let (settings, state) = (settings_file(&host), state_file(&host));

    // No settings are made where there are none.
    let applied = harness().apply(&old, &host).unwrap();
    let text = instructions_file(&host);
    let expected = Applied {
        written: vec![text.clone()],
        left: left.map(str::to_owned).to_vec(),
        ..Applied::default()
    };
    assert_eq!(applied, expected);
    assert_eq!(read(&text), "Write English.\n");
    assert_eq!(
        names(&host.home.join(".claude")),
        ["CLAUDE.md", "CLAUDE.md.before-maykr"]
    );

    // Those that are there stay, and nothing comes to lie beside them. The
    // theme has a value there: it is no key that was left.
    let before = SHARED.replace("OURS", "");
    std::fs::write(&settings, &before).unwrap();
    std::fs::write(&state, "{ \"copyOnSelect\": true }").unwrap();
    let applied = harness().apply(&old, &host).unwrap();
    assert_eq!(applied.left, left[..4]);
    assert!(applied.written.is_empty(), "{applied:?}");
    assert_eq!(read(&settings), before);
    assert_eq!(read(&state), "{ \"copyOnSelect\": true }");
    assert_eq!(names(&host.home), [".claude", ".claude.json"]);
    assert_eq!(
        names(&host.home.join(".claude")),
        ["CLAUDE.md", "CLAUDE.md.before-maykr", "settings.json"]
    );
    // What cannot be read is still said.
    std::fs::write(&settings, "{").unwrap();
    assert!(harness().apply(&old, &host).is_err());
}

/// A person may keep the settings elsewhere, as a tool that sets up homes
/// does, and lay a link there. Whoever holds a key writes it there.
#[test]
fn settings_that_are_a_link_stay_one_and_the_file_it_leads_to_is_written() {
    let scratch = Scratch::new("takeover");
    let host = scratch.host("home");
    let theirs = scratch.dir("away");
    let links = [
        (settings_file(&host), theirs.join("settings.json")),
        (state_file(&host), theirs.join("state.json")),
    ];
    std::fs::remove_file(state_file(&host)).unwrap();
    for (link, file) in &links {
        std::fs::write(file, r#"{"hooks": {"Stop": [1.10]}}"#).unwrap();
        symlink(file, link).unwrap();
    }
    let profile = profile(
        "[managed]\ncopyOnSelect = false\ncleanupPeriodDays = 30\n[held]\nothers = [\"hooks\"]\n",
    );

    let applied = harness().apply(&profile, &host).unwrap();

    assert_eq!(
        applied.written,
        links.each_ref().map(|(link, _)| link.clone())
    );
    for ((link, file), ours) in links
        .iter()
        .zip(["cleanupPeriodDays\": 30", "copyOnSelect\": false"])
    {
        assert_eq!(read_link(link).unwrap(), *file);
        let expected = format!(r#"{{"hooks": {{"Stop": [1.10]}}, "{ours}}}"#);
        assert_eq!(read(file), expected);
        // The copy lies where the harness has its files.
        assert_eq!(read(&backup(link)), r#"{"hooks": {"Stop": [1.10]}}"#);
    }
    assert_eq!(names(&theirs), ["settings.json", "state.json"]);
    assert_eq!(harness().drift(&profile, &host).unwrap(), []);
}

#[test]
fn a_link_that_leads_nowhere_is_no_host_without_settings() {
    let scratch = Scratch::new("takeover");
    let host = scratch.host("home");
    let file = settings_file(&host);
    symlink("/nowhere/settings.json", &file).unwrap();
    let mut profile = profile("[managed]\ntheme = \"dark\"\n[held]\n");
    profile.set_host_text("Ours.\n");

    for refused in [
        harness().drift(&profile, &host).map(|_| ()),
        harness().apply(&profile, &host).map(|_| ()),
    ] {
        let said = refused.unwrap_err().to_string();
        assert!(said.contains("leads nowhere"), "{said}");
    }
    assert_eq!(
        read_link(&file).unwrap(),
        Path::new("/nowhere/settings.json")
    );
    assert_eq!(names(file.parent().unwrap()), ["settings.json"]);
}

#[test]
fn settings_that_are_no_table_are_left_with_every_byte() {
    let scratch = Scratch::new("takeover");
    let host = scratch.host("home");
    let file = settings_file(&host);
    let mut profile = profile("[managed]\ntheme = \"dark\"\n[held]\n");
    profile.set_host_text("Ours.\n");
    let held: [&[u8]; 8] = [
        b"",
        b" \n",
        b"[]",
        b"null",
        b"{\"hooks\": {}",
        b"{\"hooks\": {},}",
        b"\xef\xbb\xbf{\"hooks\": {}}",
        b"{\"hooks\": \"\xff\"}",
    ];
    for held in held {
        std::fs::write(&file, held).unwrap();
        for refused in [
            harness().drift(&profile, &host).map(|_| ()),
            harness().apply(&profile, &host).map(|_| ()),
        ] {
            let shown = held.escape_ascii();
            let Err(ConfigError::Unreadable { path, .. }) = &refused else {
                panic!("{shown}: {refused:?}");
            };
            assert_eq!(*path, file, "{shown}");
        }
        assert_eq!(std::fs::read(&file).unwrap(), held);
        assert_eq!(names(file.parent().unwrap()), ["settings.json"]);
    }
}

#[test]
fn a_table_is_looked_into_where_somebody_holds_a_key_in_it() {
    let scratch = Scratch::new("takeover");
    let host = scratch.host("home");
    let write = |settings: Json| {
        std::fs::write(settings_file(&host), settings.to_string()).unwrap();
    };
    let mut held = profile("[held]\ntool = [\"plugins.theirs\", \"copyOnSelect\"]\n");
    let undeclared = |profile: &Profile| -> Vec<String> {
        let drift = harness().drift(profile, &host).unwrap();
        let named = drift.into_iter().map(|one| {
            assert_eq!(one.how, Differs::Undeclared, "{}", one.key);
            one.key
        });
        named.collect()
    };

    // Beside the held key lies one that nobody holds, and one that only
    // begins like it.
    write(json!({ "plugins": { "theirs": { "on": 1 }, "theirs-too": 1, "a": 1 } }));
    assert_eq!(undeclared(&held), ["plugins.a", "plugins.theirs-too"]);
    write(json!({ "plugins": { "theirs": 1 }, "plugin": 1 }));
    assert_eq!(undeclared(&held), ["plugin"]);
    // Something else stands where the key would lie: that is not theirs.
    write(json!({ "plugins": [1] }));
    assert_eq!(undeclared(&held), ["plugins"]);

    // The program reads a key of its state file from no settings file: one
    // that stands there all the same is nobody's.
    let off = Setting::Managed(Value::Boolean(false));
    let mut ours = profile("[held]\n");
    ours.declare(key("diffTool"), off).unwrap();
    std::fs::write(state_file(&host), r#"{"diffTool": false}"#).unwrap();
    write(json!({ "diffTool": true }));
    assert_eq!(undeclared(&ours), ["diffTool"]);
    // Whoever holds such a key is asked no question about it.
    write(json!({ "copyOnSelect": true }));
    assert_eq!(undeclared(&held), [""; 0]);
    write(json!({ "plugins": [1] }));

    // A key somebody holds in the state file is not looked for there.
    let off = Setting::Managed(Value::Boolean(false));
    held.declare(key("copyOnSelect"), off).unwrap();
    std::fs::remove_file(state_file(&host)).unwrap();
    assert_eq!(undeclared(&held), ["plugins"]);
    assert!(harness().apply(&held, &host).unwrap().is_nothing());
}

#[test]
fn the_first_copy_is_never_overwritten() {
    let scratch = Scratch::new("takeover");
    let host = scratch.host("home");
    let file = instructions_file(&host);
    std::fs::write(&file, "My own notes.\n").unwrap();
    let mut profile = Profile::default();

    let mut before = "My own notes.\n".to_owned();
    for text in ["First.\n", "Second.\n", "Third.\n"] {
        profile.set_host_text(text);
        let applied = harness().apply(&profile, &host).unwrap();
        assert_eq!(applied.written, std::slice::from_ref(&file));
        assert_eq!((&*read(&file), read(&backup(&file))), (text, before));
        assert_eq!(read(&beside(&file, FIRST)), "My own notes.\n");
        // Nothing differs, so nothing is written, a copy neither.
        assert!(harness().apply(&profile, &host).unwrap().is_nothing());
        before = text.to_owned();
    }
}

#[test]
fn where_the_first_copy_cannot_be_made_nothing_is_written() {
    let scratch = Scratch::new("takeover");
    let host = scratch.host("home");
    let file = instructions_file(&host);
    std::fs::write(&file, "My own notes.\n").unwrap();
    std::fs::create_dir(beside(&file, FIRST)).unwrap();
    let mut profile = profile("[managed]\ncopyOnSelect = false\ntheme = \"dark\"\n[held]\n");
    profile.set_host_text("Ours.\n");

    let refused = harness().apply(&profile, &host).unwrap_err();

    let ConfigError::NotWritten { path, .. } = &refused else {
        panic!("{refused:?}");
    };
    assert_eq!(*path, beside(&file, FIRST));
    assert_eq!(read(&file), "My own notes.\n");
    assert!(!settings_file(&host).exists());
    assert!(!object(&state_file(&host)).contains_key("copyOnSelect"));
}

/// The answer is an error, and still something was written: the look after
/// it says what is left, and the next time does the rest.
#[test]
fn a_write_that_fails_after_another_one_leaves_the_rest_to_be_done() {
    let scratch = Scratch::new("takeover");
    let host = scratch.host("home");
    let (settings, text) = (settings_file(&host), instructions_file(&host));
    std::fs::write(&settings, "{}").unwrap();
    // The usual copy of the settings cannot be made.
    let in_the_way = backup(&settings);
    std::fs::create_dir(&in_the_way).unwrap();
    let mut profile = profile("[managed]\ncleanupPeriodDays = 30\n[held]\n");
    profile.set_host_text("Ours.\n");

    let refused = harness().apply(&profile, &host).unwrap_err();

    assert!(
        matches!(&refused, ConfigError::NotWritten { path, .. } if *path == in_the_way),
        "{refused:?}"
    );
    assert_eq!((&*read(&text), &*read(&settings)), ("Ours.\n", "{}"));
    let drift = harness().drift(&profile, &host).unwrap();
    assert_eq!(rows(&drift), [("cleanupPeriodDays", &Differs::Missing)]);
    std::fs::remove_dir(&in_the_way).unwrap();
    let applied = harness().apply(&profile, &host).unwrap();
    assert_eq!(applied.written, [settings]);
    assert_eq!(harness().drift(&profile, &host).unwrap(), []);
}

#[test]
fn what_another_program_writes_while_we_read_is_not_lost() {
    let scratch = Scratch::new("takeover");
    let host = scratch.host("home");
    let (settings, text) = (settings_file(&host), instructions_file(&host));
    std::fs::write(&settings, r#"{"theme": "dark"}"#).unwrap();
    // The settings are read first. Then the text is to be written, and its
    // lock is waited for: meanwhile the other one writes.
    let lock = beside(&text, ".lock");
    std::fs::create_dir(&lock).unwrap();
    let theirs = settings.clone();
    let another = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        std::fs::write(theirs, r#"{"theme": "light", "model": "opus"}"#).unwrap();
        std::fs::remove_dir(lock).unwrap();
    });
    let mut profile = profile("[managed]\ncleanupPeriodDays = 30\n[held]\ntool = [\"theme\"]\n");
    profile.set_host_text("Ours.\n");

    let applied = harness().apply(&profile, &host).unwrap();

    assert_eq!(applied.written, [text, settings.clone()]);
    let expected = json!({ "theme": "light", "model": "opus", "cleanupPeriodDays": 30 });
    assert_eq!(Json::Object(object(&settings)), expected);
    another.join().unwrap();
}

#[test]
fn maykr_ships_a_global_layer_that_parses_and_shows_every_kind() {
    let shipped = profile(PROFILE);
    let kinds: Vec<Kind> = shipped
        .settings()
        .map(|(_, setting)| setting.kind())
        .collect();
    // Every kind is in it: it is also the example of the format.
    for kind in Kind::ALL {
        assert!(kinds.contains(kind), "no {kind} key");
    }
    // The daemon decides when a tool is upgraded, and no hook runs that
    // it did not declare.
    let updates = shipped.get(&key("env.DISABLE_AUTOUPDATER"));
    assert_eq!(updates, Some(&Setting::Managed(text("1"))));
    let hooks = shipped.get(&key("hooks")).and_then(Setting::value);
    assert_eq!(hooks, Some(&Value::Table(Default::default())));
    // The logins are named, so that none is ever written or shown.
    assert_eq!(shipped.get(&key("apiKeyHelper")), Some(&Setting::Secret));
    // While both run, the system before this one writes its keys, and
    // several programs their hooks.
    let held = shipped.held().expect("it says who else writes");
    let of = |owner: &str| -> Vec<String> {
        let theirs = held.iter().filter(|(_, by)| *by == owner);
        theirs.map(|(key, _)| key.to_string()).collect()
    };
    assert_eq!(
        of("vega 1.0"),
        [
            "autoCompactEnabled",
            "cleanupPeriodDays",
            "enabledPlugins.vega-hooks@vega-local",
            "extraKnownMarketplaces.vega-local",
            "includeCoAuthoredBy",
            "outputStyle",
            "statusLine",
            "theme",
        ]
    );
    assert_eq!(of("others"), ["hooks"]);
    assert_eq!(held.len(), 9);
    // It is the file of the harness the shipped role files name.
    for (role, file) in maykr_daemon::files::DEFAULT_ROLES {
        assert!(
            file.contains(&format!("[harness]\nname = \"{NAME}\"")),
            "{role}"
        );
    }
}
