//! The tool asked on an Arena, by commands that only look: whether it is a
//! guard at all, and whether it knows the names a configuration uses.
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
    "core.filesystem:rm-recursive-general",
    "core.filesystem:rm-recursive-root-home",
];

/// The groups about scripts in other languages. The tool lists none of them.
const SCRIPTS: &str = "heredoc.";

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

/// The names in the rules the tool does not know, each in a sentence: the
/// tool itself takes them in silence, and a group with a slip in its name
/// protects nothing. An error says why the tool could not be asked.
///
/// The rules about scripts in other languages are taken as they stand, since
/// the tool names none of them.
pub fn unknown(rules: &GuardRules, tool: &str, run: &mut Run<'_>) -> Result<Vec<String>, String> {
    let ran = run(&call(tool, &["--robot", "packs"]))?;
    let groups = names(&ran, "packs", "id").ok_or("the tool does not name its groups of rules")?;
    let missing = rules.packs.iter().filter(|pack| !groups.contains(*pack));
    let mut told: Vec<String> = missing
        .map(|pack| format!("no group of rules is called {pack}"))
        .collect();

    let mut listed: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for rule in rules.rules.keys() {
        if rule.starts_with(SCRIPTS) || UNLISTED.contains(&rule.as_str()) {
            continue;
        }
        let (group, name) = rule.split_once(':').unwrap_or((rule, ""));
        if groups.contains(group) && !listed.contains_key(group) {
            let ran = run(&call(tool, &["--robot", "pack", "info", group, "--json"]))?;
            let names = names(&ran, "destructive_patterns", "name");
            let names =
                names.ok_or_else(|| format!("the tool does not name the rules of {group}"))?;
            listed.insert(group, names);
        }
        if !listed.get(group).is_some_and(|names| names.contains(name)) {
            told.push(format!("no rule is called {rule}"));
        }
    }
    Ok(told)
}

/// The names in a list the tool printed: `{"<list>": [{"<key>": "<name>"}]}`.
fn names(ran: &Ran, list: &str, key: &str) -> Option<BTreeSet<String>> {
    let said: Value = serde_json::from_str(&ran.stdout)
        .ok()
        .filter(|_| ran.ok())?;
    let entries = said.get(list)?.as_array()?;
    let name = |entry: &Value| entry.get(key)?.as_str().map(str::to_owned);
    entries.iter().map(name).collect()
}
