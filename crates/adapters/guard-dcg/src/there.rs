//! The tool asked on an Arena, by commands that only look: whether it is a
//! guard at all, and whether what a configuration says counts for it.
//!
//! It is asked without a rules file and without a home, so nothing has to be
//! written there first, and nothing that lies there has a say.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use maykr_core::guard::Verdict;
use maykr_core::{Call, GuardRules, Ran};
use serde_json::Value;

use crate::read;

/// Runs one command on the Arena the tool is on. An error says why it could
/// not be run there.
pub type Run<'a> = dyn FnMut(&Call) -> Result<Ran, String> + 'a;

/// The two commands that show that a guard answers, and whether each may
/// run. To ask about them runs neither. The one that may needs no rule, the
/// one that may not needs no rules file.
pub const TRIAL: [(&str, bool); 2] = [("git status", true), ("git reset --hard", false)];

/// The file that says nothing.
const NO_RULES: &str = "/dev/null";

/// Rules the tool answers with and does not list.
const UNLISTED: &[&str] = &[
    "core.filesystem:powershell-remove-item-recursive",
    "core.filesystem:rm-bare-glob",
    "core.filesystem:rm-bare-glob-root",
    "core.filesystem:rm-protected-file",
    "core.filesystem:rm-recursive-general",
    "core.filesystem:rm-recursive-root-home",
    "core.filesystem:rm-recursive-unverified",
];

/// The groups about scripts that stand in a command, by their language. The
/// tool lists neither them nor their rules.
const SCRIPTS: &[&str] = &[
    "heredoc.bash",
    "heredoc.go",
    "heredoc.javascript",
    "heredoc.perl",
    "heredoc.php",
    "heredoc.posix",
    "heredoc.powershell",
    "heredoc.python",
    "heredoc.ruby",
    "heredoc.shell",
    "heredoc.typescript",
];

/// The tool with these words, and with nothing of the environment there.
fn call(tool: &str, words: &[&str]) -> Call {
    let mut args = vec![
        "-i",
        "HOME=/nonexistent",
        "XDG_CONFIG_HOME=/nonexistent",
        "DCG_ALLOWLIST_SYSTEM_PATH=",
        tool,
    ];
    args.extend(words);
    Call::new("/usr/bin/env", &args)
}

/// Whether the program `tool` there is a guard: by its own rules it lets the
/// first command of `TRIAL` go and stops the second. An error says what it
/// did in the place of that.
pub fn judges(tool: &str, run: &mut Run<'_>) -> Result<(), String> {
    TRIAL
        .iter()
        .try_for_each(|(command, may_run)| judged(tool, command, *may_run, run))
}

/// One question of the trial.
pub(crate) fn judged(
    tool: &str,
    command: &str,
    may_run: bool,
    run: &mut Run<'_>,
) -> Result<(), String> {
    let words = [
        "--robot",
        "test",
        "--dialect",
        "posix",
        "--config",
        NO_RULES,
        "--stdin",
    ];
    let ran = run(&call(tool, &words).stdin(&format!("{command}\n")))?;
    match read(command, Path::new(NO_RULES), ran.code, &ran.stdout) {
        Ok(Verdict::Go) if !may_run => Err(format!("it lets `{command}` go")),
        Ok(Verdict::No { .. }) if may_run => Err(format!("it stops `{command}`")),
        Ok(_) => Ok(()),
        Err(nothing) => Err(nothing.reason),
    }
}

/// What the rules say in vain, each in a sentence: the names the tool does
/// not know, and the rules of a group that is not on. The tool itself takes
/// both in silence, and they protect nothing. An error says why the tool could
/// not be asked.
///
/// Ask about the rules a Session will have, with those of its Project laid
/// over: a Project may speak of a group that is on for all. Of a rule about
/// scripts the group is looked at alone, since the tool names none of them.
pub fn unknown(rules: &GuardRules, tool: &str, run: &mut Run<'_>) -> Result<Vec<String>, String> {
    let name = |entry: &Value, key: &str| entry.get(key)?.as_str().map(str::to_owned);
    // Each group, and whether it is on without being named.
    let ran = run(&call(tool, &["--robot", "packs"]))?;
    let groups: BTreeMap<String, bool> = entries(&ran, "packs", |group| {
        Some((name(group, "id")?, group.get("enabled")?.as_bool()?))
    })
    .ok_or("the tool does not name its groups of rules")?;
    let missing = rules
        .packs
        .iter()
        .filter(|pack| !groups.contains_key(*pack));
    let mut told: Vec<String> = missing
        .map(|pack| format!("no group of rules is called {pack}"))
        .collect();

    let mut listed: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for rule in rules.rules.keys() {
        let (group, title) = rule.split_once(':').unwrap_or((rule, ""));
        let of_a_script = SCRIPTS.contains(&group) && !title.is_empty();
        if of_a_script || UNLISTED.contains(&rule.as_str()) {
            continue;
        }
        if groups.contains_key(group) && !listed.contains_key(group) {
            let ran = run(&call(tool, &["--robot", "pack", "info", group, "--json"]))?;
            let titles = entries(&ran, "destructive_patterns", |rule| name(rule, "name"));
            let titles =
                titles.ok_or_else(|| format!("the tool does not name the rules of {group}"))?;
            listed.insert(group, titles);
        }
        if !listed
            .get(group)
            .is_some_and(|titles| titles.contains(title))
        {
            told.push(format!("no rule is called {rule}"));
        } else if !groups[group] && !rules.packs.contains(group) {
            told.push(format!("{rule} counts for nothing: its group is not on"));
        }
    }
    Ok(told)
}

/// The entries of a list the tool printed, `{"<list>": [<entry>, …]}`. `None`
/// when it is no such list or one of them cannot be read.
fn entries<T, All: FromIterator<T>>(
    ran: &Ran,
    list: &str,
    read: impl Fn(&Value) -> Option<T>,
) -> Option<All> {
    let said: Value = serde_json::from_str(&ran.stdout)
        .ok()
        .filter(|_| ran.ok())?;
    said.get(list)?.as_array()?.iter().map(read).collect()
}
