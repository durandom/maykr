//! Folder trust for a user on an Arena that is not the daemon's host,
//! against a double with a file system of its own.

mod support;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use maykr_core::harness_config::{ConfigError, Differs, Host, Profile, Trusted};
use maykr_core::{ArenaExec, ArenaName, Call, ExecError, HarnessConfig, Ran};
use maykr_daemon::ArenaFiles;
use maykr_daemon::tools::LocalExec;
use maykr_harness_claude::ArenaHarness;
use maykr_harness_claude::trust::{state_file, trusts};
use maykr_testkit::FarArena;
use serde_json::{Value as Json, json};
use support::{Scratch, harness, object, state_and_trusted};

fn triton() -> ArenaName {
    "triton".parse().unwrap()
}

struct Stage {
    _scratch: Scratch,
    far: FarArena,
    host: Host,
    harness: ArenaHarness,
}

/// The login a state file may hold. No test shows it.
const LOGIN: &str = "a-login-of-the-test";

impl Stage {
    fn new() -> Self {
        let scratch = Scratch::new("far");
        let root = scratch.dir("far");
        let exec = LocalExec::new(triton(), scratch.dir("far/home/agent"));
        let prefix = format!("/maykr-far-h-{}", std::process::id());
        let far = FarArena::new(Rc::new(exec), &root, &prefix).forbid(&scratch.dir("daemon"));
        let host = Host {
            home: far.path("home/agent"),
        };
        let files = ArenaFiles::new(Rc::new(far.clone()), triton());
        let stage = Self {
            _scratch: scratch,
            far,
            host,
            harness: ArenaHarness::on(harness(), files),
        };
        stage.write_state(&json!({"b": 1, "oauth": LOGIN, "projects": {}}).to_string());
        stage
    }

    fn state_there(&self) -> PathBuf {
        self.far.real(&state_file(&self.host))
    }

    fn write_state(&self, text: &str) {
        std::fs::write(self.state_there(), text).unwrap();
    }

    /// A directory there, as the daemon knows it.
    fn dir(&self, name: &str) -> PathBuf {
        let dir = self.far.path(name);
        std::fs::create_dir_all(self.far.real(&dir)).unwrap();
        dir
    }

    fn trust(&self, dir: &Path) -> Result<Trusted, ConfigError> {
        self.harness.trust(&self.host, dir)
    }

    fn trusted(&self, dir: &Path) -> bool {
        trusts(&object(&self.state_there()), dir.to_str().unwrap())
    }

    /// What lies in the home there beside the state file.
    fn left(&self) -> usize {
        let home = self.far.real(&self.host.home);
        std::fs::read_dir(home).unwrap().count() - 1
    }
}

#[test]
fn a_directory_there_is_trusted_there_and_the_rest_of_the_state_stays() {
    let stage = Stage::new();
    let dir = stage.dir("work/tree");
    let sub = stage.dir("work/tree/sub");
    std::fs::create_dir(stage.far.real(&dir).join(".git")).unwrap();

    assert_eq!(stage.trust(&sub), Ok(Trusted::New));

    // The top of the working tree, by the name the Arena has for it.
    assert!(stage.trusted(&dir) && !stage.trusted(&sub));
    let state = object(&stage.state_there());
    assert_eq!((&state["b"], &state["oauth"]), (&json!(1), &json!(LOGIN)));
    let mode = std::fs::metadata(stage.state_there()).unwrap();
    assert_eq!(mode.permissions().mode() & 0o777, 0o600);
    assert_eq!(stage.left(), 0, "no lock and no half file stays");
    let before = std::fs::read_to_string(stage.state_there()).unwrap();
    assert_eq!(stage.trust(&sub), Ok(Trusted::Already));
    assert_eq!(
        std::fs::read_to_string(stage.state_there()).unwrap(),
        before
    );
    assert!(!stage.far.leaked());
    // The state may hold a login: it stands in no argument.
    for call in stage.far.calls() {
        assert!(!format!("{:?}{:?}", call.args, call.env).contains(LOGIN));
    }
}

#[test]
fn trust_there_adds_its_entry_and_changes_no_other_byte() {
    let stage = Stage::new();
    let dir = stage.dir("work");
    let (before, expected) = state_and_trusted(&dir);
    for end in ["", "\n", "\r\n\n"] {
        stage.write_state(&(before.clone() + end));

        assert_eq!(stage.trust(&dir), Ok(Trusted::New));

        let after = std::fs::read_to_string(stage.state_there()).unwrap();
        assert_eq!(after, expected.clone() + end);
    }
}

#[test]
fn a_state_there_that_cannot_be_written_into_safely_is_left_and_the_answer_says_why() {
    let stage = Stage::new();
    let dir = stage.dir("work");
    // What a command says arrives as text: a byte that is none would come
    // back as another character. The second has as many bytes either way.
    let cases: [(&[u8], &str); 4] = [
        (b"{\"projects\": {}, \"projects\": {}}", "twice"),
        (b"{\"a\": \"\xff\", \"projects\": {}}", "byte for byte"),
        (
            b"{\"a\": \"\xf0\x9f\xa6\", \"projects\": {}}",
            "byte for byte",
        ),
        (b"{\"a\": \"\\ud83e\", \"projects\": {}}", "not JSON"),
    ];
    for (state, why) in cases {
        std::fs::write(stage.state_there(), state).unwrap();

        let refused = stage.trust(&dir).unwrap_err();

        assert!(refused.to_string().contains(why), "{refused}");
        assert!(matches!(refused, ConfigError::Unreadable { .. }));
        assert_eq!(std::fs::read(stage.state_there()).unwrap(), state);
        assert_eq!(stage.left(), 0);
    }
}

#[test]
fn a_worktree_there_is_trusted_as_itself_and_as_its_main_checkout() {
    let stage = Stage::new();
    let main = stage.dir("src/app");
    let tree = stage.dir("trees/fix");
    let gitdir = stage.dir("src/app/.git/worktrees/fix");
    let text = format!("gitdir: {}\n", gitdir.display());
    std::fs::write(stage.far.real(&tree).join(".git"), text).unwrap();

    assert_eq!(stage.trust(&tree), Ok(Trusted::New));

    assert!(stage.trusted(&tree) && stage.trusted(&main));
    assert_eq!(stage.trust(&tree), Ok(Trusted::Already));
}

#[test]
fn a_user_there_whose_harness_never_ran_and_a_broken_state_are_left_alone() {
    let stage = Stage::new();
    let dir = stage.dir("work");
    for broken in ["{broken", "[]", r#"{"projects": []}"#] {
        stage.write_state(broken);
        let refused = stage.trust(&dir).unwrap_err();
        assert!(
            matches!(refused, ConfigError::Unreadable { .. }),
            "{refused:?}"
        );
        assert_eq!(
            std::fs::read_to_string(stage.state_there()).unwrap(),
            broken
        );
    }
    std::fs::remove_file(stage.state_there()).unwrap();
    let refused = stage.trust(&dir).unwrap_err().to_string();
    assert!(refused.contains("has not been run"), "{refused}");
    assert!(!stage.state_there().exists());
    let home = stage.host.home.clone();
    stage.write_state("{}");
    assert!(matches!(
        stage.trust(&home),
        Err(ConfigError::Refused { .. })
    ));
}

#[test]
fn an_arena_that_is_away_is_no_trust() {
    let stage = Stage::new();
    let dir = stage.dir("work");
    stage.far.away(true);
    let refused = stage.trust(&dir).unwrap_err().to_string();
    assert!(refused.contains("off the network"), "{refused}");
    // Its configuration cannot be looked at either, and that is said.
    let drift = stage.harness.drift(&Profile::default(), &stage.host);
    assert!(
        drift.is_err_and(|error| error.to_string().contains("off the network")),
        "it was away"
    );
}

#[test]
fn what_differs_on_the_arena_is_told_and_nothing_is_written_there() {
    let stage = Stage::new();
    let mut profile = Profile::parse(
        "instructions = \"For a Session.\"\nsecret = [\"apiKeyHelper\"]\n\
         [managed]\nmodel = \"opus\"\ntui = \"default\"\ncopyOnSelect = true\n\
         [fleeting]\ntheme = \"dark\"\n[held]\ntool = [\"statusLine\"]\n",
    )
    .unwrap();
    profile.set_host_text("Be brief.\n");
    let there = |name: &str| stage.far.real(&stage.host.home.join(name));

    // Never set up: that is no "nothing differs".
    std::fs::remove_dir_all(there(".claude")).ok();
    let refused = stage.harness.drift(&profile, &stage.host).unwrap_err();
    assert!(refused.to_string().contains("not been set up"), "{refused}");

    std::fs::create_dir_all(there(".claude")).unwrap();
    let settings = "{\"model\": \"haiku\", \"apiKeyHelper\": \"SECRET\", \"other\": \"SECRET\", \
         \"statusLine\": {}}";
    std::fs::write(there(".claude/settings.json"), settings).unwrap();
    stage.write_state("{\"copyOnSelect\": true, \"oauthAccount\": \"SECRET\"}");
    let calls = stage.far.calls().len();

    let drift = stage.harness.drift(&profile, &stage.host).unwrap();

    let told: Vec<(&str, &Differs)> = (drift.iter())
        .map(|drift| (drift.key.as_str(), &drift.how))
        .collect();
    let changed = Differs::Changed {
        wanted: "\"opus\"".to_owned(),
        found: "\"haiku\"".to_owned(),
    };
    assert_eq!(
        told,
        [
            ("model", &changed),
            ("theme", &Differs::Missing),
            ("tui", &Differs::Missing),
            ("other", &Differs::Undeclared),
            ("instructions", &Differs::Missing),
        ]
    );
    assert!(!format!("{drift:?}").contains("SECRET"));
    let settings_now = std::fs::read_to_string(there(".claude/settings.json")).unwrap();
    assert_eq!(settings_now, settings);
    assert!(!there(".claude/CLAUDE.md").exists());
    let asked = &stage.far.calls()[calls..];
    assert!(asked.iter().all(|call| call.stdin.is_none()));
    // Written it is not.
    let refused = stage.harness.apply(&profile, &stage.host);
    assert!(matches!(refused, Err(ConfigError::Refused { .. })));
}

/// The program there writes its state just before the daemon does, so
/// often.
struct Busy(FarArena, PathBuf, std::cell::Cell<u32>);

impl ArenaExec for Busy {
    fn run(&self, arena: &ArenaName, call: &Call) -> Result<Ran, ExecError> {
        if call.stdin.is_some() && self.2.get() > 0 {
            self.2.set(self.2.get() - 1);
            let mut state = Json::Object(object(&self.1));
            state["counter"] = json!(self.2.get() + 100);
            std::fs::write(&self.1, state.to_string()).unwrap();
        }
        self.0.run(arena, call)
    }
}

#[test]
fn what_the_program_writes_in_between_is_never_lost() {
    for (times, wins) in [(1, true), (9, false)] {
        let stage = Stage::new();
        let dir = stage.dir("work");
        let busy = Busy(stage.far.clone(), stage.state_there(), times.into());
        let files = ArenaFiles::new(Rc::new(busy), triton());
        let trusted = ArenaHarness::on(harness(), files).trust(&stage.host, &dir);

        assert_eq!(trusted.is_ok(), wins, "{trusted:?}");
        assert_eq!(stage.trusted(&dir), wins);
        let state = object(&stage.state_there());
        assert!(state["counter"].as_u64().unwrap() >= 100, "{times}");
        assert_eq!(state["oauth"], json!(LOGIN));
        assert_eq!(stage.left(), 0);
    }
}

#[test]
fn trust_that_the_last_try_brings_is_seen() {
    let stage = Stage::new();
    let dir = stage.dir("work");
    let busy = Busy(stage.far.clone(), stage.state_there(), 2.into());
    let files = ArenaFiles::new(Rc::new(busy), triton());

    let trusted = ArenaHarness::on(harness(), files).trust(&stage.host, &dir);

    assert_eq!(trusted, Ok(Trusted::New));
    assert!(stage.trusted(&dir));
}

#[test]
#[ignore = "full check: waits for seconds of real time"]
fn a_lock_the_program_holds_there_is_not_broken() {
    let stage = Stage::new();
    let dir = stage.dir("work");
    let lock = stage.far.real(&stage.host.home).join(".claude.json.lock");
    std::fs::create_dir(&lock).unwrap();

    let refused = stage.trust(&dir).unwrap_err().to_string();

    assert!(refused.contains("holds its lock"), "{refused}");
    assert!(lock.is_dir() && !stage.trusted(&dir));
}

mod the_harness_of_this_host {
    use super::support::Bench;
    use maykr_core::harness_config::{Host, Key, Rendered, Value};
    use maykr_core::{HarnessConfig, harness_config::Trusted};
    use maykr_harness_claude::ArenaHarness;
    use maykr_testkit::harness_config_contract::{ConfigBench, Keys};

    use std::path::{Path, PathBuf};

    /// The bench of the plain harness, asked through the Arena's.
    struct Here(Bench, ArenaHarness);

    impl ConfigBench for Here {
        fn config(&self) -> &dyn HarnessConfig {
            &self.1
        }
        fn keys(&self) -> Keys {
            ConfigBench::keys(&self.0)
        }
        fn host(&mut self) -> Host {
            self.0.host()
        }
        fn found(&self, host: &Host, key: &Key) -> Option<Value> {
            self.0.found(host, key)
        }
        fn put(&mut self, host: &Host, key: &Key, value: &Value) {
            self.0.put(host, key, value);
        }
        fn instructions(&self, host: &Host) -> Option<String> {
            self.0.instructions(host)
        }
        fn put_instructions(&mut self, host: &Host, text: &str) {
            self.0.put_instructions(host, text);
        }
        fn break_settings(&mut self, host: &Host) {
            self.0.break_settings(host);
        }
        fn session_dir(&mut self) -> PathBuf {
            ConfigBench::session_dir(&mut self.0)
        }
        fn rendered(&self, rendered: &Rendered, key: &Key) -> Option<Value> {
            self.0.rendered(rendered, key)
        }
        fn work_dir(&mut self) -> PathBuf {
            self.0.work_dir()
        }
        fn trusted(&self, host: &Host, dir: &Path) -> bool {
            self.0.trusted(host, dir)
        }
    }

    maykr_testkit::harness_config_contract!(|| Box::new(Here(
        Bench::new(),
        ArenaHarness::here(super::harness())
    )));

    #[test]
    fn it_trusts_on_this_disk() {
        let mut bench = Bench::new();
        let (host, dir) = (bench.host(), bench.work_dir());
        let harness = ArenaHarness::here(super::harness());
        assert_eq!(harness.trust(&host, &dir), Ok(Trusted::New));
        assert!(bench.trusted(&host, &dir));
    }
}
