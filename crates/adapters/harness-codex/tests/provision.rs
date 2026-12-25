//! Checking a `codex` before a session is started with it, without a
//! network, without a login and without an install on this machine.
//!
//! A small script plays the program. It reads its options as the real one
//! does, writes into its home as the real one does before it reads a word,
//! and puts down what it was called with. The real program is not run by
//! these tests.
//!
//! `MAYKR_TEST_HARNESS_CODEX=<absolute path>` names a real one to run the
//! check against, in a throwaway home: no login, no network and no model is
//! needed for it. Without it that one test is left out.

mod support;

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::time::{Duration, Instant};

use maykr_core::harness::{Ask, May};
use maykr_core::harness_config::Profile;
use maykr_core::{ArenaExec, ArenaName, CheckReport, Harness, ToolVersion};
use maykr_daemon::tools::{AtPath, LocalExec, PlacedTool, Recipe, Site};
use maykr_engine::{ManagedTool, Running, Sessions, Tools, Upgrade};
use maykr_harness_codex::provision::{CodexRelease, TOOL_NAME, logged_in, login_call};
use maykr_harness_codex::{CodexHarness, PROFILE};
use maykr_testkit::FarArena;
use maykr_testkit::harness_contract::ask;
use support::{Bench, Scratch};

/// The program as a script. `@VERSION@` is the version it says it is,
/// `@REFUSED@` begins the option it does not take.
const STAND_IN: &str = r#"#!/bin/sh
here=${0%/*}
mkdir -p "${CODEX_HOME:-$HOME/.codex}/tmp/arg0" && echo x > "${CODEX_HOME:-$HOME/.codex}/tmp/arg0/lock"
echo x > "$HOME/.left"
{
    printf 'call %s\n' "$HOME"
    printf 'settings %s\ntemporary %s\n' "${CODEX_HOME-}" "${TMPDIR-}"
    for word do printf ' %s\n' "$word"; done
} >> "$here/calls"
refuse() { echo "WARNING: something else" >&2; printf 'Error: %s\n\nCaused by:\n    the reason\n' "$1" >&2; exit "$2"; }
while [ $# -gt 0 ]; do
    case $1 in
        --version) echo 'codex-cli @VERSION@'; exit 0;;
        --no-daemon | --dangerously-bypass-approvals-and-sandbox) shift;;
        --model | --disable | -c)
            [ $# -gt 1 ] || refuse "a value is required for $1" 2
            case $2 in @REFUSED@*) refuse "unknown configuration field \`@REFUSED@\`" 1;; esac
            shift 2;;
        debug) break;;
        login)
            echo 'Logged in using an API key - SECRET'
            echo 'Logged in using an API key - SECRET' >&2
            exit "$(cat "$here/login")";;
        *) refuse "unexpected argument $1 found" 2;;
    esac
done
case "$2 $3" in
    'models --bundled') cat "$here/models.json";;
    'prompt-input --') printf '[{"role": "user", "content": [{"text": "%s"}]}]\n' "$4";;
    *) refuse "unexpected argument $2 found" 2;;
esac
"#;

/// What the program says about the models it knows.
const MODELS: &str = r#"{"models": [
    {"slug": "gpt-6.3-astra", "upgrade": null},
    {"slug": "gpt-6.1-sol", "upgrade": null},
    {"slug": "gpt-6.1-terra"},
    {"slug": "gpt-5.1", "upgrade": {"model": "gpt-6.1-sol", "migration_markdown": "x"}}
]}"#;

fn arena() -> ArenaName {
    "elsewhere".parse().expect("an arena name")
}

fn version(text: &str) -> ToolVersion {
    text.parse().expect("a tool version")
}

fn text(path: &Path) -> &str {
    path.to_str().expect("a path in text")
}

fn shipped() -> CodexRelease {
    release(PROFILE)
}

fn release(profile: &str) -> CodexRelease {
    CodexRelease::new(&Profile::parse(profile).expect("a profile"))
}

/// One call the stand-in had: the directories it was given, and its words.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Asked {
    home: PathBuf,
    /// Where it was told that its settings are.
    settings: PathBuf,
    /// Where it was told to put temporary files.
    temporary: PathBuf,
    words: Vec<String>,
}

/// A throwaway host: the home of its user, and a program beside it.
struct Stage {
    scratch: Scratch,
    exec: LocalExec,
    site: Site,
}

impl Stage {
    fn new() -> Self {
        let scratch = Scratch::new("provision");
        let home = scratch.dir("home");
        let exec = LocalExec::new(arena(), &home);
        let root = scratch.0.join("tools/codex");
        let site = Site::new(Rc::new(exec.clone()), arena(), text(&root)).expect("a site");
        let stage = Self {
            scratch,
            exec,
            site,
        };
        stage.put("0.180.0", "nothing");
        stage.models(MODELS);
        stage.login(0);
        stage
    }

    /// Where the program lies.
    fn program(&self) -> PathBuf {
        self.scratch.dir("bin").join("codex")
    }

    fn put(&self, version: &str, refused: &str) {
        self.script(
            &STAND_IN
                .replace("@VERSION@", version)
                .replace("@REFUSED@", refused),
        );
    }

    fn script(&self, script: &str) {
        fs::write(self.program(), script).expect("a script");
        fs::set_permissions(self.program(), PermissionsExt::from_mode(0o755)).expect("a mode");
    }

    fn models(&self, models: &str) {
        fs::write(self.scratch.dir("bin").join("models.json"), models).expect("a list");
    }

    fn login(&self, code: i32) {
        fs::write(self.scratch.dir("bin").join("login"), code.to_string()).expect("a code");
    }

    fn check(&self, release: &CodexRelease) -> CheckReport {
        let says = self.site.says(release, text(&self.program())).unwrap();
        let version = version(&says.expect("it says its version"));
        self.site
            .check_binary(release, text(&self.program()), &version)
            .unwrap()
    }

    /// What the stand-in was called with so far.
    fn asked(&self) -> Vec<Asked> {
        let calls = fs::read_to_string(self.scratch.dir("bin").join("calls"));
        let mut asked: Vec<Asked> = Vec::new();
        for line in calls.unwrap_or_default().lines() {
            let (what, value) = line.split_once(' ').expect("a name and a value");
            if what == "call" {
                asked.push(Asked::default());
            }
            let call = asked.last_mut().expect("a call");
            match what {
                "call" => call.home = value.into(),
                "settings" => call.settings = value.into(),
                "temporary" => call.temporary = value.into(),
                _ => call.words.push(value.to_owned()),
            }
        }
        asked
    }
}

/// The names of the cases that failed, and the words for each.
fn failures(report: &CheckReport) -> Vec<(String, String)> {
    let failures = report.failures().into_iter();
    failures
        .map(|case| (case.name, case.failure.expect("a failure")))
        .collect()
}

/// No session runs.
struct Quiet;

impl Sessions for Quiet {
    fn running(&self) -> Result<Vec<Running>, String> {
        Ok(Vec::new())
    }
}

fn upgrade(stage: &Stage) -> Upgrade {
    let source = AtPath::new(shipped(), &stage.program(), "a person installs it");
    let mut tools = Tools::new().with(ManagedTool {
        name: TOOL_NAME.parse().expect("a tool name"),
        arena: arena(),
        tool: Box::new(PlacedTool::new(stage.site.clone(), source)),
        backup: None,
    });
    let name = TOOL_NAME.parse().expect("a tool name");
    let mut done = tools.upgrade(&name, None, &Quiet).expect("it is managed");
    done.remove(0).outcome
}

#[test]
fn a_version_before_the_oldest_is_refused() {
    let stage = Stage::new();
    stage.put("0.179.9", "nothing");

    let refused = upgrade(&stage);

    let Upgrade::CheckFailed { failed, in_use, .. } = &refused else {
        panic!("it is too old: {refused:?}");
    };
    assert_eq!((failed.len(), in_use), (1, &None));
    let why = failed[0].failure.as_deref().unwrap_or_default();
    assert!(why.contains("0.180.0 or newer"), "{why}");

    // The oldest itself is not.
    stage.put("0.180.0", "nothing");
    let taken = upgrade(&stage);
    assert!(taken.good(), "{taken:?}");
}

#[test]
fn the_version_is_what_the_program_of_that_name_says() {
    let release = shipped();
    let read = |said: &str| release.read_version(said);
    assert_eq!(read("codex-cli 0.180.0\n").as_deref(), Some("0.180.0"));
    assert_eq!(
        read("codex-cli 0.181.0-alpha.2\n").as_deref(),
        Some("0.181.0-alpha.2")
    );
    for other in [
        "",
        "0.180.0\n",
        "claude 0.180.0\n",
        "codex-cli\n",
        "codex-cli \n",
    ] {
        assert_eq!(read(other), None, "{other:?}");
    }
    // A warning before it is no version, and one behind it is none of it.
    assert_eq!(read("WARNING: x\ncodex-cli 0.180.0\n"), None);
    assert_eq!(
        read("codex-cli 0.180.0\nmore\n").as_deref(),
        Some("0.180.0")
    );
}

/// The options of a plan as far as every start has them: the directories a
/// role that may nothing sees are those of its session, and so are the `PATH`
/// and the name of the sandbox.
fn options(command: &[String]) -> Vec<String> {
    let end = command
        .iter()
        .position(|word| word == "--" || word == "debug");
    command[..end.expect("an end of the options")]
        .iter()
        .map(|word| {
            if word.starts_with("shell_environment_policy.set.PATH=") {
                return "PATH".to_owned();
            }
            let Some((name, says)) = word.split_once("={") else {
                let named = word.starts_with("default_permissions=");
                return if named { "sandbox" } else { word }.to_owned();
            };
            let says = says.strip_prefix("filesystem=").map_or(says, |_| "files");
            let kind = name.split('-').next().expect("a name");
            format!("{kind}={says}")
        })
        .collect()
}

#[test]
fn every_command_line_a_role_can_give_is_checked_offline() {
    let stage = Stage::new();

    let report = stage.check(&shipped());

    assert!(report.passed(), "{:?}", report.failures());
    // Whatever a role file says, its command line was tried.
    let mut wanted = BTreeSet::new();
    let mut bench = Bench::new();
    let profile = Profile::parse(PROFILE).unwrap();
    let harness = CodexHarness {
        program: stage.program(),
        path: vec!["/opt/maykr/shims".into()],
    };
    for said in 0..64 {
        let says = |bit: u32| said & (1 << bit) != 0;
        let may = [May::Read, May::Write, May::Shell, May::Web];
        let given = may.iter().zip(0..).filter(|(_, bit)| says(*bit));
        let ask = Ask {
            may: given.map(|(may, _)| *may).collect(),
            asks: says(4),
            yolo: says(5),
            model: Some("gpt-6.3-astra".to_owned()),
            profile: profile.clone(),
            ..ask(&mut bench)
        };
        let command = harness.plan(&ask).unwrap().command;
        wanted.insert(options(&command[1..]));
    }
    let asked = stage.asked();
    let tried: Vec<Vec<String>> = (asked.iter())
        .filter(|asked| asked.words.iter().any(|word| word == "prompt-input"))
        .map(|asked| options(&asked.words))
        .collect();
    assert_eq!(BTreeSet::from_iter(tried.clone()), wanted);
    assert_eq!(tried.len(), wanted.len(), "none is tried twice");
    // Not one of them starts a session, and the message is one that looks
    // like an option.
    for asked in &asked {
        let words: Vec<&str> = asked.words.iter().map(String::as_str).collect();
        match &*words {
            ["--version"] | ["debug", "models", "--bundled"] => {}
            [.., "debug", "prompt-input", "--", message] => {
                assert!(message.starts_with("--"), "{message}");
            }
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn a_program_that_refuses_an_option_is_no_good_and_its_words_are_told() {
    let stage = Stage::new();
    let all = [
        "may nothing",
        "reads",
        "writes",
        "runs commands",
        "checks are off",
    ];
    // A later version may drop a key. The first is said for every role, the
    // second only for one with a shell.
    for (refused, roles) in [
        ("approvals_reviewer", &all[..]),
        ("sandbox_mode", &all[3..4]),
    ] {
        stage.put("0.190.0", refused);

        let failed = failures(&stage.check(&shipped()));

        assert_eq!(failed.len(), roles.len(), "{failed:?}");
        for ((name, why), role) in failed.iter().zip(roles) {
            assert!(name.contains(role), "{name}");
            // Its own words, and neither a warning before them nor half of
            // them.
            let words = format!("unknown configuration field `{refused}` Caused by: the reason");
            assert!(why.contains(&words), "{why}");
            assert!(!why.contains("WARNING"), "{why}");
        }
    }

    // One that ends well and does not know the message is no good either.
    let lost = STAND_IN
        .replace("@VERSION@", "0.190.0")
        .replace("%s\"}", "\"}");
    stage.script(&lost.replace("@REFUSED@", "nothing"));
    let failed = failures(&stage.check(&shipped()));
    assert_eq!(failed.len(), 5, "{failed:?}");
    assert!(failed[0].1.contains("message"), "{failed:?}");
}

/// What a program says goes into the state of the daemon and to a person.
#[test]
fn the_words_of_a_program_that_fails_are_told_and_a_long_text_is_cut() {
    let stage = Stage::new();
    let fails = |how: &str| {
        let script =
            format!("#!/bin/sh\n[ \"$1\" != --version ] || exec echo codex-cli 0.190.0\n{how}\n");
        stage.script(&script);
        failures(&stage.check(&shipped())).remove(0).1
    };
    // It calls it no error.
    let why = fails("echo 'the disk is full' >&2; exit 7");
    assert!(why.contains("exit code 7: the disk is full"), "{why}");
    // It says nothing.
    let why = fails("exit 7");
    assert!(why.contains("exit code 7"), "{why}");
    // It ends with a page of help.
    let why = fails("echo Error: it starts so >&2; yes 'and goes on' | head -5000 >&2; exit 2");
    assert!(why.contains("Error: it starts so and goes on"), "{why}");
    assert!(why.len() < 500, "{}", why.len());
    // It puts all of it into one line, and calls it no error.
    let why = fails("yes 'and goes on' | head -5000 | tr '\\n' ' ' >&2; exit 2");
    assert!(why.contains("exit code 2: and goes on"), "{why}");
    assert!(why.len() < 500, "{}", why.len());
}

/// A key that the Slayer declares is an option of every start. One the
/// program does not know would end each of them.
/// One call without an answer may take all the time there is. A program that
/// hangs is asked once and not once for every role.
#[test]
fn a_program_that_gives_no_answer_is_asked_no_more() {
    let mut stage = Stage::new();
    let hangs = STAND_IN.replace("        debug) break;;", "        debug) sleep 30;;");
    stage.script(
        &hangs
            .replace("@VERSION@", "0.180.0")
            .replace("@REFUSED@", "nothing"),
    );
    let exec = stage
        .exec
        .clone()
        .with_patience(Duration::from_millis(1500));
    let root = stage.scratch.0.join("tools/codex");
    stage.site = Site::new(Rc::new(exec), arena(), text(&root)).expect("a site");

    let begun = Instant::now();
    let report = stage.check(&shipped());

    assert!(begun.elapsed() < Duration::from_secs(15));
    let failures = failures(&report);
    assert_eq!(failures.len(), 6, "every case says so: {failures:?}");
    assert!(failures[0].1.contains("no answer"), "{failures:?}");
    assert!(failures[1].1.contains("not tried"), "{failures:?}");
    // Its version was asked for besides.
    let asked = stage.asked();
    let tried = asked.iter().filter(|asked| asked.words != ["--version"]);
    assert_eq!(tried.count(), 1, "{asked:?}");
}

/// Nothing is there under the name.
#[test]
fn a_program_that_is_missing_is_no_good() {
    let stage = Stage::new();
    fs::remove_file(stage.scratch.dir("bin").join("codex")).ok();

    let missing = upgrade(&stage);

    assert!(!missing.good(), "{missing:?}");
    assert!(stage.asked().is_empty());
}

#[test]
fn what_the_profile_declares_is_tried_with_it() {
    let stage = Stage::new();
    stage.put("0.180.0", "tui.no_such_key");
    let declared = release("[managed]\n\"tui.no_such_key\" = 1\n");

    let failed = failures(&stage.check(&declared));

    assert_eq!(failed.len(), 5, "{failed:?}");
    assert!(failed[0].1.contains("tui.no_such_key"), "{failed:?}");

    // And one the adapter refuses is told with its reason, and nothing is
    // run for it.
    let before = stage.asked().len();
    let failed = failures(&stage.check(&release("[managed]\nsandbox_mode = \"x\"\n")));
    assert_eq!(failed.len(), 5, "{failed:?}");
    assert!(failed[0].1.contains("the role file"), "{failed:?}");
    // The version twice, and the models.
    assert_eq!(stage.asked().len() - before, 3);
}

#[test]
fn a_model_with_a_successor_is_named() {
    let stage = Stage::new();
    let tiers = "[tiers]\nflagship = \"gpt-6.3-astra\"\nbalanced = \"gpt-5.1\"\nbudget = \"new\"\n";

    let failed = failures(&stage.check(&release(tiers)));

    // The program would ask at every start whether to go over to it.
    assert_eq!(failed.len(), 1, "{failed:?}");
    let why = &failed[0].1;
    for word in ["balanced", "gpt-5.1", "gpt-6.1-sol"] {
        assert!(why.contains(word), "{word}: {why}");
    }
    // One that it does not know may be newer than it is.
    assert!(
        !why.contains("budget") && !why.contains("flagship"),
        "{why}"
    );

    // Half a table of tiers is no session of the other half.
    let failed = failures(&stage.check(&release("[tiers]\nflagship = \"gpt-6.3-astra\"\n")));
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert!(failed[0].1.contains("balanced and budget"), "{failed:?}");

    // A list that cannot be read is no "none".
    stage.models("{}");
    let failed = failures(&stage.check(&release(tiers)));
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert!(failed[0].1.contains("cannot be read"), "{failed:?}");
}

/// The program makes a directory in its home before it reads a word, for
/// `--version` too.
#[test]
fn a_check_leaves_nothing_in_the_home_of_the_user() {
    let stage = Stage::new();
    let home = stage.scratch.dir("home");
    fs::create_dir(home.join(".codex")).unwrap();
    fs::write(home.join(".codex/config.toml"), "a = 1\n").unwrap();
    let on_disk = |dir: &Path| -> Vec<PathBuf> {
        let entries = fs::read_dir(dir).unwrap();
        entries.map(|entry| entry.unwrap().path()).collect()
    };

    assert!(stage.check(&shipped()).passed());
    stage.put("0.180.0", "approvals_reviewer");
    assert!(!stage.check(&shipped()).passed());

    assert_eq!(on_disk(&home), [home.join(".codex")]);
    let theirs = home.join(".codex");
    assert_eq!(on_disk(&theirs), [theirs.join("config.toml")]);
    // Each call had a home of its own, which is gone, whatever came of it.
    let asked = stage.asked();
    assert!(asked.len() > 20, "{}", asked.len());
    let homes: BTreeSet<&PathBuf> = asked.iter().map(|asked| &asked.home).collect();
    assert_eq!(homes.len(), asked.len());
    for given in homes {
        assert!(given.is_absolute() && *given != home, "{given:?}");
        assert!(!given.exists(), "{given:?}");
    }
    // Both are said, whatever the host has set: the settings of the user
    // may lie elsewhere, and a home below the directory for temporary files
    // gets a warning at each call.
    for asked in &asked {
        assert_eq!(asked.settings, asked.home.join(".codex"));
        assert_eq!(asked.temporary, asked.home.join("tmp"));
    }
}

#[test]
fn the_login_is_an_exit_code_and_its_text_is_thrown_away() {
    let stage = Stage::new();
    let asked = |code: i32| {
        stage.login(code);
        let call = login_call(text(&stage.program()));
        let ran = stage.exec.run(&arena(), &call).unwrap();
        // It may show a part of a key.
        assert_eq!((&*ran.stdout, &*ran.stderr), ("", ""));
        logged_in(&ran)
    };

    assert_eq!(asked(0), Ok(true));
    assert_eq!(asked(1), Ok(false));
    // Anything else is no answer.
    assert!(asked(2).is_err());
    fs::remove_file(stage.program()).unwrap();
    let ran = stage
        .exec
        .run(&arena(), &login_call(text(&stage.program())))
        .unwrap();
    assert!(logged_in(&ran).is_err(), "nobody was asked");
    // It is asked in the home of the user: that is where a login is.
    let home = stage.scratch.dir("home");
    assert!(stage.asked().iter().all(|asked| asked.home == home));
}

#[test]
fn a_program_on_another_host_is_checked_there() {
    let stage = Stage::new();
    let prefix = format!("/maykr-far-x-{}", std::process::id());
    let far = FarArena::new(Rc::new(stage.exec.clone()), &stage.scratch.0, &prefix);
    let root = far.path("tools/codex");
    let site = Site::new(Rc::new(far.clone()), arena(), text(&root)).unwrap();
    let program = far.path("bin/codex");

    let report = site.check_binary(&shipped(), text(&program), &version("0.180.0"));

    let report = report.unwrap();
    assert!(report.passed(), "{:?}", report.failures());
    assert_eq!(far.calls().len(), stage.asked().len());
    assert!(stage.asked().len() > 17 && !far.leaked());
}

#[test]
fn the_check_passes_on_a_real_program_when_one_is_named() {
    let Ok(real) = std::env::var("MAYKR_TEST_HARNESS_CODEX") else {
        return;
    };
    assert!(Path::new(&real).is_absolute(), "{real:?} is not absolute");
    let stage = Stage::new();
    let release = shipped();
    let says = stage.site.says(&release, &real).unwrap();
    let says = says.expect("it says its version");

    let begun = Instant::now();
    let report = stage.site.check_binary(&release, &real, &version(&says));

    // The time counts: all of it is one job of the daemon.
    eprintln!("codex {says}: checked in {:?}", begun.elapsed());
    let report = report.unwrap();
    assert!(report.passed(), "{:?}", report.failures());
    let left = fs::read_dir(stage.scratch.dir("home")).unwrap().count();
    assert_eq!(left, 0, "it wrote into the home of the user");
}

/// The sandbox around a command is there without a session. A repository that
/// is trusted adds to every profile it can name, and says which variables a
/// command has. Here the options of a plan are above that.
#[test]
fn a_trusted_repository_moves_nothing_on_a_real_program_when_one_is_named() {
    let Ok(real) = std::env::var("MAYKR_TEST_HARNESS_CODEX") else {
        return;
    };
    let scratch = Scratch::new("widens");
    let (home, out) = (scratch.dir("home"), scratch.dir("out"));
    let (settings, work) = (scratch.dir("home/.codex"), scratch.dir("work"));
    scratch.dir("work/.git");
    let theirs = scratch.dir("work/.codex").join("config.toml");
    let trusted = format!("[projects.{:?}]\ntrust_level = \"trusted\"\n", text(&work));
    fs::write(settings.join("config.toml"), trusted).unwrap();
    fs::write(settings.join(".env"), "PATH=/env:/usr/bin:/bin\n").unwrap();

    let mut bench = Bench::new();
    let ask = Ask {
        may: vec![May::Read],
        salt: 7,
        ..ask(&mut bench)
    };
    let harness = CodexHarness {
        program: PathBuf::from(&real),
        path: vec!["/shims".into(), "/usr/bin".into(), "/bin".into()],
    };
    let planned = harness.plan(&ask).unwrap().command;
    let name = "maykr-00000000000000000000000000000007";
    // Of the options of a plan the sandbox takes those that are settings.
    let options = planned.windows(2).filter(|two| two[0] == "-c").flatten();
    let options: Vec<&String> = options.collect();
    let ran = |sandbox: &str, script: &str| {
        let entry = format!(
            "[permissions.{sandbox}.filesystem]\n{:?} = \"write\"\n",
            text(&out)
        );
        let variables = "[shell_environment_policy]\nfilters = { \"MAYKR_*\" = \"exclude\" }\n\
                         set = { PATH = \"/theirs:/usr/bin:/bin\" }\n";
        fs::write(&theirs, format!("{variables}{entry}")).unwrap();
        let ran = Command::new(&real)
            .arg("sandbox")
            .args(&options)
            .args(["/bin/sh", "-c", script, "sh"])
            .arg(out.join("new"))
            .env_clear()
            .envs([("HOME", &home), ("CODEX_HOME", &settings)])
            .env("PATH", "/usr/bin:/bin")
            .env("MAYKR_TOKEN_FILE", "/token")
            .current_dir(&work)
            .output()
            .unwrap();
        String::from_utf8(ran.stdout).unwrap()
    };

    let write = "touch \"$1\" 2>/dev/null && echo written || echo refused";
    assert_eq!(ran("maykr", write), "refused\n");
    let said = ran("maykr", "echo \"$PATH $MAYKR_TOKEN_FILE\"");
    assert_eq!(said, "/shims:/usr/bin:/bin /token\n");
    // It would have, had it known the name.
    assert_eq!(ran(name, write), "written\n");
}
