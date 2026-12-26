//! The watch: a session that stops without a report is reminded once. Still
//! silent, it wakes the coordinating role; where that cannot help, the
//! Slayer is told. No session is stopped for it.

use std::time::Duration;

use maykr_core::steering::Action;
use maykr_core::{
    Actor, Attached, BeadId, BlockedOn, ChangeKind, DialogKind, LaunchSpec, Mux, ProgramStatus,
    Report, SeatAddress, SummonId, ToldOfSilence,
};
use maykr_engine::{HOLD_TEXT, RoleConfig, SILENT_TEXT, pointer};
use maykr_testkit::mux_contract::Shown;
use maykr_testkit::{Crash, Interference};

use super::{
    World, beat, dismissed_for_good, ganymede, notices, parsed, sentinel, t, the_notice, triton,
    uac, world,
};

/// After how long a session at rest is silent, in these tests, in seconds.
const SILENT: u64 = 120;

fn watching() -> World {
    let mut w = world();
    w.config.silent_after = Duration::from_secs(SILENT);
    w
}

/// The daemon beats every ten seconds from one second to another.
fn beats(w: &World, from: u64, to: u64) {
    for second in (from..=to).step_by(10) {
        beat(w, second, 1);
    }
}

/// How often the session of a Sentinel was reminded.
fn reminders(w: &World, id: &SummonId) -> usize {
    let sent = w.mux.sent(&triton(), id);
    sent.iter().filter(|text| *text == SILENT_TEXT).count()
}

/// How often the daemon said that the session on a bead is silent.
fn fell_silent(w: &World, bead: &BeadId) -> usize {
    let facts = w.facts(bead).into_iter();
    facts.filter(|fact| *fact == ChangeKind::TimerFired).count()
}

/// The coordinating role fetches the brief it was woken with, if it was,
/// and reports. Gives why it was woken.
fn coordinated(w: &World, now: u64) -> Vec<String> {
    let mut engine = w.engine();
    let briefs = w.fetch(&mut engine, &uac(), t(now));
    if let Some((_, session)) = w.session_of(&uac()) {
        let done = Report::Done { head: None };
        engine.report(&session, done, t(now)).unwrap();
        w.exit(&uac());
    }
    briefs.into_iter().map(|brief| brief.reason).collect()
}

#[test]
fn the_reminder_names_the_three_ways_to_report() {
    let text = "no report yet: go on, or run maykr report done, waiting or gave-up";
    assert_eq!(SILENT_TEXT, text);
}

#[test]
fn a_session_that_stops_without_a_report_is_reminded_once() {
    let w = watching();
    let id = w.at_work(&w.one, "s-1");
    beats(&w, 10, 120);
    assert_eq!(w.mux.sent(&triton(), &id), [""; 0]);

    beats(&w, 130, 130);
    assert_eq!(w.mux.sent(&triton(), &id), [SILENT_TEXT]);

    // It goes on, and stops again without a report: that was said.
    w.mux.report(&triton(), &id, ProgramStatus::Working);
    beats(&w, 140, 400);
    w.mux.report(&triton(), &id, ProgramStatus::Done);
    beats(&w, 410, 900);
    assert_eq!(w.mux.sent(&triton(), &id), [SILENT_TEXT]);
    assert_eq!(fell_silent(&w, &w.one), 1);
}

#[test]
fn still_silent_it_wakes_the_coordinating_role_once() {
    let w = watching();
    let id = w.at_work(&w.one, "s-1");
    beats(&w, 10, 240);
    assert_eq!(fell_silent(&w, &w.one), 0, "the reminder has its time");
    beats(&w, 250, 270);

    assert_eq!(fell_silent(&w, &w.one), 1);
    let why = "The Session on this bead stopped without a report. See `maykr waits`.";
    assert_eq!(coordinated(&w, 271), [why]);
    assert_eq!(w.ledger.state().watched[&sentinel(&w.one)].told, {
        Some(ToldOfSilence::Coordinator)
    });
    // Nothing more happens for this brief, and the session goes on.
    beats(&w, 280, 2000);
    assert_eq!(reminders(&w, &id), 1);
    assert_eq!(fell_silent(&w, &w.one), 1);
    assert_eq!(w.session_of(&uac()), None);
    assert_eq!(notices(&w), []);
}

#[test]
fn a_silent_session_is_never_stopped() {
    let w = watching();
    let id = w.at_work(&w.one, "s-1");
    beats(&w, 10, 10 * SILENT);
    assert!(w.mux.running().contains(&(triton(), id)));
    assert_eq!(w.mux.stopped(), []);
    assert_eq!(w.owner(&w.one).unwrap().seat, sentinel(&w.one));
}

#[test]
fn a_session_that_worked_between_two_looks_is_not_silent() {
    let w = watching();
    let id = w.at_work(&w.one, "s-1");
    beats(&w, 10, 100);
    // Between two looks it takes a turn, and says the same words again.
    w.mux.report(&triton(), &id, ProgramStatus::Working);
    w.mux.report(&triton(), &id, ProgramStatus::Idle);
    beats(&w, 110, 240);
    assert_eq!(reminders(&w, &id), 0);
    beats(&w, 250, 250);
    assert_eq!(reminders(&w, &id), 1);
}

#[test]
fn a_session_that_works_or_says_nothing_is_not_silent() {
    for status in [ProgramStatus::Working, ProgramStatus::Unknown] {
        let w = watching();
        let id = w.at_work(&w.one, "s-1");
        w.mux.report(&triton(), &id, status);
        beats(&w, 10, 10 * SILENT);
        assert_eq!(w.mux.sent(&triton(), &id), [""; 0], "{status:?}");
        assert_eq!(notices(&w), []);
    }
}

#[test]
fn a_new_brief_starts_the_count_anew() {
    let w = watching();
    let id = w.at_work(&w.one, "s-1");
    beats(&w, 10, 270);
    coordinated(&w, 271);
    assert_eq!((reminders(&w, &id), fell_silent(&w, &w.one)), (1, 1));

    // The coordinating role says how to go on.
    let mut engine = w.engine();
    let (seat, by) = (sentinel(&w.one), Actor::Slayer);
    let mail = (engine.post(&by, &seat, Some(&w.one), "Skip the test.", t(280))).unwrap();
    beat(&w, 281, 1);
    let sent = w.mux.sent(&triton(), &id);
    assert!(sent.last().unwrap().contains(&format!("{mail}:")));
    assert_eq!(w.fetch(&mut engine, &seat, t(282)).len(), 2);
    engine.ack(&seat, mail, t(282)).unwrap();

    beats(&w, 290, 400);
    assert_eq!(reminders(&w, &id), 1, "it has its time again");
    beats(&w, 410, 410);
    assert_eq!(reminders(&w, &id), 2);
    beats(&w, 420, 550);
    assert_eq!(fell_silent(&w, &w.one), 2);
}

#[test]
fn a_session_that_cannot_be_typed_into_is_told_to_the_slayer() {
    let blocked = ProgramStatus::Blocked(BlockedOn::Permission);
    let dialog = Shown::Dialog(DialogKind::Permission);
    let cases = [
        (blocked, dialog, Attached::No, "it waits for a permission"),
        (
            ProgramStatus::Idle,
            Shown::Draft,
            Attached::No,
            "a text stands in its input box",
        ),
        // Nobody can tell whether a human looks, and there is no box.
        (
            ProgramStatus::Idle,
            Shown::Output,
            Attached::Unknown,
            "a human looks at it, or may",
        ),
    ];
    for (status, shown, attached, why) in cases {
        let w = watching();
        let id = w.at_work(&w.one, "s-1");
        w.mux.report(&triton(), &id, status);
        w.mux.show(&triton(), &id, shown);
        w.mux.attach(&triton(), &id, attached);
        beats(&w, 10, 140);

        let seat = sentinel(&w.one).to_string();
        the_notice(
            &w,
            &w.one,
            &[&seat, triton().as_str(), "without a report", why],
        );
        dismissed_for_good(&w, &w.one, 150);
        assert_eq!(w.mux.sent(&triton(), &id), [""; 0], "{why}");
        assert_eq!(fell_silent(&w, &w.one), 0, "{why}");
    }
}

#[test]
fn a_session_that_is_blocked_after_the_reminder_is_told_to_the_slayer() {
    let w = watching();
    let id = w.at_work(&w.one, "s-1");
    beats(&w, 10, 130);
    assert_eq!(reminders(&w, &id), 1);
    // It went on, and now a person must say yes.
    let blocked = ProgramStatus::Blocked(BlockedOn::Permission);
    w.mux.report(&triton(), &id, blocked);
    beats(&w, 140, 330);
    the_notice(&w, &w.one, &["it waits for a permission"]);
    assert_eq!(fell_silent(&w, &w.one), 0);
}

#[test]
fn a_silent_session_without_a_bead_is_told_to_the_slayer() {
    let w = watching();
    let tracker = w.tracker();
    w.catch_up();
    let id = w.coordinating("s-1");
    beats(&w, 10, 130);
    assert_eq!(w.mux.sent(&ganymede(), &id), [SILENT_TEXT]);
    beats(&w, 140, 270);
    let next = "`maykr post uac@maykr \"<what it shall do>\"";
    the_notice(&w, &tracker, &["uac@maykr", ganymede().as_str(), next]);
    dismissed_for_good(&w, &tracker, 280);
    assert_eq!(w.mux.sent(&ganymede(), &id), [SILENT_TEXT]);
    assert_eq!(fell_silent(&w, &tracker), 0);
}

#[test]
fn a_silent_session_whose_bead_is_not_its_own_is_told_to_the_slayer() {
    // A role that looks at a bead and does not claim it. There is no tracker.
    let mut w = watching();
    let role = RoleConfig {
        claims: false,
        ..w.config.roles[&parsed("sentinel")].clone()
    };
    w.config.roles.insert(parsed("reviewer"), role);
    let seat: SeatAddress = parsed(&format!("reviewer@maykr/{}", w.one));
    let mut engine = w.engine();
    let look = "Look at this.";
    (engine.post(&Actor::Slayer, &seat, Some(&w.one), look, t(1))).unwrap();
    engine.pump(t(1)).unwrap();
    assert_eq!(w.fetch(&mut engine, &seat, t(2)).len(), 1);
    beats(&w, 10, 270);
    the_notice(&w, &w.one, &[&seat.to_string(), "did not go on"]);
    assert_eq!(fell_silent(&w, &w.one), 0);
    // The view has it on the bead the seat was woken for, as the notice.
    let rows = w.engine().waits().unwrap().waits;
    let rows: Vec<_> = rows.iter().map(|row| (&row.bead, &row.who)).collect();
    assert_eq!(rows, [(&w.one, &Some(seat))]);
}

#[test]
fn silent_sessions_that_fill_the_cap_are_told_to_the_slayer() {
    let mut w = watching();
    w.config.cap = 2;
    let [one, two] = [w.at_work(&w.one, "s-1"), w.at_work(&w.two, "s-2")];
    // The other one works: the coordinating role is woken when it ends.
    w.mux.report(&triton(), &two, ProgramStatus::Working);
    beats(&w, 10, 270);
    assert_eq!(fell_silent(&w, &w.one), 1);
    assert_eq!(w.session_of(&uac()), None);
    assert_eq!(notices(&w), []);

    // Now it stops as well, and no place is left that could get free.
    w.mux.report(&triton(), &two, ProgramStatus::Idle);
    beats(&w, 280, 600);
    the_notice(&w, &w.two, &[&sentinel(&w.two).to_string(), "2 Sessions"]);
    assert_eq!(fell_silent(&w, &w.two), 0);
    assert_eq!((reminders(&w, &one), reminders(&w, &two)), (1, 1));
}

#[test]
fn a_session_with_a_new_brief_is_no_longer_one_of_the_silent() {
    let mut w = watching();
    w.config.cap = 2;
    let [one, _] = [w.at_work(&w.one, "s-1"), w.at_work(&w.two, "s-2")];
    // The one works on for a while when the other has stopped.
    w.mux.report(&triton(), &one, ProgramStatus::Working);
    beats(&w, 10, 70);
    w.mux.report(&triton(), &one, ProgramStatus::Idle);
    beats(&w, 80, 360);
    assert_eq!((fell_silent(&w, &w.one), fell_silent(&w, &w.two)), (0, 1));

    // The other fetches a new brief, just before the one is found silent.
    let (seat, by) = (sentinel(&w.two), Actor::Slayer);
    let mut engine = w.engine();
    (engine.post(&by, &seat, Some(&w.two), "Go on.", t(361))).unwrap();
    engine.pump(t(361)).unwrap();
    assert_eq!(w.fetch(&mut engine, &seat, t(362)).len(), 2);
    beats(&w, 370, 380);

    // One of two is silent: the coordinating role can get a place.
    assert_eq!(fell_silent(&w, &w.one), 1);
    assert_eq!(notices(&w), []);
}

#[test]
fn under_a_hold_nothing_is_reminded() {
    let w = watching();
    let id = w.at_work(&w.one, "s-1");
    beats(&w, 10, 100);
    w.steer(Action::Hold, &w.mission);
    beats(&w, 110, 200);
    assert_eq!(w.mux.sent(&triton(), &id), [HOLD_TEXT]);
    // A session no hold stops: the bead it was woken for is held.
    let w = watching();
    let id = w.coordinating("s-1");
    let epic = w.intent_bead(&id);
    w.steer(Action::Hold, &epic);
    beats(&w, 10, 10 * SILENT);
    assert_eq!(w.mux.sent(&ganymede(), &id), [""; 0]);
}

#[test]
fn while_a_person_looks_at_it_a_session_is_left_alone() {
    let w = watching();
    let id = w.at_work(&w.one, "s-1");
    beats(&w, 10, 100);
    w.mux.attach(&triton(), &id, Attached::Yes);
    beats(&w, 110, 10 * SILENT);
    assert_eq!(w.mux.sent(&triton(), &id), [""; 0]);
    assert_eq!((fell_silent(&w, &w.one), notices(&w)), (0, Vec::new()));

    // The person left: the session has its whole time again.
    w.mux.attach(&triton(), &id, Attached::No);
    let left = 10 * SILENT + 10;
    beats(&w, left, left + 110);
    assert_eq!(reminders(&w, &id), 0);
    beats(&w, left + 120, left + 180);
    assert_eq!(reminders(&w, &id), 1);
}

/// While an app is open a mux may not know which session it shows, so of no
/// session it can tell who looks. That a person may look is no reason to
/// leave one alone: the reminder goes into an input box that was seen empty,
/// where it disturbs nobody.
#[test]
fn a_silent_session_is_noticed_when_nobody_can_tell_who_looks() {
    let w = watching();
    let id = w.at_work(&w.one, "s-1");
    beats(&w, 10, 60);
    // The Slayer opens his app. The time of the session goes on.
    w.mux.attach(&triton(), &id, Attached::Unknown);
    beats(&w, 70, 120);
    assert_eq!(reminders(&w, &id), 0);
    beats(&w, 130, 130);
    assert_eq!(w.mux.sent(&triton(), &id), [SILENT_TEXT]);
    beats(&w, 140, 270);
    assert_eq!(fell_silent(&w, &w.one), 1);
}

#[test]
fn a_session_the_daemon_did_not_start_is_left_alone() {
    let w = watching();
    let id = w.assign(&w.one);
    // A person took the seat: a session runs for it already.
    let spec = LaunchSpec::for_summon(&id, &w.one);
    w.mux.clone().start(&triton(), &id, &spec).unwrap();
    let mut engine = w.engine();
    engine.pump(t(1)).unwrap();
    engine.brief(&id, &parsed("s-1"), t(2)).unwrap();
    beats(&w, 10, 10 * SILENT);
    assert_eq!(w.mux.sent(&triton(), &id), [""; 0]);
    assert_eq!((fell_silent(&w, &w.one), notices(&w)), (0, Vec::new()));
}

#[test]
fn a_session_that_was_pointed_to_a_summon_is_not_reminded_as_well() {
    let w = watching();
    let id = w.at_work(&w.one, "s-1");
    let (seat, by) = (sentinel(&w.one), Actor::Slayer);
    (w.engine()
        .post(&by, &seat, Some(&w.one), "Look at this.", t(5)))
    .unwrap();
    beats(&w, 10, 1000);
    let sent = w.mux.sent(&triton(), &id);
    let ids = w.ledger.state().intents.into_keys();
    let pointers: Vec<String> = ids.map(|id| pointer(&id)).collect();
    assert!(sent.iter().all(|text| pointers.contains(text)), "{sent:?}");
    // The Slayer hears once that nobody follows the pointer.
    the_notice(&w, &w.one, &["did not fetch its brief"]);
    assert_eq!(fell_silent(&w, &w.one), 0);
}

#[test]
fn a_reminder_that_was_not_typed_is_typed_at_the_next_look() {
    let w = watching();
    let id = w.at_work(&w.one, "s-1");
    beats(&w, 10, 120);
    let draft = Interference::Shows(Shown::Draft);
    w.mux.interfere(&triton(), &id, draft);
    beats(&w, 130, 130);
    assert_eq!(w.mux.sent(&triton(), &id), [""; 0]);
    w.mux.show(&triton(), &id, Shown::EmptyInput);
    beats(&w, 140, 190);
    assert_eq!(reminders(&w, &id), 1);
}

#[test]
fn an_arena_that_is_away_makes_no_session_silent() {
    let w = watching();
    let id = w.at_work(&w.one, "s-1");
    beats(&w, 10, 100);
    w.mux.make_unreachable(&triton());
    beats(&w, 110, 1000);
    w.mux.make_reachable(&triton());
    beats(&w, 1010, 1010);
    // It said nothing new in all that time, and that is certain.
    assert_eq!(reminders(&w, &id), 1);
    assert_eq!(fell_silent(&w, &w.one), 0);
}

#[test]
fn a_session_nobody_can_look_at_for_a_while_is_what_it_was() {
    let w = watching();
    let id = w.at_work(&w.one, "s-1");
    beats(&w, 10, 60);
    // The Arena lists its sessions and shows none of them.
    w.mux.hides_screens(&triton(), true);
    beats(&w, 70, 200);
    assert_eq!(w.mux.sent(&triton(), &id), [""; 0]);
    assert_eq!((fell_silent(&w, &w.one), notices(&w)), (0, Vec::new()));

    // The first look that shows it again finds it at rest as before, with
    // the statement it had made: it was silent all that time.
    w.mux.hides_screens(&triton(), false);
    beats(&w, 210, 250);
    assert_eq!(reminders(&w, &id), 1);
}

#[test]
fn a_tick_names_the_seat_it_found_silent_each_time_it_does_something_about_it() {
    let w = watching();
    w.at_work(&w.one, "s-1");
    let mut found = Vec::new();
    for second in (10..=600).step_by(10) {
        w.engine().pump(t(second)).unwrap();
        let ticked = w.engine().tick(t(second)).unwrap();
        found.extend(ticked.silent.into_iter().map(|seat| (second, seat)));
    }
    // When it is reminded, and when the coordinating role is to hear of it.
    let seat = sentinel(&w.one);
    assert_eq!(found, [(130, seat.clone()), (250, seat)]);
}

#[test]
fn with_no_time_set_no_session_is_silent() {
    let w = world();
    let id = w.at_work(&w.one, "s-1");
    beats(&w, 10, 1000);
    assert_eq!(w.mux.sent(&triton(), &id), [""; 0]);
    assert!(w.ledger.state().watched.is_empty());
}

#[test]
fn what_was_seen_of_a_session_goes_with_it() {
    let w = watching();
    w.at_work(&w.one, "s-1");
    beats(&w, 10, 20);
    assert_eq!(w.ledger.state().watched.len(), 1);
    let report = Report::Done { head: None };
    let mut engine = w.engine();
    engine.report(&parsed("s-1"), report, t(25)).unwrap();
    beats(&w, 30, 40);
    assert!(w.ledger.state().watched.is_empty());
}

#[test]
fn a_daemon_killed_after_any_side_effect_reminds_once_at_most() {
    let mut points = 0;
    for point in 1.. {
        let w = watching();
        let id = w.at_work(&w.one, "s-1");
        w.crash.after(point);
        let died = Crash::catch(|| beats(&w, 10, 300)).is_err();
        w.crash.disarm();
        beats(&w, 310, 700);

        assert!(reminders(&w, &id) <= 1, "killed after effect {point}");
        assert_eq!(fell_silent(&w, &w.one), 1, "killed after effect {point}");
        assert_eq!(coordinated(&w, 701).len(), 1, "killed after effect {point}");
        if !died {
            break;
        }
        points = point;
    }
    // The looks, the reminder and its save, the fact and its save, the
    // summon that follows.
    assert!(points >= 8, "{points} side effects");
}
