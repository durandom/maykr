//! What stands still is told: every stall of a summon gives the Slayer one
//! notice on the bead it is about, and no more than one.

use maykr_core::rule::RuleSet;
use maykr_core::{Actor, BeadStore, SeatAddress, Stall, Stalled, SummonId};
use maykr_engine::{NoSeat, Pending, Step};
use maykr_testkit::Crash;

use super::{
    DEADLINE, World, beat, dismissed_for_good, notices, parsed, sentinel, t, the_notice, triton,
    world,
};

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

    let said = [
        "did not fetch its brief",
        "60 seconds",
        &format!("Look at it on {}", triton()),
    ];
    the_notice(&w, &w.one, &[&id.to_string(), said[0], said[1], said[2]]);
    dismissed_for_good(&w, &w.one, 2 * DEADLINE);
    assert_eq!(w.mux.started().len(), 1);

    // The Slayer ended it there: the seat gets another one.
    w.mux.end(&triton(), &id);
    beat(&w, 200 * DEADLINE, 1);
    assert_eq!(w.mux.started().len(), 2);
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
fn a_post_starts_a_seat_again_whose_starts_are_spent() {
    let w = world();
    let id = started(&w);
    for second in 2..6 {
        w.mux.vanish(&triton(), &id);
        beat(&w, second, 1);
    }
    let seat = sentinel(&w.one);
    let post = format!(
        "`maykr post {seat} \"<what it shall do>\" --about {}`",
        w.one
    );
    the_notice(&w, &w.one, &[&post]);

    // What was in the way is gone, and the Slayer does as the notice says.
    let mut engine = w.engine();
    let text = "Start now.";
    (engine.post(&Actor::Slayer, &seat, Some(&w.one), text, t(10))).unwrap();
    beat(&w, 10, 2);

    // One session has both briefs: the one of the post and the old one.
    assert_eq!(w.mux.started().len(), 4);
    assert_eq!(w.fetch(&mut engine, &seat, t(12)).len(), 2);
    assert_eq!(engine.waits().unwrap().waits, []);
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

/// Wakes the seat a bead is assigned to.
const WAKES: &str = r#"
[[rule]]
id = "wakes"
on = { change = "assigned" }
by = ["human"]
reaction = "summon"
target = { to = "addressee" }
reason = "Do the work."
bound = { max = 3, then = "notify_slayer" }
"#;

/// Tells the Slayer of the same change.
const TELLS: &str = r#"
[[rule]]
id = "tells"
on = { change = "assigned" }
by = ["human"]
reaction = "notify_slayer"
reason = "A seat got work."
"#;

#[test]
fn what_a_rule_tells_of_the_same_change_is_told_beside_it() {
    for rules in [[WAKES, TELLS], [TELLS, WAKES]] {
        let mut w = world();
        let file = format!("coordinator = \"uac\"\n{}", rules.concat());
        w.rules = RuleSet::parse(&file).unwrap();
        let behind = w.ledger.state().cursor;
        let ghost: SeatAddress = parsed(&format!("ghost@maykr/{}", w.one));
        w.store()
            .assign(&Actor::Slayer, &w.one, &ghost, t(0))
            .unwrap();
        beat(&w, 1, 2);
        let told = notices(&w);
        let says = |words: &str| told.iter().filter(|(_, text)| text.contains(words)).count();
        assert_eq!(told.len(), 2, "{told:?}");
        assert_eq!(says("A seat got work."), 1);
        assert_eq!(says("no such role is configured"), 1);

        // The change is read a second time: the same two.
        let mut state = w.ledger.state();
        state.cursor = behind;
        w.ledger.set(state);
        beat(&w, 3, 2);
        assert_eq!(notices(&w), told);
    }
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
