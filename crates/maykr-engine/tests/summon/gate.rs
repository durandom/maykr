//! The gate: a head reported done is gated on the base as it is, and the
//! verdict becomes a fact on the bead.

use maykr_core::steering::Action;
use maykr_core::{Actor, BeadStore, Reaction, Report, Verdict};
use maykr_engine::{EVIDENCE_IN_BRIEF, Step};

use super::{EVIDENCE, World, commit, parsed, sentinel, summon, t, uac, verdict, world};

/// The gate runs the ledger still has in hand, each with the base it was
/// started on, if it was.
fn in_hand(w: &World) -> Vec<(Reaction, bool)> {
    let reactions = w.ledger.state().reactions;
    let gates = reactions
        .into_iter()
        .filter(|held| matches!(held.reaction, Reaction::RunGate { .. }));
    gates
        .map(|held| (held.reaction, held.base.is_some()))
        .collect()
}

#[test]
fn done_with_a_head_starts_one_gate_run_on_the_base_as_it_is() {
    let w = world();
    let (head, base) = (commit('1'), w.forge.tip());

    w.offered(&w.one, "s-1", &head);

    let run = w.run(&w.one, &head, &base);
    assert_eq!(w.gate.started(), std::slice::from_ref(&run));
    // The daemon remembers the run by its base, durably.
    let gate = Reaction::RunGate {
        bead: w.one.clone(),
        head: head.clone(),
    };
    assert_eq!(in_hand(&w), [(gate, true)]);
    // While it runs, every tick asks and nothing else happens. A base that
    // moves meanwhile does not move the run.
    w.forge.advance();
    for second in 5..9 {
        w.engine().tick(t(second)).unwrap();
    }
    assert_eq!(w.gate.started(), [run]);
    assert_eq!(w.facts(&w.one).len(), 1, "the report, and no verdict yet");
}

#[test]
fn a_green_verdict_is_recorded_once_and_wakes_the_coordinating_role() {
    let w = world();
    let (head, base) = (commit('1'), w.forge.tip());
    w.offered(&w.one, "s-1", &head);

    w.gate.finish_all();
    w.engine().tick(t(5)).unwrap();

    let green = verdict(&head, &base, Verdict::Green);
    assert_eq!(w.facts(&w.one)[1..], *std::slice::from_ref(&green));
    assert_eq!(in_hand(&w), []);
    // The default rule wakes the coordinating role, who asks for the
    // landing.
    let wake = summon(w.last_change(), "landing", &uac());
    let pumped = w.engine().pump(t(6)).unwrap();
    assert_eq!(pumped.summons, [(wake, Step::Started)]);
    // Nothing is recorded a second time.
    for second in 7..10 {
        w.engine().tick(t(second)).unwrap();
        w.engine().pump(t(second)).unwrap();
    }
    assert_eq!(w.facts(&w.one)[1..], [green]);
    assert_eq!(w.gate.started().len(), 1);
    // The seat keeps the bead until it has landed.
    assert_eq!(w.owner(&w.one).unwrap().seat, sentinel(&w.one));
}

#[test]
fn a_red_verdict_carries_the_evidence_and_goes_back_to_the_owner() {
    let w = world();
    let (head, base) = (commit('1'), w.forge.tip());
    w.gate.fail(&head, EVIDENCE);

    w.judged(&w.one, "s-1", &head);

    let red = verdict(&head, &base, Verdict::Red);
    assert_eq!(w.facts(&w.one)[1..], [red]);
    let wake = summon(w.last_change(), "r8-gate-red", &sentinel(&w.one));
    let pumped = w.engine().pump(t(6)).unwrap();
    assert_eq!(pumped.summons, [(wake.clone(), Step::Started)]);
    let brief = w.engine().brief(&wake, &parsed("s-2"), t(7)).unwrap();
    assert!(brief.reason.contains("The gate is red"));
}

#[test]
fn a_gate_that_cannot_be_reached_is_asked_again_until_it_can() {
    let w = world();
    let head = commit('1');
    w.gate.make_unavailable();
    w.offered(&w.one, "s-1", &head);
    w.engine().tick(t(5)).unwrap();
    assert_eq!(w.gate.started(), []);
    assert_eq!(in_hand(&w).len(), 1);

    w.gate.make_available();
    w.engine().tick(t(6)).unwrap();
    assert_eq!(w.gate.started().len(), 1);

    // Cut off again while the run is over: unknown is no verdict.
    w.gate.finish_all();
    w.gate.make_unavailable();
    w.engine().tick(t(7)).unwrap();
    assert_eq!(w.facts(&w.one).len(), 1);
    w.gate.make_available();
    w.engine().tick(t(8)).unwrap();
    assert_eq!(w.facts(&w.one).len(), 2);
    assert_eq!(w.gate.started().len(), 1);
}

#[test]
fn without_the_base_no_gate_run_starts() {
    let w = world();
    w.forge.make_unavailable();
    w.offered(&w.one, "s-1", &commit('1'));
    w.engine().tick(t(5)).unwrap();
    assert_eq!(w.gate.started(), []);
    assert_eq!(in_hand(&w).len(), 1);

    w.forge.make_available();
    w.engine().tick(t(6)).unwrap();

    assert_eq!(w.gate.started().len(), 1);
}

#[test]
fn under_a_hold_no_gate_run_starts_and_no_verdict_is_taken() {
    let w = world();
    let (head, base) = (commit('1'), w.forge.tip());
    w.at_work(&w.one, "s-1");
    let report = Report::Done {
        head: Some(head.clone()),
    };
    w.engine().report(&parsed("s-1"), report, t(3)).unwrap();
    w.exit(&sentinel(&w.one));
    w.steer(Action::Hold, &w.mission);

    // The hold is in effect when the report is read: the run is kept.
    w.engine().pump(t(4)).unwrap();
    w.engine().tick(t(5)).unwrap();
    assert_eq!(w.gate.started(), []);
    assert_eq!(in_hand(&w).len(), 1);

    w.steer(Action::ClearHold, &w.mission);
    w.engine().pump(t(6)).unwrap();
    assert_eq!(w.gate.started(), [w.run(&w.one, &head, &base)]);

    // A hold that comes while the gate runs: the verdict waits with it.
    w.steer(Action::Hold, &w.mission);
    w.engine().pump(t(7)).unwrap();
    w.gate.finish_all();
    w.engine().tick(t(8)).unwrap();
    assert_eq!(w.facts(&w.one).len(), 1);
    w.steer(Action::ClearHold, &w.mission);
    w.engine().pump(t(9)).unwrap();
    w.engine().tick(t(10)).unwrap();
    assert_eq!(
        w.facts(&w.one)[1..],
        [verdict(&head, &base, Verdict::Green)]
    );
}

#[test]
fn a_new_head_replaces_the_one_before() {
    let w = world();
    let (first, second, base) = (commit('1'), commit('2'), w.forge.tip());
    w.offered(&w.one, "s-1", &first);

    // The Slayer has one more thing; the owner is woken and reports a
    // new head while the gate still runs for the first.
    w.store()
        .comment(&Actor::Slayer, &w.one, None, "One more thing.", t(5))
        .unwrap();
    let again = summon(w.last_change(), "r2", &sentinel(&w.one));
    let mut engine = w.engine();
    engine.pump(t(6)).unwrap();
    engine.brief(&again, &parsed("s-2"), t(7)).unwrap();
    let report = Report::Done {
        head: Some(second.clone()),
    };
    engine.report(&parsed("s-2"), report, t(8)).unwrap();
    w.exit(&sentinel(&w.one));
    engine.pump(t(9)).unwrap();

    w.gate.finish_all();
    engine.tick(t(10)).unwrap();

    // One verdict, for the head that counts.
    assert_eq!(in_hand(&w), []);
    let verdicts: Vec<_> = w.facts(&w.one).into_iter().skip(2).collect();
    assert_eq!(verdicts, [verdict(&second, &base, Verdict::Green)]);
}

#[test]
fn a_bead_that_was_closed_meanwhile_is_not_gated() {
    let w = world();
    w.offered(&w.one, "s-1", &commit('1'));
    w.store().close(&Actor::Slayer, &w.one, t(5)).unwrap();

    w.gate.finish_all();
    w.engine().tick(t(6)).unwrap();

    assert_eq!(in_hand(&w), []);
    assert_eq!(w.facts(&w.one).len(), 1, "no verdict on a closed bead");
}

/// The owner of a red head is woken, and the brief it gets.
fn brief_of_red(w: &World, head: &str) -> String {
    let head = commit(head.chars().next().unwrap());
    w.gate.fail(&head, EVIDENCE);
    w.judged(&w.one, "s-1", &head);
    w.engine().pump(t(6)).unwrap();
    let wake = summon(w.last_change(), "r8-gate-red", &sentinel(&w.one));
    let brief = w.engine().brief(&wake, &parsed("s-2"), t(7)).unwrap();
    brief.reason
}

#[test]
fn the_brief_of_a_red_verdict_holds_the_end_of_the_evidence_and_never_more_than_its_bound() {
    let w = world();
    let long = format!(
        "the beginning\n{}the very end\n",
        "a line \u{e4}\n".repeat(5000)
    );
    w.gate.write_evidence(EVIDENCE, &long);

    let reason = brief_of_red(&w, "1");

    let (said, end) = reason.split_once("evidence:\n").expect("the evidence");
    assert!(said.contains("The gate is red"), "{said}");
    assert!(end.ends_with("the very end"), "{end}");
    assert!(!end.contains("the beginning"));
    assert!(end.len() <= EVIDENCE_IN_BRIEF, "{}", end.len());
    assert!(end.len() > EVIDENCE_IN_BRIEF / 2, "{}", end.len());
}

#[test]
fn without_evidence_to_read_the_brief_is_given_all_the_same() {
    let w = world();
    let reason = brief_of_red(&w, "1");
    assert!(reason.contains("The gate is red"), "{reason}");
    assert!(!reason.contains("evidence"), "{reason}");
}

#[test]
fn a_red_head_reported_again_is_gated_anew_only_when_the_gate_was_configured_anew() {
    for reconfigured in [false, true] {
        let w = world();
        let head = commit('1');
        brief_of_red(&w, "1");
        if reconfigured {
            w.gate.reconfigure();
            w.gate.pass(&head);
        }

        let report = Report::Done {
            head: Some(head.clone()),
        };
        w.engine().report(&parsed("s-2"), report, t(8)).unwrap();
        w.exit(&sentinel(&w.one));
        w.engine().pump(t(9)).unwrap();
        w.gate.finish_all();
        w.engine().tick(t(10)).unwrap();

        assert_eq!(w.gate.started().len(), if reconfigured { 2 } else { 1 });
        let base = w.forge.tip();
        let says = if reconfigured {
            Verdict::Green
        } else {
            Verdict::Red
        };
        assert_eq!(w.facts(&w.one).last(), Some(&verdict(&head, &base, says)));
    }
}
