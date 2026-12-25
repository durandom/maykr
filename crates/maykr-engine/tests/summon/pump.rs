//! `pump`: a change becomes an intent, the intent is saved with the cursor,
//! and only then a session is started or pointed to it.

use maykr_core::steering::Action;
use maykr_core::{
    Actor, BeadKind, BeadStore, ChangeSeq, CommitId, Fact, InboxKind, LaunchSpec, LedgerError,
    LedgerState, Mux, Reaction, Report, SeatAddress, SessionEnd, SessionState,
};
use maykr_engine::{EngineError, NoSeat, Pending, Step, Undeliverable, pointer};

use maykr_testkit::Crash;

use super::{World, ganymede, parsed, sentinel, summon, t, triton, uac, world};

#[test]
fn a_change_by_the_slayer_that_fires_a_summon_starts_one_session_under_its_id() {
    let w = world();
    let id = w.assign(&w.one);

    let pumped = w.engine().pump(t(1)).unwrap();

    assert_eq!(pumped.cursor, w.last_change());
    assert_eq!(pumped.summons, [(id.clone(), Step::Started)]);
    assert_eq!(pumped.reactions, []);
    assert_eq!(pumped.undeliverable, []);
    assert_eq!(pumped.not_saved, None);

    // One session, in the Arena of the role, under the id of the summon,
    // with a launch spec that points back to it.
    assert_eq!(w.mux.started(), [(triton(), id.clone())]);
    assert_eq!(w.mux.state(&triton(), &id), SessionState::Running);
    let sessions = w.mux.list(&triton()).unwrap();
    assert_eq!(sessions[0].spec, LaunchSpec::for_summon(&id, &w.one));
    assert_eq!(sessions[0].spec.seat, sentinel(&w.one));
    assert_eq!(sessions[0].spec.role, parsed("sentinel"));

    // The ledger holds the cursor and the intent, and knows it was started.
    let state = w.ledger.state();
    assert_eq!(state.cursor, w.last_change());
    assert_eq!(state.intents.len(), 1);
    let intent = w.intent(&id);
    assert_eq!(intent.bead, w.one);
    assert_eq!(
        intent.reason,
        "This bead was assigned to your seat. Claim it and do the work."
    );
    assert_eq!(intent.intended_at, t(1));
    assert_eq!(intent.fired_at, Some(t(1)));
    assert_eq!(intent.starts, 1);
    assert_eq!(intent.receipt, None);
}

#[test]
fn the_id_of_a_summon_is_change_rule_and_seat() {
    let w = world();
    let id = w.assign(&w.one);
    assert_eq!(id.seq(), w.last_change());
    assert_eq!(
        id.to_string(),
        format!("{}:r4-assign:sentinel@maykr/{}", w.last_change(), w.one)
    );

    let pumped = w.engine().pump(t(1)).unwrap();

    assert_eq!(pumped.summons[0].0, id);
}

#[test]
fn a_change_that_fires_no_rule_still_advances_the_cursor() {
    let w = world();
    let before = w.ledger.state().cursor;
    // A creation, a plain label and a comment by an agent to nobody.
    w.add(BeadKind::Task, "Something new", Some(&w.mission));
    let mut store = w.store();
    store
        .add_label(&Actor::Slayer, &w.one, "docs", t(0))
        .unwrap();
    let agent = Actor::Seat {
        seat: uac(),
        session: None,
    };
    store.comment(&agent, &w.one, None, "Noted.", t(0)).unwrap();

    let pumped = w.engine().pump(t(1)).unwrap();

    assert!(w.last_change() > before);
    assert_eq!(pumped.cursor, w.last_change());
    assert_eq!(pumped.summons, []);
    assert_eq!(pumped.reactions, []);
    let state = w.ledger.state();
    assert_eq!(state.cursor, w.last_change());
    assert!(state.intents.is_empty());
    assert!(state.attempts.is_empty());
    assert_eq!(w.mux.started(), []);

    // The next pump has nothing to read and writes nothing.
    let saved = w.ledger.saved();
    let again = w.engine().pump(t(2)).unwrap();
    assert_eq!(again.cursor, w.last_change());
    assert_eq!(w.ledger.saved(), saved);
}

#[test]
fn nothing_is_started_before_cursor_and_intent_are_saved() {
    let w = world();
    let before = w.ledger.state();
    w.assign(&w.one);
    w.ledger.fail_on_save(1);

    let failed = w.engine().pump(t(1));

    assert!(matches!(
        failed,
        Err(EngineError::Ledger(LedgerError::Unavailable { .. }))
    ));
    // Cursor, intents and attempts are as they were, and no session runs.
    assert_eq!(w.ledger.state(), before);
    assert_eq!(w.mux.started(), []);
    assert_eq!(w.mux.running(), []);
}

#[test]
fn a_change_read_twice_gives_the_same_id_and_one_session() {
    let w = world();
    let id = w.assign(&w.one);
    // The cursor does not advance: the save fails.
    w.ledger.fail_on_save(1);
    w.engine().pump(t(1)).unwrap_err();

    // A new engine reads the change again.
    let pumped = w.engine().pump(t(2)).unwrap();

    assert_eq!(pumped.summons, [(id.clone(), Step::Started)]);
    assert_eq!(w.mux.started(), [(triton(), id.clone())]);
    assert_eq!(w.ledger.state().intents.len(), 1);
    // Counted once: the failed pump left no attempt behind.
    let attempts = &w.ledger.state().attempts[&w.one];
    assert_eq!(attempts[&parsed("r4-assign")], 1);
}

#[test]
fn a_ledger_put_back_behind_a_started_summon_gives_no_second_session() {
    let w = world();
    let behind = w.ledger.state();
    let id = w.assign(&w.one);
    w.engine().pump(t(1)).unwrap();
    assert_eq!(w.mux.started().len(), 1);

    // The ledger loses the intent and the cursor falls back, as after a
    // restore from an older copy. The session runs on.
    w.ledger.set(behind);
    let pumped = w.engine().pump(t(2)).unwrap();

    // The same change gives the same id, and the session under that id is
    // found, not started again.
    assert_eq!(pumped.summons, [(id.clone(), Step::Running)]);
    assert_eq!(w.mux.started(), [(triton(), id.clone())]);
    assert_eq!(w.mux.running(), [(triton(), id.clone())]);
    assert_eq!(w.intent(&id).fired_at, Some(t(2)));
}

#[test]
fn an_intent_that_is_already_in_the_ledger_stays_as_it_is() {
    let w = world();
    let behind = w.ledger.state();
    let id = w.assign(&w.one);
    w.engine().pump(t(1)).unwrap();
    let first = w.intent(&id);

    // Only the cursor falls back; the intent is still there.
    let mut state = w.ledger.state();
    state.cursor = behind.cursor;
    w.ledger.set(state);
    w.engine().pump(t(2)).unwrap();

    assert_eq!(w.ledger.state().intents.len(), 1);
    assert_eq!(w.intent(&id).intended_at, first.intended_at);
    assert_eq!(w.intent(&id).starts, 1);
    assert_eq!(w.mux.started().len(), 1);
}

#[test]
fn a_hold_in_effect_starts_no_session() {
    let w = world();
    w.steer(Action::Hold, &w.mission);
    // Go is in effect, the bead is ready and has no owner: without the hold
    // this assignment wakes the Sentinel.
    let id = w.assign(&w.one);

    let pumped = w.engine().pump(t(1)).unwrap();

    // The summon is kept under the hold, and nothing starts.
    let held = Step::Pending(Pending::Held {
        by: w.mission.clone(),
    });
    assert_eq!(pumped.summons, [(id.clone(), held)]);
    assert_eq!(pumped.cursor, w.last_change());
    assert_eq!(w.intent(&id).fired_at, None);
    assert_eq!(w.mux.started(), []);

    // The same without the hold, to show the hold was what stood in the way.
    let free = world();
    free.assign(&free.one);
    assert_eq!(free.engine().pump(t(1)).unwrap().summons.len(), 1);
}

#[test]
fn a_second_wake_for_a_seat_with_a_running_session_is_sent_as_a_pointer() {
    let w = world();
    let first = w.go_on_a_new_epic("One more Mission");
    w.engine().pump(t(1)).unwrap();
    assert_eq!(w.mux.started(), [(ganymede(), first.clone())]);

    let second = w.go_on_a_new_epic("And another");
    let pumped = w.engine().pump(t(2)).unwrap();

    // No second session for the seat: the running one is told where to look.
    assert_eq!(
        pumped.summons,
        [(second.clone(), Step::Delivered { to: first.clone() })]
    );
    assert_eq!(w.mux.started(), [(ganymede(), first.clone())]);
    assert_eq!(w.mux.sent(&ganymede(), &first), [pointer(&second)]);
    assert!(pointer(&second).contains(&second.to_string()));
    // The intent is in the ledger like any other, and counts as carried out.
    let intent = w.intent(&second);
    assert_eq!(intent.fired_at, Some(t(2)));
    assert_eq!(intent.starts, 0);
}

#[test]
fn a_wake_for_a_seat_whose_session_has_ended_starts_a_new_session() {
    let w = world();
    let first = w.go_on_a_new_epic("One more Mission");
    w.engine().pump(t(1)).unwrap();
    w.mux.end(&ganymede(), &first);

    let second = w.go_on_a_new_epic("And another");
    let pumped = w.engine().pump(t(2)).unwrap();

    assert_eq!(pumped.summons, [(second.clone(), Step::Started)]);
    assert_eq!(w.mux.running(), [(ganymede(), second)]);
}

#[test]
fn two_wakes_in_one_pump_give_one_session_and_one_pointer() {
    let w = world();
    let first = w.go_on_a_new_epic("One more Mission");
    let second = w.go_on_a_new_epic("And another");
    let third = w.assign(&w.one);

    let pumped = w.engine().pump(t(1)).unwrap();

    assert_eq!(
        pumped.summons,
        [
            (first.clone(), Step::Started),
            (second.clone(), Step::Delivered { to: first.clone() }),
            (third.clone(), Step::Started),
        ]
    );
    assert_eq!(
        w.mux.started(),
        [(ganymede(), first.clone()), (triton(), third)]
    );
    assert_eq!(w.mux.sent(&ganymede(), &first), [pointer(&second)]);
}

const HEAD: &str = "0123456789abcdef0123456789abcdef01234567";

/// Two owned beads, and three changes that lead to reactions that are not
/// summons: a hold on the first, then an expired lease and a session that
/// reported done with a head on the second. Gives the reactions with the
/// numbers of their changes.
fn three_reactions(w: &World) -> Vec<(ChangeSeq, Reaction)> {
    let mut engine = w.engine();
    let daemon = Actor::Daemon;
    for bead in [&w.one, &w.two] {
        engine
            .store_mut()
            .claim(&daemon, bead, &sentinel(bead), t(600), t(0))
            .unwrap();
    }
    w.catch_up();

    // A hold by the Slayer on an owned bead: the core stops its session.
    w.steer(Action::Hold, &w.one);
    let held = w.last_change();
    // A lease that ran out: a notice.
    let store = engine.store_mut();
    store
        .record_fact(&daemon, &w.two, Fact::LeaseExpired, t(700))
        .unwrap();
    let expired = w.last_change();
    // A session that reported done with a head: the gate.
    let head: CommitId = parsed(HEAD);
    let done = Fact::SessionEnded {
        seat: sentinel(&w.one),
        end: SessionEnd::Reported {
            report: Report::Done {
                head: Some(head.clone()),
            },
        },
    };
    store.record_fact(&daemon, &w.two, done, t(701)).unwrap();
    let reported = w.last_change();

    let stop = Reaction::StopSession {
        bead: w.one.clone(),
    };
    let notice = Reaction::NotifySlayer {
        bead: w.two.clone(),
        kind: InboxKind::Notice,
    };
    let gate = Reaction::RunGate {
        bead: w.two.clone(),
        head,
    };
    vec![(held, stop), (expired, notice), (reported, gate)]
}

#[test]
fn reactions_that_are_not_summons_are_handed_back() {
    let w = world();
    let wanted = three_reactions(&w);

    let pumped = w.engine().pump(t(702)).unwrap();

    assert_eq!(pumped.reactions, wanted);
    assert_eq!(pumped.summons, []);
    assert_eq!(pumped.cursor, wanted[2].0);
    assert_eq!(w.mux.started(), []);
    assert!(w.ledger.state().intents.is_empty());
}

#[test]
fn every_reaction_is_saved_in_the_same_step_as_the_cursor() {
    let w = world();
    let wanted = three_reactions(&w);
    // The daemon dies right after the one save of the pump.
    w.crash.after(1);
    assert!(Crash::catch(|| w.engine().pump(t(702))).is_err());

    // The cursor is past the changes, and what they led to is beside it.
    let state = w.ledger.state();
    assert_eq!(state.cursor, w.last_change());
    let saved: Vec<(ChangeSeq, Reaction)> = state
        .reactions
        .iter()
        .map(|held| (held.change, held.reaction.clone()))
        .collect();
    assert_eq!(saved, wanted);
    assert!(state.reactions.iter().all(|r| r.intended_at == t(702)));
    assert_eq!(state.reactions[0].reason, "The Slayer applied a hold.");
    assert_eq!(
        state.reactions[1].reason,
        format!("Rule r11 reacted to lease_expired on {}.", w.two)
    );

    // The restarted daemon reads nothing again and still has them.
    let mut engine = w.engine();
    assert_eq!(engine.pump(t(703)).unwrap().reactions, []);
    let held: Vec<Reaction> = engine
        .reactions()
        .unwrap()
        .into_iter()
        .map(|r| r.reaction)
        .collect();
    let wanted: Vec<Reaction> = wanted.into_iter().map(|(_, reaction)| reaction).collect();
    assert_eq!(held, wanted);
}

#[test]
fn a_change_read_twice_gives_its_reaction_once() {
    let w = world();
    let behind = w.ledger.state().cursor;
    three_reactions(&w);
    let behind = ChangeSeq(behind.0.max(w.ledger.state().cursor.0));
    w.engine().pump(t(702)).unwrap();
    let first = w.ledger.state().reactions;

    // Only the cursor falls back; the reactions are still there.
    let mut state = w.ledger.state();
    state.cursor = behind;
    w.ledger.set(state);
    w.engine().pump(t(900)).unwrap();

    assert_eq!(w.ledger.state().reactions, first);
}

#[test]
fn a_reaction_after_a_bound_says_which_bound() {
    let w = world();
    // The coordinating role hands the bead back and forth, four times. The
    // rule for an assignment allows three attempts, then the Slayer gets a
    // notice.
    let agent = Actor::Seat {
        seat: uac(),
        session: None,
    };
    let mut store = w.store();
    for seat in [sentinel(&w.one), parsed("pm@maykr")]
        .iter()
        .cycle()
        .take(4)
    {
        store.assign(&agent, &w.one, seat, t(0)).unwrap();
    }

    let pumped = w.engine().pump(t(1)).unwrap();

    assert_eq!(pumped.summons.len(), 3);
    assert_eq!(pumped.reactions.len(), 1);
    assert_eq!(pumped.reactions[0].0, w.last_change_of(&agent));
    // The notice is carried out: it is in the Inbox and out of the ledger.
    assert_eq!(w.ledger.state().reactions, []);
    let text = format!(
        "Rule r4-assign reached its bound of 3 attempts on {}.",
        w.one
    );
    let notice = maykr_engine::InboxItem::Note {
        bead: w.one.clone(),
        kind: InboxKind::Notice,
        text,
    };
    assert_eq!(w.engine().inbox_slayer().unwrap(), [notice]);
}

fn crashed(seat: &SeatAddress) -> Fact {
    Fact::SessionEnded {
        seat: seat.clone(),
        end: SessionEnd::Crashed,
    }
}

#[test]
fn attempts_are_counted_in_the_ledger_and_the_bound_ends_the_chain() {
    let w = world();
    let mut engine = w.engine();
    let daemon = Actor::Daemon;
    let owner = sentinel(&w.one);
    engine
        .store_mut()
        .claim(&daemon, &w.one, &owner, t(600), t(0))
        .unwrap();
    w.catch_up();

    // Four sessions end without a report, all read in one pump. The rule
    // allows two attempts, then the coordinating role hears of it, once.
    let mut seqs = Vec::new();
    for second in 1..=4 {
        engine
            .store_mut()
            .record_fact(&daemon, &w.one, crashed(&sentinel(&w.one)), t(second))
            .unwrap();
        seqs.push(w.last_change());
    }
    let pumped = engine.pump(t(5)).unwrap();

    let first = summon(seqs[0], "r7", &owner);
    let second = summon(seqs[1], "r7", &owner);
    let after = summon(seqs[2], "r7", &uac());
    assert_eq!(
        pumped.summons,
        [
            (first.clone(), Step::Started),
            (second, Step::Delivered { to: first }),
            (after.clone(), Step::Started),
        ]
    );
    assert_eq!(
        w.intent(&after).reason,
        format!("Rule r7 reached its bound of 2 attempts on {}.", w.one)
    );
    // Two attempts and what follows the bound; the fourth change used
    // nothing up.
    let state = w.ledger.state();
    assert_eq!(state.attempts[&w.one][&parsed("r7")], 3);
    assert_eq!(state.intents.len(), 3);
    assert_eq!(pumped.cursor, seqs[3]);

    // And it stays ended over a restart: the count is in the ledger.
    w.engine()
        .store_mut()
        .record_fact(&daemon, &w.one, crashed(&sentinel(&w.one)), t(6))
        .unwrap();
    assert_eq!(w.engine().pump(t(7)).unwrap().summons, []);
    assert_eq!(w.ledger.state().attempts[&w.one][&parsed("r7")], 3);
}

#[test]
fn a_change_by_the_slayer_gives_the_rules_their_attempts_on_the_bead_anew() {
    let w = world();
    let agent = Actor::Seat {
        seat: uac(),
        session: None,
    };
    let seats = [sentinel(&w.one), parsed("pm@maykr")];
    let hand_over = |times: usize| {
        let mut store = w.store();
        for seat in seats.iter().cycle().take(times) {
            store.assign(&agent, &w.one, seat, t(0)).unwrap();
        }
        w.engine().pump(t(1)).unwrap()
    };
    // The bound of three is used up, the notice given, the rule silent.
    assert_eq!(hand_over(4).summons.len(), 3);
    assert_eq!(hand_over(2).summons, []);
    assert_eq!(w.ledger.state().attempts[&w.one][&parsed("r4-assign")], 4);

    // The Slayer touches the bead: whatever it is, it is fresh intent.
    w.store()
        .add_label(&Actor::Slayer, &w.one, "docs", t(2))
        .unwrap();

    assert_eq!(hand_over(2).summons.len(), 2);
    assert_eq!(w.ledger.state().attempts[&w.one][&parsed("r4-assign")], 2);
    // The attempts on another bead are not touched by it.
    assert!(!w.ledger.state().attempts.contains_key(&w.two));
}

#[test]
fn a_rule_that_reacts_to_the_slayer_is_counted_from_that_change_on() {
    let w = world();
    // The Slayer assigns the bead again and again. Each time is fresh
    // intent, so the bound of three never ends it.
    let seats = [sentinel(&w.one), parsed("pm@maykr")];
    let mut store = w.store();
    for seat in seats.iter().cycle().take(7) {
        store.assign(&Actor::Slayer, &w.one, seat, t(0)).unwrap();
    }

    let pumped = w.engine().pump(t(1)).unwrap();

    assert_eq!(pumped.summons.len(), 7);
    assert_eq!(pumped.reactions, []);
    assert_eq!(w.ledger.state().attempts[&w.one][&parsed("r4-assign")], 1);
}

#[test]
fn the_summons_of_a_seat_whose_bead_closed_are_finished() {
    let mut w = world();
    w.config.cap = 1;
    let first = w.assign(&w.one);
    let second = w.assign(&w.two);
    let other = w.go_on_a_new_epic("One more Mission");
    w.engine().pump(t(1)).unwrap();
    w.engine().brief(&first, &parsed("s-1"), t(2)).unwrap();
    assert_eq!(w.ledger.state().intents.len(), 3);

    // The Slayer closes both beads: one in work, one whose summon waits
    // for a free place.
    for bead in [&w.one, &w.two] {
        w.store().close(&Actor::Slayer, bead, t(3)).unwrap();
    }
    let pumped = w.engine().pump(t(4)).unwrap();

    assert_eq!(pumped.summons, []);
    let left: Vec<_> = w.ledger.state().intents.into_keys().collect();
    assert_eq!(left, std::slice::from_ref(&other));
    assert!(first != other && second != other);
    // The place is free now, and it goes to the summon that is left: no
    // session is started for a closed bead.
    w.mux.end(&triton(), &first);
    let ticked = w.engine().tick(t(5)).unwrap();
    assert_eq!(ticked.summons, [(other.clone(), Step::Started)]);
    assert_eq!(w.mux.running(), [(ganymede(), other)]);
}

#[test]
fn a_summon_made_and_finished_in_one_pump_is_not_started() {
    let w = world();
    let id = w.assign(&w.one);
    w.store().close(&Actor::Slayer, &w.one, t(0)).unwrap();

    let pumped = w.engine().pump(t(1)).unwrap();

    assert_eq!(pumped.summons, []);
    assert!(!w.ledger.state().intents.contains_key(&id));
    assert_eq!(w.mux.started(), []);
}

#[test]
fn attempts_are_counted_per_bead() {
    let w = world();
    w.assign(&w.one);
    w.assign(&w.two);
    w.engine().pump(t(1)).unwrap();

    let attempts = w.ledger.state().attempts;
    assert_eq!(attempts[&w.one][&parsed("r4-assign")], 1);
    assert_eq!(attempts[&w.two][&parsed("r4-assign")], 1);
}

#[test]
fn a_summon_no_session_can_be_started_for_is_reported_and_not_kept() {
    let w = world();
    // The Slayer addresses comments to seats that do not exist.
    let seats: [(&str, NoSeat); 5] = [
        ("uac@other", NoSeat::OtherProject),
        ("ghost@maykr", NoSeat::UnknownRole),
        ("sentinel@maykr", NoSeat::BeadMissing),
        ("uac@maykr/bead-2", NoSeat::BeadGiven),
        (
            "sentinel@maykr/no-such-bead",
            NoSeat::NoSuchBead {
                bead: parsed("no-such-bead"),
            },
        ),
    ];
    let mut wanted = Vec::new();
    for (seat, why) in seats {
        let seat: SeatAddress = parsed(seat);
        w.store()
            .comment(&Actor::Slayer, &w.one, Some(&seat), "Hello?", t(0))
            .unwrap();
        wanted.push(Undeliverable {
            change: w.last_change(),
            rule: parsed("r4-comment"),
            seat,
            why,
        });
    }
    let last = w.last_change();

    let pumped = w.engine().pump(t(1)).unwrap();

    assert_eq!(pumped.undeliverable, wanted);
    assert_eq!(pumped.summons, []);
    // The changes are dealt with: they are not read again.
    assert_eq!(pumped.cursor, last);
    assert!(w.ledger.state().intents.is_empty());
    assert_eq!(w.mux.started(), []);
}

#[test]
fn a_summon_whose_start_cannot_be_counted_is_reported_and_stands() {
    let w = world();
    let first = w.assign(&w.one);
    let second = w.assign(&w.two);
    // The save of cursor and intents goes through, the next one fails.
    w.ledger.fail_on_save(2);

    let pumped = w.engine().pump(t(1)).unwrap();

    // The engine stopped at the failed save: a start that is not counted
    // is not made. Both intents are in the ledger for the next tick.
    assert!(pumped.not_saved.is_some());
    assert_eq!(pumped.summons, []);
    assert_eq!(pumped.cursor, w.last_change());
    assert_eq!(w.mux.started(), []);
    assert_eq!(w.intent(&first).fired_at, None);
    assert_eq!(w.intent(&second).fired_at, None);

    let ticked = w.engine().tick(t(2)).unwrap();
    assert_eq!(
        ticked.summons,
        [(first.clone(), Step::Started), (second, Step::Started)]
    );
    assert_eq!(w.intent(&first).starts, 1);
}

#[test]
fn a_pump_at_the_cap_keeps_the_intent() {
    let mut w = world();
    w.config.cap = 0;
    let id = w.assign(&w.one);

    let pumped = w.engine().pump(t(1)).unwrap();

    let at_cap = Pending::AtCap { running: 0, cap: 0 };
    assert_eq!(pumped.summons, [(id.clone(), Step::Pending(at_cap))]);
    assert_eq!(w.intent(&id).fired_at, None);
    assert_eq!(w.mux.started(), []);
}

#[test]
fn the_cursor_starts_at_zero_and_reads_everything() {
    let w = world();
    // A ledger nothing was saved to: the daemon reads from the first change.
    w.ledger.set(LedgerState::default());

    let pumped = w.engine().pump(t(1)).unwrap();

    // The go on the Mission is among what it reads: the coordinator wakes.
    assert_eq!(pumped.cursor, w.last_change());
    let id = summon(w.last_change(), "r3", &uac());
    assert_eq!(pumped.summons, [(id, Step::Started)]);
    assert!(pumped.cursor > ChangeSeq(0));
}
