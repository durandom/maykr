//! The configuration of a user on an Arena that is not the daemon's host,
//! against a double with a file system of its own.

mod support;

use std::cell::Cell;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use maykr_core::harness_config::{ConfigError, Differs, Host, Profile, Trusted};
use maykr_core::{ArenaExec, ArenaName, Call, ExecError, HarnessConfig, Ran};
use maykr_daemon::ArenaFiles;
use maykr_daemon::tools::LocalExec;
use maykr_harness_codex::ArenaHarness;
use maykr_harness_files::checkout::cksum;
use maykr_testkit::FarArena;
use support::{SETTINGS, Scratch, at, harness, settings_of, table, trusts};

fn elsewhere() -> ArenaName {
    "elsewhere".parse().unwrap()
}

struct Stage {
    _scratch: Scratch,
    far: FarArena,
    host: Host,
    harness: ArenaHarness,
}

impl Stage {
    /// A user there with these settings.
    fn new(settings: &str) -> Self {
        let scratch = Scratch::new("far");
        let root = scratch.dir("far");
        let exec = LocalExec::new(elsewhere(), scratch.dir("far/home/agent"));
        let prefix = format!("/maykr-far-x-{}", std::process::id());
        let far = FarArena::new(Rc::new(exec), &root, &prefix).forbid(&scratch.dir("daemon"));
        let host = Host {
            home: far.path("home/agent"),
        };
        let files = ArenaFiles::new(Rc::new(far.clone()), elsewhere());
        let stage = Self {
            _scratch: scratch,
            far,
            host,
            harness: ArenaHarness::on(harness(), files),
        };
        std::fs::create_dir(stage.there(".codex")).unwrap();
        std::fs::write(stage.file(), settings).unwrap();
        stage
    }

    /// A file of the user, where this host has it.
    fn there(&self, name: &str) -> PathBuf {
        self.far.real(&self.host.home.join(name))
    }

    fn file(&self) -> PathBuf {
        self.far.real(&settings_of(&self.host))
    }

    fn settings(&self) -> String {
        std::fs::read_to_string(self.file()).unwrap()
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

    /// The same, with somebody there who is busy.
    fn trust_beside(
        &self,
        busy: impl ArenaExec + 'static,
        dir: &Path,
    ) -> Result<Trusted, ConfigError> {
        let files = ArenaFiles::new(Rc::new(busy), elsewhere());
        ArenaHarness::on(harness(), files).trust(&self.host, dir)
    }

    fn trusts(&self, dir: &Path) -> bool {
        trusts(&self.file(), dir)
    }

    /// What lies beside the settings there.
    fn beside(&self) -> usize {
        std::fs::read_dir(self.there(".codex")).unwrap().count() - 1
    }
}

fn entry(dir: &Path) -> String {
    format!(
        "[projects.\"{}\"]\ntrust_level = \"trusted\"\n",
        dir.display()
    )
}

#[test]
fn trust_on_another_host_is_appended_there() {
    let stage = Stage::new(SETTINGS);
    std::fs::set_permissions(stage.file(), PermissionsExt::from_mode(0o640)).unwrap();
    let main = stage.dir("src/app");
    let gitdir = stage.dir("src/app/.git/worktrees/fix");
    let tree = stage.dir("trees/fix");
    let link = format!("gitdir: {}\n", gitdir.display());
    std::fs::write(stage.far.real(&tree).join(".git"), link).unwrap();

    let sub = stage.dir("trees/fix/docs");
    assert_eq!(stage.trust(&sub), Ok(Trusted::New));

    // The main checkout, by the name that host has for it, and no other
    // byte: the file stays the one it was.
    assert_eq!(stage.settings(), format!("{SETTINGS}\n{}", entry(&main)));
    assert!(stage.trusts(&main));
    let mode = std::fs::metadata(stage.file()).unwrap().permissions();
    assert_eq!(mode.mode() & 0o777, 0o640);
    assert_eq!(stage.beside(), 0, "no lock and no half file stays");
    let before = stage.settings();
    assert_eq!(stage.trust(&tree), Ok(Trusted::Already));
    assert_eq!(stage.settings(), before);
    assert!(!stage.far.leaked());
    // The settings may hold a login: it stands in no argument.
    for call in stage.far.calls() {
        assert!(!format!("{:?}{:?}", call.args, call.env).contains("SECRET"));
    }
}

#[test]
fn a_missing_file_is_made_there_with_the_entry_alone() {
    let stage = Stage::new("");
    let dir = stage.dir("a \"b\" $(c) 'd'");
    let quoted = entry(&dir).replace("a \"b\"", "a \\\"b\\\"");
    // An empty one is as good as none.
    assert_eq!(stage.trust(&dir), Ok(Trusted::New));
    assert_eq!(stage.settings(), quoted);
    std::fs::remove_file(stage.file()).unwrap();

    assert_eq!(stage.trust(&dir), Ok(Trusted::New));

    assert_eq!(stage.settings(), quoted);
    assert!(stage.trusts(&dir));
    let mode = std::fs::metadata(stage.file()).unwrap().permissions();
    assert_eq!(mode.mode() & 0o777, 0o600);
    assert_eq!(stage.beside(), 0);
}

#[test]
fn settings_there_that_cannot_take_an_entry_are_left_and_the_answer_says_why() {
    let stage = Stage::new("");
    let dir = stage.dir("work");
    let untrusted = entry(&dir).replace("trusted", "untrusted");
    // What a command says arrives as text: a byte that is none would come
    // back as another character.
    let cases: [(&[u8], &str); 5] = [
        (b"key = SECRET\n", "not TOML"),
        (b"a = \"\xff\"\n", "byte for byte"),
        (b"projects = {}\n", "in one line"),
        (b"projects = 1\n", "not shaped"),
        (untrusted.as_bytes(), "untrusted"),
    ];
    for (settings, why) in cases {
        std::fs::write(stage.file(), settings).unwrap();

        let refused = stage.trust(&dir).unwrap_err().to_string();

        assert!(refused.contains(why), "{refused}");
        assert!(!refused.contains("SECRET"), "{refused}");
        assert_eq!(std::fs::read(stage.file()).unwrap(), settings);
        assert_eq!(stage.beside(), 0);
    }
    // A link that leads nowhere is not made up.
    std::fs::remove_file(stage.file()).unwrap();
    let theirs = stage.there("dotfiles.toml");
    symlink(&theirs, stage.file()).unwrap();
    let refused = stage.trust(&dir).unwrap_err().to_string();
    assert!(refused.contains("leads nowhere"), "{refused}");
    assert!(!theirs.exists());
    // One that leads somewhere stays, and the file behind it is written.
    std::fs::write(&theirs, "a = 1\n").unwrap();
    assert_eq!(stage.trust(&dir), Ok(Trusted::New));
    assert!(stage.file().is_symlink() && trusts(&theirs, &dir));
    // The home itself, and a user who has no such harness.
    let home = stage.host.home.clone();
    assert!(matches!(
        stage.trust(&home),
        Err(ConfigError::Refused { .. })
    ));
    std::fs::remove_dir_all(stage.there(".codex")).unwrap();
    let refused = stage.trust(&dir).unwrap_err().to_string();
    assert!(refused.contains("not been set up"), "{refused}");
    assert!(!stage.there(".codex").exists());
}

/// Somebody there writes the settings just before the daemon does, so
/// often.
struct Busy {
    far: FarArena,
    file: PathBuf,
    times: Cell<u32>,
    /// He writes when the daemon has compared the file already.
    late: bool,
    text: String,
}

impl ArenaExec for Busy {
    fn run(&self, arena: &ArenaName, call: &Call) -> Result<Ran, ExecError> {
        let mut call = call.clone();
        let appends = (call.stdin.iter()).any(|text| text.contains("trust_level"));
        if appends && self.times.get() > 0 {
            self.times.set(self.times.get() - 1);
            let now = format!("n = {}\n{}", self.times.get(), self.text);
            std::fs::write(&self.file, &now).unwrap();
            if self.late {
                let sum = call.args.len() - 2;
                call.args[sum] = cksum(now.as_bytes());
            }
        }
        self.far.run(arena, &call)
    }
}

fn busy(stage: &Stage, times: u32, late: bool, text: &str) -> Busy {
    Busy {
        far: stage.far.clone(),
        file: stage.file(),
        times: times.into(),
        late,
        text: text.to_owned(),
    }
}

#[test]
fn what_somebody_there_writes_in_between_is_never_lost() {
    for (times, wins) in [(1, true), (2, true), (9, false)] {
        let stage = Stage::new("n = 0\n");
        let dir = stage.dir("work");

        let trusted = stage.trust_beside(busy(&stage, times, false, "a = 1\n"), &dir);

        assert_eq!(trusted.is_ok(), wins, "{trusted:?}");
        assert_eq!(stage.trusts(&dir), wins);
        if let Err(error) = trusted {
            assert!(error.to_string().contains("keeps writing"), "{error}");
        }
        let settings = table(&stage.file());
        assert!(at(&settings, &["a"]).is_some(), "{times}");
        assert_eq!(stage.beside(), 0);
    }
}

/// Twice the same table, and the program there would read nothing of the
/// file any more.
#[test]
fn an_entry_somebody_there_writes_at_the_same_moment_does_not_stay_twice() {
    let stage = Stage::new("");
    let dir = stage.dir("work");

    let trusted = stage.trust_beside(busy(&stage, 1, true, &entry(&dir)), &dir);

    assert_eq!(trusted, Ok(Trusted::New));
    assert_eq!(stage.settings(), format!("n = 0\n{}", entry(&dir)));
    assert_eq!(stage.beside(), 0);
}

#[test]
fn a_lock_vega_holds_there_is_not_broken() {
    let stage = Stage::new("");
    let dir = stage.dir("work");
    let lock = stage.there(".codex/config.toml.vega.lock");
    std::fs::create_dir(&lock).unwrap();

    let refused = stage.trust(&dir).unwrap_err().to_string();

    assert!(refused.contains("holds its lock"), "{refused}");
    assert!(lock.is_dir() && stage.settings().is_empty());

    // One older than a minute was left behind by a program that is gone.
    let long_ago = SystemTime::now() - Duration::from_secs(180);
    std::fs::File::open(&lock)
        .unwrap()
        .set_modified(long_ago)
        .unwrap();
    assert_eq!(stage.trust(&dir), Ok(Trusted::New));
    assert!(!lock.exists());

    // Who is trusted already needs none.
    std::fs::create_dir(&lock).unwrap();
    assert_eq!(stage.trust(&dir), Ok(Trusted::Already));
    assert!(lock.is_dir());
}

#[test]
fn an_arena_that_is_away_is_no_trust_and_no_nothing_differs() {
    let stage = Stage::new("");
    let dir = stage.dir("work");
    stage.far.away(true);
    for refused in [
        stage.trust(&dir).map(|_| ()),
        stage
            .harness
            .drift(&Profile::default(), &stage.host)
            .map(|_| ()),
    ] {
        let said = refused.expect_err("it was away").to_string();
        assert!(said.contains("off the network"), "{said}");
    }
}

#[test]
fn what_differs_there_is_told_and_nothing_is_written_there() {
    let stage =
        Stage::new("model = \"a\"\nother = \"SECRET\"\n[mcp_servers.x]\ntoken = \"SECRET\"\n");
    let mut profile = Profile::parse(
        "instructions = \"For a Session.\"\nsecret = [\"mcp_servers\"]\n\
         [managed]\nmodel = \"b\"\n[fleeting]\n\"tui.theme\" = \"dracula\"\n[held]\n",
    )
    .unwrap();
    profile.set_host_text("Be brief.\n");
    let other = ".codex/AGENTS.override.md";
    std::fs::write(stage.there(other), "SECRET\n").unwrap();
    let before = stage.settings();
    let calls = stage.far.calls().len();

    let drift = stage.harness.drift(&profile, &stage.host).unwrap();

    let told: Vec<(&str, &Differs)> = (drift.iter())
        .map(|drift| (drift.key.as_str(), &drift.how))
        .collect();
    let changed = Differs::Changed {
        wanted: "\"b\"".to_owned(),
        found: "\"a\"".to_owned(),
    };
    assert_eq!(
        told,
        [
            ("model", &changed),
            ("tui.theme", &Differs::Missing),
            ("other", &Differs::Undeclared),
            ("instructions", &Differs::Missing),
            ("instructions", &Differs::Undeclared),
        ]
    );
    assert_eq!(drift[4].file, stage.host.home.join(other));
    assert!(!format!("{drift:?}").contains("SECRET"));
    assert_eq!((stage.settings(), stage.beside()), (before, 1));
    let asked = &stage.far.calls()[calls..];
    assert!(asked.iter().all(|call| call.stdin.is_none()));
    // Written it is not, and that is said.
    let refused = stage.harness.apply(&profile, &stage.host).unwrap_err();
    assert!(refused.to_string().contains("elsewhere"), "{refused}");
    assert_eq!(stage.beside(), 1);
}

mod the_harness_of_this_host {
    use std::path::{Path, PathBuf};

    use maykr_core::harness_config::{Host, Key, Rendered, Value};
    use maykr_core::{Harness, HarnessConfig};
    use maykr_harness_codex::ArenaHarness;
    use maykr_testkit::harness_config_contract::{ConfigBench, Keys};
    use maykr_testkit::harness_contract::ask;

    use super::support::Bench;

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

    /// A plan looks at no disk, so it is the same for every Arena.
    #[test]
    fn it_plans_what_the_plain_harness_plans() {
        let mut bench = Bench::new();
        let ask = ask(&mut bench);
        let planned = ArenaHarness::here(super::harness()).plan(&ask).unwrap();
        assert_eq!(planned, super::harness().plan(&ask).unwrap());
    }
}
