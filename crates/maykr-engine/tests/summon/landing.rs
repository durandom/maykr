//! The landing: a head with a green verdict lands when the coordinating
//! role asks for it, or by a rule, and only when everything holds at that
//! moment. What comes of it is a fact on the bead.

use maykr_core::rule::{DEFAULT_RULES, RuleSet};
use maykr_core::steering::Action;
use maykr_core::{
    Actor, BeadError, BeadId, BeadStore, ChangeKind, CommitId, InboxKind, LandingResult, Reaction,
    SeatAddress, Verdict,
};
use maykr_engine::{EngineError, InboxItem, Step};

use super::{EVIDENCE, World, commit, landed, parsed, sentinel, summon, t, uac, verdict, world};

fn agent(seat: &SeatAddress) -> Actor {
    Actor::Seat {
        seat: seat.clone(),
        session: None,
    }
}

fn land(bead: &BeadId, head: &CommitId) -> Reaction {
    Reaction::Land {
        bead: bead.clone(),
        head: head.clone(),
    }
}

/// The landings the ledger still has in hand, each with whether it is
/// under way.
fn in_hand(w: &World) -> Vec<(Reaction, bool)> {
    let reactions = w.ledger.state().reactions;
    let lands = reactions
        .into_iter()
        .filter(|held| matches!(held.reaction, Reaction::Land { .. }));
    lands
        .map(|held| (held.reaction, held.base.is_some()))
        .collect()
}

fn result(result: LandingResult) -> ChangeKind {
    ChangeKind::LandingResult { result }
}

/// The default rules, with the landing made on the verdict alone.
fn landing_directly() -> RuleSet {
    let start = DEFAULT_RULES
        .find("[[rule]]\nid = \"landing\"")
        .expect("the landing rule is the last of the file");
    let direct = format!(
        "{}{}",
        &DEFAULT_RULES[..start],
        r#"[[rule]]
id = "landing"
on = { change = "gate_verdict", verdict = "green" }
by = ["system"]
bead = { kinds = ["epic", "task", "bug"] }
require = ["go"]
reaction = "land"
"#
    );
    RuleSet::parse(&direct).expect("a valid rule file")
}

#[test]
fn only_the_coordinating_role_and_the_slayer_ask_for_a_landing() {
    let w = world();
    w.judged(&w.one, "s-1", &commit('1'));

    for actor in [
        agent(&sentinel(&w.one)),
        agent(&parsed("pm@maykr")),
        agent(&parsed("uac@other")),
        agent(&parsed("uac@maykr/bead-2")),
        Actor::Daemon,
    ] {
        let asked = w.engine().request_landing(&actor, &w.one, t(6));
        assert_eq!(asked, Err(EngineError::NotCoordinator { actor }));
    }
    assert_eq!(in_hand(&w), []);
    assert_eq!(w.forge.landings(), []);

    for actor in [agent(&uac()), Actor::Slayer] {
        let w = world();
        let head = commit('1');
        w.judged(&w.one, "s-1", &head);
        let asked = w.engine().request_landing(&actor, &w.one, t(6));
        assert_eq!(asked, Ok(land(&w.one, &head)), "{actor}");
        assert_eq!(w.forge.landings().len(), 1, "{actor}");
    }
}

#[test]
fn a_landing_needs_a_green_verdict() {
    let w = world();
    let no_verdict = EngineError::NoGreenVerdict {
        bead: w.one.clone(),
    };
    // No verdict at all: the gate still runs.
    w.offered(&w.one, "s-1", &commit('1'));
    let asked = w.engine().request_landing(&agent(&uac()), &w.one, t(5));
    assert_eq!(asked, Err(no_verdict.clone()));

    // A red one.
    let w = world();
    w.gate.fail(&commit('1'), EVIDENCE);
    w.judged(&w.one, "s-1", &commit('1'));
    let asked = w.engine().request_landing(&agent(&uac()), &w.one, t(6));
    assert_eq!(asked, Err(no_verdict));
    assert_eq!(w.forge.landings(), []);

    // And a bead that is closed lands nothing.
    let w = world();
    w.judged(&w.one, "s-1", &commit('1'));
    w.store().close(&Actor::Slayer, &w.one, t(6)).unwrap();
    let asked = w.engine().request_landing(&agent(&uac()), &w.one, t(7));
    let closed = BeadError::Closed { id: w.one.clone() };
    assert_eq!(asked, Err(EngineError::Store(closed)));
}

#[test]
fn a_landing_records_the_commit_closes_the_bead_and_wakes_the_coordinating_role() {
    let w = world();
    let head = commit('1');
    w.judged(&w.one, "s-1", &head);
    let before = w.changes_to(&w.one).len();

    w.engine()
        .request_landing(&agent(&uac()), &w.one, t(6))
        .unwrap();

    let on_main = w.forge.tip();
    assert_eq!(w.forge.landings(), [(w.one.clone(), head, on_main.clone())]);
    // The fact with the commit, then the end of the ownership and the
    // close, all the daemon's.
    let daemon = |what| (Actor::Daemon, what);
    assert_eq!(
        w.changes_to(&w.one)[before..],
        [
            daemon(landed(&on_main)),
            daemon(ChangeKind::Released),
            daemon(ChangeKind::Closed)
        ]
    );
    assert!(w.is_closed(&w.one));
    assert_eq!(w.owner(&w.one), None);
    assert_eq!(in_hand(&w), []);
    assert_eq!(w.ledger.state().closing, []);

    // The default rule for a landing wakes the coordinating role. It was
    // woken for the verdict as well: that summon is the older one.
    let pumped = w.engine().pump(t(7)).unwrap();
    let rules: Vec<&str> = pumped
        .summons
        .iter()
        .map(|(id, _)| id.rule().as_str())
        .collect();
    assert_eq!(rules, ["landing", "r9"]);
    assert_eq!(pumped.summons[0].1, Step::Started);
}

#[test]
fn a_landing_asked_for_twice_is_made_once() {
    let w = world();
    let head = commit('1');
    w.judged(&w.one, "s-1", &head);
    w.forge.make_unavailable();

    for second in 6..9 {
        let asked = w
            .engine()
            .request_landing(&Actor::Slayer, &w.one, t(second));
        assert_eq!(asked, Ok(land(&w.one, &head)));
    }
    assert_eq!(in_hand(&w), [(land(&w.one, &head), false)]);

    w.forge.make_available();
    w.engine().tick(t(9)).unwrap();
    w.engine().tick(t(10)).unwrap();

    assert_eq!(w.forge.landings().len(), 1);
    assert_eq!(w.facts(&w.one).len(), 3, "report, verdict, landing");
    // Closed: asking again is refused, and nothing lands again.
    let again = w.engine().request_landing(&Actor::Slayer, &w.one, t(11));
    assert!(matches!(again, Err(EngineError::Store(_))));
    assert_eq!(w.forge.landings().len(), 1);
}

#[test]
fn a_project_whose_rules_say_land_lands_on_the_verdict_alone() {
    let mut w = world();
    w.rules = landing_directly();
    let head = commit('1');

    w.judged(&w.one, "s-1", &head);
    assert_eq!(w.forge.landings(), []);
    let pumped = w.engine().pump(t(6)).unwrap();

    // Nobody was woken to ask: the rule gave the landing, the daemon made it.
    assert_eq!(pumped.summons, []);
    assert_eq!(pumped.reactions.len(), 1);
    assert_eq!(pumped.reactions[0].1, land(&w.one, &head));
    assert_eq!(w.forge.landings().len(), 1);
    assert!(w.is_closed(&w.one));
    assert_eq!(w.mux.running(), []);
}

#[test]
fn without_go_nothing_lands() {
    let w = world();
    let head = commit('1');
    w.judged(&w.one, "s-1", &head);
    w.steer(Action::ClearGo, &w.mission);

    w.engine()
        .request_landing(&agent(&uac()), &w.one, t(6))
        .unwrap();
    w.engine().tick(t(7)).unwrap();
    assert_eq!(w.forge.landings(), []);
    assert_eq!(in_hand(&w), [(land(&w.one, &head), false)]);

    // Go again: it lands.
    w.steer(Action::Go, &w.mission);
    w.engine().tick(t(8)).unwrap();
    assert_eq!(w.forge.landings().len(), 1);
}

#[test]
fn a_base_that_moved_makes_the_gate_run_again_before_the_landing() {
    let w = world();
    let (head, first) = (commit('1'), w.forge.tip());
    w.judged(&w.one, "s-1", &head);
    w.engine().pump(t(6)).unwrap();
    let moved = w.forge.advance();

    w.engine()
        .request_landing(&agent(&uac()), &w.one, t(7))
        .unwrap();

    // A verdict for another base is no verdict for this one.
    assert_eq!(w.forge.landings(), []);
    assert_eq!(
        w.gate.started(),
        [w.run(&w.one, &head, &first), w.run(&w.one, &head, &moved)]
    );
    assert_eq!(in_hand(&w), [(land(&w.one, &head), false)]);
    w.engine().tick(t(8)).unwrap();
    assert_eq!(w.forge.landings(), [], "the gate still runs");

    w.gate.finish_all();
    w.engine().tick(t(9)).unwrap();
    assert_eq!(
        w.facts(&w.one)[1..],
        [
            verdict(&head, &first, Verdict::Green),
            verdict(&head, &moved, Verdict::Green)
        ]
    );
    // The landing is asked for already: the second green verdict wakes
    // nobody to ask again.
    let pumped = w.engine().pump(t(10)).unwrap();
    assert_eq!(pumped.summons, []);
    w.engine().tick(t(11)).unwrap();

    let landings = w.forge.landings();
    assert_eq!(landings.len(), 1);
    assert!(w.is_closed(&w.one));
    assert_eq!(w.gate.started().len(), 2);
}

#[test]
fn a_second_green_verdict_that_is_read_after_the_landing_wakes_nobody_to_ask_again() {
    for conflict in [false, true] {
        let w = world();
        let head = commit('1');
        w.judged(&w.one, "s-1", &head);
        w.engine().pump(t(6)).unwrap();
        w.forge.advance();
        if conflict {
            w.forge.conflict(&head);
        }
        w.engine()
            .request_landing(&agent(&uac()), &w.one, t(7))
            .unwrap();
        w.gate.finish_all();
        // Two ticks before the next pump: the second verdict is recorded
        // and the landing is made before the verdict is read.
        w.engine().tick(t(8)).unwrap();
        w.engine().tick(t(9)).unwrap();
        assert_eq!(in_hand(&w), [], "conflict: {conflict}");

        let pumped = w.engine().pump(t(10)).unwrap();

        let rules: Vec<&str> = pumped
            .summons
            .iter()
            .map(|(id, _)| id.rule().as_str())
            .collect();
        let wanted = if conflict { "r8-conflict" } else { "r9" };
        assert_eq!(rules, [wanted]);
        w.engine().tick(t(11)).unwrap();
        assert_eq!(w.facts(&w.one).len(), 4, "report, two verdicts, one result");
    }
}

#[test]
fn a_green_verdict_after_a_landing_result_is_news_again() {
    let w = world();
    let head = commit('1');
    w.judged(&w.one, "s-1", &head);
    w.engine().pump(t(6)).unwrap();
    w.forge.conflict(&head);
    w.engine()
        .request_landing(&agent(&uac()), &w.one, t(7))
        .unwrap();
    let woken = summon(w.last_change(), "r8-conflict", &sentinel(&w.one));
    let mut engine = w.engine();
    engine.pump(t(8)).unwrap();
    engine.brief(&woken, &parsed("s-9"), t(9)).unwrap();

    // The owner reports the same head again, and the forge takes it now.
    w.forge.accept(&head);
    let report = maykr_core::Report::Done {
        head: Some(head.clone()),
    };
    engine.report(&parsed("s-9"), report, t(10)).unwrap();
    w.exit(&sentinel(&w.one));
    engine.pump(t(11)).unwrap();
    engine.tick(t(12)).unwrap();

    // Green for the same head as before, but a landing result lies
    // between: the coordinating role is asked again.
    let wake = summon(w.last_change(), "landing", &uac());
    let pumped = engine.pump(t(13)).unwrap();
    assert_eq!(pumped.summons.len(), 1);
    assert_eq!(pumped.summons[0].0, wake);
}

#[test]
fn a_gate_that_turns_red_on_the_new_base_lands_nothing() {
    let w = world();
    let head = commit('1');
    w.judged(&w.one, "s-1", &head);
    w.engine().pump(t(6)).unwrap();
    let moved = w.forge.advance();
    w.engine()
        .request_landing(&agent(&uac()), &w.one, t(7))
        .unwrap();

    w.gate.fail(&head, EVIDENCE);
    w.gate.finish_all();
    w.engine().tick(t(8)).unwrap();
    w.engine().tick(t(9)).unwrap();

    assert_eq!(
        w.facts(&w.one).last(),
        Some(&verdict(&head, &moved, Verdict::Red))
    );
    assert_eq!(w.forge.landings(), []);
    assert_eq!(in_hand(&w), [], "the landing is dropped");
    // The red verdict goes back to the owner.
    let wake = summon(w.last_change(), "r8-gate-red", &sentinel(&w.one));
    let pumped = w.engine().pump(t(10)).unwrap();
    assert_eq!(pumped.summons, [(wake, Step::Started)]);
}

#[test]
fn a_conflict_is_recorded_and_goes_back_to_the_owner() {
    let w = world();
    let head = commit('1');
    w.judged(&w.one, "s-1", &head);
    w.engine().pump(t(6)).unwrap();
    w.forge.conflict(&head);

    w.engine()
        .request_landing(&agent(&uac()), &w.one, t(7))
        .unwrap();

    assert_eq!(
        w.facts(&w.one).last(),
        Some(&result(LandingResult::Conflict))
    );
    assert_eq!(w.forge.landings(), []);
    assert!(!w.is_closed(&w.one));
    assert_eq!(w.owner(&w.one).unwrap().seat, sentinel(&w.one));
    assert_eq!(in_hand(&w), []);
    let wake = summon(w.last_change(), "r8-conflict", &sentinel(&w.one));
    let pumped = w.engine().pump(t(8)).unwrap();
    assert_eq!(pumped.summons, [(wake.clone(), Step::Started)]);
    let brief = w.engine().brief(&wake, &parsed("s-9"), t(9)).unwrap();
    assert!(brief.reason.contains("met a conflict"));
    // Nothing is tried again by itself.
    w.engine().tick(t(10)).unwrap();
    assert_eq!(w.facts(&w.one).len(), 3);
}

#[test]
fn a_refused_landing_is_recorded_and_the_slayer_gets_a_notice() {
    let w = world();
    let head = commit('1');
    w.judged(&w.one, "s-1", &head);
    w.engine().pump(t(6)).unwrap();
    w.forge.refuse(&head);

    w.engine()
        .request_landing(&agent(&uac()), &w.one, t(7))
        .unwrap();

    assert_eq!(
        w.facts(&w.one).last(),
        Some(&result(LandingResult::Refused))
    );
    assert!(!w.is_closed(&w.one));
    let pumped = w.engine().pump(t(8)).unwrap();
    assert_eq!(pumped.summons, []);
    let notice = InboxItem::Note {
        bead: w.one.clone(),
        kind: InboxKind::Notice,
        text: "The forge refused to land the head of this bead.".to_owned(),
    };
    assert_eq!(w.engine().inbox_slayer().unwrap(), [notice]);
}

#[test]
fn two_green_heads_land_one_after_the_other_each_on_the_base_as_it_is() {
    let w = world();
    let (one, two, start) = (commit('1'), commit('2'), w.forge.tip());
    w.judged(&w.one, "s-1", &one);
    w.judged(&w.two, "s-2", &two);
    let mut engine = w.engine();

    engine
        .request_landing(&agent(&uac()), &w.one, t(6))
        .unwrap();
    engine
        .request_landing(&agent(&uac()), &w.two, t(6))
        .unwrap();

    // The first landed and moved the base: the second was judged on the
    // base before it, so the gate runs for it again.
    let first = w.forge.tip();
    assert_eq!(w.forge.landings(), [(w.one.clone(), one, first.clone())]);
    assert_eq!(in_hand(&w), [(land(&w.two, &two), false)]);
    assert_eq!(w.gate.started().len(), 3);
    assert_eq!(w.gate.started()[2], w.run(&w.two, &two, &first));

    w.gate.finish_all();
    engine.tick(t(7)).unwrap();
    engine.tick(t(8)).unwrap();

    let landings = w.forge.landings();
    assert_eq!(landings.len(), 2);
    assert_eq!(landings[1], (w.two.clone(), two, w.forge.tip()));
    assert_ne!(start, first);
    assert!(w.is_closed(&w.one) && w.is_closed(&w.two));
}

#[test]
fn while_one_landing_is_under_way_no_other_begins() {
    let w = world();
    let (one, two) = (commit('1'), commit('2'));
    w.judged(&w.one, "s-1", &one);
    w.judged(&w.two, "s-2", &two);
    // The daemon died with the first landing under way, and the forge
    // cannot be asked what came of it.
    w.forge.make_unavailable();
    w.engine()
        .request_landing(&Actor::Slayer, &w.one, t(6))
        .unwrap();
    let mut state = w.ledger.state();
    state.reactions[0].base = Some(w.forge.tip());
    w.ledger.set(state);
    w.engine()
        .request_landing(&Actor::Slayer, &w.two, t(6))
        .unwrap();
    assert_eq!(
        in_hand(&w),
        [(land(&w.one, &one), true), (land(&w.two, &two), false)]
    );

    w.forge.make_available();
    w.engine().tick(t(7)).unwrap();

    // The one under way is settled first, the other after the gate ran on
    // the new base.
    assert_eq!(w.forge.landings().len(), 1);
    assert_eq!(w.forge.landings()[0].0, w.one);
    w.gate.finish_all();
    w.engine().tick(t(8)).unwrap();
    w.engine().tick(t(9)).unwrap();
    assert_eq!(w.forge.landings().len(), 2);
}

#[test]
fn a_landing_that_was_under_way_when_the_base_moved_is_gated_again() {
    let w = world();
    let head = commit('1');
    w.judged(&w.one, "s-1", &head);
    w.forge.make_unavailable();
    w.engine()
        .request_landing(&Actor::Slayer, &w.one, t(6))
        .unwrap();
    // Under way on the base of the verdict, and then somebody else landed.
    let mut state = w.ledger.state();
    state.reactions[0].base = Some(w.forge.tip());
    w.ledger.set(state);
    w.forge.make_available();
    let moved = w.forge.advance();

    w.engine().tick(t(7)).unwrap();

    assert_eq!(w.forge.landings(), []);
    assert_eq!(in_hand(&w), [(land(&w.one, &head), false)]);
    assert_eq!(w.gate.started().last(), Some(&w.run(&w.one, &head, &moved)));
}

#[test]
fn a_tick_names_the_arenas_that_cannot_be_asked() {
    let w = world();
    assert_eq!(w.engine().tick(t(1)).unwrap().unreachable, []);

    w.mux.make_unreachable(&super::triton());

    assert_eq!(
        w.engine().tick(t(2)).unwrap().unreachable,
        [super::triton()]
    );
}
