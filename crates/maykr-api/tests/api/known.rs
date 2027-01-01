//! Every session is seen, whoever started it, with what the daemon knows of
//! it. What it does not know is unknown and never guessed.

use std::time::Duration;

use maykr_api::{
    ArenaRow, Credentials, ErrorCode, KnownView, Reply, Request, ScreenView, SessionRow,
    TerminalClaim, Verb, WhichSession,
};
use maykr_core::{
    Actor, BeadStore, CommitId, LaunchSpec, Mux, ProgramStatus, ProjectKey, Report, SeatAddress,
    StartedAs, SummonId,
};

use super::{World, ganymede, parsed, sentinel, t, triton, uac, world};

const NAME: &str = "terminal:1";

/// The Slayer sits at a terminal on ganymede and takes the seat of the
/// coordinating role of a Project.
fn take_in(w: &World, project: &ProjectKey, name: &str, program: u32) {
    w.projects.terminals().open(&ganymede(), name, program);
    let terminal = Some(TerminalClaim {
        name: name.to_owned(),
        under: vec![program, 1],
    });
    let request = Request::new(Verb::SeatTake { terminal }).in_project(project.clone());
    let taken = w.api().handle(&request, &w.slayer(), t(1)).into_result();
    taken.expect("the seat is free");
}

fn take(w: &World) {
    take_in(w, &w.project, NAME, 4711);
}

fn list(w: &World, who: &Credentials) -> (Vec<ArenaRow>, Vec<SessionRow>) {
    match w.call_at(who, Verb::Sessions {}, t(9)) {
        Ok(Reply::Sessions {
            arenas, sessions, ..
        }) => (arenas, sessions),
        other => panic!("no sessions: {other:?}"),
    }
}

fn row(w: &World, seat: &SeatAddress) -> SessionRow {
    let rows = list(w, &w.slayer()).1;
    let mut of_seat = rows.into_iter().filter(|row| row.seat == *seat);
    let row = of_seat.next().expect("it is listed");
    assert_eq!(of_seat.next(), None, "it is listed once");
    // What is shown of one session is what the list says of it.
    assert_eq!(show(w, seat).0.known, row.known);
    row
}

fn show(w: &World, seat: &SeatAddress) -> (SessionRow, ScreenView) {
    let session = WhichSession::Seat(seat.clone());
    match w.call_at(&w.slayer(), Verb::SessionShow { session }, t(9)) {
        Ok(Reply::SessionShown { session, screen }) => (*session, screen),
        other => panic!("no session: {other:?}"),
    }
}

// A seat taken by hand.

#[test]
fn a_seat_taken_by_hand_is_listed_and_shown_as_a_session_that_runs() {
    let w = world();
    take(&w);

    let (arenas, sessions) = list(&w, &w.slayer());

    assert_eq!(sessions.len(), 1, "{sessions:?}");
    let listed = &sessions[0];
    assert_eq!((&listed.seat, &listed.arena), (&uac(), &ganymede()));
    assert_eq!(listed.state, "running");
    assert_eq!(listed.problem, None);
    assert_eq!(arenas[0].running, Some(1));
    let (shown, screen) = show(&w, &uac());
    assert_eq!(shown, *listed);
    // The Slayer sits there: what they see is not read out.
    let ScreenView::Unknown { reason } = screen else {
        panic!("their screen is theirs: {screen:?}");
    };
    assert!(reason.contains("sits in that terminal"), "{reason}");
    // And its summon is a name of it as good as its seat.
    let session = WhichSession::Summon(listed.summon.clone());
    assert!(w.call(&w.slayer(), Verb::SessionShow { session }).is_ok());
}

#[test]
fn a_terminal_that_is_gone_is_said_to_be_gone_and_is_no_running_session() {
    let w = world();
    take(&w);
    w.projects.terminals().close(&ganymede(), NAME);

    let (arenas, sessions) = list(&w, &w.slayer());

    assert_eq!(arenas[0].running, Some(0));
    let gone = &sessions[0];
    assert_eq!(gone.state, "absent");
    let why = gone.problem.as_deref();
    assert!(
        why.is_some_and(|why| why.contains("terminal is gone")),
        "{gone:?}"
    );
    let (shown, screen) = show(&w, &uac());
    assert_eq!(
        (shown.state, screen),
        ("absent".to_owned(), ScreenView::Gone {})
    );
}

/// An older session of the seat that ended is still kept in the Arena. It is
/// not what the seat is now.
#[test]
fn an_older_session_that_ended_does_not_hide_that_the_terminal_is_gone() {
    let w = world();
    let old: SummonId = parsed("3:r3-post:uac@maykr");
    let spec = LaunchSpec::for_summon(&old, &w.mission);
    let mut mux = w.projects.mux();
    mux.start(&ganymede(), &old, &spec).unwrap();
    mux.end(&ganymede(), &old);
    take(&w);
    w.projects.terminals().close(&ganymede(), NAME);

    assert_eq!(show(&w, &uac()).0.state, "absent");

    // One that runs in its place goes before the terminal that is gone.
    let new: SummonId = parsed("9:r3-post:uac@maykr");
    let spec = LaunchSpec::for_summon(&new, &w.mission);
    mux.start(&ganymede(), &new, &spec).unwrap();
    assert_eq!(show(&w, &uac()).0.summon, new);
}

#[test]
fn a_terminal_nobody_can_ask_about_hides_no_other_session() {
    let w = world();
    take(&w);
    let pm: SummonId = parsed("3:r4-comment:pm@maykr");
    let spec = LaunchSpec::for_summon(&pm, &w.mission);
    w.projects.mux().start(&ganymede(), &pm, &spec).unwrap();
    w.projects.terminals().make_unreachable(&ganymede());

    let (arenas, sessions) = list(&w, &w.slayer());

    assert_eq!(arenas[0].problem, None);
    let state = |seat: &SeatAddress| {
        let row = sessions.iter().find(|row| row.seat == *seat);
        row.map(|row| (row.state.as_str(), row.problem.is_some()))
    };
    assert_eq!(state(pm.seat()), Some(("running", false)));
    // Taken it is; whether it runs, nobody can say.
    assert_eq!(state(&uac()), Some(("unknown", true)));
}

#[test]
fn an_arena_that_does_not_answer_hides_neither_the_others_nor_a_taken_seat() {
    let w = world();
    take(&w);
    w.sentinel_at_work(&w.one);
    w.projects.mux().make_unreachable(&ganymede());

    let (arenas, sessions) = list(&w, &w.slayer());

    assert!(arenas[0].problem.is_some());
    assert_eq!(arenas[0].running, None, "how many is not known");
    let mut seats: Vec<&SeatAddress> = sessions.iter().map(|row| &row.seat).collect();
    seats.sort();
    assert_eq!(seats, [&sentinel(&w.one), &uac()]);
}

#[test]
fn a_session_in_a_seat_sees_no_session_of_another_project() {
    let w = world();
    let other: ProjectKey = parsed("other");
    let add = Verb::ProjectAdd {
        project: other.clone(),
    };
    let session = w.sentinel_at_work(&w.one);
    w.call(&w.slayer(), add).expect("a second project");
    take_in(&w, &other, NAME, 4711);
    take_in(&w, &w.project, "terminal:2", 4800);

    let sessions = list(&w, &session).1;

    let of: Vec<&ProjectKey> = sessions.iter().map(|row| &row.seat.project).collect();
    assert_eq!(of, [&w.project, &w.project]);
    let theirs = WhichSession::Seat(parsed("uac@other"));
    let show = Verb::SessionShow { session: theirs };
    let refused = w.call(&session, show).expect_err("not theirs to see");
    assert_ne!(refused.code, ErrorCode::NoSuchSession, "{refused:?}");
    // The Slayer sees them all.
    assert_eq!(list(&w, &w.slayer()).1.len(), 3);
}

// What is known of a session, and what is not.

#[test]
fn of_a_session_the_daemon_started_it_says_what_it_knows() {
    let w = world();
    let pm: SeatAddress = parsed("pm@maykr");
    let mut store = w.store();
    let mut claim = |bead, seat| {
        let claimed = store.claim(&Actor::Daemon, bead, seat, t(600), t(0));
        claimed.expect("the bead is free");
    };
    claim(&w.mission, &pm);
    w.catch_up();
    let seat = sentinel(&w.one);
    w.sentinel_at_work(&w.one);
    claim(&w.one, &seat);
    let summon = w.running(&seat).expect("it runs");
    let ledger = w.projects.ledger(&w.project);
    let mut state = ledger.state();
    let started = state.started.get_mut(&summon).expect("how it was started");
    assert_eq!(started.at, t(1));
    *started = StartedAs {
        at: t(1),
        harness: Some("some-agent".to_owned()),
        model: Some("large".to_owned()),
        effort: Some("high".to_owned()),
    };
    let head: CommitId = parsed(&"a".repeat(40));
    state.offered.insert(w.one.clone(), head.clone());
    ledger.set(state);
    let mux = w.projects.mux();
    mux.report(&triton(), &summon, ProgramStatus::Idle);
    mux.age(&triton(), &summon, Duration::from_secs(5));

    let known = row(&w, &seat).known;

    let wanted = KnownView {
        title: Some("Add the workspace".to_owned()),
        parent: Some("pm@maykr".to_owned()),
        since: Some(t(1)),
        harness: Some("some-agent".to_owned()),
        model: Some("large".to_owned()),
        effort: Some("high".to_owned()),
        branch: Some(maykr_testkit::branch_of(&seat)),
        head: Some(head),
        worked_at: Some(t(4)),
        waits_for: known.waits_for.clone(),
        context: None,
    };
    assert_eq!(known, wanted);
    assert!(known.waits_for.is_some());

    // One that works gave its last sign just now.
    mux.report(&triton(), &summon, ProgramStatus::Working);
    assert_eq!(row(&w, &seat).known.worked_at, Some(t(9)));
}

#[test]
fn of_a_seat_taken_by_hand_the_program_and_the_branch_are_unknown() {
    let w = world();
    take(&w);

    let known = row(&w, &uac()).known;

    assert_eq!(known.since, Some(t(1)));
    assert_eq!(known.parent.as_deref(), Some("nobody"));
    assert!(known.title.is_some(), "its bead is the tracker");
    assert_eq!(
        (known.harness, known.model, known.effort),
        (None, None, None)
    );
    assert_eq!(
        (known.branch, known.head, known.context),
        (None, None, None)
    );
}

#[test]
fn of_a_session_nobody_wrote_down_nothing_is_guessed() {
    let w = world();
    // It runs for a bead that is not there, and no ledger knows it.
    let id: SummonId = parsed("4:r4-assign:sentinel@maykr/maykr-999");
    let spec = LaunchSpec::for_summon(&id, &parsed("maykr-999"));
    let mut mux = w.projects.mux();
    mux.start(&triton(), &id, &spec).unwrap();
    mux.report(&triton(), &id, ProgramStatus::Unknown);

    let known = row(&w, id.seat()).known;

    // Its branch follows from its name, and nothing is said to hold it up.
    let wanted = KnownView {
        branch: Some(maykr_testkit::branch_of(id.seat())),
        waits_for: Some(Vec::new()),
        ..KnownView::default()
    };
    assert_eq!(known, wanted);
}

#[test]
fn a_work_store_that_does_not_answer_leaves_unknown_what_it_would_have_said() {
    let w = world();
    w.sentinel_at_work(&w.one);
    let slayer = w.slayer();
    w.store().make_unavailable();

    let sessions = list(&w, &slayer).1;

    assert_eq!(sessions.len(), 1);
    let known = &sessions[0].known;
    assert_eq!((&known.title, &known.parent), (&None, &None));
    assert_eq!(known.waits_for, None, "not known is not nothing");
    assert_eq!(known.since, Some(t(1)), "the ledger still says it");
}

#[test]
fn what_a_session_waits_for_is_said_as_the_waits_say_it() {
    let w = world();
    let seat = sentinel(&w.one);
    let session = w.sentinel_at_work(&w.one);
    assert_eq!(row(&w, &seat).known.waits_for, Some(Vec::new()));
    let summon = w.running(&seat).expect("it runs");
    w.call(
        &session,
        Verb::Brief {
            summon: Some(summon),
        },
    )
    .expect("the brief");
    let report = Report::Waiting {
        on: maykr_core::WaitingOn::Slayer,
    };
    w.call_at(&session, Verb::Report { report }, t(3))
        .expect("report");

    let Ok(Reply::Waits { waits, .. }) = w.call_at(&w.slayer(), Verb::Waits { limit: None }, t(9))
    else {
        panic!("no waits");
    };

    assert_eq!(waits.len(), 1, "{waits:?}");
    assert_eq!(row(&w, &seat).known.waits_for, Some(waits));
}
