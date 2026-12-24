//! A summon that a hold stops is kept, not lost: it stays pending under the
//! hold and is carried out when the hold is cleared, if it is still wanted.

use maykr_core::steering::Action;
use maykr_core::{Actor, BeadKind, BeadState, BeadStore, ClaimNumber, Report, WaitingOn};
use maykr_engine::{Pending, Step, Withdrawn};

use super::{LEASE, parsed, sentinel, summon, t, triton, uac, world};

fn held_by(bead: &maykr_core::BeadId) -> Step {
    Step::Pending(Pending::Held { by: bead.clone() })
}

#[test]
fn an_assignment_made_under_a_hold_is_kept_and_starts_when_the_hold_is_cleared() {
    let w = world();
    w.steer(Action::Hold, &w.mission);
    let id = w.assign(&w.two);

    let pumped = w.engine().pump(t(1)).unwrap();

    // Nothing starts, and the summon is in the ledger all the same.
    assert_eq!(pumped.summons, [(id.clone(), held_by(&w.mission))]);
    assert_eq!(pumped.undeliverable, []);
    assert!(w.intent(&id).held);
    assert_eq!(w.intent(&id).fired_at, None);
    assert_eq!(w.mux.started(), []);
    // The rule gave its reaction: that is one attempt, counted once.
    assert_eq!(w.ledger.state().attempts[&w.two][&parsed("r4-assign")], 1);
    for later in [2, 300, 10 * LEASE] {
        let ticked = w.engine().tick(t(later)).unwrap();
        assert_eq!(ticked.summons, [(id.clone(), held_by(&w.mission))]);
    }
    assert_eq!(w.mux.started(), []);
    assert_eq!(w.owner(&w.two), None);

    w.steer(Action::ClearHold, &w.mission);
    let late = 10 * LEASE + 1;
    // Nobody owns a bead below: clearing the hold wakes no owner.
    assert_eq!(w.engine().pump(t(late)).unwrap().summons, []);
    let ticked = w.engine().tick(t(late)).unwrap();

    assert_eq!(ticked.summons, [(id.clone(), Step::Started)]);
    assert_eq!(w.mux.started(), [(triton(), id.clone())]);
    let brief = w.engine().brief(&id, &parsed("s-1"), t(late + 1)).unwrap();
    assert_eq!(brief.claim, Some(ClaimNumber(1)));
    assert_eq!(w.ledger.state().attempts[&w.two][&parsed("r4-assign")], 1);
}

#[test]
fn an_answer_to_a_decision_below_a_held_bead_wakes_the_asker_when_the_hold_is_cleared() {
    let w = world();
    let seat = sentinel(&w.two);
    let first = w.at_work(&w.two, "s-1");
    let mut engine = w.engine();
    let options = ["Old".to_owned(), "New".to_owned()];
    let decision = engine
        .ask(&seat, &w.two, "Old API or new?", &options, None, t(3))
        .unwrap();
    let waiting = Report::Waiting {
        on: WaitingOn::Bead {
            bead: decision.clone(),
        },
    };
    engine.report(&parsed("s-1"), waiting, t(4)).unwrap();
    w.mux.end(&triton(), &first);
    engine.pump(t(5)).unwrap();
    engine.tick(t(5)).unwrap();

    w.steer(Action::Hold, &w.mission);
    engine
        .answer(&decision, Some("New"), None, &Actor::Slayer, t(6))
        .unwrap();
    let pumped = engine.pump(t(7)).unwrap();

    // The answer is the Slayer's and wakes nobody under the hold.
    assert_eq!(pumped.summons.len(), 1);
    let (answer, step) = &pumped.summons[0];
    assert_eq!((answer.rule().as_str(), answer.seat()), ("r5", &seat));
    assert_eq!(*step, held_by(&w.mission));
    assert_eq!(w.store.show(&decision).unwrap().state, BeadState::Closed);
    assert_eq!(w.mux.started().len(), 1);

    // Cleared: the owner goes on, and the answer reaches the same session.
    w.steer(Action::ClearHold, &w.mission);
    let cleared = w.last_change();
    let pumped = engine.pump(t(8)).unwrap();
    let again = summon(cleared, "r6", &seat);
    assert_eq!(pumped.summons, [(again.clone(), Step::Started)]);
    let ticked = engine.tick(t(8)).unwrap();
    let delivered = Step::Delivered { to: again.clone() };
    assert!(ticked.summons.contains(&(answer.clone(), delivered)));
    assert_eq!(w.mux.started().len(), 2);
    let brief = engine.brief(answer, &parsed("s-2"), t(9)).unwrap();
    assert_eq!(brief.bead, decision);
    assert_eq!(brief.reason, "The Slayer answered this decision.");
}

#[test]
fn a_kept_summon_for_work_is_withdrawn_when_go_is_gone_as_the_hold_is_cleared() {
    let w = world();
    w.steer(Action::Hold, &w.mission);
    let id = w.assign(&w.two);
    w.engine().pump(t(1)).unwrap();

    // The Slayer takes the go back under the hold, then clears the hold.
    w.steer(Action::ClearGo, &w.mission);
    w.steer(Action::ClearHold, &w.mission);
    w.engine().pump(t(2)).unwrap();
    let ticked = w.engine().tick(t(3)).unwrap();

    let no_go = Step::Withdrawn(Withdrawn::NoGo {
        bead: w.two.clone(),
    });
    assert_eq!(ticked.summons, [(id.clone(), no_go)]);
    assert!(!w.ledger.state().intents.contains_key(&id));
    assert_eq!(w.mux.started(), []);
    assert_eq!(w.engine().tick(t(4)).unwrap().summons, []);
}

#[test]
fn a_kept_summon_for_work_is_withdrawn_when_its_bead_closed_under_the_hold() {
    let w = world();
    w.steer(Action::Hold, &w.mission);
    // The Slayer says go on an epic below the held Mission: the
    // coordinating role would take it up.
    let epic = w.add(BeadKind::Epic, "One more part", Some(&w.mission));
    w.steer(Action::Go, &epic);
    let id = summon(w.last_change(), "r3", &uac());
    let pumped = w.engine().pump(t(1)).unwrap();
    assert_eq!(pumped.summons, [(id.clone(), held_by(&w.mission))]);

    w.store().close(&Actor::Slayer, &epic, t(2)).expect("close");
    w.steer(Action::ClearHold, &w.mission);
    w.engine().pump(t(3)).unwrap();
    let ticked = w.engine().tick(t(4)).unwrap();

    let closed = Step::Withdrawn(Withdrawn::Closed { bead: epic });
    assert_eq!(ticked.summons, [(id.clone(), closed)]);
    assert!(!w.ledger.state().intents.contains_key(&id));
    assert_eq!(w.mux.started(), []);
}

#[test]
fn a_summon_that_was_pending_when_the_hold_came_is_asked_again_too() {
    let w = world();
    // The Arena is off the network: the summon is saved and not started.
    w.mux.make_unreachable(&triton());
    let id = w.assign(&w.two);
    w.engine().pump(t(1)).unwrap();
    assert!(!w.intent(&id).held);

    w.steer(Action::Hold, &w.mission);
    w.mux.make_reachable(&triton());
    w.engine().pump(t(2)).unwrap();
    w.engine().tick(t(3)).unwrap();
    assert!(w.intent(&id).held);

    w.steer(Action::ClearGo, &w.mission);
    w.steer(Action::ClearHold, &w.mission);
    w.engine().pump(t(4)).unwrap();
    let ticked = w.engine().tick(t(5)).unwrap();

    assert!(matches!(ticked.summons[0].1, Step::Withdrawn(_)));
    assert_eq!(w.mux.started(), []);
}

#[test]
fn the_clearing_of_one_hold_is_not_kept_under_another() {
    let w = world();
    w.at_work(&w.two, "s-1");
    w.steer(Action::Hold, &w.mission);
    w.steer(Action::Hold, &w.two);
    w.engine().pump(t(3)).unwrap();

    // The hold on the bead goes, the one on the Mission stays: the owner
    // is not woken, and nothing is kept: clearing the Mission wakes it.
    w.steer(Action::ClearHold, &w.two);
    let pumped = w.engine().pump(t(4)).unwrap();
    assert_eq!(pumped.summons, []);

    w.steer(Action::ClearHold, &w.mission);
    let cleared = w.last_change();
    let pumped = w.engine().pump(t(5)).unwrap();
    let again = summon(cleared, "r6", &sentinel(&w.two));
    assert_eq!(pumped.summons.len(), 1);
    assert_eq!(pumped.summons[0].0, again);
}
