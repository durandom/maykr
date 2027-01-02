//! Who waits for whom: one view over the beads and the ledger, for every
//! seat of the Project and for the Slayer. It asks no Arena.

use std::time::Duration;

use maykr_api::{Reply, Verb, WaitView};
use maykr_core::steering::Action;
use maykr_core::{
    Actor, ArenaName, BeadId, BeadKind, BeadStore, BeadUpdate, BlockedOn, Ledger, NewBead,
    ProgramStatus, Report, SeatAddress, WaitingOn, agreed,
};

use super::{T0, World, sentinel, t, triton, uac, world};

/// What the view says at a time: how many wait in all, which Arenas are
/// unknown, and the rows.
fn waits(w: &World, limit: Option<u32>, at: u64) -> (u32, Vec<ArenaName>, Vec<WaitView>) {
    match w.call_at(&w.slayer(), Verb::Waits { limit }, t(at)) {
        Ok(Reply::Waits {
            total,
            unknown,
            waits,
        }) => (total, unknown, waits),
        other => panic!("no view: {other:?}"),
    }
}

/// A row as the tests write it: who waits on which bead for whom since when,
/// why, and what to do about it. The view is asked for at second 1000.
fn row(
    bead: &BeadId,
    who: &SeatAddress,
    (on, since): (&str, u64),
    why: &str,
    next: &str,
) -> WaitView {
    WaitView {
        bead: bead.clone(),
        who: Some(who.clone()),
        on: on.to_owned(),
        since: t(since),
        age_ms: (1000 - since) * 1000,
        why: why.to_owned(),
        next: next.to_owned(),
    }
}

fn rows(w: &World) -> Vec<WaitView> {
    waits(w, None, 1000).2
}

/// The command that tells a waiting Sentinel how to go on.
fn post(bead: &BeadId, what: &str) -> String {
    format!("maykr post {} \"<{what}>\" --about {bead}", sentinel(bead))
}

/// The Sentinel of a bead starts, fetches its brief and reports at a time
/// what it waits for.
fn waits_on(w: &World, bead: &BeadId, on: WaitingOn, at: u64) {
    let session = w.sentinel_at_work(bead);
    w.call(&session, Verb::Brief { summon: None }).unwrap();
    let report = Report::Waiting { on };
    let report = Verb::Report { report };
    w.call_at(&session, report, t(at)).unwrap();
    w.exit(&sentinel(bead));
    w.beat(t(at));
}

/// One more task below the Mission.
fn task(w: &World, title: &str) -> BeadId {
    let new = NewBead::new(BeadKind::Task, title).parent(w.mission.clone());
    w.store().create(&Actor::Slayer, new, T0).unwrap()
}

#[test]
fn every_wait_says_who_waits_for_whom_since_when_and_what_to_do() {
    let w = world();
    let [three, four] = [task(&w, "Add the docs"), task(&w, "Add the tests")];
    waits_on(
        &w,
        &w.one,
        WaitingOn::Bead {
            bead: w.two.clone(),
        },
        30,
    );
    waits_on(&w, &three, WaitingOn::Seat { seat: uac() }, 20);
    waits_on(&w, &four, WaitingOn::Slayer, 10);

    let (total, unknown, found) = waits(&w, None, 1000);

    // The longest first.
    let wanted = [
        row(
            &four,
            &sentinel(&four),
            ("slayer", 10),
            "it asked nothing",
            &post(&four, "what it shall do"),
        ),
        row(
            &three,
            &sentinel(&three),
            ("uac@maykr", 20),
            "until it posts",
            &post(&three, "answer"),
        ),
        row(
            &w.one,
            &sentinel(&w.one),
            (w.two.as_str(), 30),
            "Add the check",
            &format!("maykr show {}", w.two),
        ),
    ];
    assert_eq!(found, wanted);
    assert_eq!((total, unknown), (3, Vec::new()));
    // A limit cuts the rows and says how many there are.
    let (total, _, found) = waits(&w, Some(1), 1000);
    assert_eq!((total, &found[..]), (3, &wanted[..1]));
}

#[test]
fn a_seat_that_waits_for_the_seat_of_a_bead_waits_for_that_bead_as_well() {
    let w = world();
    let seat = sentinel(&w.two);
    waits_on(&w, &w.one, WaitingOn::Seat { seat: seat.clone() }, 10);
    let why = format!("until it posts or {} closes", w.two);
    let wanted = row(
        &w.one,
        &sentinel(&w.one),
        (&seat.to_string(), 10),
        &why,
        &post(&w.one, "answer"),
    );
    assert_eq!(rows(&w), [wanted]);
}

#[test]
fn a_seat_that_asked_and_waits_is_one_row() {
    // It names the decision, or the Slayer: both say the same.
    for names_it in [true, false] {
        let w = world();
        let session = w.sentinel_at_work(&w.one);
        w.call(&session, Verb::Brief { summon: None }).unwrap();
        let ask = Verb::Ask {
            about: w.one.clone(),
            question: "Keep the old API?".to_owned(),
            options: vec!["keep".to_owned(), "break".to_owned()],
            recommendation: None,
        };
        let Ok(Reply::Asked { decision }) = w.call(&session, ask) else {
            panic!("no decision");
        };
        let on = if names_it {
            WaitingOn::Bead {
                bead: decision.clone(),
            }
        } else {
            WaitingOn::Slayer
        };
        let report = Report::Waiting { on };
        (w.call_at(&session, Verb::Report { report }, t(10))).unwrap();

        let wanted = row(
            &w.one,
            &sentinel(&w.one),
            ("slayer", 10),
            "Keep the old API?",
            &format!("maykr show {decision}"),
        );
        assert_eq!(rows(&w), [wanted]);
    }
}

#[test]
fn the_question_of_one_seat_is_not_shown_for_another_that_waits_for_the_slayer() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    w.call(&session, Verb::Brief { summon: None }).unwrap();
    let ask = Verb::Ask {
        about: w.one.clone(),
        question: "Keep the old API?".to_owned(),
        options: vec!["keep".to_owned()],
        recommendation: None,
    };
    w.call(&session, ask).unwrap();
    let on = WaitingOn::Slayer;
    let report = Report::Waiting { on };
    (w.call_at(&session, Verb::Report { report }, t(10))).unwrap();
    w.exit(&sentinel(&w.one));
    waits_on(&w, &w.two, WaitingOn::Slayer, 20);

    let rows = rows(&w).into_iter().map(|row| (row.bead, row.why));
    let asked = (w.one.clone(), "Keep the old API?".to_owned());
    let did_not = (w.two.clone(), "it asked nothing".to_owned());
    assert_eq!(rows.collect::<Vec<_>>(), [asked, did_not]);
}

#[test]
fn who_left_a_note_and_waits_for_the_slayer_shows_the_note() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    w.call(&session, Verb::Brief { summon: None }).unwrap();
    let note = Verb::Notify {
        bead: w.one.clone(),
        kind: maykr_core::InboxKind::Notice,
        text: "The test host is down.".to_owned(),
    };
    w.call(&session, note).unwrap();
    let report = Report::Waiting {
        on: WaitingOn::Slayer,
    };
    (w.call_at(&session, Verb::Report { report }, t(10))).unwrap();

    let wanted = row(
        &w.one,
        &sentinel(&w.one),
        ("slayer", 10),
        "The test host is down.",
        &post(&w.one, "answer"),
    );
    assert_eq!(rows(&w), [wanted]);
}

#[test]
fn the_note_of_one_seat_is_not_shown_for_another_that_waits_for_the_slayer() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    w.call(&session, Verb::Brief { summon: None }).unwrap();
    let note = Verb::Notify {
        bead: w.one.clone(),
        kind: maykr_core::InboxKind::Notice,
        text: "The test host is down.".to_owned(),
    };
    w.call(&session, note).unwrap();
    let report = Report::Waiting {
        on: WaitingOn::Slayer,
    };
    (w.call_at(&session, Verb::Report { report }, t(10))).unwrap();
    w.exit(&sentinel(&w.one));
    waits_on(&w, &w.two, WaitingOn::Slayer, 20);

    let rows = rows(&w).into_iter().map(|row| (row.bead, row.why));
    let left_one = (w.one.clone(), "The test host is down.".to_owned());
    let did_not = (w.two.clone(), "it asked nothing".to_owned());
    assert_eq!(rows.collect::<Vec<_>>(), [left_one, did_not]);
}

#[test]
fn a_seat_that_waits_again_waits_since_it_said_so_last() {
    let w = world();
    let seat = sentinel(&w.one);
    let on = || WaitingOn::Bead {
        bead: w.two.clone(),
    };
    waits_on(&w, &w.one, on(), 10);
    // A post wakes it. It reads it, and waits for the same again.
    let post = Verb::Post {
        to: seat.clone(),
        about: Some(w.one.clone()),
        text: "Any news?".to_owned(),
    };
    let Ok(Reply::Posted { mail }) = w.call_at(&w.slayer(), post, t(20)) else {
        panic!("no post");
    };
    w.beat(t(20));
    let session = w.session(&seat);
    (w.call_at(&session, Verb::Brief { summon: None }, t(21))).unwrap();
    (w.call_at(&session, Verb::Ack { mail }, t(22))).unwrap();
    let report = Report::Waiting { on: on() };
    (w.call_at(&session, Verb::Report { report }, t(50))).unwrap();
    w.exit(&seat);
    w.beat(t(50));

    let show = format!("maykr show {}", w.two);
    let wanted = row(&w.one, &seat, (w.two.as_str(), 50), "Add the check", &show);
    assert_eq!(rows(&w), [wanted]);
}

#[test]
fn a_wait_that_is_over_and_woke_nobody_says_what_is_missing() {
    // There is no go for the owner to go on with.
    let w = world();
    waits_on(
        &w,
        &w.one,
        WaitingOn::Bead {
            bead: w.two.clone(),
        },
        10,
    );
    w.steer(&w.slayer(), Action::ClearGo, &w.mission);
    w.store().close(&Actor::Slayer, &w.two, t(20)).unwrap();
    w.beat(t(20));
    w.beat(t(21));
    let explain = format!("maykr steering explain {}", w.one);
    let why = format!("{} is closed, and no go is in effect", w.two);
    let missing = row(&w.one, &sentinel(&w.one), ("slayer", 10), &why, &explain);
    assert_eq!(rows(&w), [missing]);

    // Its question was dismissed: that wakes nobody.
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    w.call(&session, Verb::Brief { summon: None }).unwrap();
    let ask = Verb::Ask {
        about: w.one.clone(),
        question: "Keep the old API?".to_owned(),
        options: vec!["keep".to_owned()],
        recommendation: None,
    };
    let Ok(Reply::Asked { decision }) = w.call(&session, ask) else {
        panic!("no decision");
    };
    let on = WaitingOn::Bead {
        bead: decision.clone(),
    };
    let report = Report::Waiting { on };
    (w.call_at(&session, Verb::Report { report }, t(10))).unwrap();
    let dismiss = Verb::Dismiss {
        bead: decision.clone(),
    };
    w.call(&w.slayer(), dismiss).unwrap();
    w.beat(t(20));
    let wanted = row(
        &w.one,
        &sentinel(&w.one),
        (decision.as_str(), 10),
        &format!("{decision} is closed, and that woke nobody"),
        &post(&w.one, "what it shall do"),
    );
    assert_eq!(rows(&w), [wanted]);
}

#[test]
fn a_seat_that_is_being_woken_waits_no_longer() {
    let w = world();
    waits_on(
        &w,
        &w.one,
        WaitingOn::Bead {
            bead: w.two.clone(),
        },
        10,
    );
    w.store().close(&Actor::Slayer, &w.two, t(20)).unwrap();
    w.beat(t(20));
    w.beat(t(21));
    assert!(w.running(&sentinel(&w.one)).is_some());
    assert_eq!(rows(&w), []);
}

#[test]
fn a_summon_that_is_not_carried_out_says_why() {
    let assigned = |w: &World, bead: &BeadId| {
        let assign = Verb::Assign {
            bead: bead.clone(),
            seat: sentinel(bead),
        };
        w.call_at(&w.slayer(), assign, t(5)).unwrap();
        w.beat(t(5));
    };
    let the_row = |w: &World, (on, since): (&str, u64), why: &str, next: &str| {
        let next = format!("{next} {}", w.one);
        let wanted = row(&w.one, &sentinel(&w.one), (on, since), why, &next);
        assert_eq!(rows(w), [wanted]);
    };

    // A hold.
    let w = world();
    w.steer(&w.slayer(), Action::Hold, &w.mission);
    assigned(&w, &w.one);
    let why = format!("a hold on {}", w.mission);
    the_row(&w, ("slayer", 5), &why, "maykr steering explain");

    // The Arena of its seat.
    let w = world();
    w.projects.mux().make_unreachable(&triton());
    assigned(&w, &w.one);
    let arena = triton();
    let why = format!("the Arena {arena} could not be asked");
    the_row(&w, (arena.as_str(), 5), &why, "maykr show");

    // It is there and does not say what runs there. The reason is all a
    // person has to put it right.
    let w = world();
    let stray = "the terminal labelled \"notes\" is none of this mux: close it";
    w.projects.mux().refuses_lists(&triton(), Some(stray));
    assigned(&w, &w.one);
    let why = format!("it lists no Sessions: {stray}");
    the_row(&w, (arena.as_str(), 5), &why, "maykr show");
    // What is said of the sessions there is old here, too.
    assert_eq!(waits(&w, None, 1000).1, [triton()]);

    // The cap: before its first Session, and after one that was lost.
    let w = world();
    w.projects.configure(&w.project, |config| config.cap = 0);
    assigned(&w, &w.one);
    let full = "at most 0 Sessions run at once";
    the_row(&w, ("a place", 5), full, "maykr show");
    let w = world();
    assigned(&w, &w.one);
    w.projects.configure(&w.project, |config| config.cap = 0);
    w.exit(&sentinel(&w.one));
    w.beat(t(10));
    the_row(&w, ("a place", 5), full, "maykr show");
    w.projects.configure(&w.project, |config| config.cap = 1);
    w.beat(t(11));
    assert_eq!(rows(&w), [], "it has its place");

    // It was started and stands still.
    let w = world();
    assigned(&w, &w.one);
    assert_eq!(rows(&w), [], "it has its time");
    w.beat(t(66));
    let why = "a Session runs for it and did not fetch the brief";
    the_row(&w, ("slayer", 66), why, "maykr show");

    // It was started as often as allowed.
    let w = world();
    assigned(&w, &w.one);
    for second in 10..14 {
        w.exit(&sentinel(&w.one));
        w.beat(t(second));
    }
    let why = "a Session was started 3 times and none fetched the brief";
    let post = post(&w.one, "what it shall do");
    let spent = row(&w.one, &sentinel(&w.one), ("slayer", 12), why, &post);
    assert_eq!(rows(&w), [spent]);
}

#[test]
fn a_seat_that_is_woken_twice_on_one_bead_is_one_row_since_the_first() {
    let w = world();
    let seat = sentinel(&w.one);
    w.steer(&w.slayer(), Action::Hold, &w.one);
    for (text, at) in [("Look at this.", 10), ("And at that.", 20)] {
        let post = Verb::Post {
            to: seat.clone(),
            about: Some(w.one.clone()),
            text: text.to_owned(),
        };
        w.call_at(&w.slayer(), post, t(at)).unwrap();
        w.beat(t(at));
    }
    let why = format!("a hold on {}", w.one);
    let explain = format!("maykr steering explain {}", w.one);
    let wanted = row(&w.one, &seat, ("slayer", 10), &why, &explain);
    assert_eq!(rows(&w), [wanted]);
}

#[test]
fn a_summon_that_is_pointed_to_the_session_of_its_seat_waits_for_no_place() {
    let w = world();
    let seat = sentinel(&w.one);
    w.projects.configure(&w.project, |config| config.cap = 0);
    for (text, at) in [("Look at this.", 10), ("And at that.", 20)] {
        let post = Verb::Post {
            to: seat.clone(),
            about: Some(w.one.clone()),
            text: text.to_owned(),
        };
        w.call_at(&w.slayer(), post, t(at)).unwrap();
        w.beat(t(at));
    }
    let full = "at most 0 Sessions run at once";
    let show = format!("maykr show {}", w.one);
    let wanted = row(&w.one, &seat, ("a place", 10), full, &show);
    assert_eq!(rows(&w), [wanted]);

    // A place is free: the first starts the Session of the seat, and the
    // second is pointed to it.
    w.projects.configure(&w.project, |config| config.cap = 1);
    w.beat(t(21));
    w.beat(t(22));
    assert!(w.running(&seat).is_some());
    assert_eq!(rows(&w), []);
}

#[test]
fn a_summon_that_reaches_a_running_session_has_its_time_too() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    w.call(&session, Verb::Brief { summon: None }).unwrap();
    let seat = sentinel(&w.one);
    let id = w.running(&seat).unwrap();
    // Somebody writes in its input box: nothing can be typed there.
    let draft = maykr_testkit::mux_contract::Shown::Draft;
    w.projects.mux().show(&triton(), &id, draft);
    let post = Verb::Post {
        to: seat.clone(),
        about: Some(w.one.clone()),
        text: "Look at this.".to_owned(),
    };
    w.call_at(&w.slayer(), post, t(10)).unwrap();
    w.beat(t(10));
    assert_eq!(rows(&w), []);
    w.beat(t(191));
    let why = "the Session of the seat cannot be typed into";
    let show = format!("maykr show {}", w.one);
    assert_eq!(rows(&w), [row(&w.one, &seat, ("slayer", 191), why, &show)]);
}

#[test]
fn a_summon_waits_until_the_session_that_reported_is_gone() {
    let w = world();
    let seat = sentinel(&w.one);
    let session = w.sentinel_at_work(&w.one);
    w.call(&session, Verb::Brief { summon: None }).unwrap();
    w.projects.mux().stops_nothing(&triton(), true);
    let report = Report::Waiting {
        on: WaitingOn::Slayer,
    };
    (w.call_at(&session, Verb::Report { report }, t(10))).unwrap();
    let post = Verb::Post {
        to: seat.clone(),
        about: Some(w.one.clone()),
        text: "Go on.".to_owned(),
    };
    w.call_at(&w.slayer(), post, t(20)).unwrap();
    w.beat(t(20));
    let why = "its Session has reported and is not gone yet";
    let show = format!("maykr show {}", w.one);
    assert_eq!(
        rows(&w),
        [row(&w.one, &seat, ("its Session", 20), why, &show)]
    );
}

#[test]
fn a_head_in_the_gate_and_one_on_its_way_to_land_are_shown() {
    let w = world();
    let head: maykr_core::CommitId = super::parsed(&"a".repeat(40));
    let session = w.sentinel_at_work(&w.one);
    w.call(&session, Verb::Brief { summon: None }).unwrap();
    let report = Report::Done {
        head: Some(head.clone()),
    };
    w.call(&session, Verb::Report { report }).unwrap();
    w.exit(&sentinel(&w.one));
    w.beat(t(10));
    let show = format!("maykr show {}", w.one);
    let why = format!("the head {head}");
    let row_of = |why: &str, on: (&str, u64)| row(&w.one, &sentinel(&w.one), on, why, &show);
    let shown = |on: &str, since: u64| row_of(&why, (on, since));
    assert_eq!(rows(&w), [shown("gate", 10)]);

    // Green, the landing is asked for, and the forge does not answer.
    w.projects.gate(&w.project).finish_all();
    w.beat(t(20));
    w.projects.forge(&w.project).make_unavailable();
    let land = Verb::Land {
        bead: w.one.clone(),
        failed: None,
    };
    w.call_at(&w.slayer(), land, t(30)).unwrap();
    let landing = |rows: &[WaitView]| {
        rows.iter().any(|row| {
            let why = format!("{why}: the forge is not available: the test cut it off");
            let wanted = row_of(&why, ("landing", 30));
            *row == wanted
        })
    };
    assert!(landing(&rows(&w)), "{:?}", rows(&w));

    // Under a hold it is the Slayer it waits for.
    w.steer(&w.slayer(), Action::Hold, &w.one);
    let why = format!("the landing stands still under a hold on {}", w.one);
    let explain = format!("maykr steering explain {}", w.one);
    let held = row(&w.one, &sentinel(&w.one), ("slayer", 30), &why, &explain);
    assert!(rows(&w).contains(&held), "{:?}", rows(&w));
}

#[test]
fn a_head_whose_go_was_taken_back_waits_for_the_slayer() {
    let w = world();
    let head: maykr_core::CommitId = super::parsed(&"a".repeat(40));
    let session = w.sentinel_at_work(&w.one);
    w.call(&session, Verb::Brief { summon: None }).unwrap();
    let report = Report::Done { head: Some(head) };
    w.call(&session, Verb::Report { report }).unwrap();
    w.exit(&sentinel(&w.one));
    w.beat(t(10));

    w.steer(&w.slayer(), Action::ClearGo, &w.mission);

    let why = "the gate stands still without a go";
    let explain = format!("maykr steering explain {}", w.one);
    let wanted = row(&w.one, &sentinel(&w.one), ("slayer", 10), why, &explain);
    assert_eq!(rows(&w), [wanted]);
}

#[test]
fn a_silent_session_waits_for_whoever_was_told_of_it() {
    // The coordinating role, and the Slayer where a person must look.
    let idle = ProgramStatus::Idle;
    let blocked = ProgramStatus::Blocked(BlockedOn::Permission);
    for (status, on, silent_at) in [(idle, "uac@maykr", 250), (blocked, "slayer", 130)] {
        let w = world();
        let two_minutes = Duration::from_secs(120);
        (w.projects).configure(&w.project, |config| config.silent_after = two_minutes);
        let session = w.sentinel_at_work(&w.one);
        w.call(&session, Verb::Brief { summon: None }).unwrap();
        let seat = sentinel(&w.one);
        let id = w.running(&seat).unwrap();
        w.projects.mux().report(&triton(), &id, status);
        for second in (10..silent_at).step_by(60) {
            w.beat(t(second));
            assert_eq!(rows(&w), [], "at {second}");
        }
        w.beat(t(silent_at));

        let stopped = "its Session stopped without a report";
        let (why, next) = if status == idle {
            (stopped.to_owned(), post(&w.one, "what it shall do"))
        } else {
            let why = format!("{stopped}: it waits for a permission");
            (why, format!("maykr show {}", w.one))
        };
        assert_eq!(rows(&w), [row(&w.one, &seat, (on, 10), &why, &next)]);

        // It works again: that was all.
        (w.projects.mux()).report(&triton(), &id, ProgramStatus::Working);
        w.beat(t(silent_at + 60));
        let of_it = rows(&w)
            .into_iter()
            .filter(|row| row.who.as_ref() == Some(&seat));
        assert_eq!(of_it.count(), 0);
    }
}

#[test]
fn a_silent_session_that_reported_or_is_being_woken_waits_no_longer() {
    for reports in [true, false] {
        let w = world();
        let two_minutes = Duration::from_secs(120);
        (w.projects).configure(&w.project, |config| config.silent_after = two_minutes);
        let session = w.sentinel_at_work(&w.one);
        w.call(&session, Verb::Brief { summon: None }).unwrap();
        for second in (10..=250).step_by(60) {
            w.beat(t(second));
        }
        let seat = sentinel(&w.one);
        let of_it = || {
            let rows = rows(&w).into_iter();
            rows.filter(|row| row.who.as_ref() == Some(&seat)).count()
        };
        assert_eq!(of_it(), 1);

        // The next look at it is a minute away.
        let verb = if reports {
            let report = Report::Done { head: None };
            w.call_at(&session, Verb::Report { report }, t(251))
        } else {
            let post = Verb::Post {
                to: seat.clone(),
                about: Some(w.one.clone()),
                text: "Go on.".to_owned(),
            };
            let posted = w.call_at(&w.slayer(), post, t(251));
            w.beat(t(252));
            posted
        };
        verb.unwrap();
        assert_eq!(of_it(), 0, "it reported: {reports}");
    }
}

#[test]
fn an_arena_that_cannot_be_asked_is_named() {
    let w = world();
    w.beat(t(1));
    assert_eq!(waits(&w, None, 2), (0, Vec::new(), Vec::new()));

    w.projects.mux().make_unreachable(&triton());
    // The view itself asks no Arena: it knows what the last beat found.
    assert_eq!(waits(&w, None, 2).1, []);
    w.beat(t(3));
    assert_eq!(waits(&w, None, 4).1, [triton()]);

    w.projects.mux().make_reachable(&triton());
    w.beat(t(5));
    assert_eq!(waits(&w, None, 6).1, []);
}

#[test]
fn looking_changes_nothing() {
    let w = world();
    waits_on(&w, &w.one, WaitingOn::Slayer, 10);
    let ledger = w.projects.ledger(&w.project);
    let before = (w.last_change(), ledger.load().unwrap(), ledger.saved());
    for _ in 0..3 {
        assert_eq!(rows(&w).len(), 1);
    }
    let after = (w.last_change(), ledger.load().unwrap(), ledger.saved());
    assert_eq!(after, before);
}

#[test]
fn a_sentinel_sees_the_same_view_as_the_slayer() {
    let w = world();
    waits_on(
        &w,
        &w.one,
        WaitingOn::Bead {
            bead: w.two.clone(),
        },
        10,
    );
    let other = w.sentinel_at_work(&w.two);
    let seen = w.call_at(&other, Verb::Waits { limit: None }, t(20));
    let same = w.call_at(&w.slayer(), Verb::Waits { limit: None }, t(20));
    assert_eq!(seen, same);
    assert!(matches!(seen, Ok(Reply::Waits { total: 1, .. })));
}

/// The Slayer agreed to a bead as it reads now, at a time.
fn agrees(w: &World, bead: &BeadId, at: u64) {
    let held = w.store().show(bead).unwrap();
    let mark = agreed::fingerprint(&held.title, &held.description, &held.acceptance);
    let update = BeadUpdate::new().set_metadata(agreed::MARK, mark);
    (w.store().update(&Actor::Slayer, bead, update, t(at))).unwrap();
}

fn assigns(w: &World, bead: &BeadId, at: u64) {
    let seat = sentinel(bead);
    (w.store().assign(&Actor::Slayer, bead, &seat, t(at))).unwrap();
}

/// A task outside the Mission, which has a go: this one has none.
fn alone(w: &World, title: &str) -> BeadId {
    let new = NewBead::new(BeadKind::Task, title);
    w.store().create(&Actor::Slayer, new, T0).unwrap()
}

#[test]
fn a_bead_that_lacks_nothing_but_the_go_waits_for_the_slayer() {
    let w = world();
    let bead = alone(&w, "Add the docs");
    assigns(&w, &bead, 10);
    assert_eq!(rows(&w), [], "it was not agreed to");
    agrees(&w, &bead, 20);
    let why = "agreed to as it reads now, and it has no go";
    let go = format!("maykr go {bead}");
    let wanted = row(&bead, &sentinel(&bead), ("slayer", 20), why, &go);
    assert_eq!(rows(&w), [wanted]);

    // Each thing that stands in its way is another wait, or none.
    let update = BeadUpdate::new().description("More.");
    (w.store().update(&Actor::Slayer, &bead, update, t(30))).unwrap();
    assert_eq!(rows(&w), [], "it reads different now");
    agrees(&w, &bead, 40);
    assert_eq!(rows(&w).len(), 1);
    (w.store()
        .add_dependency(&Actor::Slayer, &bead, &w.one, t(50)))
    .unwrap();
    assert_eq!(rows(&w), [], "it waits for another bead");
    w.store().close(&Actor::Slayer, &w.one, t(60)).unwrap();
    assert_eq!(rows(&w).len(), 1);
    let question = NewBead::new(BeadKind::Decision, "Which docs?").parent(bead.clone());
    let question = w.store().create(&Actor::Slayer, question, t(61)).unwrap();
    assert_eq!(rows(&w), [], "a question about it is open");
    w.store().close(&Actor::Slayer, &question, t(62)).unwrap();
    w.steer(&w.slayer(), Action::Hold, &bead);
    assert_eq!(rows(&w), [], "it was stopped");
    w.steer(&w.slayer(), Action::ClearHold, &bead);
    assert_eq!(rows(&w).len(), 1);
    w.steer(&w.slayer(), Action::Go, &bead);
    assert_eq!(rows(&w), [], "it has its go");
}

#[test]
fn a_bead_nobody_was_given_or_that_is_closed_waits_for_no_go() {
    let w = world();
    let bead = alone(&w, "Add the docs");
    agrees(&w, &bead, 10);
    assert_eq!(rows(&w), [], "nobody is to do it");
    assigns(&w, &bead, 20);
    assert_eq!(rows(&w).len(), 1);
    w.store().close(&Actor::Slayer, &bead, t(30)).unwrap();
    assert_eq!(rows(&w), []);
}

#[test]
fn one_go_for_a_mission_is_one_row_and_needs_every_open_task_agreed_to() {
    let w = world();
    w.steer(&w.slayer(), Action::ClearGo, &w.mission);
    let seat = uac();
    (w.store().assign(&Actor::Slayer, &w.mission, &seat, t(10))).unwrap();
    assigns(&w, &w.one, 10);
    agrees(&w, &w.mission, 20);
    agrees(&w, &w.one, 30);
    // The Mission lacks a mark below. The task has all of its own.
    let beads = |w: &World| -> Vec<BeadId> { rows(w).into_iter().map(|row| row.bead).collect() };
    assert_eq!(beads(&w), std::slice::from_ref(&w.one));
    agrees(&w, &w.two, 40);
    assert_eq!(beads(&w), std::slice::from_ref(&w.mission));
}

/// The head of `one` was reported, and the gate judged it green at second 20.
fn green(w: &World) -> maykr_core::CommitId {
    let head: maykr_core::CommitId = super::parsed(&"a".repeat(40));
    let session = w.sentinel_at_work(&w.one);
    w.call(&session, Verb::Brief { summon: None }).unwrap();
    let report = Report::Done {
        head: Some(head.clone()),
    };
    w.call(&session, Verb::Report { report }).unwrap();
    w.exit(&sentinel(&w.one));
    w.beat(t(10));
    w.projects.gate(&w.project).finish_all();
    w.beat(t(20));
    head
}

#[test]
fn a_green_head_that_is_not_landed_waits_for_the_coordinating_role() {
    let w = world();
    let head = green(&w);
    let why = format!("the head {head} is green, and nobody landed it yet");
    let land = format!("maykr land {}", w.one);
    let wanted = row(&w.one, &sentinel(&w.one), ("uac@maykr", 20), &why, &land);
    assert_eq!(rows(&w), [wanted]);

    // Without a go or under a hold the landing is refused: that is the Slayer's.
    w.steer(&w.slayer(), Action::Hold, &w.one);
    let why = format!("the landing stands still under a hold on {}", w.one);
    let explain = format!("maykr steering explain {}", w.one);
    let held = row(&w.one, &sentinel(&w.one), ("slayer", 20), &why, &explain);
    assert_eq!(rows(&w), [held]);
    w.steer(&w.slayer(), Action::ClearHold, &w.one);

    // Asked for, it is one row still, and says who has to act.
    let land = Verb::Land {
        bead: w.one.clone(),
        failed: None,
    };
    w.call_at(&w.slayer(), land, t(30)).unwrap();
    let of_it = rows(&w);
    let [asked] = &of_it[..] else {
        panic!("{of_it:?}");
    };
    assert_eq!(asked.on, "uac@maykr");
    assert_eq!(asked.next, format!("maykr land {}", w.one));
}

#[test]
fn a_head_that_landed_or_was_judged_anew_waits_for_nobody() {
    let w = world();
    green(&w);
    w.store().close(&Actor::Slayer, &w.one, t(30)).unwrap();
    assert_eq!(rows(&w), [], "it is done");

    let w = world();
    let head = green(&w);
    let fact = maykr_core::Fact::LandingResult {
        result: maykr_core::LandingResult::Landed { commit: head },
    };
    (w.store().record_fact(&Actor::Daemon, &w.one, fact, t(30))).unwrap();
    assert_eq!(rows(&w), [], "it landed");
}

/// The coordinating role owns no bead, so none says what it waits for. What it reported does.
#[test]
fn a_seat_without_a_bead_that_reported_what_it_waits_for_is_named() {
    let w = world();
    let wakes = |text: &str, at: u64| {
        let post = Verb::Post {
            to: uac(),
            about: Some(w.mission.clone()),
            text: text.to_owned(),
        };
        let Ok(Reply::Posted { mail }) = w.call_at(&w.slayer(), post, t(at)) else {
            panic!("no post");
        };
        w.beat(t(at));
        let session = w.session(&uac());
        (w.call_at(&session, Verb::Brief { summon: None }, t(at))).unwrap();
        (w.call_at(&session, Verb::Ack { mail }, t(at))).unwrap();
        session
    };
    let session = wakes("Look at the check.", 10);
    let report = Report::Waiting {
        on: WaitingOn::Bead {
            bead: w.two.clone(),
        },
    };
    (w.call_at(&session, Verb::Report { report }, t(20))).unwrap();
    w.exit(&uac());
    w.beat(t(21));
    let show = format!("maykr show {}", w.two);
    let of_uac = || {
        let rows = rows(&w).into_iter();
        let mut rows: Vec<_> = rows.filter(|row| row.who == Some(uac())).collect();
        assert!(rows.len() < 2, "{rows:?}");
        rows.pop()
    };
    let said = of_uac().expect("a row");
    let wanted = row(
        &said.bead,
        &uac(),
        (w.two.as_str(), 20),
        "Add the check",
        &show,
    );
    assert_eq!(said, wanted);

    // Woken again it waits no longer, and a later report counts.
    let session = wakes("Go on.", 30);
    assert_eq!(of_uac(), None);
    let report = Report::Done { head: None };
    (w.call_at(&session, Verb::Report { report }, t(40))).unwrap();
    w.exit(&uac());
    w.beat(t(41));
    assert_eq!(of_uac(), None);
}

#[test]
fn who_waited_for_a_bead_that_is_closed_waits_for_it_no_longer() {
    let w = world();
    let post = Verb::Post {
        to: uac(),
        about: Some(w.mission.clone()),
        text: "Look at the check.".to_owned(),
    };
    w.call_at(&w.slayer(), post, t(10)).unwrap();
    w.beat(t(10));
    let session = w.session(&uac());
    (w.call_at(&session, Verb::Brief { summon: None }, t(10))).unwrap();
    let report = Report::Waiting {
        on: WaitingOn::Bead {
            bead: w.two.clone(),
        },
    };
    (w.call_at(&session, Verb::Report { report }, t(20))).unwrap();
    w.exit(&uac());
    w.store().close(&Actor::Slayer, &w.two, t(30)).unwrap();
    let on_it = |row: &WaitView| row.on == w.two.as_str();
    assert!(!rows(&w).iter().any(on_it), "{:?}", rows(&w));
}
