//! The exit test of `PLAN.md` step 4: the rule file, its validation, the
//! matcher with its bounds, the hold that always wins, explain, and the
//! default rule set.

mod bound;
mod explain;
mod file;
mod hold;
mod matching;

use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;

use vega_core::rule::{MatchContext, Outcome, RuleError, RuleProblem, RuleSet};
use vega_core::{
    Actor, Bead, BeadKind, BeadState, Change, ChangeKind, ChangeSeq, ClaimNumber, Owner,
    ParseError, Reaction, Report, SessionEnd, Timestamp, Verdict,
};

const HEAD: &str = "0123456789abcdef0123456789abcdef01234567";
const BASE: &str = "89abcdef0123456789abcdef0123456789abcdef";

/// The bead every test is about: `vega-12`, open, without an owner.
fn bead(kind: BeadKind) -> Bead {
    Bead {
        id: parsed("vega-12"),
        kind,
        state: BeadState::Open,
        title: "Add the skeleton".to_owned(),
        description: String::new(),
        acceptance: String::new(),
        parent: None,
        labels: BTreeSet::new(),
        metadata: BTreeMap::new(),
        dependencies: BTreeSet::new(),
        assigned: None,
        owner: None,
        comments: Vec::new(),
    }
}

/// The bead, owned by a seat.
fn owned(mut bead: Bead, seat: &str) -> Bead {
    bead.state = BeadState::InProgress;
    bead.owner = Some(Owner {
        seat: parsed(seat),
        claim: ClaimNumber(1),
        lease_until: Timestamp::from_unix_millis(1_798_000_600_000),
    });
    bead
}

/// The bead, carrying a label.
fn labelled(mut bead: Bead, label: &str) -> Bead {
    bead.labels.insert(label.to_owned());
    bead
}

/// Change number 42, on `vega-12`.
fn change(actor: Actor, what: ChangeKind) -> Change {
    Change {
        seq: ChangeSeq(42),
        bead: parsed("vega-12"),
        actor,
        at: Timestamp::from_unix_millis(1_798_000_000_000),
        what,
    }
}

fn agent(seat: &str) -> Actor {
    Actor::Seat {
        seat: parsed(seat),
        session: Some(parsed("s-1")),
    }
}

/// The Project `vega`; go in effect, no hold, ready, no attempts so far.
fn context() -> MatchContext {
    let mut context = MatchContext::new(parsed("vega"));
    context.go = true;
    context.ready = true;
    context
}

/// The context, with attempts behind a rule.
fn after_attempts(rule: &str, attempts: u32) -> MatchContext {
    let mut context = context();
    context.attempts.insert(parsed(rule), attempts);
    context
}

fn label_added(label: &str) -> ChangeKind {
    ChangeKind::LabelAdded {
        label: label.to_owned(),
    }
}

fn comment_to(seat: Option<&str>) -> ChangeKind {
    ChangeKind::CommentAdded {
        to: seat.map(parsed),
    }
}

/// A session ended with the report "done", with a head or without one.
fn done(head: Option<&str>) -> ChangeKind {
    ChangeKind::SessionEnded {
        end: SessionEnd::Reported {
            report: Report::Done {
                head: head.map(parsed),
            },
        },
    }
}

fn verdict(verdict: Verdict) -> ChangeKind {
    ChangeKind::GateVerdict {
        head: parsed(HEAD),
        base: parsed(BASE),
        verdict,
    }
}

fn summon(seat: &str, rule: &str, reason: &str) -> Reaction {
    Reaction::Summon {
        seat: parsed(seat),
        rule: parsed(rule),
        reason: reason.to_owned(),
    }
}

/// What the first rule of a set makes of a change.
fn outcome(set: &RuleSet, change: &Change, bead: &Bead, context: &MatchContext) -> Outcome {
    let explanation = set.explain(change, bead, context);
    explanation.rules[0].outcome.clone()
}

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
