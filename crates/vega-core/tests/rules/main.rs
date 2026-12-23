//! The exit test of `PLAN.md` step 4: the rule file, its validation, the
//! matcher with its bounds, the hold that always wins, explain, and the
//! default rule set.

mod file;

use std::str::FromStr;

use vega_core::ParseError;
use vega_core::rule::{RuleError, RuleProblem, RuleSet};

/// Parses a value the test takes for granted.
fn parsed<T>(text: &str) -> T
where
    T: FromStr<Err = ParseError>,
{
    text.parse().unwrap_or_else(|e| panic!("{text:?}: {e}"))
}

/// Parses a rule file the test takes for valid.
fn rule_set(text: &str) -> RuleSet {
    RuleSet::parse(text).unwrap_or_else(|e| panic!("{e}\n{text}"))
}

/// Expects a rule file to be refused. Returns the error.
fn refused(text: &str) -> RuleError {
    match RuleSet::parse(text) {
        Ok(_) => panic!("must be refused:\n{text}"),
        Err(e) => e,
    }
}

/// Expects the one rule of a file, `t`, to be refused. Returns its problem.
fn problem(text: &str) -> RuleProblem {
    match refused(text) {
        RuleError::Invalid { rule, problem } => {
            assert_eq!(rule, parsed("t"));
            problem
        }
        other => panic!("expected a problem with rule t, got: {other}\n{text}"),
    }
}

/// A rule file with one rule, `t`, made of the lines given.
fn one_rule(lines: &[&str]) -> String {
    let mut text = String::from("coordinator = \"uac\"\n\n[[rule]]\nid = \"t\"\n");
    for line in lines {
        text.push_str(line);
        text.push('\n');
    }
    text
}

/// The lines of a valid summon rule: the Slayer says go, the planner is woken.
const SUMMON: [&str; 6] = [
    r#"on = { change = "label_added", label = "steer:go" }"#,
    r#"by = ["human"]"#,
    r#"reaction = "summon""#,
    r#"target = { to = "role", role = "pm", scope = "project" }"#,
    r#"reason = "The Slayer said go.""#,
    r#"bound = { max = 3, then = "notify_slayer" }"#,
];

/// `SUMMON` with every line that starts with one of `keys` taken out and
/// `lines` put in.
fn summon_with(keys: &[&str], lines: &[&str]) -> String {
    let mut all: Vec<&str> = SUMMON
        .iter()
        .copied()
        .filter(|line| !keys.iter().any(|key| line.starts_with(&format!("{key} ="))))
        .collect();
    all.extend(lines);
    one_rule(&all)
}
