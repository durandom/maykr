//! What stands still is told: every stall of a summon gives the Slayer one
//! notice on the bead it is about, and no more than one.

use maykr_core::{Actor, BeadId, BeadStore, InboxKind, SeatAddress, Stall, Stalled, SummonId};
use maykr_engine::{InboxItem, NoSeat, Pending, Step};
use maykr_testkit::Crash;

use super::{DEADLINE, World, parsed, t, triton, world};

/// The notices that wait in the Inbox: each with its bead.
fn notices(w: &World) -> Vec<(BeadId, String)> {
    let items = w.engine().inbox_slayer().unwrap().into_iter();
    let notice = |item| match item {
        InboxItem::Note {
            bead,
            kind: InboxKind::Notice,
            text,
        } => Some((bead, text)),
        _ => None,
    };
    items.filter_map(notice).collect()
}

/// The one notice there is, which must be on `bead` and say all of `words`.
fn the_notice(w: &World, bead: &BeadId, words: &[&str]) {
    let notices = notices(w);
    let [(on, text)] = &notices[..] else {
        panic!("not one notice: {notices:?}");
    };
    assert_eq!(on, bead);
    for word in words {
        assert!(text.contains(word), "no {word:?} in {text:?}");
    }
}

/// The daemon beats from second `from` on, `beats` times.
fn beat(w: &World, from: u64, beats: u64) {
    for second in from..from + beats {
        w.engine().pump(t(second)).unwrap();
        w.engine().tick(t(second)).unwrap();
    }
}

/// The Slayer read the notice and took it out of the Inbox. Long after, it
/// has not come back.
fn dismissed_for_good(w: &World, bead: &BeadId, at: u64) {
    w.engine().dismiss(bead, &Actor::Slayer, t(at)).unwrap();
    beat(w, at, 3);
    beat(w, at + 100 * DEADLINE, 3);
    assert_eq!(notices(w), []);
}

/// The Slayer assigns `one` and the pump starts its Sentinel, at second 1.
fn started(w: &World) -> SummonId {
    let id = w.assign(&w.one);
    w.engine().pump(t(1)).unwrap();
    id
}

#[test]
fn a_brief_nobody_fetches_is_told_to_the_slayer_once() {
    let w = world();
    let id = started(&w);
    beat(&w, DEADLINE, 2);
    assert_eq!(notices(&w), [], "it is not late yet");

    beat(&w, DEADLINE + 2, 3);

    let said = ["did not fetch its brief", "60 seconds"];
    the_notice(&w, &w.one, &[&id.to_string(), said[0], said[1]]);
    dismissed_for_good(&w, &w.one, 2 * DEADLINE);
    assert_eq!(w.mux.started().len(), 1);
}

#[test]
fn spent_starts_are_told_to_the_slayer_once() {
    let w = world();
    let id = started(&w);
    for second in 2..6 {
        w.mux.vanish(&triton(), &id);
        beat(&w, second, 1);
    }

    the_notice(&w, &w.one, &[&id.to_string(), "3 times", "none"]);
    dismissed_for_good(&w, &w.one, 10);
    assert_eq!(w.mux.started().len(), 3);
}

#[test]
fn a_summon_for_a_seat_nobody_can_fill_is_told_to_the_slayer() {
    let w = world();
    let ghost: SeatAddress = parsed(&format!("ghost@maykr/{}", w.one));
    w.store()
        .assign(&Actor::Slayer, &w.one, &ghost, t(0))
        .unwrap();

    let pumped = w.engine().pump(t(1)).unwrap();

    assert_eq!(pumped.undeliverable.len(), 1);
    let said = ["r4-assign", "no such role is configured"];
    the_notice(&w, &w.one, &[&ghost.to_string(), said[0], said[1]]);
    dismissed_for_good(&w, &w.one, 10);
}

#[test]
fn a_summon_whose_role_is_gone_is_told_once_and_kept_until_the_role_is_back() {
    let mut w = world();
    w.mux.make_unreachable(&triton());
    let id = started(&w);
    // The Slayer took the role out of the configuration.
    let role = parsed("sentinel");
    let sentinel = w.config.roles.remove(&role).unwrap();

    let ticked = w.engine().tick(t(2)).unwrap();

    let why = NoSeat::UnknownRole;
    let pending = Step::Pending(Pending::NoSeat { why });
    assert_eq!(ticked.summons, [(id.clone(), pending)]);
    assert_eq!(ticked.stalled, [(id.clone(), Stall::NoSeat)]);
    let stalled = Stalled {
        why: Stall::NoSeat,
        since: t(2),
    };
    assert_eq!(w.intent(&id).stalled, Some(stalled));
    beat(&w, 3, 3);
    the_notice(&w, &w.one, &[&id.to_string(), "no such role is configured"]);
    dismissed_for_good(&w, &w.one, 10);

    // With the role back the wake is still there.
    w.config.roles.insert(role, sentinel);
    w.mux.make_reachable(&triton());
    let ticked = w.engine().tick(t(100_000)).unwrap();
    assert_eq!(ticked.summons, [(id.clone(), Step::Started)]);
    assert_eq!(w.intent(&id).stalled, None);
}

#[test]
fn a_daemon_killed_over_a_stall_tells_it_once() {
    let mut points = 0;
    for point in 1.. {
        let w = world();
        started(&w);
        w.crash.after(point);
        let died = Crash::catch(|| beat(&w, DEADLINE + 2, 3)).is_err();
        w.crash.disarm();
        beat(&w, DEADLINE + 5, 3);
        the_notice(&w, &w.one, &["did not fetch its brief"]);
        if !died {
            break;
        }
        points = point;
    }
    // The save of the stall, the note, its label, the save that takes the
    // notice from the ledger.
    assert!(points >= 4, "{points} side effects");
}
