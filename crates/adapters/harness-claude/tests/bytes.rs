//! What a writer of this crate leaves of a file it does not own whole:
//! every byte but those of its own entry. The state file belongs to a
//! program and to a person; the settings file to a person.
//!
//! No file here was taken from anywhere: they are made up, with everything
//! in them that a parser and a printer do not give back as it was.

mod support;

use std::path::{Path, PathBuf};

use maykr_core::HarnessConfig;
use maykr_core::harness_config::{ConfigError, Host, Profile, Setting, Trusted, Value};
use maykr_harness_claude::config::settings_file;
use maykr_harness_claude::trust::{STATE as STATE_FILE, state_file};
use maykr_harness_claude::{BACKUP, PROFILE};
use serde_json::json;
use support::{SHARED, STATE, Scratch, harness, key, one_project_more, state_and_trusted, text};

struct Stage {
    _scratch: Scratch,
    host: Host,
    dir: PathBuf,
}

impl Stage {
    fn new() -> Self {
        let scratch = Scratch::new("bytes");
        Self {
            host: scratch.host("home"),
            dir: scratch.dir("work"),
            _scratch: scratch,
        }
    }

    fn name(&self) -> &str {
        self.dir.to_str().unwrap()
    }

    fn trust(&self) -> Result<Trusted, ConfigError> {
        harness().trust(&self.host, &self.dir)
    }
}

fn read(file: &Path) -> String {
    std::fs::read_to_string(file).unwrap()
}

#[test]
fn trust_adds_its_entry_and_changes_no_other_byte() {
    let stage = Stage::new();
    let file = state_file(&stage.host);
    let (before, expected) = state_and_trusted(&stage.dir);
    std::fs::write(&file, &before).unwrap();

    assert_eq!(stage.trust(), Ok(Trusted::New));

    let after = read(&file);
    assert_eq!(after, expected);
    assert!(one_project_more(&before, &after, &stage.dir));
    assert_eq!(stage.trust(), Ok(Trusted::Already));
    assert_eq!(read(&file), expected);
}

#[test]
fn an_entry_without_trust_gets_that_one_value() {
    let stage = Stage::new();
    let file = state_file(&stage.host);
    // `@` is what changes: from the first to the second.
    for (shape, from, to) in [
        (
            r#"{"b": 1.10, "projects": {"DIR": {"z": 1e2, "hasTrustDialogAccepted": @, "a": 0.9817547999999999}, "/b": {}}}"#,
            "false",
            "true",
        ),
        (
            "{\n  \"projects\": {\n    \"DIR\": {\n      \"z\": 1.10@\n    },\n    \"/b\": {}\n  }\n}",
            "",
            ",\n      \"hasTrustDialogAccepted\": true",
        ),
        (
            "{\n  \"projects\": {\n    \"DIR\": {@}\n  },\n  \"a\": 1.10\n}\n",
            "",
            "\n      \"hasTrustDialogAccepted\": true\n    ",
        ),
    ] {
        let shape = shape.replace("DIR", stage.name());
        std::fs::write(&file, shape.replace('@', from)).unwrap();
        assert_eq!(stage.trust(), Ok(Trusted::New));
        assert_eq!(read(&file), shape.replace('@', to));
    }
    // The same name, written with an escape.
    let shape = r#"{"z":-0,"projects":{"DIR":{"hasTrustDialogAccepted":@}}}"#;
    let shape = shape.replace("DIR", &stage.name().replace('/', "\\/"));
    std::fs::write(&file, shape.replace('@', "false")).unwrap();
    assert_eq!(stage.trust(), Ok(Trusted::New));
    assert_eq!(read(&file), shape.replace('@', "true"));
}

#[test]
fn a_file_of_any_shape_keeps_it() {
    let stage = Stage::new();
    let file = state_file(&stage.host);
    // `@` is where the text goes that stands beside it.
    for (shape, put) in [
        // No projects yet.
        (
            "{\n  \"z\": 1.10,\n  \"a\": -0@\n}",
            ",\n  \"projects\": {\n    \"DIR\": {\n      \"hasTrustDialogAccepted\": true\n    }\n  }",
        ),
        // Projects, and none in them.
        (
            "{\n  \"projects\": {@},\n  \"a\": -0\n}",
            "\n    \"DIR\": {\n      \"hasTrustDialogAccepted\": true\n    }\n  ",
        ),
        (
            "{\n  \"projects\": {@\n  },\n  \"a\": -0\n}",
            "\n    \"DIR\": {\n      \"hasTrustDialogAccepted\": true\n    }",
        ),
        // Tabs, four spaces, the line ends of another system.
        (
            "{\n\t\"z\": 1e2,\n\t\"projects\": {\n\t\t\"/b\": {}@\n\t}\n}\n",
            ",\n\t\t\"DIR\": {\n\t\t\t\"hasTrustDialogAccepted\": true\n\t\t}",
        ),
        (
            "{\n    \"z\": 1e2,\n    \"projects\": {\n        \"/b\": {}@\n    }\n}\n\n",
            ",\n        \"DIR\": {\n            \"hasTrustDialogAccepted\": true\n        }",
        ),
        (
            "{\r\n  \"projects\": {\r\n    \"/b\": {}@\r\n  }\r\n}\r\n",
            ",\r\n    \"DIR\": {\r\n      \"hasTrustDialogAccepted\": true\r\n    }",
        ),
        // One line, tight and wide.
        (
            r#"{"z":1.10,"projects":{"/b":{"x":[1,{"y":"}"}]}@},"a":-0}"#,
            r#","DIR":{"hasTrustDialogAccepted":true}"#,
        ),
        (
            r#"{"z": 1.10, "projects": {"/b": {}@}, "a": -0}"#,
            r#", "DIR": {"hasTrustDialogAccepted": true}"#,
        ),
        // Nothing at all.
        (
            "{@}\n",
            r#""projects":{"DIR":{"hasTrustDialogAccepted":true}}"#,
        ),
        // Odd, and right all the same.
        (
            "\n { \"z\"  :1.10 , \"projects\"  :{ \"/b\" : { }@ } }\n",
            ",\"DIR\"  :{\"hasTrustDialogAccepted\"  :true}",
        ),
    ] {
        std::fs::write(&file, shape.replace('@', "")).unwrap();
        assert_eq!(stage.trust(), Ok(Trusted::New), "{shape}");
        let expected = shape.replace('@', &put.replace("DIR", stage.name()));
        assert_eq!(read(&file), expected);
        assert_eq!(stage.trust(), Ok(Trusted::Already), "{shape}");
    }
}

#[test]
fn a_name_that_needs_escapes_is_written_with_them() {
    let scratch = Scratch::new("bytes");
    let host = scratch.host("home");
    let dir = scratch.dir("a \"b\" \\ ü");
    std::fs::write(state_file(&host), r#"{"z":1.10,"projects":{"/b":{}}}"#).unwrap();

    assert_eq!(harness().trust(&host, &dir), Ok(Trusted::New));

    let after = read(&state_file(&host));
    let before = r#"{"z":1.10,"projects":{"/b":{}}}"#;
    assert!(one_project_more(before, &after, &dir), "{after}");
}

#[test]
fn a_worktree_and_its_main_checkout_are_two_entries_and_no_other_change() {
    let scratch = Scratch::new("bytes");
    let host = scratch.host("home");
    let main = scratch.dir("app");
    let gitdir = scratch.dir("app/.git/worktrees/fix");
    let tree = scratch.dir("fix");
    std::fs::write(tree.join(".git"), format!("gitdir: {}\n", gitdir.display())).unwrap();
    std::fs::write(state_file(&host), STATE.replace('@', "")).unwrap();

    assert_eq!(harness().trust(&host, &tree), Ok(Trusted::New));

    let entry = |dir: &Path| {
        let name = dir.display();
        format!(",\n    \"{name}\": {{\n      \"hasTrustDialogAccepted\": true\n    }}")
    };
    let expected = STATE.replace('@', &(entry(&tree) + &entry(&main)));
    assert_eq!(read(&state_file(&host)), expected);
}

/// The program holds the lock of its state file, writes the file in one
/// step and gives the lock back; `ours` runs from before that.
fn beside_the_program(file: &Path, theirs: &str, ours: impl FnOnce()) {
    let (new, lock) = (file.with_extension("new"), file.with_extension("json.lock"));
    std::fs::write(&new, theirs).unwrap();
    std::fs::create_dir(&lock).unwrap();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(300));
            std::fs::rename(&new, file).unwrap();
            std::fs::remove_dir(&lock).unwrap();
        });
        ours();
    });
    assert!(!lock.exists());
}

#[test]
fn what_the_program_writes_while_its_lock_is_waited_for_is_kept() {
    let stage = Stage::new();
    let file = state_file(&stage.host);
    let (theirs, expected) = state_and_trusted(&stage.dir);
    std::fs::write(&file, "{\"projects\": {}}").unwrap();
    beside_the_program(&file, &theirs, || {
        assert_eq!(stage.trust(), Ok(Trusted::New));
    });
    assert_eq!(read(&file), expected);

    // A key of the profile that the program keeps there.
    let profile = Profile::parse("[managed]\ncopyOnSelect = false\n[held]\n").unwrap();
    std::fs::write(&file, "{}").unwrap();
    beside_the_program(&file, "{\"counter\": 1.10}", || {
        let applied = harness().apply(&profile, &stage.host).unwrap();
        assert_eq!(applied.set, ["copyOnSelect"]);
    });
    assert_eq!(read(&file), "{\"counter\": 1.10, \"copyOnSelect\": false}");
    let kept = stage.host.home.join(format!("{STATE_FILE}{BACKUP}"));
    assert_eq!(read(&kept), "{\"counter\": 1.10}");
}

/// What cannot be written into without a guess, and a word of the answer.
fn unsafe_states(name: &str) -> Vec<(Vec<u8>, &'static str)> {
    let deep = format!("{{\"a\":{}{}}}", "[".repeat(200), "]".repeat(200));
    let mut all: Vec<(Vec<u8>, &str)> = [
        // Which of the two counts is the reader's choice.
        (r#"{"projects": {}, "projects": {}}"#.to_owned(), "twice"),
        (
            r#"{"projects": {"DIR": {}, "DIR": {}}}"#.to_owned(),
            "twice",
        ),
        (r#"{"projects": {"DIR": null}}"#.to_owned(), "not shaped"),
        (r#"{"projects": null}"#.to_owned(), "not shaped"),
        // Half a character: the program can write it, and no Rust text
        // can hold it.
        (
            r#"{"cut": "\ud83e", "projects": {}}"#.to_owned(),
            "not JSON",
        ),
        // A number that no program reads as what it says.
        (r#"{"n": 1e999, "projects": {}}"#.to_owned(), "not JSON"),
        ("{\"projects\": {},}".to_owned(), "not JSON"),
        ("{\"projects\": {}} x".to_owned(), "not JSON"),
        ("\u{feff}{\"projects\": {}}".to_owned(), "not JSON"),
        (String::new(), "not JSON"),
        (deep, "not JSON"),
    ]
    .into_iter()
    .map(|(state, why)| (state.replace("DIR", name).into_bytes(), why))
    .collect();
    all.push((b"{\"a\": \"\xff\", \"projects\": {}}".to_vec(), "UTF-8"));
    all
}

#[test]
fn a_file_that_cannot_be_written_into_safely_is_left_and_the_answer_says_why() {
    let stage = Stage::new();
    let file = state_file(&stage.host);
    for (state, why) in unsafe_states(stage.name()) {
        std::fs::write(&file, &state).unwrap();

        let refused = stage.trust().unwrap_err();

        let shown = String::from_utf8_lossy(&state);
        assert!(refused.to_string().contains(why), "{shown}: {refused}");
        assert!(matches!(refused, ConfigError::Unreadable { .. }));
        assert_eq!(std::fs::read(&file).unwrap(), state, "{shown}");
        let beside = std::fs::read_dir(&stage.host.home).unwrap().count();
        assert_eq!(beside, 2, "the state file and the harness's directory");
    }
}

#[test]
fn a_managed_key_changes_no_other_byte_of_the_settings_or_of_the_state() {
    let scratch = Scratch::new("bytes");
    let host = scratch.host("home");
    // What the first is before and the second after stands between `<|>`.
    let settings = "{\n    \"theme\": \"light\",\n    \"feedbackSurveyRate\": 0.9817547999999999,\n    \
         \"env\": {\n        \"Z\": \"\\u00e9\",\n        \"A\": \"1\"<|,\n        \
         \"DISABLE_AUTOUPDATER\": \"1\">\n    },\n    \"hooks\": <{\"Stop\": [1.10]}|{}>,\n    \
         \"big\": 123456789012345678901234567890<|,\n    \"sandbox\": {\n        \"network\": {\n            \
         \"ports\": [\n                1,\n                2\n            ]\n        }\n    }>\n}";
    let state = "{\"z\":134.77643979999993,\"copyOnSelect\":<true|false>,\"b\":-0,\"a\":{\"z\":1,\"a\":1e2}\
         <|,\"diffTool\":\"terminal\">}\n";
    let side = |text: &str, after: bool| {
        let mut out = String::new();
        for part in text.split('>') {
            let (same, choice) = part.split_once('<').unwrap_or((part, "|"));
            let (from, to) = choice.split_once('|').unwrap();
            out.push_str(same);
            out.push_str(if after { to } else { from });
        }
        out
    };
    std::fs::write(settings_file(&host), side(settings, false)).unwrap();
    std::fs::write(state_file(&host), side(state, false)).unwrap();
    let mut profile = Profile::parse(
        "[managed]\n\"env.DISABLE_AUTOUPDATER\" = \"1\"\nhooks = {}\ncopyOnSelect = false\n\
         \"sandbox.network.ports\" = [1, 2]\n[held]\n",
    )
    .unwrap();
    profile
        .declare(key("diffTool"), Setting::Fleeting(text("terminal")))
        .unwrap();

    harness().apply(&profile, &host).unwrap();

    assert_eq!(read(&settings_file(&host)), side(settings, true));
    assert_eq!(read(&state_file(&host)), side(state, true));
}

#[test]
fn of_a_settings_file_with_three_owners_only_our_key_changes() {
    let scratch = Scratch::new("bytes");
    let host = scratch.host("home");
    let file = settings_file(&host);
    let shipped = Profile::parse(PROFILE).unwrap();
    let ours = |value: &str| format!(",\n    \"DISABLE_AUTOUPDATER\": {value}");
    let after = SHARED.replace("OURS", &ours("\"1\""));

    // It is not there yet; or a hand has changed it.
    for before in [String::new(), ours("\"0\""), ours("{\"z\": 1.10}")] {
        std::fs::write(&file, SHARED.replace("OURS", &before)).unwrap();

        let applied = harness().apply(&shipped, &host).unwrap();

        assert_eq!(applied.set, ["env.DISABLE_AUTOUPDATER"]);
        assert_eq!(read(&file), after, "{before}");
        assert!(harness().apply(&shipped, &host).unwrap().is_nothing());
        assert_eq!(read(&file), after);
    }
}

#[test]
fn settings_that_cannot_be_written_into_safely_stop_the_whole_of_it() {
    let scratch = Scratch::new("bytes");
    let host = scratch.host("home");
    let settings = r#"{"env": {"A": "1"}, "env": {"B": "2"}}"#;
    std::fs::write(settings_file(&host), settings).unwrap();
    let state = "{\"copyOnSelect\": true, \"copyOnSelect\": true}";
    let profile = |text: &str| Profile::parse(text).unwrap();

    let env = profile("[managed]\n\"env.DISABLE_AUTOUPDATER\" = \"1\"\n[held]\n");
    let refused = harness().apply(&env, &host).unwrap_err();
    assert!(refused.to_string().contains("twice"), "{refused}");
    assert_eq!(read(&settings_file(&host)), settings);
    // The look says so too, and has no row that nobody can write.
    assert_eq!(harness().drift(&env, &host), Err(refused));

    // The state is looked at before the settings are written.
    std::fs::write(settings_file(&host), "{}").unwrap();
    std::fs::write(state_file(&host), state).unwrap();
    let both = profile("[managed]\ncopyOnSelect = false\ntheme = \"dark\"\n[held]\n");
    let refused = harness().apply(&both, &host).unwrap_err();
    assert!(refused.to_string().contains("twice"), "{refused}");
    assert_eq!(harness().drift(&both, &host), Err(refused));
    assert_eq!(read(&settings_file(&host)), "{}");
    assert_eq!(read(&state_file(&host)), state);
}

#[test]
fn a_number_that_is_as_declared_is_no_drift() {
    let scratch = Scratch::new("bytes");
    let host = scratch.host("home");
    let numbers = [
        0.981_754_799_999_999_9,
        134.776_439_799_999_93,
        0.300_000_000_000_000_04,
        5e-324,
    ];
    let mut profile = Profile::parse("[held]\n").unwrap();
    let all = numbers.iter().map(|number| Value::Float(*number)).collect();
    let all = Setting::Managed(Value::Array(all));
    profile.declare(key("numbers"), all).unwrap();
    let file = json!({ "numbers": numbers }).to_string();
    std::fs::write(settings_file(&host), &file).unwrap();

    assert_eq!(harness().drift(&profile, &host).unwrap(), []);
    assert!(harness().apply(&profile, &host).unwrap().is_nothing());
    assert_eq!(read(&settings_file(&host)), file);
}

#[test]
fn the_comparison_of_these_tests_sees_one_byte() {
    let dir = Path::new("/w");
    let (before, after) = state_and_trusted(dir);
    assert!(one_project_more(&before, &after, dir));
    for (from, to) in [
        ("0.9817547999999999", "0.9817548"),
        ("1e+21", "1e21"),
        ("\\/", "/"),
        ("  \"tips\": {},\n", ""),
        ("true\n    }", "true, \"x\": 1\n    }"),
        ("\"/w\"", "\"/v\""),
    ] {
        let wrong = after.replacen(from, to, 1);
        assert_ne!(wrong, after);
        assert!(!one_project_more(&before, &wrong, dir), "{from}");
    }
    assert!(!one_project_more(&before, &before, dir));
}
