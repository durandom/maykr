//! Delivery: a summon for a seat whose session runs is typed into that
//! session as a pointer, when the session's state allows it, and again
//! until the session has fetched the brief.
//!
//! The coordinating role runs and has its brief; then the Slayer says go
//! on another epic. Before the daemon looks, the test makes the running
//! session what it wants: blocked, at a dialog, with a draft, watched.

use maykr_core::steering::Action;
use maykr_core::{
    Attached, BlockedOn, DialogKind, InboxKind, Pointer, ProgramStatus, Stall, SummonId,
};
use maykr_engine::{InboxItem, NotTyped, Pending, Step, pointer};
use maykr_testkit::Interference;
use maykr_testkit::mux_contract::Shown;

use super::{DEADLINE, World, ganymede, parsed, t, uac, world};

/// The coordinating role is at work as `s-1`; a second wake for its seat is
/// in the work store and the daemon has not seen it. Gives the id the
/// session runs under and the new summon.
fn woken_again() -> (World, SummonId, SummonId) {
    let w = world();
    let carrier = w.coordinating("s-1");
    let id = w.go_on_a_new_epic("And another");
    (w, carrier, id)
}

/// What was typed into the session.
fn typed(w: &World, carrier: &SummonId) -> Vec<String> {
    w.mux.sent(&ganymede(), carrier)
}

/// The step a tick took for the summon.
fn tick(w: &World, id: &SummonId, at: u64) -> Step {
    let ticked = w.engine().tick(t(at)).expect("tick");
    let step = ticked.summons.into_iter().find(|(of, _)| of == id);
    step.unwrap_or_else(|| panic!("the tick did nothing about {id}"))
        .1
}

/// The step the pump took for the summon.
fn pump(w: &World, id: &SummonId, at: u64) -> Step {
    let pumped = w.engine().pump(t(at)).expect("pump");
    let step = pumped.summons.into_iter().find(|(of, _)| of == id);
    step.unwrap_or_else(|| panic!("the pump did nothing about {id}"))
        .1
}

fn held(carrier: &SummonId, why: NotTyped) -> Step {
    let to = carrier.clone();
    Step::Held { to, why }
}

fn delivered(carrier: &SummonId) -> Step {
    Step::Delivered {
        to: carrier.clone(),
    }
}

/// The notices in the Slayer's inbox.
fn notices(w: &World) -> Vec<String> {
    let items = w.engine().inbox_slayer().expect("the inbox");
    let texts = items.into_iter().filter_map(|item| match item {
        InboxItem::Note {
            kind: InboxKind::Notice,
            text,
            ..
        } => Some(text),
        _ => None,
    });
    texts.collect()
}

// When a pointer is typed, and when not.

#[test]
fn a_pointer_is_typed_into_a_session_at_rest_and_written_down() {
    let (w, carrier, id) = woken_again();

    assert_eq!(pump(&w, &id, 3), delivered(&carrier));

    assert_eq!(typed(&w, &carrier), [pointer(&id)]);
    let intent = w.intent(&id);
    assert_eq!(intent.fired_at, Some(t(3)));
    assert_eq!(intent.starts, 0);
    let once = Pointer {
        since: t(3),
        typed: 1,
        last: Some(t(3)),
    };
    assert_eq!(intent.pointer, Some(once));
    assert_eq!(w.mux.started().len(), 1);
}

#[test]
fn the_text_of_the_configuration_is_what_is_typed_and_it_stands_like_any_other() {
    let (mut w, carrier, id) = woken_again();
    w.config.new_summon = "Here: {command} and then go on.".to_owned();

    assert_eq!(pump(&w, &id, 3), delivered(&carrier));

    let text = format!("Here: maykr brief {id} and then go on.");
    assert_eq!(typed(&w, &carrier), [text]);
    // It was typed and not entered: it stands in the box, and nothing is
    // typed on top of it, also when its time is over.
    w.mux.show(&ganymede(), &carrier, Shown::Draft);
    assert_eq!(tick(&w, &id, 4 + DEADLINE), held(&carrier, NotTyped::Draft));
    assert_eq!(typed(&w, &carrier).len(), 1);
}

#[test]
fn nothing_is_typed_while_the_session_is_blocked_and_the_pointer_follows_when_it_is_free() {
    for on in [
        BlockedOn::Permission,
        BlockedOn::Question,
        BlockedOn::Login,
        BlockedOn::Unsaid,
    ] {
        let (w, carrier, id) = woken_again();
        w.mux
            .report(&ganymede(), &carrier, ProgramStatus::Blocked(on));
        // The fake names the dialog of a blocked program; the rule about
        // the status is asked first.
        let blocked = held(&carrier, NotTyped::Blocked(on));

        assert_eq!(pump(&w, &id, 3), blocked, "{on:?}");
        assert_eq!(tick(&w, &id, 4), blocked, "{on:?}");

        assert_eq!(typed(&w, &carrier), Vec::<String>::new(), "{on:?}");
        // Nothing was done: the intent is pending, and says since when.
        let intent = w.intent(&id);
        assert_eq!(intent.fired_at, None);
        let waiting = Pointer {
            since: t(3),
            typed: 0,
            last: None,
        };
        assert_eq!(intent.pointer, Some(waiting));

        // Someone answers: the pointer is not lost.
        w.mux.report(&ganymede(), &carrier, ProgramStatus::Working);
        assert_eq!(tick(&w, &id, 5), delivered(&carrier), "{on:?}");
        assert_eq!(typed(&w, &carrier), [pointer(&id)]);
    }
}

#[test]
fn nothing_is_typed_into_a_dialog() {
    let (w, carrier, id) = woken_again();
    // At its start a program has reported nothing, and asks for trust.
    w.mux.report(&ganymede(), &carrier, ProgramStatus::Unknown);
    let trust = Shown::Dialog(DialogKind::Trust);
    w.mux.show(&ganymede(), &carrier, trust);

    let at_dialog = held(&carrier, NotTyped::Dialog(DialogKind::Trust));
    assert_eq!(pump(&w, &id, 3), at_dialog);
    assert_eq!(tick(&w, &id, 4), at_dialog);

    assert_eq!(typed(&w, &carrier), Vec::<String>::new());
}

#[test]
fn nothing_is_typed_into_a_draft_with_a_human_attached_or_without() {
    for attached in [Attached::Yes, Attached::No, Attached::Unknown] {
        let (w, carrier, id) = woken_again();
        w.mux.attach(&ganymede(), &carrier, attached);
        w.mux.show(&ganymede(), &carrier, Shown::Draft);

        assert_eq!(pump(&w, &id, 3), held(&carrier, NotTyped::Draft));
        assert_eq!(tick(&w, &id, 4), held(&carrier, NotTyped::Draft));
        assert_eq!(typed(&w, &carrier), Vec::<String>::new(), "{attached:?}");

        // The draft is entered: the box is empty again.
        w.mux.show(&ganymede(), &carrier, Shown::EmptyInput);
        assert_eq!(tick(&w, &id, 5), delivered(&carrier), "{attached:?}");
        assert_eq!(typed(&w, &carrier), [pointer(&id)]);
    }
}

#[test]
fn with_a_human_attached_a_pointer_goes_only_into_an_input_box_seen_empty() {
    for attached in [Attached::Yes, Attached::Unknown] {
        let (w, carrier, id) = woken_again();
        w.mux.attach(&ganymede(), &carrier, attached);
        // No input box anyone knows: the human may type anywhere on it.
        w.mux.show(&ganymede(), &carrier, Shown::Output);

        assert_eq!(pump(&w, &id, 3), held(&carrier, NotTyped::Watched));
        assert_eq!(typed(&w, &carrier), Vec::<String>::new(), "{attached:?}");

        // What the harness suggests, dimmed, is not a human's text.
        w.mux.show(&ganymede(), &carrier, Shown::Suggestion);
        assert_eq!(tick(&w, &id, 4), delivered(&carrier), "{attached:?}");
        assert_eq!(typed(&w, &carrier), [pointer(&id)]);
    }
}

#[test]
fn a_human_who_begins_to_type_after_the_look_keeps_the_draft_and_the_pointer_waits() {
    let (w, carrier, id) = woken_again();
    w.mux.attach(&ganymede(), &carrier, Attached::Yes);
    // The box is seen empty; before the typing, a first letter stands in it.
    let begins = Interference::Shows(Shown::Draft);
    w.mux.interfere(&ganymede(), &carrier, begins);

    assert_eq!(pump(&w, &id, 3), held(&carrier, NotTyped::Changed));

    assert_eq!(typed(&w, &carrier), Vec::<String>::new());
    // The typing was counted before it was made, and taken back.
    let intent = w.intent(&id);
    assert_eq!(intent.fired_at, None);
    assert_eq!(intent.pointer.map(|pointer| pointer.typed), Some(0));
    assert_eq!(tick(&w, &id, 4), held(&carrier, NotTyped::Draft));
    assert_eq!(typed(&w, &carrier), Vec::<String>::new());
}

#[test]
fn a_program_that_says_nothing_gets_a_pointer_only_through_an_empty_input_box() {
    let (w, carrier, id) = woken_again();
    w.mux.report(&ganymede(), &carrier, ProgramStatus::Unknown);
    w.mux.show(&ganymede(), &carrier, Shown::Output);

    // Nobody looks, and still: it may be blocked, and nothing says no.
    assert_eq!(pump(&w, &id, 3), held(&carrier, NotTyped::StatusUnknown));
    assert_eq!(typed(&w, &carrier), Vec::<String>::new());

    w.mux.show(&ganymede(), &carrier, Shown::EmptyInput);
    assert_eq!(tick(&w, &id, 4), delivered(&carrier));
    assert_eq!(typed(&w, &carrier), [pointer(&id)]);
}

#[test]
fn a_session_nobody_looks_at_that_says_what_it_does_is_typed_into_freely() {
    for status in [ProgramStatus::Working, ProgramStatus::Idle] {
        let (w, carrier, id) = woken_again();
        w.mux.report(&ganymede(), &carrier, status);
        // No input box is seen: output scrolls by.
        w.mux.show(&ganymede(), &carrier, Shown::Output);

        assert_eq!(pump(&w, &id, 3), delivered(&carrier), "{status:?}");
        assert_eq!(typed(&w, &carrier), [pointer(&id)], "{status:?}");
    }
}

#[test]
fn an_arena_that_cannot_be_asked_gets_no_pointer_and_nothing_is_written() {
    let (w, carrier, id) = woken_again();
    w.mux.make_unreachable(&ganymede());

    assert!(matches!(pump(&w, &id, 3), Step::Unknown { .. }));

    w.mux.make_reachable(&ganymede());
    assert_eq!(typed(&w, &carrier), Vec::<String>::new());
    assert_eq!(w.intent(&id).pointer, None);
    assert_eq!(tick(&w, &id, 4), delivered(&carrier));
}

// The rhythm, the receipt and the bound.

#[test]
fn a_pointer_that_goes_unanswered_is_typed_again_after_the_deadline_and_no_sooner() {
    let (w, carrier, id) = woken_again();
    assert_eq!(pump(&w, &id, 3), delivered(&carrier));

    for at in [4, 30, 3 + DEADLINE] {
        assert_eq!(tick(&w, &id, at), Step::Running, "second {at}");
    }
    assert_eq!(typed(&w, &carrier).len(), 1);

    assert_eq!(tick(&w, &id, 4 + DEADLINE), delivered(&carrier));

    assert_eq!(typed(&w, &carrier), [pointer(&id), pointer(&id)]);
    let twice = Pointer {
        since: t(3),
        typed: 2,
        last: Some(t(4 + DEADLINE)),
    };
    assert_eq!(w.intent(&id).pointer, Some(twice));
    // And it stands again.
    assert_eq!(tick(&w, &id, 5 + DEADLINE), Step::Running);
    assert_eq!(typed(&w, &carrier).len(), 2);
}

#[test]
fn the_fetch_of_the_brief_is_the_receipt_and_ends_the_typing() {
    let (w, carrier, id) = woken_again();
    assert_eq!(pump(&w, &id, 3), delivered(&carrier));

    w.engine().brief(&id, &parsed("s-1"), t(5)).expect("brief");

    assert!(w.intent(&id).is_settled());
    for at in [6, 4 + DEADLINE, 10 * DEADLINE] {
        let ticked = w.engine().tick(t(at)).expect("tick");
        assert!(ticked.summons.iter().all(|(of, _)| *of != id), "{at}");
    }
    assert_eq!(typed(&w, &carrier), [pointer(&id)]);
    assert_eq!(notices(&w), Vec::<String>::new());
}

#[test]
fn a_typed_pointer_stands_while_the_session_works_however_long() {
    let (w, carrier, id) = woken_again();
    assert_eq!(pump(&w, &id, 3), delivered(&carrier));
    // The pointer is in the queue of the harness: the turn goes on.
    w.mux.report(&ganymede(), &carrier, ProgramStatus::Working);

    for round in 1..20 {
        assert_eq!(tick(&w, &id, 3 + round * (DEADLINE + 1)), Step::Running);
    }

    assert_eq!(typed(&w, &carrier).len(), 1);
    assert_eq!(w.intent(&id).stalled, None);
    assert_eq!(notices(&w), Vec::<String>::new());

    // The turn is over and the brief was not fetched: the pointer was
    // lost on the way, and is typed again.
    w.mux.report(&ganymede(), &carrier, ProgramStatus::Idle);
    assert_eq!(tick(&w, &id, 3 + 20 * (DEADLINE + 1)), delivered(&carrier));
    assert_eq!(typed(&w, &carrier).len(), 2);
}

#[test]
fn after_as_many_pointers_as_starts_are_allowed_the_slayer_is_told_once_and_no_more_is_typed() {
    let (w, carrier, id) = woken_again();
    assert_eq!(w.config.max_starts, 3);
    let round = |n: u64| 3 + n * (DEADLINE + 1);
    assert_eq!(pump(&w, &id, round(0)), delivered(&carrier));
    assert_eq!(tick(&w, &id, round(1)), delivered(&carrier));
    assert_eq!(tick(&w, &id, round(2)), delivered(&carrier));
    assert_eq!(typed(&w, &carrier).len(), 3);
    assert_eq!(notices(&w), Vec::<String>::new());

    // The third stood for its time as well.
    let ticked = w.engine().tick(t(round(3))).expect("tick");

    assert_eq!(ticked.summons, [(id.clone(), Step::Overdue)]);
    assert_eq!(ticked.stalled, [(id.clone(), Stall::ReceiptOverdue)]);
    for n in 4..40 {
        let ticked = w.engine().tick(t(round(n))).expect("tick");
        assert_eq!(ticked.summons, [(id.clone(), Step::Overdue)]);
        assert_eq!(ticked.stalled, []);
    }
    // Three pointers, however long it goes on, and one notice.
    assert_eq!(typed(&w, &carrier).len(), 3);
    let told = format!(
        "The session of uac@maykr was pointed to the summon {id} 3 times and did not fetch its \
         brief. Nothing more is typed into it. `maykr session show uac@maykr` shows its screen."
    );
    assert_eq!(notices(&w), [told]);
    assert!(w.ledger.state().reactions.is_empty());

    // The brief is still there for the session that comes to fetch it.
    w.engine()
        .brief(&id, &parsed("s-1"), t(round(41)))
        .expect("brief");
    assert!(w.intent(&id).is_settled());
}

#[test]
fn a_pointer_that_cannot_be_typed_for_too_long_is_told_of_once_and_still_typed_when_it_can_be() {
    let (w, carrier, id) = woken_again();
    let waits = ProgramStatus::Blocked(BlockedOn::Permission);
    w.mux.report(&ganymede(), &carrier, waits);
    let blocked = held(&carrier, NotTyped::Blocked(BlockedOn::Permission));
    assert_eq!(pump(&w, &id, 3), blocked);

    // As long as three pointers would have stood, nothing is said.
    let ticked = w.engine().tick(t(3 + 3 * DEADLINE)).expect("tick");
    assert_eq!(ticked.summons, [(id.clone(), blocked.clone())]);
    assert_eq!(ticked.stalled, []);
    let ticked = w.engine().tick(t(4 + 3 * DEADLINE)).expect("tick");
    assert_eq!(ticked.summons, [(id.clone(), blocked.clone())]);
    assert_eq!(ticked.stalled, [(id.clone(), Stall::NotDelivered)]);
    for at in [5 + 3 * DEADLINE, 100 * DEADLINE] {
        let ticked = w.engine().tick(t(at)).expect("tick");
        assert_eq!(ticked.stalled, []);
    }

    let told = format!(
        "The session of uac@maykr could not be pointed to the summon {id} for {} seconds: it \
         waits for a permission. The pointer is typed when it can be. \
         `maykr session show uac@maykr` shows its screen.",
        3 * DEADLINE + 1
    );
    assert_eq!(notices(&w), [told]);
    assert_eq!(typed(&w, &carrier), Vec::<String>::new());

    // Hours later someone grants the permission.
    w.mux.report(&ganymede(), &carrier, ProgramStatus::Working);
    assert_eq!(tick(&w, &id, 200 * DEADLINE), delivered(&carrier));
    assert_eq!(typed(&w, &carrier), [pointer(&id)]);
    w.engine()
        .brief(&id, &parsed("s-1"), t(200 * DEADLINE + 5))
        .expect("brief");
    assert!(w.intent(&id).is_settled());
}

// What goes wrong on the way.

#[test]
fn a_typing_nobody_knows_the_end_of_stands_as_typed_and_is_not_made_twice_in_a_row() {
    let (w, carrier, id) = woken_again();
    // The call is cut off. The text arrived; the daemon cannot know.
    w.mux
        .interfere(&ganymede(), &carrier, Interference::Garbles);

    assert!(matches!(pump(&w, &id, 3), Step::Unknown { .. }));

    assert_eq!(typed(&w, &carrier), [pointer(&id)]);
    assert_eq!(w.intent(&id).pointer.map(|pointer| pointer.typed), Some(1));
    // Not again at once: the session may be fetching its brief.
    assert_eq!(tick(&w, &id, 4), Step::Running);
    assert_eq!(tick(&w, &id, 3 + DEADLINE), Step::Running);
    assert_eq!(typed(&w, &carrier).len(), 1);
    // Unanswered, it is typed again like any other.
    assert_eq!(tick(&w, &id, 4 + DEADLINE), delivered(&carrier));
}

#[test]
fn a_session_that_ends_before_the_typing_gets_none_and_the_wake_becomes_a_session() {
    let (w, carrier, id) = woken_again();
    w.mux.interfere(&ganymede(), &carrier, Interference::Ends);

    assert!(matches!(pump(&w, &id, 3), Step::Unknown { .. }));

    // Nothing was typed, for certain: the count is taken back.
    let intent = w.intent(&id);
    assert_eq!(intent.fired_at, None);
    assert_eq!(intent.pointer.map(|pointer| pointer.typed), Some(0));
    // The seat has no session now: one is started under the summon's id.
    assert_eq!(tick(&w, &id, 4), Step::Started);
    assert_eq!(w.mux.running(), [(ganymede(), id.clone())]);
    assert_eq!(typed(&w, &id), Vec::<String>::new());
}

#[test]
fn a_session_started_for_a_summon_that_was_pointed_to_before_is_not_pointed_to_itself() {
    let (w, carrier, id) = woken_again();
    assert_eq!(pump(&w, &id, 3), delivered(&carrier));
    // The session ends without fetching; a new one is started for the
    // summon and does not fetch either.
    w.mux.end(&ganymede(), &carrier);
    assert_eq!(tick(&w, &id, 4), Step::Started);

    for at in [5, 4 + DEADLINE] {
        assert_eq!(tick(&w, &id, at), Step::Running, "second {at}");
    }
    // Past the deadline of a started session it is overdue, as ever, and
    // nothing is typed into it: it knows its brief from its start.
    let ticked = w.engine().tick(t(5 + DEADLINE)).expect("tick");
    assert!(ticked.summons.contains(&(id.clone(), Step::Overdue)));
    assert_eq!(typed(&w, &id), Vec::<String>::new());
}

#[test]
fn hold_wins_over_a_pointer_that_is_due_again() {
    let (w, carrier, id) = woken_again();
    assert_eq!(pump(&w, &id, 3), delivered(&carrier));
    let epic = w.intent_bead(&id);
    w.steer(Action::Hold, &epic);

    let step = tick(&w, &id, 4 + DEADLINE);

    assert_eq!(step, Step::Pending(Pending::Held { by: epic }));
    assert_eq!(typed(&w, &carrier), [pointer(&id)]);
    assert_eq!(uac(), *id.seat());
}
