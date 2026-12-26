//! The tool asked on an Arena: whether it judges at all, and whether it
//! knows the names a configuration uses. Asking writes nothing there.
//!
//! Most of it runs against scripts in the place of the tool; the last two
//! tests ask the tool itself (`MAYKR_TEST_DCG`, see `support`).

mod support;

use std::path::Path;

use maykr_core::guard::Stance;
use maykr_core::{ArenaExec, ArenaName, Call, GuardRules, Ran};
use maykr_daemon::tools::LocalExec;
use maykr_git_lab::Scratch;
use maykr_guard_dcg::{judges, shipped, unknown};
use support::{skipped, stand_in, tool};

/// Runs a command as the daemon does on an Arena, in a home of its own.
fn on_an_arena(home: &Path) -> impl FnMut(&Call) -> Result<Ran, String> + use<> {
    let arena: ArenaName = "second".parse().expect("an arena name");
    let exec = LocalExec::new(arena.clone(), home);
    move |call| exec.run(&arena, call).map_err(|error| error.to_string())
}

fn text(path: &Path) -> &str {
    path.to_str().expect("a path in text")
}

/// Whether a script with this body is a guard.
fn judged(body: &str) -> Result<(), String> {
    let scratch = Scratch::new("guard-there");
    let tool = stand_in(scratch.path(), body);
    judges(text(&tool), &mut on_an_arena(&scratch.path().join("home")))
}

const GOES: &str = r#"echo '{"schema_version":1,"dcg_version":"0.18.1","command":"git status","decision":"allow"}'"#;

const STOPS: &str = r#"echo '{"schema_version":1,"dcg_version":"0.18.1","command":"git reset --hard","decision":"deny","rule_id":"core.git:reset-hard","reason":"It is gone."}'; exit 1"#;

/// A script that answers one of the two questions with each of these.
fn answers(status: &str, reset: &str) -> String {
    format!("read -r command\ncase $command in\n'git status') {status};;\n*) {reset};;\nesac")
}

#[test]
fn a_guard_lets_one_command_go_and_stops_the_other() {
    assert_eq!(judged(&answers(GOES, STOPS)), Ok(()));

    let all_go = GOES.replace("git status", "git reset --hard");
    let error = judged(&answers(GOES, &all_go)).expect_err("it stops nothing");
    assert_eq!(error, "it lets `git reset --hard` go");

    let all_stop = STOPS.replace("git reset --hard\"", "git status\"");
    let error = judged(&answers(&all_stop, STOPS)).expect_err("it stops everything");
    assert_eq!(error, "it stops `git status`");

    let error = judged("echo ok").expect_err("it says nothing");
    assert!(error.contains("nobody can read"), "{error}");
}

#[test]
fn a_tool_that_is_not_there_is_no_guard() {
    let scratch = Scratch::new("guard-nowhere");
    let missing = scratch.path().join("nothing");
    let mut run = on_an_arena(&scratch.path().join("home"));
    judges(text(&missing), &mut run).expect_err("there is no program");
    unknown(&shipped(), text(&missing), &mut run).expect_err("there is no program");
    // Nor is one whose Arena cannot be reached.
    let mut away = |_: &Call| Err("nobody is there".to_owned());
    assert_eq!(
        judges(text(&missing), &mut away),
        Err("nobody is there".to_owned())
    );
}

#[test]
fn it_is_asked_with_its_own_rules_and_nothing_of_the_place() {
    let scratch = Scratch::new("guard-bare");
    let note = "{ /usr/bin/env; printf '%s\\n' \"$@\"; } > \"$0.asked\"";
    let tool = stand_in(scratch.path(), &format!("{note}\n{}", answers(GOES, STOPS)));
    let mut run = on_an_arena(&scratch.path().join("home"));
    // As a login on the Arena may set it.
    let mut run = |call: &Call| run(&call.clone().env("DCG_BYPASS", "1"));
    assert_eq!(judges(text(&tool), &mut run), Ok(()));

    let asked = std::fs::read_to_string(tool.with_extension("asked")).expect("what it was asked");
    assert!(!asked.contains("DCG_BYPASS"), "{asked}");
    for line in [
        "HOME=/nonexistent",
        "XDG_CONFIG_HOME=/nonexistent",
        "DCG_ALLOWLIST_SYSTEM_PATH=",
        "/dev/null",
        "--stdin",
    ] {
        assert!(asked.lines().any(|asked| asked == line), "{line}: {asked}");
    }
}

fn rules(packs: &[&str], names: &[&str]) -> GuardRules {
    GuardRules {
        packs: packs.iter().map(|pack| (*pack).to_owned()).collect(),
        rules: names
            .iter()
            .map(|name| ((*name).to_owned(), Stance::Let))
            .collect(),
        ..GuardRules::default()
    }
}

/// A script that lists its rules. Two of its groups are always on.
const LISTS: &str = r#"case "$*" in
"--robot packs") echo '{"packs":[{"id":"core.git","enabled":true},{"id":"core.filesystem","enabled":true},
    {"id":"strict_git","enabled":false},{"id":"system.processes","enabled":false}]}';;
"--robot pack info core.git --json") echo '{"destructive_patterns":[{"name":"reset-hard"}]}';;
"--robot pack info core.filesystem --json") echo '{"destructive_patterns":[]}';;
"--robot pack info strict_git --json") echo '{"destructive_patterns":[{"name":"rebase"}]}';;
*) exit 1;;
esac"#;

#[test]
fn a_rule_of_a_group_that_is_not_on_is_told() {
    let scratch = Scratch::new("guard-off");
    let tool = stand_in(scratch.path(), LISTS);
    let mut run = on_an_arena(&scratch.path().join("home"));
    let mut told = |rules: &GuardRules| unknown(rules, text(&tool), &mut run);

    // The tool would take it in silence, and stop nothing.
    let off = rules(&[], &["core.git:reset-hard", "strict_git:rebase"]);
    let said = "strict_git:rebase counts for nothing: its group is not on".to_owned();
    assert_eq!(told(&off), Ok(vec![said]));
    let on = rules(&["strict_git"], &["strict_git:rebase"]);
    assert_eq!(told(&on), Ok(Vec::new()));
}

#[test]
fn names_the_tool_does_not_know_are_told() {
    let scratch = Scratch::new("guard-names");
    let tool = stand_in(scratch.path(), LISTS);
    let mut run = on_an_arena(&scratch.path().join("home"));
    let mut told = |rules: &GuardRules| unknown(rules, text(&tool), &mut run);

    let known = rules(
        &["system.processes"],
        &[
            "core.git:reset-hard",
            // It answers with these and does not list them.
            "core.filesystem:rm-recursive-general",
            "core.filesystem:rm-bare-glob",
            // It lists none about the scripts of other languages.
            "heredoc.python:os_remove",
        ],
    );
    assert_eq!(told(&known), Ok(Vec::new()));

    let slips = rules(
        &["system.proceses", "containers"],
        &[
            "core.git:reset-hrad",
            "core.gti:reset-hard",
            "reset-hard",
            "heredoc.pythn:os_remove",
            "heredoc.python",
        ],
    );
    assert_eq!(
        told(&slips),
        Ok(vec![
            "no group of rules is called containers".to_owned(),
            "no group of rules is called system.proceses".to_owned(),
            "no rule is called core.git:reset-hrad".to_owned(),
            "no rule is called core.gti:reset-hard".to_owned(),
            "no rule is called heredoc.pythn:os_remove".to_owned(),
            "no rule is called heredoc.python".to_owned(),
            "no rule is called reset-hard".to_owned(),
        ])
    );
}

#[test]
fn a_list_nobody_can_read_is_said_and_is_no_empty_list() {
    let scratch = Scratch::new("guard-lists");
    let mut run = on_an_arena(&scratch.path().join("home"));
    let failed = r#"echo '{"packs":[]}'; exit 3"#;
    // Whether its groups are on, it does not say.
    let half = r#"echo '{"packs":[{"id":"core.git"}]}'"#;
    for body in ["echo ok", "echo '{}'", "exit 3", failed, half] {
        let tool = stand_in(scratch.path(), body);
        let error = unknown(&shipped(), text(&tool), &mut run).expect_err(body);
        assert!(error.contains("groups"), "{error}");
    }
}

#[test]
#[ignore = "full check: needs the real dcg"]
fn the_tool_itself_is_a_guard_by_its_own_rules() {
    if let Some(reason) = skipped() {
        return maykr_testkit::not_run(&reason);
    }
    let scratch = Scratch::new("guard-real-there");
    let tool = tool().expect("the tool");
    let mut run = on_an_arena(&scratch.path().join("home"));
    assert_eq!(judges(text(&tool), &mut run), Ok(()));
}

#[test]
#[ignore = "full check: needs the real dcg"]
fn the_tool_itself_knows_every_name_of_the_shipped_rules_and_of_the_table() {
    if let Some(reason) = skipped() {
        return maykr_testkit::not_run(&reason);
    }
    let scratch = Scratch::new("guard-real-names");
    let tool = tool().expect("the tool");
    let mut run = on_an_arena(&scratch.path().join("home"));
    let mut rules = shipped();
    for line in include_str!("table.txt").lines() {
        if let Some((rule, _)) = line.split_once(" | ").filter(|(word, _)| *word != "go") {
            rules.rules.insert(rule.to_owned(), Stance::Stop);
        }
    }
    assert!(rules.rules.len() > 50, "{:?}", rules.rules);
    assert_eq!(unknown(&rules, text(&tool), &mut run), Ok(Vec::new()));

    rules.packs.insert("containers.dockr".to_owned());
    for slip in ["core.git:branch-delet", "strict_git:rebase"] {
        rules.rules.insert(slip.to_owned(), Stance::Stop);
    }
    assert_eq!(
        unknown(&rules, text(&tool), &mut run),
        Ok(vec![
            "no group of rules is called containers.dockr".to_owned(),
            "no rule is called core.git:branch-delet".to_owned(),
            "strict_git:rebase counts for nothing: its group is not on".to_owned(),
        ])
    );
}
