//! The invariant: a change by an agent wakes its addressee and nobody else.
//!
//! Not one example: every rule set a small grammar can write, and for each
//! valid one every kind of change, made by an agent.

use maykr_core::rule::{MatchContext, RuleSet};
use maykr_core::{Bead, BeadKind, Change, ChangeKind, ChangeName, Reaction, SeatAddress};

use crate::{agent, bead, change, context, every_kind_of_change, owned, parsed};

const TARGETS: [&str; 6] = [
    r#"target = { to = "role", role = "pm", scope = "project" }"#,
    r#"target = { to = "role", role = "sentinel", scope = "bead" }"#,
    r#"target = { to = "owner" }"#,
    r#"target = { to = "addressee" }"#,
    r#"target = { to = "metadata", key = "reply-to" }"#,
    r#"target = { to = "coordinator" }"#,
];

const BY: [&str; 8] = [
    r#"by = ["agent"]"#,
    "by = [\"agent\"]\nrole = \"uac\"",
    r#"by = ["human", "agent"]"#,
    r#"by = ["system", "agent"]"#,
    r#"by = ["human", "system", "agent"]"#,
    r#"by = ["human"]"#,
    r#"by = ["system"]"#,
    r#"by = ["human", "system"]"#,
];

/// Every trigger: each change by its name alone, and each narrowing.
fn triggers() -> Vec<String> {
    let mut triggers: Vec<String> = ChangeName::ALL
        .iter()
        .map(|name| format!(r#"on = {{ change = "{name}" }}"#))
        .collect();
    for narrowed in [
        r#"on = { change = "comment_added", addressed = true }"#,
        r#"on = { change = "comment_added", addressed = false }"#,
        r#"on = { change = "label_added", label = "steer:go" }"#,
        r#"on = { change = "field_set", field = "metadata.answer" }"#,
        r#"on = { change = "session_ended", end = "done" }"#,
        r#"on = { change = "session_ended", end = "crashed" }"#,
        r#"on = { change = "gate_verdict", verdict = "green" }"#,
        r#"on = { change = "landing_result", result = "landed" }"#,
    ] {
        triggers.push(narrowed.to_owned());
    }
    triggers
}

/// What a rule does: every reaction, with every target and every bound.
fn reactions() -> Vec<String> {
    let mut bounds = vec![
        String::new(),
        r#"bound = { max = 1, then = "notify_slayer" }"#.to_owned(),
    ];
    for target in TARGETS {
        bounds.push(format!(
            r#"bound = {{ max = 1, then = "summon", {target} }}"#
        ));
    }
    let mut reactions = Vec::new();
    for bound in &bounds {
        for target in TARGETS {
            reactions.push(format!(
                "reaction = \"summon\"\n{target}\nreason = \"Wake up.\"\n{bound}"
            ));
        }
        for other in ["run_gate", "land", "stop_session", "notify_slayer"] {
            reactions.push(format!("reaction = \"{other}\"\n{bound}"));
        }
    }
    reactions
}

/// Every rule file the grammar writes: one rule each. Most are refused.
fn every_rule_file() -> Vec<String> {
    let mut files = Vec::new();
    for on in triggers() {
        for by in BY {
            for reaction in reactions() {
                files.push(format!(
                    "coordinator = \"uac\"\n\n[[rule]]\nid = \"t\"\n{on}\n{by}\n{reaction}\n"
                ));
            }
        }
    }
    files
}

/// The seat a change is addressed to, if it names one.
fn addressee(what: &ChangeKind) -> Option<&SeatAddress> {
    match what {
        ChangeKind::CommentAdded { to } => to.as_ref(),
        ChangeKind::Assigned { seat } => Some(seat),
        _ => None,
    }
}

/// Every kind of change made by an agent, on beads and in contexts that put
/// nothing else in the way of a rule.
struct Cases {
    changes: Vec<Change>,
    beads: Vec<Bead>,
    contexts: Vec<MatchContext>,
}

impl Cases {
    fn new() -> Self {
        let mut changes = Vec::new();
        for what in every_kind_of_change() {
            for seat in ["uac@maykr", "sentinel@maykr/maykr-12"] {
                changes.push(change(agent(seat), what.clone()));
            }
        }
        // Every target finds a seat on the first bead; the second has no owner.
        let mut free = bead(BeadKind::Decision);
        free.metadata
            .insert("reply-to".to_owned(), "pm@maykr".to_owned());
        let mut task = owned(bead(BeadKind::Task), "sentinel@maykr/maykr-12");
        task.metadata = free.metadata.clone();
        // Before, at and past a bound of one attempt.
        let contexts = (0..3)
            .map(|attempts| {
                let mut context = context();
                context.attempts.insert(parsed("t"), attempts);
                context
            })
            .collect();
        Self {
            changes,
            beads: vec![task, free],
            contexts,
        }
    }

    /// Checks one rule set against every case. Returns how many summons it
    /// saw, all of them to the addressee of the change.
    fn check(&self, set: &RuleSet, text: &str) -> usize {
        let mut summons = 0;
        for change in &self.changes {
            for bead in &self.beads {
                for context in &self.contexts {
                    for reaction in set.match_change(change, bead, context) {
                        match (&reaction, addressee(&change.what)) {
                            (Reaction::Summon { seat, .. }, Some(addressee)) => {
                                assert_eq!(seat, addressee, "{change:?} under\n{text}");
                                summons += 1;
                            }
                            // What ends the bound of a summon of the addressee.
                            (Reaction::NotifySlayer { .. }, Some(_)) => {}
                            _ => panic!(
                                "a change by an agent gave {reaction:?}: {change:?} under\n{text}"
                            ),
                        }
                    }
                }
            }
        }
        summons
    }
}

#[test]
fn an_unaddressed_change_by_an_agent_wakes_no_one_under_any_valid_rule_set() {
    let cases = Cases::new();
    let files = every_rule_file();
    let mut valid = 0;
    let mut valid_for_agents = 0;
    let mut summons = 0;
    for text in &files {
        let Ok(set) = RuleSet::parse(text) else {
            continue;
        };
        valid += 1;
        if text.contains("\"agent\"") {
            valid_for_agents += 1;
        }
        summons += cases.check(&set, text);
    }
    // The loop was not empty-handed: it saw valid sets, some of them for
    // agents, and addressed changes did wake their addressee.
    assert!(
        valid > 1000,
        "{valid} of {} rule files are valid",
        files.len()
    );
    assert!(valid_for_agents >= 10, "{valid_for_agents}");
    assert!(summons > 0);
}

#[test]
fn an_unaddressed_change_by_an_agent_wakes_no_one_under_the_default_set() {
    let set = RuleSet::default_set();
    assert!(Cases::new().check(&set, "the default set") > 0);
    // Spelled out for the changes an agent makes all day.
    for what in every_kind_of_change() {
        if addressee(&what).is_some() {
            continue;
        }
        let change = change(agent("sentinel@maykr/maykr-12"), what);
        let task = owned(bead(BeadKind::Task), "sentinel@maykr/maykr-12");
        assert_eq!(
            set.match_change(&change, &task, &context()),
            [],
            "{change:?}"
        );
    }
}
