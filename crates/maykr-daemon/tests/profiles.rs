//! The declared configuration of a harness in the daemon's tree: one file
//! per layer, and the layers of a role laid over one another.

mod scratch;

use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

use maykr_core::ProjectKey;
use maykr_core::harness_config::{Key, Kind, Profile, Setting, Value};
use maykr_daemon::allowed::Known;
use maykr_daemon::files::{self, FilesError};
use maykr_daemon::profiles;
use maykr_daemon::{CONFIG_ENV, Home, STATE_ENV};
use maykr_testkit::FakeHarnessBench;
use maykr_testkit::harness_config_contract::ConfigBench;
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

/// A host in memory whose harness holds a text of the person's own.
fn host_with(bench: &mut FakeHarnessBench, text: &str) -> maykr_core::harness_config::Host {
    let host = bench.host();
    bench.put_instructions(&host, text);
    host
}

#[test]
fn a_harness_with_a_text_of_its_own_gets_that_and_every_other_the_common_one() {
    let scratch = Scratch::new("profiles");
    let home = home(&scratch);
    // Byte for byte: no head, no mark, and no end of a line that was not
    // there.
    let common = "\r\n Write English.  \n\n";
    let own = "Say who wrote a commit.";
    let common_file = home.config().join("instructions.md");
    write(&common_file, common);
    let own_file = home.config().join("harness/some-agent.md");
    write(&own_file, own);

    for (harness, text, file) in [
        ("some-agent", own, &own_file),
        ("another-agent", common, &common_file),
    ] {
        let declared = profiles::for_hosts(&home, harness).unwrap();
        assert_eq!(declared.profile.host_text(), Some(text), "{harness}");
        assert_eq!(declared.text.as_ref(), Some(file), "{harness}");
        // It is the host's. No Session gets it.
        assert_eq!(declared.profile.instructions(), "", "{harness}");
        let role = "sentinel".parse().unwrap();
        let layers = profiles::layers(&home, &project(), &role, harness).unwrap();
        assert_eq!(layers.effective().unwrap(), Profile::default(), "{harness}");
    }

    // A text of its own needs no common one, and is for nobody else.
    std::fs::remove_file(&common_file).unwrap();
    let of = |harness| profiles::for_hosts(&home, harness).unwrap().profile;
    assert_eq!(of("some-agent").host_text(), Some(own));
    assert_eq!(of("another-agent").host_text(), None);
}

#[test]
fn without_a_text_a_file_is_left_alone() {
    let scratch = Scratch::new("profiles");
    let home = home(&scratch);
    let mut bench = FakeHarnessBench::new();
    let host = host_with(&mut bench, "The person's own.\n");
    let config = home.config();
    let steps: [(&str, &str); 3] = [
        ("daemon.toml", ""),
        // The text of another harness.
        ("harness/another-agent.md", "Be brief.\n"),
        // And the instructions of a profile, which are for the Sessions.
        (
            "harness/some-agent.toml",
            "instructions = \"Run the check.\"\n",
        ),
    ];
    for (file, text) in steps {
        write(&config.join(file), text);

        let declared = profiles::for_hosts(&home, "some-agent").unwrap();

        assert_eq!(declared.profile.host_text(), None, "{file}");
        assert_eq!(declared.text, None, "{file}");
        let drift = bench.config().drift(&declared.profile, &host);
        assert_eq!(drift, Ok(Vec::new()), "{file}");
        let applied = bench.config().apply(&declared.profile, &host).unwrap();
        assert!(applied.is_nothing(), "{file}: {applied:?}");
        let there = bench.instructions(&host);
        assert_eq!(there.as_deref(), Some("The person's own.\n"), "{file}");
    }
}

#[test]
fn a_harness_without_a_profile_still_gets_its_text() {
    let scratch = Scratch::new("profiles");
    let home = home(&scratch);
    write(&home.config().join("instructions.md"), "Be brief.\n");
    let mut bench = FakeHarnessBench::new();
    let host = host_with(&mut bench, "The person's own.\n");

    let declared = profiles::for_hosts(&home, "some-agent").unwrap();

    // It declares no setting, and does not say who else writes any.
    assert!(!declared.has_profile);
    assert_eq!(declared.profile.settings().count(), 0);
    assert_eq!(declared.profile.held(), None);
    let applied = bench.config().apply(&declared.profile, &host).unwrap();
    assert_eq!((applied.written.len(), applied.left.len()), (1, 0));
    assert_eq!(bench.instructions(&host).as_deref(), Some("Be brief.\n"));

    // With a profile it has the settings and the text.
    write(
        &home.config().join("harness/some-agent.toml"),
        "[managed]\nupdates = \"off\"\n[held]\n",
    );
    let declared = profiles::for_hosts(&home, "some-agent").unwrap();
    assert!(declared.has_profile);
    assert_eq!(declared.profile.get(&key("updates")), Some(&managed("off")));
    assert!(declared.profile.held().is_some());
    assert_eq!(declared.profile.host_text(), Some("Be brief.\n"));
}

/// Why the text of `some-agent` is refused, and the file that is named.
fn refused_text(home: &Home) -> (PathBuf, String) {
    match profiles::for_hosts(home, "some-agent") {
        Err(FilesError::Invalid { path, reason } | FilesError::Unreadable { path, reason }) => {
            (path, reason)
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_text_that_names_a_product_of_ours_is_refused_with_its_line() {
    let scratch = Scratch::new("profiles");
    let home = home(&scratch);
    for file in ["instructions.md", "harness/some-agent.md"] {
        let path = home.config().join(file);
        for (word, product) in [
            ("vega", "vega"),
            ("Vega", "vega"),
            ("(vegad)", "vega"),
            ("vega-mux", "vega"),
            ("~/.config/vega/x", "vega"),
            ("VEGA_HOME", "vega"),
            ("maykr", "maykr"),
            ("MAYKRD.", "maykr"),
            ("`maykrd check`", "maykr"),
            ("$MAYKR_TOKEN_FILE", "maykr"),
            ("maykr_x", "maykr"),
            // What is written around a word in Markdown is no part of it.
            ("_vega_", "vega"),
            ("**_Maykr_**", "maykr"),
            ("__maykrd__", "maykr"),
            // A variable of a daemon.
            ("MAYKRD_LOG", "maykr"),
            ("vegad_x", "vega"),
            // Names of something else that ours is a part of.
            ("my_vega", "vega"),
            ("vega2", "vega"),
            ("vega1.0", "vega"),
            ("vegaMux", "vega"),
            ("VegaPost2", "vega"),
            ("runMaykrd", "maykr"),
            ("MayKr", "maykr"),
            // Nobody sees these in a line: a text that was copied from a
            // page has them.
            ("ve\u{ad}ga", "vega"),
            ("may\u{200b}kr", "maykr"),
            ("\u{feff}vega", "vega"),
        ] {
            write(&path, &format!("Be brief.\n\nSECRET {word} SECRET\n"));

            let (named, reason) = refused_text(&home);

            assert_eq!(named, path, "{word}");
            let line = format!("line 3 names {product}");
            assert!(reason.contains(&line), "{word}: {reason}");
            // The line is found by its number: nothing of it is shown.
            assert!(!reason.contains("SECRET"), "{word}: {reason}");
        }
        // Words that only look like one.
        for word in [
            "vegan",
            "VEGAN",
            "Las Vegas",
            "maykrs",
            "xmaykrd",
            "vegadx",
            "vegan2",
            "bodega",
            "Omega_1",
            // Two words, whatever they are once the line goes on.
            "ve-\nga",
        ] {
            write(&path, &format!("{word}\n"));
            let taken = profiles::for_hosts(&home, "some-agent");
            assert!(taken.is_ok(), "{word}: {taken:?}");
        }
    }

    // Every line is named, up to a number that can be read.
    let path = home.config().join("harness/some-agent.md");
    write(&path, "vega and maykr\nfine\nvega\n");
    let (_, reason) = refused_text(&home);
    for line in [
        "line 1 names vega",
        "line 1 names maykr",
        "line 3 names vega",
    ] {
        assert!(reason.contains(line), "{reason}");
    }
    assert!(!reason.contains("more"), "{reason}");
    write(&path, &"vega\n".repeat(30));
    let (_, reason) = refused_text(&home);
    assert!(reason.contains("line 5 names vega"), "{reason}");
    assert!(!reason.contains("line 6"), "{reason}");
    assert!(reason.contains("25 more"), "{reason}");
}

#[test]
fn a_text_nobody_can_read_or_that_says_nothing_is_refused_and_no_other_takes_its_place() {
    type Break = fn(&Path);
    let cases: [(&str, Break); 9] = [
        ("empty", |path| write(path, "")),
        ("empty", |path| write(path, " \n\t\n")),
        // What an editor leaves of an empty text, and a disk of one that was
        // not written to its end.
        ("empty", |path| write(path, "\u{feff}")),
        ("empty", |path| write(path, &"\0".repeat(4096))),
        ("empty", |path| write(path, "\u{feff}\r\n\u{200b}\r\n")),
        ("leads nowhere", |path| symlink("nowhere", path).unwrap()),
        ("it is no file", |path| std::fs::create_dir(path).unwrap()),
        // Nobody writes into it, and nobody waits for that.
        ("it is no file", |path| {
            let made = Command::new("mkfifo").arg(path).status().unwrap();
            assert!(made.success());
        }),
        ("UTF-8", |path| std::fs::write(path, [0xff, 0xfe]).unwrap()),
    ];
    for (says, put) in cases {
        for own in [false, true] {
            let scratch = Scratch::new("profiles");
            let home = home(&scratch);
            let common = home.config().join("instructions.md");
            let file = if own {
                // The common text is fine, and is not taken instead.
                write(&common, "Be brief.\n");
                home.config().join("harness/some-agent.md")
            } else {
                common
            };
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            put(&file);

            let (named, reason) = refused_text(&home);

            assert_eq!(named, file, "{says}");
            assert!(reason.contains(says), "{says}: {reason}");
        }
    }
}

#[test]
fn held_keys_stand_in_the_global_file_only() {
    let scratch = Scratch::new("profiles");
    let home = home(&scratch);
    write(
        &home.config().join("harness/some-agent.toml"),
        "[held]\n\"another tool\" = [\"theme\"]\n",
    );
    let declared = profiles::for_hosts(&home, "some-agent").unwrap();
    let holder = declared.profile.holder(&key("theme"));
    assert_eq!(holder, Some("another tool"));

    let role = "sentinel".parse().unwrap();
    let layers = || profiles::layers(&home, &project(), &role, "some-agent");
    let of_project = home.project_config(&project()).join("harness");
    for file in ["some-agent.toml", "some-agent/sentinel.toml"] {
        let file = of_project.join(file);
        write(&file, "[held]\n");

        let refused = layers().expect_err("not a file of the global layer");

        let FilesError::Invalid { path, reason } = &refused else {
            panic!("{refused:?}");
        };
        assert_eq!(path, &file);
        assert!(reason.contains("[held]"), "{reason}");
        assert!(reason.contains("only the global layer"), "{reason}");
        std::fs::remove_file(&file).unwrap();
    }
    assert_eq!(layers().unwrap().effective().unwrap().held(), None);
}

/// The layer would be passed over, and with it what it keeps out.
#[test]
fn a_layer_that_is_a_link_leading_nowhere_is_refused_and_not_taken_for_none() {
    let scratch = Scratch::new("profiles");
    let home = home(&scratch);
    let global = home.config().join("harness/some-agent.toml");
    let of_project = home.project_config(&project()).join("harness");
    let role = "sentinel".parse().unwrap();
    let files = [global.clone(), of_project.join("some-agent.toml")];
    for file in files {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        symlink("nowhere", &file).unwrap();

        let refused = profiles::layers(&home, &project(), &role, "some-agent").unwrap_err();

        let FilesError::Unreadable { path, reason } = &refused else {
            panic!("{refused:?}");
        };
        assert_eq!(path, &file);
        assert!(reason.contains("leads nowhere"), "{reason}");
        let for_hosts = profiles::for_hosts(&home, "some-agent");
        assert_eq!(for_hosts.is_err(), file == global, "{for_hosts:?}");
        std::fs::remove_file(&file).unwrap();
    }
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
        effort: None,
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
