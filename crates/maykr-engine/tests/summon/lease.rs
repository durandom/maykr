//! Leases: the daemon renews the lease of an owned bead while the mux says
//! its session runs. A lease that runs out is recorded as a fact, once, and
//! the default rule gives the Slayer a notice and wakes nobody.

use maykr_core::{
    Actor, BeadStore, ChangeKind, ClaimNumber, InboxKind, Reaction, Report, SeatAddress,
    SessionEnd, SessionId, WaitingOn,
};

use maykr_engine::InboxItem;

use super::{LEASE, parsed, sentinel, summon, t, triton, uac, world};

fn s1() -> SessionId {
    parsed("s-1")
}

fn ended(seat: &SeatAddress, report: Report) -> ChangeKind {
    ChangeKind::SessionEnded {
        seat: seat.clone(),
        end: SessionEnd::Reported { report },
    }
}

/// When the brief of `World::at_work` was fetched, and so the claim made.
const CLAIMED: u64 = 2;

#[test]
fn the_lease_is_renewed_while_the_session_runs() {
    let w = world();
    w.at_work(&w.one, "s-1");
    assert_eq!(w.owner(&w.one).unwrap().lease_until, t(CLAIMED + LEASE));

    // While more than half of it is left, nothing is written.
    let before = w.last_change();
    for second in [3, CLAIMED + LEASE / 2] {
        let ticked = w.engine().tick(t(second)).unwrap();
        assert_eq!(ticked.expired, []);
    }
    assert_eq!(w.last_change(), before);

    // Then the daemon moves it on, under the same claim.
    let now = CLAIMED + LEASE / 2 + 1;
    w.engine().tick(t(now)).unwrap();

    let owner = w.owner(&w.one).unwrap();
    assert_eq!(owner.lease_until, t(now + LEASE));
    assert_eq!(owner.claim, ClaimNumber(1));
    let renewed = ChangeKind::Renewed {
        claim: ClaimNumber(1),
        lease_until: t(now + LEASE),
    };
    assert_eq!(
        w.changes_to(&w.one).last().unwrap(),
        &(Actor::Daemon, renewed)
    );
}

#[test]
fn a_lease_that_ran_out_while_the_daemon_was_away_is_renewed_if_the_session_runs() {
    let w = world();
    w.at_work(&w.one, "s-1");

    let ticked = w.engine().tick(t(10 * LEASE)).unwrap();

    // The session is alive: that is evidence, and the lease goes on.
    assert_eq!(ticked.expired, []);
    assert_eq!(w.owner(&w.one).unwrap().lease_until, t(11 * LEASE));
    assert_eq!(w.facts(&w.one), []);
}

#[test]
fn when_the_mux_cannot_say_the_lease_is_not_renewed_and_its_end_is_recorded_once() {
    let w = world();
    w.at_work(&w.one, "s-1");
    w.mux.make_unreachable(&triton());

    // The lease holds up to and including its end, and nobody renews it.
    let ticked = w.engine().tick(t(CLAIMED + LEASE)).unwrap();
    assert_eq!(ticked.expired, []);
    assert_eq!(w.owner(&w.one).unwrap().lease_until, t(CLAIMED + LEASE));

    let ticked = w.engine().tick(t(CLAIMED + LEASE + 1)).unwrap();

    assert_eq!(ticked.expired, std::slice::from_ref(&w.one));
    assert_eq!(w.facts(&w.one), [ChangeKind::LeaseExpired]);
    // The default rule gives a notice for the Slayer and wakes nobody. No
    // second worker starts: unknown stops.
    let fact = w.last_change();
    let pumped = w.engine().pump(t(CLAIMED + LEASE + 2)).unwrap();
    let notice = Reaction::NotifySlayer {
        bead: w.one.clone(),
        kind: InboxKind::Notice,
    };
    assert_eq!(pumped.reactions, [(fact, notice)]);
    assert_eq!(pumped.summons, []);
    assert_eq!(w.mux.started().len(), 1);
    let waits = w.engine().inbox_slayer().unwrap();
    let text = format!("Rule r11 reacted to lease_expired on {}.", w.one);
    assert_eq!(
        waits,
        [InboxItem::Note {
            bead: w.one.clone(),
            kind: InboxKind::Notice,
            text
        }]
    );
    // The seat is still the owner, under the same claim.
    let owner = w.owner(&w.one).unwrap();
    assert_eq!(
        (owner.seat, owner.claim),
        (sentinel(&w.one), ClaimNumber(1))
    );

    // Recorded once, however long it lasts.
    for second in [CLAIMED + LEASE + 3, 5 * LEASE, 50 * LEASE] {
        let ticked = w.engine().tick(t(second)).unwrap();
        assert_eq!(ticked.expired, []);
    }
    assert_eq!(w.facts(&w.one), [ChangeKind::LeaseExpired]);

    // The Arena returns and the session was alive all along: the lease is
    // renewed, and the daemon forgets that it had run out.
    w.mux.make_reachable(&triton());
    w.engine().tick(t(51 * LEASE)).unwrap();
    assert_eq!(w.owner(&w.one).unwrap().lease_until, t(52 * LEASE));
    assert!(w.ledger.state().expired.is_empty());
}

#[test]
fn a_waiting_owner_without_a_session_does_not_expire() {
    let w = world();
    let id = w.at_work(&w.one, "s-1");
    let waiting = Report::Waiting {
        on: WaitingOn::Slayer,
    };
    w.engine().report(&s1(), waiting.clone(), t(3)).unwrap();
    w.mux.end(&triton(), &id);

    // Days pass.
    for second in [CLAIMED + LEASE + 1, 100 * LEASE] {
        let ticked = w.engine().tick(t(second)).unwrap();
        assert_eq!(ticked.expired, []);
        assert_eq!(ticked.crashed, []);
    }

    // The waiting suspends the lease: no fact, no notice, the same owner.
    assert_eq!(w.facts(&w.one), [ended(&sentinel(&w.one), waiting)]);
    assert_eq!(w.engine().pump(t(101 * LEASE)).unwrap().reactions, []);
    let owner = w.owner(&w.one).unwrap();
    assert_eq!(
        (owner.seat, owner.claim),
        (sentinel(&w.one), ClaimNumber(1))
    );
    assert_eq!(owner.lease_until, t(CLAIMED + LEASE), "nobody renewed it");
}

#[test]
fn an_owner_without_a_session_that_does_not_wait_expires() {
    let w = world();
    let id = w.at_work(&w.one, "s-1");
    let done = Report::GaveUp {
        reason: "I cannot reproduce it.".to_owned(),
    };
    w.engine().report(&s1(), done.clone(), t(3)).unwrap();
    w.mux.end(&triton(), &id);

    let ticked = w.engine().tick(t(CLAIMED + LEASE + 1)).unwrap();

    // The seat gave up and nobody took the bead from it: the Slayer hears
    // of it.
    assert_eq!(ticked.expired, std::slice::from_ref(&w.one));
    assert_eq!(
        w.facts(&w.one),
        [ended(&sentinel(&w.one), done), ChangeKind::LeaseExpired]
    );
    assert_eq!(w.owner(&w.one).unwrap().seat, sentinel(&w.one));
    let pumped = w.engine().pump(t(CLAIMED + LEASE + 2)).unwrap();
    assert_eq!(pumped.reactions.len(), 1);
    // The coordinating role heard of it when it gave up.
    let woken: Vec<_> = pumped.summons.iter().map(|(id, _)| id.seat()).collect();
    assert_eq!(woken, [&uac()]);
}

#[test]
fn a_new_lease_that_runs_out_is_recorded_again() {
    let w = world();
    let first = w.at_work(&w.one, "s-1");
    let done = Report::GaveUp {
        reason: "I cannot reproduce it.".to_owned(),
    };
    w.engine().report(&s1(), done.clone(), t(3)).unwrap();
    w.mux.end(&triton(), &first);
    let late = CLAIMED + LEASE + 1;
    w.engine().tick(t(late)).unwrap();
    assert_eq!(w.ledger.state().expired.len(), 1);

    // The Slayer comments; the owner is woken, works and reports again.
    w.store()
        .comment(&Actor::Slayer, &w.one, None, "One more thing.", t(late))
        .unwrap();
    let second = summon(w.last_change(), "r2", &sentinel(&w.one));
    let mut engine = w.engine();
    engine.pump(t(late + 1)).unwrap();
    engine.brief(&second, &parsed("s-2"), t(late + 2)).unwrap();
    engine.report(&parsed("s-2"), done, t(late + 3)).unwrap();
    w.mux.end(&triton(), &second);
    assert_eq!(w.owner(&w.one).unwrap().lease_until, t(late + 2 + LEASE));
    // The lease is another one now; the mark of the old one goes.
    assert_eq!(engine.tick(t(late + 4)).unwrap().expired, []);
    assert!(w.ledger.state().expired.is_empty());

    let ticked = engine.tick(t(late + 3 + LEASE)).unwrap();

    assert_eq!(ticked.expired, std::slice::from_ref(&w.one));
    let expired = |what: &&ChangeKind| **what == ChangeKind::LeaseExpired;
    assert_eq!(w.facts(&w.one).iter().filter(expired).count(), 2);
}

#[test]
fn a_bead_of_a_seat_the_engine_does_not_serve_is_left_alone() {
    let w = world();
    // A seat of another Project owns a bead in this store.
    let other = parsed("sentinel@other/bead-2");
    w.store()
        .claim(&Actor::Daemon, &w.one, &other, t(10), t(0))
        .unwrap();
    let before = w.last_change();

    let ticked = w.engine().tick(t(1000)).unwrap();

    assert_eq!(ticked.expired, []);
    assert_eq!(w.last_change(), before);
}
