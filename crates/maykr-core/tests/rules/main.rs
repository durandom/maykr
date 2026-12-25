//! The exit test of `PLAN.md` step 4: the rule file, its validation, the
//! matcher with its bounds, the hold that always wins, explain, and the
//! default rule set.

mod bound;
mod default_set;
mod explain;
mod file;
mod hold;
mod invariant;
mod matching;

use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;

use maykr_core::rule::{MatchContext, Outcome, RuleError, RuleProblem, RuleSet};
use maykr_core::{
    Actor, Bead, BeadKind, BeadState, Change, ChangeKind, ChangeName, ChangeSeq, ClaimNumber,
    LandingResult, Owner, ParseError, Reaction, Report, SessionEnd, Timestamp, Verdict, WaitingOn,
};

const HEAD: &str = "0123456789abcdef0123456789abcdef01234567";
const BASE: &str = "89abcdef0123456789abcdef0123456789abcdef";

/// The bead every test is about: `maykr-12`, open, without an owner.
fn bead(kind: BeadKind) -> Bead {
    Bead {
        id: parsed("maykr-12"),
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

/// Change number 42, on `maykr-12`.
fn change(actor: Actor, what: ChangeKind) -> Change {
    Change {
        seq: ChangeSeq(42),
        bead: parsed("maykr-12"),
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

/// The Project `maykr`; go in effect, no hold, ready, no attempts so far.
fn context() -> MatchContext {
    let mut context = MatchContext::new(parsed("maykr"));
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
        seat: parsed("sentinel@maykr/maykr-12"),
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
        evidence: None,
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

/// Every kind of change, and every form of it a rule can tell apart.
fn every_kind_of_change() -> Vec<ChangeKind> {
    let field_set = |field: &str| ChangeKind::FieldSet {
        field: field.to_owned(),
        before: None,
        after: Some("approve".to_owned()),
    };
    let ended = |report| ChangeKind::SessionEnded {
        seat: parsed("sentinel@maykr/maykr-12"),
        end: SessionEnd::Reported { report },
    };
    let landing = |result| ChangeKind::LandingResult { result };
    vec![
        ChangeKind::Created {
            kind: BeadKind::Task,
        },
        field_set("title"),
        field_set("metadata.answer"),
        field_set("metadata.alarm.rang"),
        label_added("steer:go"),
        label_added("steer:hold"),
        label_added("urgent"),
        ChangeKind::LabelRemoved {
            label: "steer:go".to_owned(),
        },
        ChangeKind::LabelRemoved {
            label: "steer:hold".to_owned(),
        },
        ChangeKind::DependencyAdded {
            on: parsed("maykr-11"),
        },
        ChangeKind::DependencyRemoved {
            on: parsed("maykr-11"),
        },
        comment_to(None),
        comment_to(Some("uac@maykr")),
        comment_to(Some("sentinel@maykr/maykr-12")),
        ChangeKind::Assigned {
            seat: parsed("sentinel@maykr/maykr-12"),
        },
        ChangeKind::Claimed {
            owner: parsed("sentinel@maykr/maykr-12"),
            claim: ClaimNumber(1),
            lease_until: Timestamp::from_unix_millis(1_798_000_600_000),
        },
        ChangeKind::Renewed {
            claim: ClaimNumber(1),
            lease_until: Timestamp::from_unix_millis(1_798_001_200_000),
        },
        ChangeKind::Released,
        ChangeKind::Closed,
        ChangeKind::Reopened,
        ChangeKind::SessionEnded {
            seat: parsed("sentinel@maykr/maykr-12"),
            end: SessionEnd::Crashed,
        },
        done(Some(HEAD)),
        done(None),
        ended(Report::Waiting {
            on: WaitingOn::Slayer,
        }),
        ended(Report::GaveUp {
            reason: "the acceptance cannot be met".to_owned(),
        }),
        verdict(Verdict::Green),
        verdict(Verdict::Red),
        landing(LandingResult::Landed {
            commit: parsed(HEAD),
        }),
        landing(LandingResult::Conflict),
        landing(LandingResult::Refused),
        ChangeKind::LeaseExpired,
        ChangeKind::TimerFired,
        ChangeKind::BecameReady,
    ]
}

#[test]
fn the_sample_changes_cover_every_kind_of_change() {
    let mut names: Vec<ChangeName> = every_kind_of_change()
        .iter()
        .map(ChangeKind::name)
        .collect();
    names.dedup();
    assert_eq!(names, ChangeName::ALL);
}
