//! No work without a claim: the check a harness hook makes before each tool
//! call, and every reason it refuses with.

use maykr_core::steering::Action;
use maykr_core::{Actor, BeadStore, ClaimNumber, Report, SessionId};
use maykr_engine::NoWork;

use super::{parsed, sentinel, t, world};

fn s1() -> SessionId {
    parsed("s-1")
}

#[test]
fn a_session_with_its_brief_on_a_bead_its_seat_owns_may_work() {
    let w = world();
    w.at_work(&w.one, "s-1");
    let effects = w.crash.effects();

    assert_eq!(w.engine().may_work(&s1(), t(3)), Ok(()));
    // Long after the lease ran out too: the seat is still the owner.
    assert_eq!(w.engine().may_work(&s1(), t(1_000_000)), Ok(()));

    assert_eq!(w.crash.effects(), effects, "the check writes nothing");
}

#[test]
fn a_session_without_a_brief_may_not_work() {
    let w = world();
    let no_brief = Err(NoWork::NoBrief { session: s1() });
    // Nobody knows it.
    assert_eq!(w.engine().may_work(&s1(), t(1)), no_brief);

    // It was started and has not fetched its brief: no claim yet.
    let id = w.assign(&w.one);
    w.engine().pump(t(1)).unwrap();
    assert_eq!(w.engine().may_work(&s1(), t(2)), no_brief);
    w.engine().brief(&id, &s1(), t(3)).unwrap();
    assert_eq!(w.engine().may_work(&s1(), t(4)), Ok(()));

    // It reported: its work has ended.
    let done = Report::Done { head: None };
    w.engine().report(&s1(), done, t(5)).unwrap();
    assert_eq!(w.engine().may_work(&s1(), t(6)), no_brief);
}

#[test]
fn a_session_whose_seat_is_not_the_owner_any_more_may_not_work() {
    let w = world();
    w.at_work(&w.one, "s-1");
    // The claim ends behind its back.
    w.store()
        .release(&Actor::Slayer, &w.one, ClaimNumber(1), t(3))
        .unwrap();

    let refused = w.engine().may_work(&s1(), t(4)).unwrap_err();

    assert_eq!(
        refused,
        NoWork::NotOwner {
            bead: w.one.clone(),
            owner: None
        }
    );

    // And another seat takes the bead.
    let other = parsed("sentinel@maykr/bead-3");
    w.store()
        .claim(&Actor::Slayer, &w.one, &other, t(600), t(5))
        .unwrap();
    assert_eq!(
        w.engine().may_work(&s1(), t(6)),
        Err(NoWork::NotOwner {
            bead: w.one.clone(),
            owner: Some(other)
        })
    );
}

#[test]
fn under_a_hold_a_session_may_not_work_from_the_moment_it_is_applied() {
    let w = world();
    w.at_work(&w.one, "s-1");

    // On the bead itself. No pump, no tick: the next check refuses.
    w.steer(Action::Hold, &w.one);
    let held = |by: &maykr_core::BeadId| Err(NoWork::Held { by: by.clone() });
    assert_eq!(w.engine().may_work(&s1(), t(3)), held(&w.one));
    w.steer(Action::ClearHold, &w.one);
    assert_eq!(w.engine().may_work(&s1(), t(4)), Ok(()));

    // On the Mission above it.
    w.steer(Action::Hold, &w.mission);
    assert_eq!(w.engine().may_work(&s1(), t(5)), held(&w.mission));
    w.steer(Action::ClearHold, &w.mission);
    assert_eq!(w.engine().may_work(&s1(), t(6)), Ok(()));
    assert_eq!(w.owner(&w.one).unwrap().seat, sentinel(&w.one));
}

#[test]
fn a_seat_without_a_bead_may_not_work_on_a_summon_whose_bead_is_held() {
    let w = world();
    let id = w.go_on_a_new_epic("One more Mission");
    w.engine().pump(t(1)).unwrap();
    w.engine().brief(&id, &s1(), t(2)).unwrap();
    assert_eq!(w.engine().may_work(&s1(), t(3)), Ok(()));
    let epic = w.intent_bead(&id);

    w.steer(Action::Hold, &epic);

    assert_eq!(
        w.engine().may_work(&s1(), t(4)),
        Err(NoWork::Held { by: epic })
    );
}

#[test]
fn a_session_whose_bead_is_closed_may_not_work() {
    let w = world();
    w.at_work(&w.one, "s-1");
    w.store().close(&Actor::Slayer, &w.one, t(3)).unwrap();

    // At once, before the daemon has read the change.
    assert_eq!(
        w.engine().may_work(&s1(), t(4)),
        Err(NoWork::Closed {
            bead: w.one.clone()
        })
    );

    // And after: the summon is finished, the session has no brief left.
    w.engine().pump(t(5)).unwrap();
    assert_eq!(
        w.engine().may_work(&s1(), t(6)),
        Err(NoWork::NoBrief { session: s1() })
    );
    // Closing ended the ownership, and the session that ends is no crash.
    assert_eq!(w.owner(&w.one), None);
    let id = w.mux.running()[0].1.clone();
    w.mux.end(&super::triton(), &id);
    assert_eq!(w.engine().tick(t(7)).unwrap().crashed, []);
}
