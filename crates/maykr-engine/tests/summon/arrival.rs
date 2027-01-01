//! A head that was reported done and that the gate cannot get at: whose
//! fault it is says who is woken, and nobody waits in silence.

use maykr_core::steering::Action;
use maykr_core::{BeadStore, Report, SeatAddress, SummonId};
use maykr_engine::{FAULT_AFTER, GATE_FAULT_RULE, NOT_ARRIVED_PROMPTS, NOT_ARRIVED_RULE, Wait};

use super::{EVIDENCE, World, beat, commit, parsed, sentinel, t, uac, world};

/// The summons of a rule the ledger holds, for a seat.
fn woken(w: &World, rule: &str, seat: &SeatAddress) -> Vec<SummonId> {
    let state = w.ledger.state();
    let ids = state.intents.keys();
    ids.filter(|id| id.rule().as_str() == rule && id.seat() == seat)
        .cloned()
        .collect()
}

/// The row of the gate in `maykr waits`.
fn gate_row(w: &World) -> Wait {
    let waits = w.engine().waits().unwrap().waits;
    let row = waits.iter().find(|wait| wait.on == "gate");
    row.unwrap_or_else(|| panic!("no row of the gate: {waits:?}"))
        .clone()
}

/// The session that was woken fetches its brief and reports `digit` done.
/// Gives the reason in the brief.
fn reports_again(w: &World, digit: char, at: u64) -> String {
    let seat = sentinel(&w.one);
    let mut engine = w.engine();
    let briefs = w.fetch(&mut engine, &seat, t(at));
    let [brief] = &briefs[..] else {
        panic!("not one brief: {briefs:?}");
    };
    let (_, session) = w.session_of(&seat).unwrap();
    let head = Some(commit(digit));
    engine
        .report(&session, Report::Done { head }, t(at))
        .unwrap();
    w.exit(&seat);
    brief.reason.clone()
}

/// Seconds after which a fault that lasts is told.
const LONG: u64 = FAULT_AFTER.as_secs() + 10;

#[test]
fn a_head_that_did_not_arrive_wakes_the_seat_that_reported_it_with_the_prompt() {
    let mut w = world();
    w.config.not_arrived = "Look: {what} Then report again.".to_owned();
    w.gate.lose(&commit('1'));
    w.offered(&w.one, "s-1", &commit('1'));
    let seat = sentinel(&w.one);

    beat(&w, 5, 5);

    // Once for this report, however often the gate is tried.
    assert_eq!(woken(&w, NOT_ARRIVED_RULE, &seat).len(), 1);
    assert_eq!(woken(&w, NOT_ARRIVED_RULE, &uac()), []);
    let reason = reports_again(&w, '1', 10);
    assert!(reason.starts_with("Look: "), "{reason}");
    assert!(reason.ends_with(" Then report again."), "{reason}");
    assert!(reason.contains(commit('1').as_str()), "{reason}");
}

#[test]
fn the_prompt_as_shipped_names_the_contract_and_no_way_of_the_work() {
    let text = maykr_engine::DEFAULT_NOT_ARRIVED;
    assert!(text.contains("{what}"));
    assert!(text.contains("contract") && text.contains("report again"));
    assert!(!text.to_lowercase().contains("push"));
}

#[test]
fn the_same_head_reported_again_after_it_arrived_is_gated() {
    let w = world();
    w.gate.lose(&commit('1'));
    w.offered(&w.one, "s-1", &commit('1'));
    beat(&w, 5, 2);

    w.gate.find(&commit('1'));
    reports_again(&w, '1', 10);
    beat(&w, 11, 2);

    assert_eq!(w.gate.started().len(), 1);
    assert!(w.ledger.state().stuck.is_empty());
    assert_eq!(woken(&w, NOT_ARRIVED_RULE, &sentinel(&w.one)), []);
}

#[test]
fn after_three_prompts_the_coordinating_role_is_woken_in_place_of_the_seat() {
    let w = world();
    let seat = sentinel(&w.one);
    // The same head and other ones: the count is that of the bead.
    let heads = ['1', '1', '2', '3'];
    for head in heads {
        w.gate.lose(&commit(head));
    }
    w.offered(&w.one, "s-1", &commit(heads[0]));
    for (nth, head) in (1..=NOT_ARRIVED_PROMPTS).zip(&heads[1..]) {
        let at = u64::from(nth) * 100;
        beat(&w, at, 3);
        assert_eq!(woken(&w, NOT_ARRIVED_RULE, &seat).len(), 1, "prompt {nth}");
        assert_eq!(woken(&w, NOT_ARRIVED_RULE, &uac()), []);
        reports_again(&w, *head, at + 10);
    }

    beat(&w, 400, 5);

    assert_eq!(woken(&w, NOT_ARRIVED_RULE, &seat), []);
    let [id] = &woken(&w, NOT_ARRIVED_RULE, &uac())[..] else {
        panic!("the coordinating role is woken once");
    };
    let intent = w.intent(id);
    assert_eq!(intent.bead, w.one);
    assert!(intent.reason.contains(commit('3').as_str()));
}

#[test]
fn when_a_head_arrives_the_count_begins_anew() {
    let w = world();
    w.gate.lose(&commit('1'));
    w.offered(&w.one, "s-1", &commit('1'));
    beat(&w, 5, 2);
    assert_eq!(w.ledger.state().stuck[&w.one].prompts, 1);

    // It arrives and is red; the next head does not arrive.
    w.gate.fail(&commit('1'), "gate/1.log");
    w.gate.find(&commit('1'));
    reports_again(&w, '1', 10);
    beat(&w, 11, 2);
    w.gate.finish_all();
    beat(&w, 20, 2);
    w.gate.lose(&commit('2'));
    reports_again(&w, '2', 30);
    beat(&w, 31, 2);

    assert_eq!(w.ledger.state().stuck[&w.one].prompts, 1);
}

#[test]
fn a_prompt_nobody_has_got_yet_is_taken_back_when_the_head_arrives() {
    let mut w = world();
    w.gate.lose(&commit('1'));
    w.offered(&w.one, "s-1", &commit('1'));
    // No place is free: the summon waits.
    w.config.cap = 0;
    beat(&w, 5, 2);
    assert_eq!(woken(&w, NOT_ARRIVED_RULE, &sentinel(&w.one)).len(), 1);

    w.gate.find(&commit('1'));
    beat(&w, 7, 2);

    assert_eq!(woken(&w, NOT_ARRIVED_RULE, &sentinel(&w.one)), []);
    assert_eq!(w.gate.started().len(), 1);
}

#[test]
fn a_seat_that_works_already_is_not_woken_beside_its_work() {
    let w = world();
    let seat = sentinel(&w.one);
    w.gate.make_unavailable();
    w.offered(&w.one, "s-1", &commit('1'));
    w.store()
        .comment(
            &maykr_core::Actor::Slayer,
            &w.one,
            None,
            "One more thing.",
            t(5),
        )
        .unwrap();
    beat(&w, 6, 2);
    w.gate.lose(&commit('1'));
    w.gate.make_available();
    beat(&w, 8, 3);

    assert_eq!(woken(&w, NOT_ARRIVED_RULE, &seat), []);
    assert_eq!(w.ledger.state().stuck[&w.one].prompts, 0);
    // It reports the same head again, and that one is still not there.
    reports_again(&w, '1', 20);
    beat(&w, 21, 3);
    assert_eq!(woken(&w, NOT_ARRIVED_RULE, &seat).len(), 1);
}

#[test]
fn a_fault_that_is_not_the_seats_wakes_the_coordinating_role_once_and_late() {
    // The gate cannot be reached, or the forge cannot say the base.
    for forge in [false, true] {
        let w = world();
        if forge {
            w.forge.make_unavailable();
        } else {
            w.gate.make_unavailable();
        }
        w.offered(&w.one, "s-1", &commit('1'));

        beat(&w, 5, 5);
        assert_eq!(woken(&w, GATE_FAULT_RULE, &uac()), [], "it may pass");

        beat(&w, LONG, 3);
        let [id] = &woken(&w, GATE_FAULT_RULE, &uac())[..] else {
            panic!("the coordinating role is woken once");
        };
        let said = w.intent(id).reason;
        assert!(said.contains("not available"), "{said}");
        // It has read that and reports; the fault goes on.
        let mut engine = w.engine();
        w.fetch(&mut engine, &uac(), t(LONG + 5));
        let (_, session) = w.session_of(&uac()).unwrap();
        engine
            .report(&session, Report::Done { head: None }, t(LONG + 5))
            .unwrap();
        w.exit(&uac());
        beat(&w, 3 * LONG, 3);
        assert_eq!(woken(&w, GATE_FAULT_RULE, &uac()), []);
        // The seat is never woken for it.
        assert_eq!(w.session_of(&sentinel(&w.one)), None);
        assert_eq!(w.ledger.state().stuck[&w.one].prompts, 0);

        w.gate.make_available();
        w.forge.make_available();
        beat(&w, 3 * LONG + 5, 1);
        assert_eq!(w.gate.started().len(), 1);
        assert!(w.ledger.state().stuck.is_empty());
    }
}

#[test]
fn waits_shows_the_reason_all_the_while() {
    let w = world();
    let head = commit('1');
    w.gate.make_unavailable();
    w.offered(&w.one, "s-1", &head);
    let row = gate_row(&w);
    assert!(row.why.contains("the gate is not available"), "{row:?}");
    assert!(row.why.contains(head.as_str()), "{row:?}");
    assert_eq!(row.since, t(4));

    w.gate.lose(&head);
    w.gate.make_available();
    // Before the seat is woken, while it is, and after its next report.
    beat(&w, 5, 1);
    assert!(gate_row(&w).why.contains("did not find"));
    beat(&w, 6, 2);
    assert!(gate_row(&w).why.contains("did not find"));
    reports_again(&w, '1', 10);
    beat(&w, 11, 2);
    assert!(gate_row(&w).why.contains("did not find"));

    // While the gate runs there is nothing to explain.
    w.gate.find(&head);
    beat(&w, 13, 1);
    assert_eq!(gate_row(&w).why, format!("the head {head}"));
}

#[test]
fn under_a_hold_and_without_a_go_nobody_is_woken() {
    for action in [Action::Hold, Action::ClearGo] {
        let w = world();
        w.gate.lose(&commit('1'));
        w.at_work(&w.one, "s-1");
        let head = Some(commit('1'));
        w.engine()
            .report(&parsed("s-1"), Report::Done { head }, t(3))
            .unwrap();
        w.exit(&sentinel(&w.one));
        w.engine().pump(t(4)).unwrap();
        // What the first look put down is taken away: only later ones count.
        let mut state = w.ledger.state();
        state.intents.clear();
        state.stuck.clear();
        w.ledger.set(state);
        w.steer(action, &w.mission);

        beat(&w, LONG, 3);

        assert_eq!(woken(&w, NOT_ARRIVED_RULE, &sentinel(&w.one)), []);
        assert!(w.ledger.state().stuck.is_empty());
    }
}

#[test]
fn a_bead_that_closed_leaves_nothing_behind() {
    let w = world();
    w.gate.lose(&commit('1'));
    w.offered(&w.one, "s-1", &commit('1'));
    beat(&w, 5, 1);
    w.store()
        .close(&maykr_core::Actor::Slayer, &w.one, t(6))
        .unwrap();

    beat(&w, 7, 2);

    let state = w.ledger.state();
    assert!(state.stuck.is_empty() && state.reactions.is_empty());
    assert_eq!(woken(&w, NOT_ARRIVED_RULE, &sentinel(&w.one)), []);
}

#[test]
fn a_check_that_could_not_run_is_no_verdict_and_wakes_the_coordinating_role_and_not_the_seat() {
    let w = world();
    let (head, seat) = (commit('1'), sentinel(&w.one));
    w.gate.break_down(&head, "exit code 127");
    w.offered(&w.one, "s-1", &head);
    w.gate.finish_all();

    // It is tried again all the while, and that is one fault.
    for second in 5..10 {
        beat(&w, second, 1);
        w.gate.finish_all();
    }
    assert!(gate_row(&w).why.contains("exit code 127"));
    assert_eq!(woken(&w, GATE_FAULT_RULE, &uac()), [], "it may pass");
    beat(&w, LONG, 1);
    let [id] = &woken(&w, GATE_FAULT_RULE, &uac())[..] else {
        panic!("the coordinating role is woken once");
    };
    assert!(w.intent(id).reason.contains("exit code 127"));
    assert!(gate_row(&w).why.contains("exit code 127"));

    // No verdict, and nothing for the seat.
    assert_eq!(w.facts(&w.one).len(), 1, "the report alone");
    assert_eq!(w.session_of(&seat), None);
    assert!(w.ledger.state().intents.keys().all(|id| *id.seat() != seat));

    w.gate.mend(&head);
    beat(&w, LONG + 5, 1);
    w.gate.finish_all();
    beat(&w, LONG + 6, 1);
    assert_eq!(w.facts(&w.one).len(), 2, "the verdict");
    assert!(w.ledger.state().stuck.is_empty());
}

#[test]
fn the_brief_of_a_fault_carries_no_evidence_of_a_verdict_that_came_later() {
    let w = world();
    let head = commit('1');
    w.gate.break_down(&head, "exit code 127");
    w.offered(&w.one, "s-1", &head);
    w.gate.finish_all();
    beat(&w, 5, 1);
    beat(&w, LONG, 1);
    let id = woken(&w, GATE_FAULT_RULE, &uac())[0].clone();

    w.gate.mend(&head);
    w.gate.fail(&head, EVIDENCE);
    w.gate.write_evidence(EVIDENCE, "it failed");
    w.gate.finish_all();
    beat(&w, LONG + 1, 1);
    assert_eq!(w.facts(&w.one).len(), 2, "the verdict");

    let brief = w.engine().brief(&id, &parsed("s-9"), t(LONG + 2)).unwrap();
    assert!(!brief.reason.contains("it failed"), "{}", brief.reason);
}
