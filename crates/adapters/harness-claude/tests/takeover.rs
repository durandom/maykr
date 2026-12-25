//! Taking over the harness files of a host: what is merged key by key,
//! what is owned whole, and what is left alone. Every host here is a
//! directory below the temporary directory; the design is in `PLAN.md`
//! under step 9, and it is applied to no real home yet.

mod support;

use maykr_core::HarnessConfig;
use maykr_core::harness_config::{ConfigError, Differs, Kind, Profile, Setting, Value};
use maykr_harness_claude::config::{instructions_file, settings_file};
use maykr_harness_claude::trust::state_file;
use maykr_harness_claude::{BACKUP, NAME, PROFILE};
use serde_json::json;
use support::{Scratch, harness, key, object, text};

fn profile(file: &str) -> Profile {
    Profile::parse(file).expect("a profile")
}

fn backup(file: &std::path::Path) -> std::path::PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(BACKUP);
    name.into()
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
         [managed]\n\"env.DISABLE_AUTOUPDATER\" = \"1\"\nhooks = {}\n",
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
    let kept: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(backup(&file)).unwrap()).unwrap();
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

    let said: Vec<(&str, &Differs)> = drift.iter().map(|d| (d.key.as_str(), &d.how)).collect();
    let hooks = Differs::Changed {
        wanted: "a table of 0".to_owned(),
        found: "a table of 1".to_owned(),
    };
    assert_eq!(
        said,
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
}

#[test]
fn the_settings_of_a_host_that_has_none_are_made_and_a_host_without_the_harness_is_refused() {
    let scratch = Scratch::new("takeover");
    let host = scratch.host("home");
    let shipped = profile(PROFILE);
    assert!(!settings_file(&host).exists());

    let applied = harness().apply(&shipped, &host).unwrap();

    let managed = ["env.DISABLE_AUTOUPDATER", "hooks", "statusLine"];
    assert_eq!(applied.set, managed);
    assert_eq!(applied.defaulted, ["theme"]);
    let settings = object(&settings_file(&host));
    let expected = json!({
        "env": { "DISABLE_AUTOUPDATER": "1" },
        "hooks": {},
        "statusLine": { "type": "command", "command": "maykr-statusline" },
        "theme": "dark",
    });
    assert_eq!(serde_json::Value::Object(settings), expected);
    assert_eq!(harness().drift(&shipped, &host).unwrap(), []);
    // No copy is kept of a file that was not there.
    assert!(!backup(&settings_file(&host)).exists());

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
        profile("[managed]\ncleanupPeriodDays = 30\n\"env.DISABLE_AUTOUPDATER\" = \"1\"\n");

    let refused = harness().apply(&profile, &host).unwrap_err();

    assert!(refused.to_string().contains("env"), "{refused}");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        r#"{"env": "none"}"#
    );
}

#[test]
fn the_instructions_are_owned_whole_and_what_stood_there_is_kept_beside_them() {
    let scratch = Scratch::new("takeover");
    let host = scratch.host("home");
    let file = instructions_file(&host);
    std::fs::write(&file, "My own notes.\n").unwrap();
    let profile = profile("instructions = \"Write English.\"\n");

    let drift = harness().drift(&profile, &host).unwrap();
    // The user's own text is in no report.
    assert!(!format!("{drift:?}").contains("My own notes"), "{drift:?}");
    let applied = harness().apply(&profile, &host).unwrap();

    assert_eq!(applied.written, std::slice::from_ref(&file));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "Write English.\n");
    assert_eq!(
        std::fs::read_to_string(backup(&file)).unwrap(),
        "My own notes.\n"
    );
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
    let mut profile = Profile::default();
    let off = Setting::Managed(Value::Boolean(false));
    profile.declare(key("autoConnectIde"), off).unwrap();
    profile
        .declare(key("diffTool"), Setting::Fleeting(text("terminal")))
        .unwrap();

    let drift = harness().drift(&profile, &host).unwrap();
    // Only the declared keys are looked at: the rest is the program's.
    assert_eq!(drift.len(), 1, "{drift:?}");
    assert_eq!(
        (drift[0].file.clone(), drift[0].key.as_str()),
        (state.clone(), "autoConnectIde")
    );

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
    let profile = profile("[managed]\nautoConnectIde = false\ncleanupPeriodDays = 30\n");

    let refused = harness().apply(&profile, &host).unwrap_err();

    assert!(
        matches!(refused, ConfigError::Unreadable { .. }),
        "{refused:?}"
    );
    assert!(!settings_file(&host).exists(), "nothing was written");
}

#[test]
fn instructions_that_cannot_be_read_stop_before_anything_is_written() {
    let scratch = Scratch::new("takeover");
    let host = scratch.host("home");
    let file = instructions_file(&host);
    // Not text: nobody can say what of it differs.
    std::fs::write(&file, b"\xff").unwrap();
    let profile =
        profile("instructions = \"Ours.\"\n[managed]\ncopyOnSelect = false\ntheme = \"dark\"\n");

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
    // It is the file of the harness the shipped role files name.
    for (role, file) in maykr_daemon::files::DEFAULT_ROLES {
        assert!(
            file.contains(&format!("[harness]\nname = \"{NAME}\"")),
            "{role}"
        );
    }
}
