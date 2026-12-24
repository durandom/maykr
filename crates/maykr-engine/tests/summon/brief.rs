//! `brief`: the receipt. The session's first call fetches what it needs to
//! begin, and a role that claims its bead gets the claim here, for its seat.

use maykr_core::steering::Action;
use maykr_core::{
    Actor, BeadState, BeadStore, ChangeKind, ChangeSeq, ClaimNumber, LedgerError, Receipt, Refused,
    SeatAddress, SessionId, SummonId,
};
use maykr_engine::{Brief, BriefError};

use super::{LEASE, World, parsed, sentinel, t, uac, world};

fn session(text: &str) -> SessionId {
    parsed(text)
}

/// The Slayer assigns `one` and the pump starts its Sentinel.
fn started(w: &World) -> SummonId {
    let id = w.assign(&w.one);
    w.engine().pump(t(1)).unwrap();
    id
}

/// The changes that made a seat the owner of a bead, with who made them.
fn claims(w: &World) -> Vec<(Actor, SeatAddress, ClaimNumber)> {
    let changes = w.store.changes_since(ChangeSeq(0)).unwrap();
    let claimed = changes.into_iter().filter_map(|change| match change.what {
        ChangeKind::Claimed { owner, claim, .. } => Some((change.actor, owner, claim)),
        _ => None,
    });
    claimed.collect()
}

#[test]
fn the_brief_gives_what_the_session_needs_and_is_the_receipt() {
    let w = world();
    let id = started(&w);

    let brief = w.engine().brief(&id, &session("s-1"), t(5)).unwrap();

    assert_eq!(
        brief,
        Brief {
            summon: id.clone(),
            seat: sentinel(&w.one),
            bead: w.one.clone(),
            reason: "This bead was assigned to your seat. Claim it and do the work.".to_owned(),
            claim: Some(ClaimNumber(1)),
            mail: Vec::new(),
        }
    );
    let receipt = Receipt {
        session: session("s-1"),
        at: t(5),
    };
    assert_eq!(w.intent(&id).receipt, Some(receipt));
    assert!(w.intent(&id).is_settled());
}

#[test]
fn a_role_that_claims_gets_its_bead_claimed_for_the_seat() {
    let w = world();
    let id = started(&w);

    w.engine().brief(&id, &session("s-1"), t(5)).unwrap();

    let bead = w.store.show(&w.one).unwrap();
    let owner = bead.owner.expect("an owner");
    assert_eq!(owner.seat, sentinel(&w.one));
    assert_eq!(owner.claim, ClaimNumber(1));
    assert_eq!(owner.lease_until, t(5 + LEASE));
    assert_eq!(bead.state, BeadState::InProgress);
    // The owner is the seat; the session is who acted for it.
    let actor = Actor::Seat {
        seat: sentinel(&w.one),
        session: Some(session("s-1")),
    };
    assert_eq!(claims(&w), [(actor, sentinel(&w.one), ClaimNumber(1))]);
}

#[test]
fn a_role_that_does_not_claim_leaves_the_bead_alone() {
    let w = world();
    let id = w.go_on_a_new_epic("One more Mission");
    w.engine().pump(t(1)).unwrap();
    let before = w.last_change();

    let brief = w.engine().brief(&id, &session("s-1"), t(5)).unwrap();

    assert_eq!(brief.seat, uac());
    assert_eq!(brief.claim, None);
    assert_eq!(
        brief.reason,
        "The Slayer said go on this work. Coordinate it."
    );
    assert_eq!(w.store.show(&brief.bead).unwrap().owner, None);
    assert_eq!(w.last_change(), before, "nothing was written to the bead");
    assert!(w.intent(&id).receipt.is_some());
}

#[test]
fn fetching_the_brief_twice_is_harmless() {
    let w = world();
    let id = started(&w);
    let first = w.engine().brief(&id, &session("s-1"), t(5)).unwrap();
    let saved = w.ledger.saved();

    let second = w.engine().brief(&id, &session("s-1"), t(5)).unwrap();

    assert_eq!(second, first);
    assert_eq!(claims(&w).len(), 1, "one claim, one owner");
    assert_eq!(w.ledger.saved(), saved, "the receipt is written once");

    // Later, and by another run of the same seat: the same brief and the
    // same claim. The receipt goes to the session that holds the seat now.
    let third = w.engine().brief(&id, &session("s-2"), t(50)).unwrap();
    assert_eq!(third, first);
    assert_eq!(claims(&w).len(), 1);
    assert_eq!(w.intent(&id).receipt.unwrap().session, session("s-2"));
    // The seat is still at work, so its lease is moved on.
    let owner = w.store.show(&w.one).unwrap().owner.unwrap();
    assert_eq!(owner.lease_until, t(50 + LEASE));
    assert_eq!(owner.claim, ClaimNumber(1));
}

#[test]
fn a_new_session_of_the_owning_seat_inherits_the_claim() {
    let w = world();
    let first = started(&w);
    w.engine().brief(&first, &session("s-1"), t(5)).unwrap();
    // The session ends; the Slayer comments; the owner is woken again.
    w.mux.end(&super::triton(), &first);
    w.store()
        .comment(&Actor::Slayer, &w.one, None, "One more thing.", t(6))
        .unwrap();
    let second = super::summon(w.last_change(), "r2", &sentinel(&w.one));
    w.engine().pump(t(7)).unwrap();

    let brief = w.engine().brief(&second, &session("s-2"), t(8)).unwrap();

    // The assignment hangs on the bead, not on the session that is gone.
    assert_eq!(brief.claim, Some(ClaimNumber(1)));
    assert_eq!(brief.reason, "The Slayer commented on a bead you own.");
    assert_eq!(claims(&w).len(), 1);
    let owner = w.store.show(&w.one).unwrap().owner.unwrap();
    assert_eq!(owner.lease_until, t(8 + LEASE));
}

#[test]
fn a_bead_owned_by_someone_else_refuses_the_brief_and_ends_the_session() {
    let w = world();
    let id = started(&w);
    // Another seat got there first.
    let other: SeatAddress = parsed("sentinel@maykr/bead-3");
    w.store()
        .claim(&Actor::Daemon, &w.one, &other, t(10), t(2))
        .unwrap();

    let refused = w.engine().brief(&id, &session("s-1"), t(5)).unwrap_err();

    assert_eq!(
        refused,
        BriefError::OwnedByOther {
            bead: w.one.clone(),
            owner: other.clone()
        }
    );
    assert!(refused.must_end());
    assert_eq!(claims(&w).len(), 1, "the other seat's claim and no second");
    assert_eq!(w.store.show(&w.one).unwrap().owner.unwrap().seat, other);
    // The intent is settled: refused, without a receipt.
    let intent = w.intent(&id);
    assert_eq!(intent.receipt, None);
    assert_eq!(
        intent.refused,
        Some(Refused::OwnedByOther {
            owner: other.clone()
        })
    );
    assert!(intent.is_settled());

    // Asked again, and after the other seat's lease ran out: the same. An
    // owner whose lease ran out is still the owner; nobody takes over.
    let again = w.engine().brief(&id, &session("s-1"), t(100)).unwrap_err();
    assert_eq!(again, refused);
    assert_eq!(w.store.show(&w.one).unwrap().owner.unwrap().seat, other);
}

#[test]
fn an_expired_lease_of_another_seat_is_not_taken_over() {
    let w = world();
    let id = started(&w);
    let other: SeatAddress = parsed("sentinel@maykr/bead-3");
    w.store()
        .claim(&Actor::Daemon, &w.one, &other, t(3), t(2))
        .unwrap();

    // The first fetch comes after the lease ran out.
    let refused = w.engine().brief(&id, &session("s-1"), t(500)).unwrap_err();

    assert!(matches!(refused, BriefError::OwnedByOther { .. }));
    assert_eq!(claims(&w).len(), 1);
}

#[test]
fn a_closed_bead_refuses_the_brief() {
    let w = world();
    let id = started(&w);
    w.store().close(&Actor::Slayer, &w.one, t(2)).unwrap();

    let refused = w.engine().brief(&id, &session("s-1"), t(5)).unwrap_err();

    assert_eq!(
        refused,
        BriefError::Closed {
            bead: w.one.clone()
        }
    );
    assert!(refused.must_end());
    assert_eq!(w.intent(&id).refused, Some(Refused::Closed));
    assert_eq!(claims(&w), []);
}

#[test]
fn a_summon_nobody_intended_has_no_brief() {
    let w = world();
    started(&w);
    let unknown: SummonId = parsed("999:r4-assign:sentinel@maykr/bead-2");

    let refused = w
        .engine()
        .brief(&unknown, &session("s-1"), t(5))
        .unwrap_err();

    assert_eq!(refused, BriefError::UnknownSummon { id: unknown });
    assert!(refused.must_end());
    assert_eq!(claims(&w), []);
}

#[test]
fn a_hold_applied_after_the_start_refuses_the_brief_and_claims_nothing() {
    let w = world();
    let id = started(&w);
    w.steer(Action::Hold, &w.mission);

    let refused = w.engine().brief(&id, &session("s-1"), t(5)).unwrap_err();

    assert_eq!(
        refused,
        BriefError::Held {
            by: w.mission.clone()
        }
    );
    assert!(refused.must_end());
    assert_eq!(claims(&w), []);
    // Not for good: the intent is neither received nor refused.
    assert!(!w.intent(&id).is_settled());

    // With the hold cleared the same summon has its brief.
    w.steer(Action::ClearHold, &w.mission);
    let brief = w.engine().brief(&id, &session("s-1"), t(9)).unwrap();
    assert_eq!(brief.claim, Some(ClaimNumber(1)));
}

#[test]
fn the_brief_of_a_summon_that_came_as_a_pointer_is_fetched_the_same_way() {
    let w = world();
    let first = w.go_on_a_new_epic("One more Mission");
    let second = w.go_on_a_new_epic("And another");
    w.engine().pump(t(1)).unwrap();

    let mut engine = w.engine();
    let one = engine.brief(&first, &session("s-1"), t(2)).unwrap();
    let two = engine.brief(&second, &session("s-1"), t(3)).unwrap();

    assert_eq!(one.seat, two.seat);
    assert_ne!(one.bead, two.bead);
    assert!(w.intent(&first).is_settled());
    assert!(w.intent(&second).is_settled());
}

#[test]
fn a_receipt_that_cannot_be_saved_is_fetched_again_without_a_second_claim() {
    let w = world();
    let id = started(&w);
    w.ledger.fail_on_save(1);

    let failed = w.engine().brief(&id, &session("s-1"), t(5)).unwrap_err();

    assert!(matches!(
        failed,
        BriefError::Ledger(LedgerError::Unavailable { .. })
    ));
    // The session shall try again, not end.
    assert!(!failed.must_end());
    assert_eq!(w.intent(&id).receipt, None);

    let brief = w.engine().brief(&id, &session("s-1"), t(6)).unwrap();
    assert_eq!(brief.claim, Some(ClaimNumber(1)));
    assert_eq!(claims(&w).len(), 1);
    assert_eq!(w.intent(&id).receipt.unwrap().at, t(6));
}

#[test]
fn a_brief_fetched_before_the_ledger_knows_of_the_start_is_good() {
    let w = world();
    let id = started(&w);
    // The ledger falls back behind the start, as after a restore from an
    // older copy; the session is up all the same.
    let mut state = w.ledger.state();
    let intent = state.intents.get_mut(&id).unwrap();
    intent.fired_at = None;
    intent.starts = 0;
    w.ledger.set(state);

    let brief = w.engine().brief(&id, &session("s-1"), t(2)).unwrap();

    assert_eq!(brief.claim, Some(ClaimNumber(1)));
    assert!(w.intent(&id).is_settled());
}
