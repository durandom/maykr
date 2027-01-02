//! A look at the sessions: which there are, what the program of each says
//! and what its terminal shows. What cannot be told is unknown and says so,
//! and nothing is changed by looking.

use std::rc::Rc;
use std::time::Duration;

use maykr_api::{
    ArenaRow, Credentials, ErrorCode, Reply, Request, ScreenView, SessionRow, Tokens, ToldView,
    Verb, WhichSession,
};
use maykr_core::{
    ArenaName, Attached, BlockedOn, Dialog, DialogKind, InputBox, LaunchSpec, Mux, ProgramStatus,
    ProjectKey, SeatAddress, Session, SessionState, SessionView, SummonId, Told,
};
use maykr_engine::{Config, Pace};
use maykr_testkit::Look;
use maykr_testkit::mux_contract::Shown;

use crate::{World, ganymede, parsed, sentinel, t, triton, uac, world};

/// Starts a session under a summon, as the daemon does.
fn started(w: &World, arena: &ArenaName, id: &str) -> SummonId {
    let id: SummonId = parsed(id);
    let bead = id.seat().bead.clone();
    let spec = LaunchSpec::for_summon(&id, &bead.unwrap_or_else(|| w.mission.clone()));
    let mut mux = w.projects.mux();
    mux.start(arena, &id, &spec).expect("it starts");
    id
}

/// The summon of a session of the Sentinel of the task `one`, `two` or
/// any other.
fn of_sentinel(seq: u64, bead: &str) -> String {
    format!("{seq}:r4-assign:sentinel@maykr/{bead}")
}

type Seen = (Vec<ArenaRow>, Vec<SessionRow>);

fn list(w: &World, who: &Credentials) -> Seen {
    listed(w.call(who, Verb::Sessions {}).expect("the sessions"))
}

fn listed(reply: Reply) -> Seen {
    match reply {
        Reply::Sessions {
            arenas,
            sessions,
            problems,
        } => {
            assert_eq!(problems, []);
            (arenas, sessions)
        }
        other => panic!("no sessions: {other:?}"),
    }
}

fn show(w: &World, who: &Credentials, which: &WhichSession) -> (SessionRow, ScreenView) {
    let session = which.clone();
    match w.call(who, Verb::SessionShow { session }) {
        Ok(Reply::SessionShown { session, screen }) => (*session, screen),
        other => panic!("no session: {other:?}"),
    }
}

fn seat(seat: &SeatAddress) -> WhichSession {
    WhichSession::Seat(seat.clone())
}

fn ids(sessions: &[SessionRow]) -> Vec<&SummonId> {
    sessions.iter().map(|row| &row.summon).collect()
}

/// What a row says of a thing, who says it, and for how many seconds.
fn told(view: &ToldView) -> (&str, &str, Option<u64>) {
    let seconds = view.age_ms.map(|age| age / 1000);
    (&view.what, &view.source, seconds)
}

#[test]
fn every_session_is_listed_with_what_its_program_says_and_who_says_it() {
    let w = world();
    let mux = w.projects.mux();
    let near = started(&w, &ganymede(), "3:r3-post:uac@maykr");
    let far = started(&w, &triton(), &of_sentinel(4, w.one.as_str()));
    mux.report(&ganymede(), &near, ProgramStatus::Working);
    mux.age(&ganymede(), &near, Duration::from_secs(12));
    mux.attach(&ganymede(), &near, Attached::Yes);
    mux.show(&triton(), &far, Shown::Draft);

    let (arenas, sessions) = list(&w, &w.slayer());

    let row = |arena, running| ArenaRow {
        arena,
        running: Some(running),
        ended: Some(0),
        problem: None,
    };
    assert_eq!(arenas, [row(ganymede(), 1), row(triton(), 1)]);
    let [first, second] = &sessions[..] else {
        panic!("two sessions run: {sessions:?}");
    };
    assert_eq!((&first.summon, &first.seat), (&near, &uac()));
    assert_eq!((&first.bead, &first.arena), (&w.mission, &ganymede()));
    assert_eq!((first.state.as_str(), first.waits), ("running", false));
    assert_eq!(told(&first.status), ("working", "tool", Some(12)));
    assert_eq!(told(&first.dialog), ("none", "tool", Some(0)));
    assert_eq!(told(&first.input), ("empty", "tool", Some(0)));
    assert_eq!(told(&first.attached), ("yes", "tool", Some(0)));
    assert_eq!((&second.summon, &second.seat), (&far, &sentinel(&w.one)));
    assert_eq!((&second.bead, &second.arena), (&w.one, &triton()));
    assert_eq!(told(&second.status), ("idle", "tool", Some(0)));
    assert_eq!(told(&second.input), ("draft", "tool", Some(0)));
    assert_eq!(told(&second.attached), ("no", "tool", Some(0)));
    assert!(sessions.iter().all(|row| row.problem.is_none()));
}

#[test]
fn what_waits_for_somebody_comes_first_and_the_longest_before_the_others() {
    let w = world();
    let mux = w.projects.mux();
    let say = |seq, status, seconds| {
        let id = started(&w, &triton(), &of_sentinel(seq, &format!("task-{seq}")));
        mux.report(&triton(), &id, status);
        mux.age(&triton(), &id, Duration::from_secs(seconds));
        id
    };
    let works = say(1, ProgramStatus::Working, 900);
    let rests = say(2, ProgramStatus::Idle, 30);
    let asks = say(3, ProgramStatus::Blocked(BlockedOn::Permission), 60);
    let fails = say(4, ProgramStatus::Error, 5);
    let asks_long = say(5, ProgramStatus::Blocked(BlockedOn::Question), 300);
    // Nothing is reported yet, and a dialog covers the screen.
    let starts = say(6, ProgramStatus::Unknown, 0);
    mux.show(&triton(), &starts, Shown::Dialog(DialogKind::Trust));
    // What has ended comes last, the newest first.
    let first_ended = say(7, ProgramStatus::Blocked(BlockedOn::Unsaid), 9000);
    let last_ended = say(8, ProgramStatus::Idle, 1);
    for id in [&first_ended, &last_ended] {
        mux.end(&triton(), id);
    }

    let (_, sessions) = list(&w, &w.slayer());

    let wanted = [
        &asks_long,
        &asks,
        &fails,
        &starts,
        &works,
        &rests,
        &last_ended,
        &first_ended,
    ];
    assert_eq!(ids(&sessions), wanted);
    let waits: Vec<bool> = sessions.iter().map(|row| row.waits).collect();
    let (t, f) = (true, false);
    assert_eq!(waits, [t, t, t, t, f, f, f, f]);
    let said: Vec<(&str, &str)> = sessions[..4]
        .iter()
        .map(|row| (row.status.what.as_str(), row.dialog.what.as_str()))
        .collect();
    assert_eq!(
        said,
        [
            ("blocked_on_question", "unrecognized"),
            ("blocked_on_permission", "unrecognized"),
            ("error", "none"),
            ("unknown", "trust"),
        ]
    );
}

#[test]
fn a_status_nobody_tells_is_unknown_and_not_idle() {
    let w = world();
    let mux = w.projects.mux();
    let silent = started(&w, &ganymede(), "3:r3-post:uac@maykr");
    mux.report(&ganymede(), &silent, ProgramStatus::Unknown);
    mux.show(&ganymede(), &silent, Shown::Output);
    mux.attach(&ganymede(), &silent, Attached::Unknown);
    // Triton lists its sessions and answers no look at one of them.
    let hidden = started(&w, &triton(), &of_sentinel(4, w.one.as_str()));
    mux.hides_screens(&triton(), true);

    let (_, sessions) = list(&w, &w.slayer());

    let nobody = ("unknown", "nobody", None);
    let row = |id: &SummonId| {
        let row = sessions.iter().find(|row| row.summon == *id);
        row.unwrap_or_else(|| panic!("{id} is listed: {sessions:?}"))
    };
    let silent = row(&silent);
    assert_eq!((silent.state.as_str(), &silent.problem), ("running", &None));
    assert_eq!(told(&silent.status), nobody);
    assert_eq!(told(&silent.input), nobody);
    assert_eq!(told(&silent.attached), nobody);
    let hidden = row(&hidden);
    assert_eq!(hidden.state, "unknown");
    let why = hidden.problem.as_deref();
    assert!(why.is_some_and(|why| why.contains("hides")), "{hidden:?}");
    for view in [&hidden.status, &hidden.dialog, &hidden.input] {
        assert_eq!(told(view), nobody);
    }
    assert!(!hidden.waits, "nothing is known of it");
}

#[test]
fn every_status_and_every_dialog_has_a_word_of_its_own() {
    let w = world();
    let slayer = w.slayer();
    let mux = w.projects.mux();
    let id = started(&w, &ganymede(), "3:r3-post:uac@maykr");
    let row = || list(&w, &slayer).1.remove(0);

    let statuses = [
        (ProgramStatus::Working, "working"),
        (ProgramStatus::Idle, "idle"),
        (ProgramStatus::Done, "done"),
        (ProgramStatus::Error, "error"),
        (
            ProgramStatus::Blocked(BlockedOn::Permission),
            "blocked_on_permission",
        ),
        (
            ProgramStatus::Blocked(BlockedOn::Question),
            "blocked_on_question",
        ),
        (ProgramStatus::Blocked(BlockedOn::Login), "blocked_on_login"),
        (ProgramStatus::Blocked(BlockedOn::Unsaid), "blocked"),
        (ProgramStatus::Unknown, "unknown"),
    ];
    for (status, word) in statuses {
        mux.report(&ganymede(), &id, status);
        assert_eq!(row().status.what, word);
    }
    let dialogs = [
        (DialogKind::Trust, "trust"),
        (DialogKind::HookReview, "hook_review"),
        (DialogKind::Update, "update"),
        (DialogKind::Permission, "permission"),
        (DialogKind::Question, "question"),
        (DialogKind::Unrecognized, "unrecognized"),
    ];
    for (kind, word) in dialogs {
        mux.show(&ganymede(), &id, Shown::Dialog(kind));
        assert_eq!(row().dialog.what, word);
    }
}

#[test]
fn an_ended_session_is_listed_and_not_viewed() {
    let w = world();
    let mut mux = w.projects.mux();
    let ended = started(&w, &triton(), &of_sentinel(4, w.one.as_str()));
    let stopped = started(&w, &triton(), &of_sentinel(5, w.two.as_str()));
    mux.end(&triton(), &ended);
    mux.stop(&triton(), &stopped).unwrap();
    let before = mux.looks().len();

    let (arenas, sessions) = list(&w, &w.slayer());

    // How the one that ended by itself did stands in the list, and the one
    // that was stopped is not there: no more than the two lists were asked
    // for.
    assert_eq!(ids(&sessions), [&ended]);
    let row = &sessions[0];
    assert_eq!((row.state.as_str(), row.exit_code), ("exited", Some(0)));
    assert_eq!((arenas[1].running, arenas[1].ended), (Some(0), Some(1)));
    let looks = [Look::List(ganymede()), Look::List(triton())];
    assert_eq!(mux.looks()[before..], looks);
}

#[test]
fn an_arena_that_is_away_is_a_row_with_its_reason() {
    let w = world();
    let mux = w.projects.mux();
    let near = started(&w, &ganymede(), "3:r3-post:uac@maykr");
    started(&w, &triton(), &of_sentinel(4, w.one.as_str()));
    mux.make_unreachable(&triton());

    let (arenas, sessions) = list(&w, &w.slayer());

    // The Arena that answers is shown all the same.
    assert_eq!(ids(&sessions), [&near]);
    assert_eq!((arenas[0].running, arenas[0].ended), (Some(1), Some(0)));
    let away = &arenas[1];
    assert_eq!(away.arena, triton());
    // How many run there is not known: not none.
    assert_eq!((away.running, away.ended), (None, None));
    let why = away.problem.as_deref();
    assert!(
        why.is_some_and(|why| why.contains("cannot be reached")),
        "{away:?}"
    );
}

#[test]
fn every_arena_a_role_runs_in_is_named_also_one_without_a_session() {
    let w = world();

    let (arenas, sessions) = list(&w, &w.slayer());

    assert_eq!(sessions, []);
    let named: Vec<(ArenaName, Option<u32>)> = arenas
        .into_iter()
        .map(|row| (row.arena, row.running))
        .collect();
    assert_eq!(named, [(ganymede(), Some(0)), (triton(), Some(0))]);
}

/// Adds the Project `other` beside `maykr`: its roles run in the same
/// Arenas.
fn with_other(w: &World) -> Credentials {
    let slayer = w.slayer();
    let project = parsed("other");
    w.call(&slayer, Verb::ProjectAdd { project }).expect("add");
    slayer
}

const OTHERS: &str = "9:r4-assign:sentinel@other/other-1";

#[test]
fn an_arena_two_projects_share_is_asked_once() {
    let w = world();
    let slayer = with_other(&w);
    let mux = w.projects.mux();
    let ours = started(&w, &triton(), &of_sentinel(4, w.one.as_str()));
    let others = started(&w, &triton(), OTHERS);
    let before = mux.looks().len();

    let (_, sessions) = list(&w, &slayer);

    assert_eq!(ids(&sessions), [&others, &ours]);
    let looks = mux.looks()[before..].to_vec();
    assert_eq!(looks[..2], [Look::List(ganymede()), Look::List(triton())]);
    // And each session that runs is looked at once.
    let mut views = looks[2..].to_vec();
    views.sort_by_key(|look| format!("{look:?}"));
    let wanted = [Look::View(triton(), ours), Look::View(triton(), others)];
    assert_eq!(views, wanted);
}

/// What the Slayer is answered by a daemon whose clock is the test's, and
/// what was looked at for it. The clock is told how many looks the request
/// has made so far, each time the daemon asks how late it is.
fn clocked(
    w: &World,
    clock: impl Fn(usize) -> Duration + 'static,
    verb: Verb,
) -> (Reply, Vec<Look>) {
    let (mux, slayer) = (w.projects.mux(), w.slayer());
    let (before, counted) = (mux.looks().len(), mux.clone());
    let mut api = w.api().paced(Pace {
        elapsed: Rc::new(move || clock(counted.looks().len() - before)),
        changes: maykr_api::CHANGES,
        beat: maykr_api::BEAT,
    });
    let answer = api.handle(&Request::new(verb), &slayer, t(1));
    let looks = mux.looks()[before..].to_vec();
    (answer.into_result().expect("an answer"), looks)
}

/// What the Slayer is answered when every look takes so many seconds, and
/// what was looked at for it.
fn slowly(w: &World, seconds: u64, verb: Verb) -> (Reply, Vec<Look>) {
    let clock = move |looks| Duration::from_secs(seconds) * u32::try_from(looks).unwrap();
    clocked(w, clock, verb)
}

/// What the Slayer is answered when a session goes from its Arena while the
/// daemon looks: after so many looks, and before the next. No time passes.
fn gone_after(
    w: &World,
    looks: usize,
    arena: &ArenaName,
    id: &SummonId,
    verb: Verb,
) -> (Reply, Vec<Look>) {
    let (mux, arena, id) = (w.projects.mux(), arena.clone(), id.clone());
    let clock = move |made| {
        if made == looks {
            mux.vanish(&arena, &id);
        }
        Duration::ZERO
    };
    clocked(w, clock, verb)
}

#[test]
fn a_list_that_takes_too_long_begins_no_further_look_and_says_so() {
    let w = world();
    for (seq, bead) in [(4, "task-4"), (5, "task-5"), (6, "task-6")] {
        started(&w, &triton(), &of_sentinel(seq, bead));
    }
    let slow = |seconds: u64| {
        let (reply, looks) = slowly(&w, seconds, Verb::Sessions {});
        (listed(reply), looks)
    };

    // Four seconds each: two lists and one session, and the time is over.
    let ((arenas, sessions), looks) = slow(4);

    assert_eq!(looks.len(), 3);
    assert!(arenas.iter().all(|row| row.problem.is_none()), "{arenas:?}");
    assert_eq!(sessions.len(), 3, "each of them is named");
    let late: Vec<&SessionRow> = sessions
        .iter()
        .filter(|row| row.status.what == "unknown")
        .collect();
    assert_eq!(late.len(), 2);
    for row in late {
        // That it runs is known from the list, and nothing more.
        assert_eq!(row.state, "running");
        assert_eq!(told(&row.status), ("unknown", "nobody", None));
        let why = row.problem.as_deref();
        assert!(why.is_some_and(|why| why.contains("time")), "{row:?}");
    }

    // Ten seconds each: the second Arena is not asked any more, and that
    // is not an Arena without sessions.
    let ((arenas, sessions), looks) = slow(10);

    assert_eq!(looks, [Look::List(ganymede())]);
    assert_eq!(sessions, []);
    assert_eq!((arenas[1].running, arenas[1].ended), (None, None));
    let why = arenas[1].problem.as_deref();
    assert!(why.is_some_and(|why| why.contains("time")), "{arenas:?}");
}

#[test]
fn a_session_that_takes_too_long_is_looked_at_no_further_and_says_so() {
    let w = world();
    let id = started(&w, &ganymede(), "3:r3-post:uac@maykr");
    let slow = |seconds: u64| {
        let session = seat(&uac());
        match slowly(&w, seconds, Verb::SessionShow { session }) {
            (Reply::SessionShown { session, screen }, looks) => (*session, screen, looks),
            other => panic!("no session: {other:?}"),
        }
    };
    // Five seconds each: the list, what it says, and the time is over.
    let (row, screen, looks) = slow(5);

    assert_eq!(looks, [Look::List(ganymede()), Look::View(ganymede(), id)]);
    assert_eq!((row.status.what.as_str(), row.problem), ("idle", None));
    let ScreenView::Unknown { reason } = screen else {
        panic!("it was not read: {screen:?}");
    };
    assert!(reason.contains("time"), "{reason}");

    // Ten seconds each: that it runs is known from the list, and no more.
    let (row, screen, looks) = slow(10);

    assert_eq!(looks, [Look::List(ganymede())]);
    assert_eq!(row.state, "running");
    assert_eq!(told(&row.status), ("unknown", "nobody", None));
    let why = row.problem.as_deref();
    assert!(why.is_some_and(|why| why.contains("time")), "{row:?}");
    assert!(matches!(screen, ScreenView::Unknown { .. }), "{screen:?}");
}

#[test]
fn a_session_sees_its_own_project_and_no_other() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    let own = w.running(&sentinel(&w.one)).expect("it runs");
    let slayer = with_other(&w);
    let others = started(&w, &triton(), OTHERS);

    let (arenas, sessions) = list(&w, &session);

    assert_eq!(ids(&sessions), [&own]);
    // Not even how many the other Project has there.
    assert_eq!((&arenas[1].arena, arenas[1].running), (&triton(), Some(1)));
    let other_project = |verb: Verb, project: Option<&str>| {
        let mut request = Request::new(verb);
        request.project = project.map(parsed);
        let answer = w.api().handle(&request, &session, t(1)).into_result();
        assert_eq!(answer.unwrap_err().code, ErrorCode::OtherProject);
    };
    other_project(Verb::Sessions {}, Some("other"));
    for which in [
        WhichSession::Summon(others.clone()),
        seat(&parsed("sentinel@other/other-1")),
    ] {
        other_project(Verb::SessionShow { session: which }, None);
    }
    // It may look at every session of its own Project.
    let coordinator = started(&w, &ganymede(), "3:r3-post:uac@maykr");
    assert_eq!(show(&w, &session, &seat(&uac())).0.summon, coordinator);

    // The Slayer sees all, and one Project when they name it.
    let (arenas, sessions) = list(&w, &slayer);
    assert_eq!(arenas[1].running, Some(2));
    assert_eq!(sessions.len(), 3);
    let request = Request::new(Verb::Sessions {}).in_project(parsed("other"));
    let only = w.api().handle(&request, &slayer, t(1)).into_result();
    let (arenas, sessions) = listed(only.unwrap());
    assert_eq!(ids(&sessions), [&others]);
    assert_eq!(arenas[1].running, Some(1));
    let theirs = show(&w, &slayer, &WhichSession::Summon(others.clone()));
    assert_eq!(theirs.0.summon, others);
}

/// Every Project is asked where its sessions are: one of them may have an
/// Arena that no other has.
#[test]
fn a_session_in_an_arena_of_one_project_alone_is_in_the_list_of_all() {
    let w = world();
    let slayer = with_other(&w);
    let workshop: ArenaName = parsed("workshop");
    w.projects.configure(&parsed("other"), |config| {
        let role = config.roles.get_mut(&uac().role).expect("the role");
        role.arena = workshop.clone();
    });
    let ours = started(&w, &ganymede(), "3:r3-post:uac@maykr");
    let others = started(&w, &workshop, "9:r3-post:uac@other");

    let (arenas, sessions) = list(&w, &slayer);

    let listed = ids(&sessions);
    assert_eq!(listed.len(), 2, "{listed:?}");
    assert!(listed.contains(&&ours) && listed.contains(&&others));
    assert!(arenas.iter().any(|row| row.arena == workshop));
}

/// Whoever opens windows by this list must not go blind because the files of
/// one Project are wrong.
#[test]
fn one_project_that_cannot_be_read_does_not_hide_the_sessions_of_the_others() {
    let w = world();
    let slayer = with_other(&w);
    let other: ProjectKey = parsed("other");
    // They share an Arena, and the other one has one more of its own.
    let own = |config: &mut Config| {
        let uac = config.roles.get_mut(&uac().role).expect("the role");
        uac.arena = parsed("far-away");
    };
    w.projects.configure(&other, own);
    let ours = started(&w, &triton(), &of_sentinel(4, w.one.as_str()));
    let others = started(&w, &triton(), OTHERS);
    w.projects.make_unavailable(&other);

    let Ok(Reply::Sessions {
        arenas,
        sessions,
        problems,
    }) = w.call(&slayer, Verb::Sessions {})
    else {
        panic!("the sessions of the first are known");
    };

    let [missing] = &problems[..] else {
        panic!("one is missing: {problems:?}");
    };
    assert_eq!(missing.project, other);
    // In the words the Project itself is refused with.
    let about = Request::new(Verb::Sessions {}).in_project(other);
    let refused = w.api().handle(&about, &slayer, t(1)).into_result();
    let refused = refused.expect_err("it was asked for by name");
    assert_eq!(refused.code, ErrorCode::Unavailable);
    assert_eq!(missing.problem, refused.message);
    // The Arenas are those of the Projects that can be read. What runs there
    // is named, whosever it is.
    let asked: Vec<&ArenaName> = arenas.iter().map(|row| &row.arena).collect();
    assert_eq!(asked, [&ganymede(), &triton()]);
    assert_eq!(ids(&sessions), [&others, &ours]);

    // With none left there is nothing to list, and that is said too.
    w.projects.make_unavailable(&w.project);
    let Ok(Reply::Sessions {
        sessions, problems, ..
    }) = w.call(&slayer, Verb::Sessions {})
    else {
        panic!("what is missing is known");
    };
    assert_eq!((sessions.len(), problems.len()), (0, 2));
}

#[test]
fn a_seat_means_its_running_session_and_else_its_newest_ended_one() {
    let w = world();
    let slayer = w.slayer();
    let mut mux = w.projects.mux();
    let of_uac = |seq: u64| started(&w, &ganymede(), &format!("{seq}:r3-post:uac@maykr"));
    let shown = || show(&w, &slayer, &seat(&uac())).0.summon;
    let none = |which: &WhichSession| {
        let session = which.clone();
        w.refused(&slayer, Verb::SessionShow { session })
    };
    assert_eq!(none(&seat(&uac())), ErrorCode::NoSuchSession);

    let runs = of_uac(3);
    let (older, newer) = (of_uac(10), of_uac(20));
    mux.end(&ganymede(), &newer);
    mux.end(&ganymede(), &older);
    assert_eq!(shown(), runs, "the one that runs, though it is the oldest");
    mux.end(&ganymede(), &runs);
    assert_eq!(shown(), newer);
    mux.forget(&ganymede(), &newer).unwrap();
    assert_eq!(shown(), older);

    // By its summon each of them is meant, and one that is gone is none.
    let by_name = WhichSession::Summon(runs.clone());
    assert_eq!(show(&w, &slayer, &by_name).0.summon, runs);
    let gone = WhichSession::Summon(newer);
    assert_eq!(none(&gone), ErrorCode::NoSuchSession);
    // No session is not a seat nobody has, and not an Arena that is away.
    let nobody = seat(&parsed("herald@maykr"));
    assert_eq!(none(&nobody), ErrorCode::NoSeat);
    mux.make_unreachable(&ganymede());
    assert_eq!(none(&seat(&uac())), ErrorCode::Unavailable);
}

#[test]
fn a_screen_comes_without_escape_sequences() {
    let w = world();
    let mut mux = w.projects.mux();
    let id = started(&w, &ganymede(), "3:r3-post:uac@maykr");
    let drawn =
        "\x1b]0;a title\x07\x1b[31mred\x1b[0m\r\nand \x1b]8;;https://forge.example\x1b\\a link";
    mux.send(&ganymede(), &id, drawn).unwrap();
    mux.report(&ganymede(), &id, ProgramStatus::Working);

    let (row, screen) = show(&w, &w.slayer(), &seat(&uac()));

    assert_eq!((row.summon, row.state.as_str()), (id, "running"));
    assert_eq!(row.status.what, "working");
    let text = "red\nand a link\n> ".to_owned();
    assert_eq!(screen, ScreenView::Shown { text });
}

#[test]
fn a_session_that_was_stopped_is_none_any_more_and_that_is_no_failed_read() {
    let w = world();
    let slayer = w.slayer();
    let mut mux = w.projects.mux();
    let id = started(&w, &ganymede(), "3:r3-post:uac@maykr");
    mux.stop(&ganymede(), &id).unwrap();
    let before = mux.looks().len();

    // By its seat or by its summon: the Arena answered, and has none.
    for session in [seat(&uac()), WhichSession::Summon(id)] {
        let refused = w.refused(&slayer, Verb::SessionShow { session });
        assert_eq!(refused, ErrorCode::NoSuchSession);
    }
    // Nothing was asked for beyond the list.
    let looks = [Look::List(ganymede()), Look::List(ganymede())];
    assert_eq!(mux.looks()[before..], looks);

    // A session that runs and whose screen cannot be read is another
    // thing, and says why.
    started(&w, &ganymede(), "4:r3-post:uac@maykr");
    mux.hides_screens(&ganymede(), true);
    let (row, screen) = show(&w, &slayer, &seat(&uac()));
    assert_eq!(row.state, "unknown");
    let ScreenView::Unknown { reason } = screen else {
        panic!("nothing is known of it: {screen:?}");
    };
    assert!(reason.contains("hides"), "{reason}");
}

#[test]
fn a_session_that_ended_by_itself_is_shown_with_its_last_screen() {
    let w = world();
    let mut mux = w.projects.mux();
    let id = started(&w, &ganymede(), "3:r3-post:uac@maykr");
    let last_words = "\x1b[31mThe limit is reached.\x1b[0m";
    mux.send(&ganymede(), &id, last_words).unwrap();
    mux.end(&ganymede(), &id);

    let (row, screen) = show(&w, &w.slayer(), &seat(&uac()));

    assert_eq!((row.state.as_str(), row.exit_code), ("exited", Some(0)));
    let text = "The limit is reached.\n> ".to_owned();
    assert_eq!(screen, ScreenView::Shown { text });
    // What it said while it ran says nothing about it now.
    assert_eq!(told(&row.status), ("unknown", "nobody", None));

    // One that cannot be read is not one that is gone.
    mux.hides_screens(&ganymede(), true);
    let (row, screen) = show(&w, &w.slayer(), &seat(&uac()));
    assert_eq!(row.state, "exited");
    let ScreenView::Unknown { reason } = screen else {
        panic!("it was not read: {screen:?}");
    };
    assert!(reason.contains("hides"), "{reason}");
}

/// The session a daemon with a clock of the test's showed, and its looks.
fn shown(answer: (Reply, Vec<Look>)) -> (SessionRow, ScreenView, Vec<Look>) {
    match answer {
        (Reply::SessionShown { session, screen }, looks) => (*session, screen, looks),
        other => panic!("no session: {other:?}"),
    }
}

#[test]
fn a_session_that_went_since_the_list_was_read_is_absent_and_stands_with_the_ended() {
    let w = world();
    let mux = w.projects.mux();
    let stays = started(&w, &triton(), &of_sentinel(4, "task-4"));
    let goes = started(&w, &triton(), &of_sentinel(5, "task-5"));
    let ended = started(&w, &triton(), &of_sentinel(6, "task-6"));
    mux.end(&triton(), &ended);

    // Both lists are read, and then it is gone.
    let (reply, _) = gone_after(&w, 2, &triton(), &goes, Verb::Sessions {});

    let (_, sessions) = listed(reply);
    assert_eq!(ids(&sessions), [&stays, &ended, &goes]);
    // It does not run, whatever the list said, and no reading failed.
    let gone = &sessions[2];
    assert_eq!((gone.state.as_str(), &gone.problem), ("absent", &None));
    assert_eq!(told(&gone.status), ("unknown", "nobody", None));
    assert!(!gone.waits, "nobody is there to wait");
}

#[test]
fn a_session_that_went_since_the_list_was_read_has_no_screen_to_ask_for() {
    let w = world();
    let id = started(&w, &ganymede(), "3:r3-post:uac@maykr");
    let session = seat(&uac());

    // The list is read, and then it is gone.
    let show = Verb::SessionShow { session };
    let (row, screen, looks) = shown(gone_after(&w, 1, &ganymede(), &id, show));

    assert_eq!((row.state.as_str(), &row.problem), ("absent", &None));
    assert_eq!(screen, ScreenView::Gone {});
    assert_eq!(looks, [Look::List(ganymede()), Look::View(ganymede(), id)]);
}

#[test]
fn a_terminal_that_goes_before_its_screen_is_read_is_gone_and_that_is_no_failed_read() {
    let w = world();
    let id = started(&w, &ganymede(), "3:r3-post:uac@maykr");
    let session = seat(&uac());

    // The list and what the session says are read, and then it is gone.
    let show = Verb::SessionShow { session };
    let (row, screen, looks) = shown(gone_after(&w, 2, &ganymede(), &id, show));

    // It ran when it was looked at, and its screen was asked for.
    assert_eq!((row.state.as_str(), &row.problem), ("running", &None));
    assert_eq!(screen, ScreenView::Gone {});
    let wanted = [
        Look::List(ganymede()),
        Look::View(ganymede(), id.clone()),
        Look::Screen(ganymede(), id),
    ];
    assert_eq!(looks, wanted);
}

#[test]
fn what_was_read_from_the_screen_is_said_to_come_from_the_bridge() {
    let id: SummonId = parsed("3:r3-post:uac@maykr");
    let session = Session {
        id: id.clone(),
        spec: LaunchSpec::for_summon(&id, &parsed("maykr-1")),
        running: true,
        ended: None,
    };
    let mut view = SessionView::unknown(SessionState::Running);
    view.dialog = Told::by_bridge(Dialog::Open(DialogKind::Trust));
    view.input = Told::by_bridge(InputBox::Draft);

    let row = SessionRow::new(ganymede(), session, &view, true);

    // A reading of the screen is as old as the look.
    assert_eq!(told(&row.dialog), ("trust", "bridge", Some(0)));
    assert_eq!(told(&row.input), ("draft", "bridge", Some(0)));
    assert_eq!(told(&row.status), ("unknown", "nobody", None));
}

#[test]
fn looking_changes_nothing() {
    let w = world();
    let session = w.sentinel_at_work(&w.one);
    let slayer = w.slayer();
    let mux = w.projects.mux();
    let own = w.running(&sentinel(&w.one)).expect("it runs");
    let held = || {
        let ledger = w.projects.ledger(&w.project).state();
        let sent = mux.sent(&triton(), &own);
        let tokens = w.tokens.sessions().unwrap();
        (w.changes(), ledger, sent, tokens)
    };
    let done = || (mux.started(), mux.stopped(), mux.running());
    let before = (held(), done());

    for who in [&session, &slayer] {
        list(&w, who);
        show(&w, who, &seat(&sentinel(&w.one)));
        show(&w, who, &WhichSession::Summon(own.clone()));
    }

    assert_eq!((held(), done()), before);
    let session = seat(&uac());
    for verb in [Verb::Sessions {}, Verb::SessionShow { session }] {
        assert!(!verb.writes(), "{verb:?}");
    }
}

#[test]
fn a_session_is_named_by_its_seat_or_by_its_summon() {
    let names = [
        ("uac@maykr", seat(&uac())),
        // The id of a bead may hold a colon, the name of a role cannot.
        ("sentinel@maykr/a:1", seat(&parsed("sentinel@maykr/a:1"))),
        (
            "41:r4-assign:sentinel@maykr/maykr-7",
            WhichSession::Summon(parsed("41:r4-assign:sentinel@maykr/maykr-7")),
        ),
    ];
    for (text, which) in names {
        assert_eq!(text.parse(), Ok(which.clone()), "{text}");
        assert_eq!(which.to_string(), text);
    }
    for nothing in ["", "maykr-7", "41:sentinel@maykr/maykr-7", "x:r4:uac@maykr"] {
        assert!(nothing.parse::<WhichSession>().is_err(), "{nothing:?}");
    }
    let verb = Verb::SessionShow {
        session: seat(&uac()),
    };
    assert_eq!(
        serde_json::to_value(verb).unwrap(),
        serde_json::json!({ "type": "session_show", "session": { "seat": "uac@maykr" } })
    );
}
