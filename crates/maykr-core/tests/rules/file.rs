//! The rule file: what it holds, and what `validate` refuses.

use maykr_core::rule::{Bound, Precondition, RuleError, RuleProblem, RuleSet, SeatScope, Target};
use maykr_core::{ActorKind, BeadKind, ChangeName, EndName, LandingName, ReactionName, Verdict};

use crate::{SUMMON, one_rule, parsed, problem, refused, rule_set, summon_with};

/// Expects a file to be refused as unreadable, with every `word` in the message.
fn unreadable(text: &str, words: &[&str]) {
    match refused(text) {
        RuleError::Syntax { message } => {
            for word in words {
                assert!(message.contains(word), "no {word:?} in:\n{message}");
            }
        }
        other => panic!("expected an unreadable file, got: {other}\n{text}"),
    }
}

#[test]
fn a_rule_file_holds_a_list_of_rules() {
    let set = rule_set(
        r#"
        coordinator = "uac"

        [[rule]]
        id = "crash"
        on = { change = "session_ended", end = "crashed" }
        by = ["system"]
        bead = { kinds = ["task", "bug"], labels = ["reviewed"], without_labels = ["draft"], owned = true }
        require = ["go", "no_hold"]
        reaction = "summon"
        target = { to = "owner" }
        reason = "Your last session ended without a report."
        bound = { max = 2, then = "summon", target = { to = "coordinator" } }

        [[rule]]
        id = "assigned"
        on = { change = "assigned" }
        by = ["human", "agent"]
        require = ["ready", "not_owned"]
        reaction = "summon"
        target = { to = "addressee" }
        reason = "This bead was handed to your seat."
        bound = { max = 3, then = "notify_slayer" }
        "#,
    );
    assert_eq!(set.coordinator(), &parsed("uac"));
    let [crash, assigned] = set.rules() else {
        panic!("two rules, in the order of the file");
    };

    assert_eq!(crash.id, parsed("crash"));
    assert_eq!(crash.on.change, ChangeName::SessionEnded);
    assert_eq!(crash.on.end, Some(EndName::Crashed));
    assert_eq!(crash.by, [ActorKind::System]);
    assert_eq!(crash.role, None);
    assert_eq!(crash.bead.kinds, [BeadKind::Task, BeadKind::Bug]);
    assert_eq!(crash.bead.labels, ["reviewed"]);
    assert_eq!(crash.bead.without_labels, ["draft"]);
    assert_eq!(crash.bead.owned, Some(true));
    assert_eq!(crash.require, [Precondition::Go, Precondition::NoHold]);
    assert_eq!(crash.reaction, ReactionName::Summon);
    assert_eq!(crash.target, Some(Target::Owner));
    assert_eq!(
        crash.reason.as_deref(),
        Some("Your last session ended without a report.")
    );
    assert_eq!(
        crash.bound,
        Some(Bound::Summon {
            max: 2,
            target: Target::Coordinator
        })
    );

    assert_eq!(assigned.id, parsed("assigned"));
    assert_eq!(assigned.by, [ActorKind::Human, ActorKind::Agent]);
    assert_eq!(assigned.bead.kinds, []);
    assert_eq!(assigned.bead.owned, None);
    assert_eq!(
        assigned.require,
        [Precondition::Ready, Precondition::NotOwned]
    );
    assert_eq!(assigned.target, Some(Target::Addressee));
    assert_eq!(assigned.bound, Some(Bound::NotifySlayer { max: 3 }));
}

#[test]
fn a_file_without_rules_is_a_valid_empty_set() {
    let set = rule_set("coordinator = \"uac\"\n");
    assert!(set.rules().is_empty());
}

#[test]
fn a_trigger_can_narrow_the_change_it_reacts_to() {
    let on = |line: &str| {
        let set = rule_set(&summon_with(&["on"], &[line]));
        set.rules()[0].on.clone()
    };
    let go = on(r#"on = { change = "label_added", label = "steer:go" }"#);
    assert_eq!(go.change, ChangeName::LabelAdded);
    assert_eq!(go.label.as_deref(), Some("steer:go"));
    let cleared = on(r#"on = { change = "label_removed", label = "steer:hold" }"#);
    assert_eq!(cleared.label.as_deref(), Some("steer:hold"));
    let answer = on(r#"on = { change = "field_set", field = "metadata.answer" }"#);
    assert_eq!(answer.field.as_deref(), Some("metadata.answer"));
    let post = on(r#"on = { change = "comment_added", addressed = true }"#);
    assert_eq!(post.addressed, Some(true));
    let done = on(r#"on = { change = "session_ended", end = "done" }"#);
    assert_eq!(done.end, Some(EndName::Done));
    let nothing = on(r#"on = { change = "session_ended", end = "done", head = false }"#);
    assert_eq!(nothing.head, Some(false));
    let red = on(r#"on = { change = "gate_verdict", verdict = "red" }"#);
    assert_eq!(red.verdict, Some(Verdict::Red));
    let conflict = on(r#"on = { change = "landing_result", result = "conflict" }"#);
    assert_eq!(conflict.result, Some(LandingName::Conflict));
    let any = on(r#"on = { change = "created" }"#);
    assert_eq!(
        (
            any.label,
            any.field,
            any.addressed,
            any.end,
            any.head,
            any.verdict,
            any.result
        ),
        (None, None, None, None, None, None, None)
    );
}

#[test]
fn every_change_can_be_named_in_a_rule() {
    for change in ChangeName::ALL {
        let line = format!(r#"on = {{ change = "{change}" }}"#);
        let set = rule_set(&summon_with(&["on"], &[&line]));
        assert_eq!(set.rules()[0].on.change, *change);
    }
}

#[test]
fn every_target_can_be_named_in_a_rule() {
    for (line, target) in [
        (
            r#"target = { to = "role", role = "pm", scope = "project" }"#,
            Target::Role {
                role: parsed("pm"),
                scope: SeatScope::Project,
            },
        ),
        (
            r#"target = { to = "role", role = "sentinel", scope = "bead" }"#,
            Target::Role {
                role: parsed("sentinel"),
                scope: SeatScope::Bead,
            },
        ),
        (r#"target = { to = "owner" }"#, Target::Owner),
        (
            r#"target = { to = "metadata", key = "reply-to" }"#,
            Target::Metadata {
                key: "reply-to".to_owned(),
            },
        ),
        (r#"target = { to = "coordinator" }"#, Target::Coordinator),
    ] {
        let set = rule_set(&summon_with(&["target"], &[line]));
        assert_eq!(set.rules()[0].target, Some(target), "{line}");
    }
    let set = rule_set(&summon_with(
        &["on", "target"],
        &[
            r#"on = { change = "assigned" }"#,
            r#"target = { to = "addressee" }"#,
        ],
    ));
    assert_eq!(set.rules()[0].target, Some(Target::Addressee));
}

#[test]
fn every_reaction_can_be_named_in_a_rule() {
    let cases = [
        (ReactionName::Summon, one_rule(&SUMMON)),
        (
            ReactionName::RunGate,
            one_rule(&[
                r#"on = { change = "session_ended", end = "done" }"#,
                r#"by = ["system"]"#,
                r#"reaction = "run_gate""#,
            ]),
        ),
        (
            ReactionName::Land,
            one_rule(&[
                r#"on = { change = "gate_verdict", verdict = "green" }"#,
                r#"by = ["system"]"#,
                r#"reaction = "land""#,
            ]),
        ),
        (
            ReactionName::StopSession,
            one_rule(&[
                r#"on = { change = "label_added", label = "stop" }"#,
                r#"by = ["human"]"#,
                r#"reaction = "stop_session""#,
            ]),
        ),
        (
            ReactionName::NotifySlayer,
            one_rule(&[
                r#"on = { change = "lease_expired" }"#,
                r#"by = ["system"]"#,
                r#"reaction = "notify_slayer""#,
            ]),
        ),
    ];
    let names: Vec<ReactionName> = cases.iter().map(|(name, _)| *name).collect();
    assert_eq!(names, ReactionName::ALL);
    for (name, text) in cases {
        assert_eq!(rule_set(&text).rules()[0].reaction, name);
    }
}

#[test]
fn a_text_that_is_not_a_rule_file_is_refused() {
    unreadable("coordinator = ", &["line 1"]);
    unreadable("", &["missing field `coordinator`"]);
    unreadable("coordinator = \"uac\"\nrule = \"none\"\n", &["line 2"]);
    // What a rule cannot do without.
    for key in ["on", "by", "reaction"] {
        unreadable(
            &summon_with(&[key], &[]),
            &[&format!("missing field `{key}`"), "line 3"],
        );
    }
    unreadable(
        "coordinator = \"uac\"\n\n[[rule]]\nby = [\"human\"]\n",
        &["missing field `id`"],
    );
}

#[test]
fn an_unknown_field_is_refused() {
    unreadable(
        "coordinator = \"uac\"\nversion = 2\n",
        &["version", "line 2"],
    );
    unreadable(&summon_with(&[], &["priority = 1"]), &["priority"]);
    unreadable(
        &summon_with(&["on"], &[r#"on = { change = "created", kind = "bug" }"#]),
        &["kind"],
    );
    unreadable(
        &summon_with(&[], &[r#"bead = { kind = ["bug"] }"#]),
        &["kind"],
    );
    unreadable(
        &summon_with(
            &["target"],
            &[r#"target = { to = "owner", scope = "bead" }"#],
        ),
        &["scope"],
    );
    unreadable(
        &summon_with(
            &["target"],
            &[r#"target = { to = "role", role = "pm", scope = "project", arena = "any" }"#],
        ),
        &["arena"],
    );
    unreadable(
        &summon_with(
            &["target"],
            &[r#"target = { to = "metadata", key = "reply-to", role = "pm" }"#],
        ),
        &["role"],
    );
    unreadable(
        &summon_with(
            &["target"],
            &[r#"target = { to = "role", role = "pm", scope = "project", key = "reply-to" }"#],
        ),
        &["key"],
    );
    unreadable(
        &summon_with(
            &["bound"],
            &[r#"bound = { max = 3, then = "notify_slayer", back_off = 60 }"#],
        ),
        &["back_off"],
    );
    unreadable(
        &summon_with(
            &["bound"],
            &[r#"bound = { max = 3, then = "notify_slayer", target = { to = "owner" } }"#],
        ),
        &["target"],
    );
}

#[test]
fn an_unknown_value_is_refused() {
    let with = |key: &str, line: &str, words: &[&str]| {
        unreadable(&summon_with(&[key], &[line]), words);
    };
    with(
        "on",
        r#"on = { change = "go_applied" }"#,
        &["go_applied", "change name"],
    );
    with(
        "on",
        r#"on = { change = "session_ended", end = "reported" }"#,
        &["reported"],
    );
    with(
        "on",
        r#"on = { change = "gate_verdict", verdict = "unknown" }"#,
        &["gate verdict"],
    );
    with(
        "on",
        r#"on = { change = "landing_result", result = "merged" }"#,
        &["merged"],
    );
    with(
        "on",
        r#"on = { change = "comment_added", addressed = "yes" }"#,
        &["addressed"],
    );
    with("on", r#"on = "created""#, &["invalid type"]);
    with("by", r#"by = ["robot"]"#, &["robot", "actor kind"]);
    with("by", r#"by = "human""#, &["invalid type"]);
    with(
        "bead",
        r#"bead = { kinds = ["message"] }"#,
        &["message", "bead kind"],
    );
    with("bead", r#"bead = { owned = "no" }"#, &["owned"]);
    with(
        "require",
        r#"require = ["approved"]"#,
        &["approved", "precondition"],
    );
    with(
        "reaction",
        r#"reaction = "close""#,
        &["close", "reaction name"],
    );
    with(
        "target",
        r#"target = { to = "slayer" }"#,
        &["slayer", "target"],
    );
    with("target", r#"target = "owner""#, &["invalid type"]);
    with("target", r#"target = { to = "metadata" }"#, &["key"]);
    with(
        "target",
        r#"target = { to = "role", role = "pm", scope = "arena" }"#,
        &["arena", "seat scope"],
    );
    with(
        "target",
        r#"target = { to = "role", role = "Product Manager", scope = "project" }"#,
        &["role name"],
    );
    with(
        "target",
        r#"target = { to = "role", role = "pm" }"#,
        &["scope"],
    );
    with(
        "bound",
        r#"bound = { max = 3, then = "retry" }"#,
        &["retry"],
    );
    with(
        "bound",
        r#"bound = { max = -1, then = "notify_slayer" }"#,
        &["max"],
    );
    with(
        "bound",
        r#"bound = { max = 3, then = "summon" }"#,
        &["target"],
    );
    with("bound", r#"bound = { then = "notify_slayer" }"#, &["max"]);
    with("role", r#"role = "the uac""#, &["role name"]);
    unreadable(
        "coordinator = \"uac\"\n\n[[rule]]\nid = \"Rule 1\"\n",
        &["rule id"],
    );
    unreadable("coordinator = \"U A C\"\n", &["role name"]);
}

#[test]
fn two_rules_with_one_id_are_refused() {
    let mut text = one_rule(&SUMMON);
    text.push_str("\n[[rule]]\nid = \"other\"\n");
    text.push_str(&SUMMON.join("\n"));
    text.push_str("\n\n[[rule]]\nid = \"t\"\n");
    text.push_str(&SUMMON.join("\n"));
    let error = refused(&text);
    assert_eq!(error, RuleError::DuplicateId { rule: parsed("t") });
    assert_eq!(error.to_string(), "two rules have the id t");
}

#[test]
fn a_rule_needs_an_actor_kind() {
    assert_eq!(
        problem(&summon_with(&["by"], &["by = []"])),
        RuleProblem::NoActorKind
    );
}

#[test]
fn a_role_is_asked_of_agents_only() {
    for by in [r#"by = ["human"]"#, r#"by = ["human", "agent"]"#] {
        assert_eq!(
            problem(&summon_with(&["by"], &[by, r#"role = "uac""#])),
            RuleProblem::RoleNeedsAgent
        );
    }
    let set = rule_set(&one_rule(&[
        r#"on = { change = "assigned" }"#,
        r#"by = ["agent"]"#,
        r#"role = "uac""#,
        r#"reaction = "summon""#,
        r#"target = { to = "addressee" }"#,
        r#"reason = "This bead was handed to your seat.""#,
        r#"bound = { max = 3, then = "notify_slayer" }"#,
    ]));
    assert_eq!(set.rules()[0].role, Some(parsed("uac")));
}

#[test]
fn a_narrowing_must_fit_the_change() {
    for (line, narrowing, change) in [
        (
            r#"on = { change = "created", label = "steer:go" }"#,
            "label",
            ChangeName::Created,
        ),
        (
            r#"on = { change = "label_added", field = "title" }"#,
            "field",
            ChangeName::LabelAdded,
        ),
        (
            r#"on = { change = "assigned", addressed = true }"#,
            "addressed",
            ChangeName::Assigned,
        ),
        (
            r#"on = { change = "gate_verdict", end = "crashed" }"#,
            "end",
            ChangeName::GateVerdict,
        ),
        (
            r#"on = { change = "gate_verdict", head = true }"#,
            "head",
            ChangeName::GateVerdict,
        ),
        (
            r#"on = { change = "landing_result", verdict = "red" }"#,
            "verdict",
            ChangeName::LandingResult,
        ),
        (
            r#"on = { change = "session_ended", result = "landed" }"#,
            "result",
            ChangeName::SessionEnded,
        ),
    ] {
        assert_eq!(
            problem(&summon_with(&["on"], &[line])),
            RuleProblem::NarrowingMisfit { narrowing, change },
            "{line}"
        );
    }
}

#[test]
fn a_summon_needs_a_target_a_reason_and_a_bound() {
    assert_eq!(
        problem(&summon_with(&["target"], &[])),
        RuleProblem::SummonWithoutTarget
    );
    assert_eq!(
        problem(&summon_with(&["reason"], &[])),
        RuleProblem::SummonWithoutReason
    );
    assert_eq!(
        problem(&summon_with(&["reason"], &[r#"reason = "  ""#])),
        RuleProblem::SummonWithoutReason
    );
    let unbounded = refused(&summon_with(&["bound"], &[]));
    assert_eq!(
        unbounded,
        RuleError::Invalid {
            rule: parsed("t"),
            problem: RuleProblem::SummonWithoutBound
        }
    );
    assert_eq!(unbounded.to_string(), "rule t: a summon needs a bound");
}

#[test]
fn a_bound_allows_at_least_one_attempt() {
    assert_eq!(
        problem(&summon_with(
            &["bound"],
            &[r#"bound = { max = 0, then = "notify_slayer" }"#]
        )),
        RuleProblem::ZeroBound
    );
}

#[test]
fn only_a_summon_has_a_target() {
    assert_eq!(
        problem(&one_rule(&[
            r#"on = { change = "lease_expired" }"#,
            r#"by = ["system"]"#,
            r#"reaction = "notify_slayer""#,
            r#"target = { to = "owner" }"#,
        ])),
        RuleProblem::TargetWithoutSummon {
            reaction: ReactionName::NotifySlayer
        }
    );
}

#[test]
fn the_seat_of_a_session_is_a_target_only_for_a_session_that_ended() {
    let seat = r#"target = { to = "seat" }"#;
    for line in [
        r#"on = { change = "label_added", label = "steer:go" }"#,
        r#"on = { change = "lease_expired" }"#,
    ] {
        let text = summon_with(&["on", "by", "target"], &[line, r#"by = ["system"]"#, seat]);
        assert!(
            matches!(problem(&text), RuleProblem::NoSessionSeat { .. }),
            "{line}"
        );
    }
    // After the bound, too.
    let text = summon_with(
        &["bound"],
        &[r#"bound = { max = 3, then = "summon", target = { to = "seat" } }"#],
    );
    assert_eq!(
        problem(&text),
        RuleProblem::NoSessionSeat {
            change: ChangeName::LabelAdded
        }
    );
    for line in [
        r#"on = { change = "session_ended" }"#,
        r#"on = { change = "session_ended", end = "crashed" }"#,
    ] {
        let text = summon_with(&["on", "by", "target"], &[line, r#"by = ["system"]"#, seat]);
        let set = rule_set(&text);
        assert_eq!(set.rules()[0].target, Some(Target::Seat), "{line}");
    }
}

#[test]
fn the_seat_a_bead_is_assigned_to_is_a_target_and_part_of_the_bead_pattern() {
    let text = summon_with(
        &["on", "by", "target", "bead"],
        &[
            r#"on = { change = "became_ready" }"#,
            r#"by = ["system"]"#,
            r#"target = { to = "assigned" }"#,
            r#"bead = { assigned = true }"#,
        ],
    );
    let set = rule_set(&text);
    let rule = &set.rules()[0];
    assert_eq!(rule.on.change, ChangeName::BecameReady);
    assert_eq!(rule.target, Some(Target::Assigned));
    assert_eq!(rule.bead.assigned, Some(true));
}

#[test]
fn the_addressee_is_a_target_only_for_a_change_that_names_one() {
    for line in [
        r#"on = { change = "label_added", label = "steer:go" }"#,
        r#"on = { change = "created" }"#,
        r#"on = { change = "comment_added", addressed = false }"#,
    ] {
        let text = summon_with(
            &["on", "target"],
            &[line, r#"target = { to = "addressee" }"#],
        );
        assert!(
            matches!(problem(&text), RuleProblem::NoAddressee { .. }),
            "{line}"
        );
    }
    // After the bound, too.
    let text = summon_with(
        &["bound"],
        &[r#"bound = { max = 3, then = "summon", target = { to = "addressee" } }"#],
    );
    assert_eq!(
        problem(&text),
        RuleProblem::NoAddressee {
            change: ChangeName::LabelAdded
        }
    );
    for line in [
        r#"on = { change = "comment_added" }"#,
        r#"on = { change = "comment_added", addressed = true }"#,
        r#"on = { change = "assigned" }"#,
    ] {
        rule_set(&summon_with(
            &["on", "target"],
            &[line, r#"target = { to = "addressee" }"#],
        ));
    }
}

/// The lines of a valid rule for an agent's change: an addressed comment
/// wakes its addressee.
const POST: [&str; 6] = [
    r#"on = { change = "comment_added", addressed = true }"#,
    r#"by = ["agent"]"#,
    r#"reaction = "summon""#,
    r#"target = { to = "addressee" }"#,
    r#"reason = "A comment is addressed to your seat.""#,
    r#"bound = { max = 3, then = "notify_slayer" }"#,
];

/// `POST` with the lines that start with one of `keys` replaced by `lines`.
fn post_with(keys: &[&str], lines: &[&str]) -> String {
    let mut all: Vec<&str> = POST
        .iter()
        .copied()
        .filter(|line| !keys.iter().any(|key| line.starts_with(&format!("{key} ="))))
        .collect();
    all.extend(lines);
    one_rule(&all)
}

#[test]
fn a_change_by_an_agent_may_summon_its_addressee() {
    rule_set(&one_rule(&POST));
    rule_set(&post_with(&["on"], &[r#"on = { change = "assigned" }"#]));
    rule_set(&post_with(
        &["by"],
        &[r#"by = ["human", "system", "agent"]"#],
    ));
    rule_set(&post_with(
        &["bound"],
        &[r#"bound = { max = 3, then = "summon", target = { to = "addressee" } }"#],
    ));
}

#[test]
fn a_change_by_an_agent_may_summon_nobody_but_its_addressee() {
    let other_targets = [
        r#"target = { to = "owner" }"#,
        r#"target = { to = "coordinator" }"#,
        r#"target = { to = "metadata", key = "reply-to" }"#,
        r#"target = { to = "role", role = "pm", scope = "project" }"#,
        r#"target = { to = "role", role = "sentinel", scope = "bead" }"#,
    ];
    for by in [
        r#"by = ["agent"]"#,
        r#"by = ["human", "agent"]"#,
        r#"by = ["agent", "system"]"#,
    ] {
        for target in other_targets {
            let error = refused(&post_with(&["by", "target"], &[by, target]));
            assert_eq!(
                error,
                RuleError::Invalid {
                    rule: parsed("t"),
                    problem: RuleProblem::AgentWakesOnlyAddressee
                },
                "{by} {target}"
            );
            assert_eq!(
                error.to_string(),
                "rule t: a change by an agent may only summon its addressee"
            );
        }
    }
    // Naming the agent's role does not lift it.
    assert_eq!(
        problem(&post_with(
            &["target"],
            &[r#"role = "uac""#, r#"target = { to = "owner" }"#]
        )),
        RuleProblem::AgentWakesOnlyAddressee
    );
    // Nor does waiting for the bound.
    for target in other_targets {
        let bound = format!(r#"bound = {{ max = 1, then = "summon", {target} }}"#);
        assert_eq!(
            problem(&post_with(&["bound"], &[&bound])),
            RuleProblem::AgentWakesOnlyAddressee,
            "{bound}"
        );
    }
}

#[test]
fn a_change_by_an_agent_triggers_no_other_reaction() {
    for lines in [
        vec![
            r#"on = { change = "session_ended", end = "done" }"#,
            r#"reaction = "run_gate""#,
        ],
        vec![
            r#"on = { change = "gate_verdict", verdict = "green" }"#,
            r#"reaction = "land""#,
        ],
        vec![
            r#"on = { change = "comment_added" }"#,
            r#"reaction = "stop_session""#,
        ],
        vec![
            r#"on = { change = "created" }"#,
            r#"reaction = "notify_slayer""#,
        ],
    ] {
        for by in [r#"by = ["agent"]"#, r#"by = ["system", "agent"]"#] {
            let mut all = lines.clone();
            all.push(by);
            assert_eq!(
                problem(&one_rule(&all)),
                RuleProblem::AgentWakesOnlyAddressee,
                "{all:?}"
            );
        }
    }
}

#[test]
fn a_change_by_the_slayer_or_a_system_fact_may_target_anything() {
    for by in [
        r#"by = ["human"]"#,
        r#"by = ["system"]"#,
        r#"by = ["human", "system"]"#,
    ] {
        for target in [
            r#"target = { to = "owner" }"#,
            r#"target = { to = "coordinator" }"#,
            r#"target = { to = "metadata", key = "reply-to" }"#,
            r#"target = { to = "role", role = "pm", scope = "project" }"#,
            r#"target = { to = "role", role = "sentinel", scope = "bead" }"#,
            r#"target = { to = "addressee" }"#,
        ] {
            let bound = format!(r#"bound = {{ max = 1, then = "summon", {target} }}"#);
            rule_set(&post_with(
                &["by", "target", "bound"],
                &[by, target, &bound],
            ));
        }
    }
}

#[test]
fn the_gate_runs_on_a_reported_head_only() {
    for on in [
        r#"on = { change = "session_ended", end = "crashed" }"#,
        r#"on = { change = "session_ended", end = "waiting" }"#,
        r#"on = { change = "gate_verdict", verdict = "red" }"#,
        r#"on = { change = "comment_added" }"#,
    ] {
        assert_eq!(
            problem(&one_rule(&[
                on,
                r#"by = ["system"]"#,
                r#"reaction = "run_gate""#
            ])),
            RuleProblem::RunGateNeedsReport,
            "{on}"
        );
    }
    rule_set(&one_rule(&[
        r#"on = { change = "session_ended" }"#,
        r#"by = ["system"]"#,
        r#"reaction = "run_gate""#,
    ]));
}

#[test]
fn nothing_lands_without_a_green_verdict() {
    for on in [
        r#"on = { change = "gate_verdict", verdict = "red" }"#,
        r#"on = { change = "gate_verdict" }"#,
        r#"on = { change = "session_ended", end = "done" }"#,
        r#"on = { change = "label_added", label = "steer:go" }"#,
    ] {
        assert_eq!(
            problem(&one_rule(&[
                on,
                r#"by = ["human", "system"]"#,
                r#"reaction = "land""#
            ])),
            RuleProblem::LandNeedsGreenVerdict,
            "{on}"
        );
    }
}

#[test]
fn the_first_bad_rule_is_the_one_named() {
    let mut text = one_rule(&SUMMON);
    text.push_str("\n[[rule]]\nid = \"late\"\n");
    text.push_str(&POST.join("\n").replace("addressee", "owner"));
    assert_eq!(
        refused(&text),
        RuleError::Invalid {
            rule: parsed("late"),
            problem: RuleProblem::AgentWakesOnlyAddressee
        }
    );
    // The same text is refused the same way every time.
    assert_eq!(RuleSet::parse(&text), RuleSet::parse(&text));
}
