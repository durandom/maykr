//! The adapter against the tool itself.
//!
//! `MAYKR_TEST_DCG` names the program by its whole path; `skip` leaves these
//! tests out. Without it they fail: a guard nobody tested must not look like
//! one that passed.
//!
//! The tool judges words. No test here runs a command it asks about, and the
//! home the tool is given is a throwaway one.

mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use maykr_core::guard::{NoAnswer, Question, Stance, Verdict};
use maykr_core::{Guard, GuardRules};
use maykr_git_lab::Scratch;
use maykr_guard_dcg::{DcgGuard, RULES_FILE, rules_file, shipped};
use maykr_testkit::guard_contract::GuardBench;
use support::{TOOL_ENV, skipped, tool};

/// The worktree of the Session the table is about: in a dot directory of a
/// home, where a clean directory counts only inside of it. It does not have
/// to be there.
const WORKTREE: &str = "/home/x/.trees/p1";

/// The table: the word the tool must say, and the command.
const TABLE: &str = include_str!("table.txt");

fn table() -> Vec<(&'static str, String)> {
    let lines = TABLE.lines();
    let lines = lines.filter(|line| !line.is_empty() && !line.starts_with('#'));
    let table = lines.map(|line| {
        let (word, command) = line.split_once(" | ").expect("a word and a command");
        let command = command.replace(r"\\", "\0").replace(r"\n", "\n");
        (word, command.replace('\0', "\\"))
    });
    table.collect()
}

/// The guard with rules of its own, a home and a place to ask from.
struct Place {
    scratch: Scratch,
    tool: PathBuf,
}

impl Place {
    fn new(what: &str) -> Self {
        let scratch = Scratch::new(what);
        for dir in ["home", "work", "guard"] {
            fs::create_dir(scratch.path().join(dir)).expect("a directory");
        }
        fs::create_dir(scratch.path().join("work/src")).expect("a directory");
        for file in ["home/notes.txt", "work/a.rs", "work/src/a.rs"] {
            fs::write(scratch.path().join(file), "x").expect("a file");
        }
        let tool = tool().expect("the test runs only with the tool");
        Self { scratch, tool }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.scratch.path().join(name)
    }

    fn rules(&self) -> PathBuf {
        self.path("guard").join(RULES_FILE)
    }

    fn guard(&self, rules: &GuardRules, worktree: &Path) -> DcgGuard {
        let text = rules_file(rules, Some(worktree)).expect("valid rules");
        fs::write(self.rules(), text).expect("the rules");
        DcgGuard::new(&self.tool, self.path("guard"), Some(self.path("home")))
    }

    /// The guard as a Session gets it that nobody configured.
    fn shipped(&self) -> DcgGuard {
        self.guard(&shipped(), Path::new(WORKTREE))
    }

    fn ask(&self, guard: &DcgGuard, command: &str) -> Result<Verdict, NoAnswer> {
        guard.ask(&Question {
            command: command.to_owned(),
            dir: self.path("work"),
        })
    }
}

/// The name of the rule that stops a command, or `go`.
fn word(judged: &Result<Verdict, NoAnswer>) -> String {
    match judged {
        Ok(Verdict::Go) => "go".to_owned(),
        Ok(Verdict::No { rule, .. }) => rule.clone(),
        Err(nothing) => nothing.to_string(),
    }
}

/// Leaves a test out where there is no tool to ask.
macro_rules! needs_the_tool {
    () => {
        if let Some(reason) = skipped() {
            return maykr_testkit::not_run(&reason);
        }
    };
}

/// The real guard on the bench of the contract.
struct Bench {
    place: Place,
    broken: bool,
    guard: Option<DcgGuard>,
}

impl GuardBench for Bench {
    fn guard(&mut self, rules: &GuardRules) -> &dyn Guard {
        let guard = self.place.guard(rules, &self.place.path("work"));
        if self.broken {
            fs::remove_file(self.place.rules()).expect("the rules were there");
        }
        self.guard.insert(guard)
    }

    fn dir(&self) -> PathBuf {
        self.place.path("work")
    }

    fn break_off(&mut self) {
        self.broken = true;
    }
}

maykr_testkit::guard_contract!(
    #[ignore = "full check: needs the real dcg"]
    || Box::new(Bench {
        place: Place::new("guard-contract"),
        broken: false,
        guard: None,
    }),
    unless skipped
);

#[test]
fn a_run_without_the_tool_is_no_success() {
    // `cargo test` keeps to itself what a test says that passes.
    let again = |tool: Option<&str>| {
        let mut run = Command::new(std::env::current_exe().expect("this program"));
        run.args(["--exact", "an_everyday_command_may_run"]);
        run.arg("--include-ignored");
        run.env_remove(TOOL_ENV).env_remove("MAYKR_TEST_NOT_RUN");
        run.envs(tool.map(|tool| (TOOL_ENV, tool)));
        run.output().expect("it runs")
    };
    for tool in [None, Some(""), Some("dcg"), Some("/nowhere/dcg")] {
        let ran = again(tool);
        let said = String::from_utf8_lossy(&ran.stdout);
        assert!(!ran.status.success(), "{tool:?}: {said}");
        assert!(said.contains("MAYKR_TEST_DCG=skip"), "{tool:?}: {said}");
    }
    assert!(again(Some("skip")).status.success());
}

#[test]
#[ignore = "full check: needs the real dcg"]
fn every_command_of_the_table_is_judged_as_written() {
    needs_the_tool!();
    let place = Place::new("guard-table");
    let guard = place.shipped();
    let table = table();
    assert!(table.len() > 400, "{} lines", table.len());

    let mut wrong = Vec::new();
    for (expected, command) in &table {
        let said = word(&place.ask(&guard, command));
        if said != *expected {
            wrong.push(format!("{command:?}: {said}, not {expected}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    eprintln!("{} commands were judged as written", table.len());
}

#[test]
#[ignore = "full check: needs the real dcg"]
fn every_command_a_refusal_names_may_run() {
    needs_the_tool!();
    let place = Place::new("guard-instead");
    let guard = place.shipped();
    let mut named = 0;
    for (_, command) in table() {
        let Ok(Verdict::No { rule, instead, .. }) = place.ask(&guard, &command) else {
            continue;
        };
        for way in instead {
            // What stands in `<…>` is for the agent to fill in.
            let filled: String = way
                .split('<')
                .enumerate()
                .map(|(at, part)| match part.split_once('>') {
                    Some((_, rest)) if at > 0 => format!("x1{rest}"),
                    _ => part.to_owned(),
                })
                .collect();
            assert!(!filled.contains(['<', '>']), "{way}");
            let judged = place.ask(&guard, &filled);
            assert_eq!(judged, Ok(Verdict::Go), "{rule} names {way:?}");
            named += 1;
        }
    }
    assert!(named > 100, "{named} commands were named");
}

#[test]
#[ignore = "full check: needs the real dcg"]
fn no_refusal_names_the_tool_or_a_way_past_it() {
    needs_the_tool!();
    let place = Place::new("guard-words");
    let guard = place.shipped();
    let mut refused = 0;
    for (_, command) in table() {
        let Ok(Verdict::No { why, instead, .. }) = place.ask(&guard, &command) else {
            continue;
        };
        refused += 1;
        let said = format!("{why}\n{}", instead.join("\n")).to_lowercase();
        for word in [
            "dcg",
            "approv",
            "manual",
            "the user to",
            "allow",
            "overrid",
            "bypass",
            "config",
            ".toml",
        ] {
            assert!(!said.contains(word), "{command:?} is told {word:?}: {said}");
        }
        assert!(
            !why.is_empty() && !why.ends_with('.'),
            "{command:?}: {why:?}"
        );
        assert!(why.chars().count() < 320, "{command:?}: {why:?}");
    }
    assert!(refused > 200, "{refused} commands were refused");
}

#[test]
#[ignore = "full check: needs the real dcg"]
fn nothing_left_by_1_0_opens_a_rule() {
    needs_the_tool!();
    let place = Place::new("guard-leftovers");
    let list = |rule: &str| {
        format!("[[allow]]\nrule = \"{rule}\"\nreason = \"by hand\"\nadded_by = \"a person\"\n")
    };
    let open = "[packs]\ndisabled = [\"core.git\"]\n[policy.rules]\n\"core.git:reset-hard\" = \"log\"\n[overrides]\nallow = [\"git reset --hard\"]\n";
    // In the home, where 1.0 had them, and in the repository, where an
    // agent could put them.
    for (dir, file, text) in [
        ("home/.config/dcg", "config.toml", open.to_owned()),
        (
            "home/.config/dcg",
            "allowlist.toml",
            list("core.git:reset-hard"),
        ),
        ("home/.dcg", "config.toml", open.to_owned()),
        ("home/.dcg", "allowlist.toml", list("core.git:reset-hard")),
        ("work", ".dcg.toml", open.to_owned()),
        ("work/.dcg", "allowlist.toml", list("core.git:reset-hard")),
        ("work/.git", "HEAD", "ref: refs/heads/main\n".to_owned()),
    ] {
        let dir = place.path(dir);
        fs::create_dir_all(&dir).expect("a directory");
        fs::write(dir.join(file), text).expect("a file");
    }
    let guard = place.shipped();
    let judged = place.ask(&guard, "git reset --hard");
    assert_eq!(word(&judged), "core.git:reset-hard");

    // One in the place that is ours is not ours either.
    let ours = place.path("guard/dcg");
    fs::create_dir(&ours).expect("a directory");
    fs::write(ours.join("allowlist.toml"), list("core.git:reset-hard")).expect("a file");
    let judged = place.ask(&guard, "git reset --hard");
    assert!(judged.is_err(), "{judged:?}");
}

#[test]
#[ignore = "full check: needs the real dcg"]
fn rules_the_tool_cannot_read_are_no_answer_and_say_what_is_wrong() {
    needs_the_tool!();
    let place = Place::new("guard-broken-rules");
    let guard = place.shipped();
    for (text, wrong) in [
        (Some("[packs\n"), "line 1"),
        (Some("[packs]\nenabled = 1\n"), "line 2"),
        (
            Some("[policy.rules]\n\"core.git:reset-hard\" = \"open\"\n"),
            "`open`",
        ),
        (None, "does not exist"),
    ] {
        match text {
            Some(text) => fs::write(place.rules(), text).expect("the rules"),
            None => fs::remove_file(place.rules()).expect("the rules"),
        }
        for command in ["git status", "git reset --hard"] {
            let judged = place.ask(&guard, command);
            let NoAnswer { reason } = judged.expect_err("nothing to judge with");
            assert!(reason.starts_with("its rules cannot be read: "), "{reason}");
            assert!(reason.contains(wrong), "{reason}");
            let place = place.rules().display().to_string();
            assert!(
                !reason.contains(&place) && !reason.contains("dcg"),
                "{reason}"
            );
        }
    }
}

#[test]
#[ignore = "full check: needs the real dcg"]
fn a_long_command_is_judged_to_its_end() {
    needs_the_tool!();
    let place = Place::new("guard-long");
    // A build for tests reads slowly, and this is no test of the time.
    let guard = place.shipped().within(Duration::from_secs(60));
    let long = "echo one more line\n".repeat(20_000);
    assert_eq!(place.ask(&guard, &long), Ok(Verdict::Go));
    let judged = place.ask(&guard, &format!("{long}git reset --hard"));
    assert!(matches!(judged, Ok(Verdict::No { .. })), "{judged:?}");
}

#[test]
#[ignore = "full check: needs the real dcg"]
fn a_worktree_below_the_home_of_its_session_is_open_and_the_one_beside_it_is_not() {
    needs_the_tool!();
    let place = Place::new("guard-home");
    place.guard(&shipped(), Path::new(WORKTREE));
    // An invented home. The tool lets every whole path below a temporary
    // directory go, and a test has no other place.
    let guard = DcgGuard::new(&place.tool, place.path("guard"), Some("/home/x".into()));
    for (command, said) in [
        ("echo x > ~/.trees/p1/out.txt", "go"),
        (
            "echo x > ~/.trees/p2/out.txt",
            "core.filesystem:redirect-truncate-root-home",
        ),
        ("rm -rf ~/.trees/p1/target", "go"),
        (
            "rm -rf ~/.trees/p2/target",
            "core.filesystem:rm-rf-root-home",
        ),
    ] {
        assert_eq!(word(&place.ask(&guard, command)), said, "{command}");
    }
}

#[test]
#[ignore = "full check: needs the real dcg"]
fn a_rule_that_only_warns_can_be_closed_and_a_group_can_be_left_out() {
    needs_the_tool!();
    let place = Place::new("guard-stances");
    let mut rules = shipped();
    rules
        .rules
        .insert("core.git:stash-drop".to_owned(), Stance::Stop);
    rules.packs.remove("system.processes");
    let guard = place.guard(&rules, Path::new(WORKTREE));

    let judged = place.ask(&guard, "git stash drop");
    assert_eq!(word(&judged), "core.git:stash-drop");
    assert_eq!(place.ask(&guard, "pkill node"), Ok(Verdict::Go));
    // The groups that are always on need no name.
    let judged = place.ask(
        &place.guard(&GuardRules::default(), Path::new(WORKTREE)),
        "rm -rf src",
    );
    assert_eq!(word(&judged), "core.filesystem:rm-rf-general");
}
