//! The in-memory mux passes the contract of the Mux facade, and gives a test
//! the handles a real mux has no verbs for.

use maykr_core::SummonId;
use maykr_core::{ArenaName, BeadId, Ending, LaunchSpec, Mux, MuxError, SessionState, Started};
use maykr_core::{Attached, BlockedOn, Dialog, DialogKind, InputBox, ProgramStatus, Sent, Source};
use maykr_core::{SessionView, Switched};
use maykr_testkit::mux_contract::Shown;
use maykr_testkit::{Crash, FakeMux, FakeMuxBench, Interference};

maykr_testkit::mux_contract!(|| Box::new(FakeMuxBench::new()));

/// A contract that is told not to run makes no bench and runs no case.
mod not_run {
    use maykr_testkit::mux_contract::MuxBench;

    fn no_bench() -> Box<dyn MuxBench> {
        panic!("a case that was not to run made its bench")
    }

    maykr_testkit::mux_contract!(no_bench, unless || Some("this test says so"));
}

fn arena(name: &str) -> ArenaName {
    name.parse().expect("an arena name")
}

fn summon(text: &str) -> SummonId {
    text.parse().expect("a summon id")
}

fn spec(id: &SummonId) -> LaunchSpec {
    let bead: BeadId = "maykr-12".parse().expect("a bead id");
    LaunchSpec::for_summon(id, &bead)
}

fn id() -> SummonId {
    summon("42:r4-assign:sentinel@maykr/maykr-12")
}

/// A mux with one running session on triton.
fn running() -> (FakeMux, ArenaName, SummonId) {
    let mut mux = FakeMux::new();
    let (triton, id) = (arena("triton"), id());
    mux.start(&triton, &id, &spec(&id)).unwrap();
    (mux, triton, id)
}

#[test]
fn a_test_sees_how_a_session_was_run_though_the_list_does_not_say() {
    let mut mux = FakeMux::new();
    let (triton, id) = (arena("triton"), id());
    let full = maykr_testkit::mux_contract::full_spec(&id, "maykr-12");
    assert_eq!(mux.launched(&triton, &id), None);

    mux.start(&triton, &id, &full).unwrap();

    assert_eq!(mux.launched(&triton, &id), Some(full.clone()));
    assert_eq!(mux.list(&triton).unwrap()[0].spec, full.who());
    let token = full.run.token.as_ref().map(|token| token.expose());
    assert_eq!(token, Some(maykr_testkit::mux_contract::TOKEN));
}

#[test]
fn a_test_sees_what_was_sent_to_a_session() {
    let (mut mux, triton, id) = running();
    assert_eq!(mux.sent(&triton, &id), Vec::<String>::new());

    mux.send(&triton, &id, "First.").unwrap();
    mux.send(&triton, &id, "Second.").unwrap();

    assert_eq!(mux.sent(&triton, &id), ["First.", "Second."]);
    // Nothing was sent to a session that is not there.
    assert_eq!(mux.sent(&arena("ganymede"), &id), Vec::<String>::new());
}

#[test]
fn a_refused_send_is_not_among_what_was_sent() {
    let (mut mux, triton, id) = running();
    mux.end(&triton, &id);
    assert!(mux.send(&triton, &id, "Too late.").is_err());
    assert_eq!(mux.sent(&triton, &id), Vec::<String>::new());
}

#[test]
fn a_test_ends_a_session_and_the_mux_reports_it_ended() {
    let (mux, triton, id) = running();
    mux.end(&triton, &id);
    let exited = SessionState::Ended(Ending::Exited { code: Some(0) });
    assert_eq!(mux.state(&triton, &id), exited);
    assert_eq!(mux.running(), []);
}

#[test]
fn a_session_starts_at_rest_with_an_empty_input_box_and_nobody_looking() {
    let (mux, triton, id) = running();

    let view = mux.view(&triton, &id);

    assert_eq!(view.state, SessionState::Running);
    assert_eq!(view.status.what, ProgramStatus::Idle);
    assert_eq!(view.attached.what, Attached::No);
    assert_eq!(view.input.what, InputBox::Empty);
    assert_eq!(view.dialog.what, Dialog::None);
    for source in [view.status.source, view.attached.source, view.input.source] {
        assert_eq!(source, Source::Tool);
    }
}

#[test]
fn a_test_makes_a_human_look_at_a_session_or_the_mux_unable_to_tell() {
    let (mux, triton, id) = running();

    mux.attach(&triton, &id, Attached::Yes);
    let attached = mux.view(&triton, &id).attached;
    assert_eq!(
        (attached.what, attached.source),
        (Attached::Yes, Source::Tool)
    );

    mux.attach(&triton, &id, Attached::Unknown);
    let attached = mux.view(&triton, &id).attached;
    assert_eq!(attached.what, Attached::Unknown);
    assert_eq!((attached.source, attached.age), (Source::Nobody, None));
}

#[test]
fn a_blocked_program_whose_screen_shows_no_known_dialog_has_an_unrecognized_one() {
    let (mux, triton, id) = running();
    mux.show(&triton, &id, Shown::Output);
    assert_eq!(mux.view(&triton, &id).dialog.what, Dialog::None);

    mux.report(&triton, &id, ProgramStatus::Blocked(BlockedOn::Login));

    let unrecognized = Dialog::Open(DialogKind::Unrecognized);
    assert_eq!(mux.view(&triton, &id).dialog.what, unrecognized);
}

#[test]
fn every_typing_changes_the_screen_so_an_old_look_types_nothing() {
    let (mut mux, triton, id) = running();
    let seen = mux.view(&triton, &id).seen.unwrap();

    mux.send(&triton, &id, "First.").unwrap();

    let late = mux.send_if_unchanged(&triton, &id, "Second.", &seen);
    assert_eq!(late, Ok(Sent::Changed));
    let seen = mux.view(&triton, &id).seen.unwrap();
    let fresh = mux.send_if_unchanged(&triton, &id, "Second.", &seen);
    assert_eq!(fresh, Ok(Sent::Typed));
    let again = mux.send_if_unchanged(&triton, &id, "Third.", &seen);
    assert_eq!(again, Ok(Sent::Changed));
    assert_eq!(mux.sent(&triton, &id), ["First.", "Second."]);
    // The screen shows what the program was handed.
    let screen = mux.screen(&triton, &id).unwrap();
    assert!(screen.text.contains("First.\nSecond."), "{screen:?}");
    assert!(!screen.styled);
}

#[test]
fn a_test_puts_something_between_a_look_and_the_next_typing_once() {
    let (mut mux, triton, id) = running();
    let look = |mux: &FakeMux| mux.view(&triton, &id).seen.unwrap();

    // A human begins to type right after the look.
    let seen = look(&mux);
    mux.interfere(&triton, &id, Interference::Shows(Shown::Draft));
    let typed = mux.send_if_unchanged(&triton, &id, "First.", &seen);
    assert_eq!(typed, Ok(Sent::Changed));
    assert_eq!(mux.view(&triton, &id).input.what, InputBox::Draft);
    // Once: the next typing is as any other.
    let seen = look(&mux);
    assert_eq!(
        mux.send_if_unchanged(&triton, &id, "First.", &seen),
        Ok(Sent::Typed)
    );

    // The call is cut off, and the text arrived all the same.
    let seen = look(&mux);
    mux.interfere(&triton, &id, Interference::Garbles);
    let cut_off = mux.send_if_unchanged(&triton, &id, "Second.", &seen);
    assert!(
        matches!(cut_off, Err(MuxError::Failed { .. })),
        "{cut_off:?}"
    );
    mux.interfere(&triton, &id, Interference::Garbles);
    assert!(matches!(
        mux.send(&triton, &id, "Third."),
        Err(MuxError::Failed { .. })
    ));
    assert_eq!(mux.sent(&triton, &id), ["First.", "Second.", "Third."]);

    // The session ends before the typing.
    let seen = look(&mux);
    mux.interfere(&triton, &id, Interference::Ends);
    assert_eq!(
        mux.send_if_unchanged(&triton, &id, "Fourth.", &seen),
        Err(MuxError::NotRunning { id: id.clone() })
    );
    assert_eq!(mux.sent(&triton, &id).len(), 3);
}

#[test]
fn a_session_that_vanished_is_certainly_absent() {
    let (mux, triton, id) = running();
    mux.vanish(&triton, &id);
    assert_eq!(mux.state(&triton, &id), SessionState::Absent);
    assert_eq!(mux.list(&triton).unwrap(), []);
}

/// As the real mux shows it: a terminal a person closed in an app is kept
/// for undoing the close, with its program at work, and nothing names it.
#[test]
fn a_session_closed_in_an_app_runs_on_where_no_request_finds_it() {
    let (mut mux, triton, id) = running();
    let here = [(triton.clone(), id.clone())];
    mux.send(&triton, &id, "First.").unwrap();

    mux.close_in_app(&triton, &id);

    assert_eq!(mux.state(&triton, &id), SessionState::Absent);
    assert_eq!(mux.list(&triton).unwrap(), []);
    assert_eq!(mux.view(&triton, &id).state, SessionState::Absent);
    let sent = mux.send(&triton, &id, "Second.");
    assert_eq!(sent, Err(MuxError::NotRunning { id: id.clone() }));
    // A stop finds nothing to stop, and says that it is done.
    mux.stop(&triton, &id).unwrap();
    assert_eq!((mux.stopped(), mux.told_to_stop()), (vec![], here.to_vec()));
    assert_eq!(mux.running(), here, "what is true is another thing");

    // The close is undone: it is there as it was.
    mux.undo_close(&triton, &id);
    assert_eq!(mux.state(&triton, &id), SessionState::Running);
    assert_eq!(mux.sent(&triton, &id), ["First."]);
    // Closed again, and nobody undid it in time: its program is over.
    mux.close_in_app(&triton, &id);
    mux.vanish(&triton, &id);
    assert_eq!(mux.running(), []);
    mux.undo_close(&triton, &id);
    assert_eq!(mux.running(), [], "nothing comes back");
}

#[test]
fn a_start_under_the_id_of_a_hidden_session_makes_a_second_one() {
    let (mut mux, triton, id) = running();
    mux.close_in_app(&triton, &id);

    assert_eq!(mux.start(&triton, &id, &spec(&id)), Ok(Started::New));

    let twice = [(triton.clone(), id.clone()), (triton.clone(), id.clone())];
    assert_eq!(mux.running(), twice);
    // One of the two is found and stopped.
    mux.stop(&triton, &id).unwrap();
    assert_eq!(mux.running(), twice[..1]);
}

#[test]
fn a_mux_that_refuses_to_list_its_sessions_says_why_and_does_the_rest() {
    let (mut mux, triton, id) = running();
    let why = "the terminal labelled \"notes\" lies in the namespace";
    mux.refuses_lists(&triton, Some(why));

    let refused = MuxError::Failed {
        arena: triton.clone(),
        reason: why.to_owned(),
    };
    assert_eq!(mux.list(&triton), Err(refused));
    assert_eq!(mux.state(&triton, &id), SessionState::Running);
    mux.send(&triton, &id, "First.").unwrap();
    assert_eq!(mux.list(&arena("ganymede")), Ok(Vec::new()));
    // Away is away, whatever it would say.
    mux.make_unreachable(&triton);
    let away = mux.list(&triton);
    assert!(
        matches!(away, Err(MuxError::Unreachable { .. })),
        "{away:?}"
    );
    mux.make_reachable(&triton);
    mux.refuses_lists(&triton, None);
    assert_eq!(mux.list(&triton).unwrap().len(), 1);
}

#[test]
fn an_arena_taken_off_the_network_keeps_its_sessions_and_hides_them() {
    let (mut mux, triton, id) = running();
    mux.make_unreachable(&triton);

    assert!(matches!(
        mux.state(&triton, &id),
        SessionState::Unknown { .. }
    ));
    let gone = |result: Result<(), MuxError>| {
        assert!(matches!(result, Err(MuxError::Unreachable { .. })));
    };
    gone(mux.list(&triton).map(drop));
    gone(mux.start(&triton, &id, &spec(&id)).map(drop));
    gone(mux.send(&triton, &id, "Anyone?"));
    gone(mux.stop(&triton, &id));
    // The session ran all the while: unknown was not "dead".
    assert_eq!(mux.running(), [(triton.clone(), id.clone())]);

    mux.make_reachable(&triton);
    assert_eq!(mux.state(&triton, &id), SessionState::Running);
    assert_eq!(mux.sent(&triton, &id), Vec::<String>::new());
    assert_eq!(mux.started().len(), 1);
}

#[test]
fn only_a_start_that_started_a_session_is_counted() {
    let (mut mux, triton, id) = running();
    assert_eq!(
        mux.start(&triton, &id, &spec(&id)),
        Ok(Started::AlreadyExists)
    );
    assert_eq!(mux.started(), [(triton.clone(), id.clone())]);

    mux.end(&triton, &id);
    assert_eq!(mux.start(&triton, &id, &spec(&id)), Ok(Started::New));
    assert_eq!(mux.started().len(), 2);
}

#[test]
fn a_test_sees_what_was_stopped_though_the_mux_has_it_no_more() {
    let (mut mux, triton, id) = running();
    let other = summon("7:r3-post:uac@maykr");
    mux.start(&triton, &other, &spec(&other)).unwrap();
    mux.end(&triton, &other);

    // Once for each session that ran: not for one that had ended, nor for
    // one that is gone.
    for _ in 0..2 {
        mux.stop(&triton, &id).unwrap();
        mux.stop(&triton, &other).unwrap();
    }

    assert_eq!(mux.state(&triton, &id), SessionState::Absent);
    assert_eq!(mux.stopped(), [(triton.clone(), id.clone())]);
    // Nothing is left of what it was started with or sent.
    assert_eq!(mux.launched(&triton, &id), None);
    assert_eq!(mux.list(&triton).unwrap().len(), 1);
}

#[test]
fn a_test_sees_what_was_to_be_forgotten_whether_there_was_something_or_not() {
    let (mut mux, triton, id) = running();
    let nowhere = summon("7:r3-post:uac@maykr");
    assert_eq!(mux.forgotten(), []);

    // One that runs, one the mux does not have, and an Arena that is away.
    mux.forget(&triton, &id).unwrap();
    mux.forget(&triton, &nowhere).unwrap();
    mux.make_unreachable(&triton);
    assert!(mux.forget(&triton, &id).is_err());

    let asked = |id: &SummonId| (triton.clone(), id.clone());
    assert_eq!(mux.forgotten(), [asked(&id), asked(&nowhere), asked(&id)]);
    mux.make_reachable(&triton);
    assert_eq!(mux.state(&triton, &id), SessionState::Running);
}

#[test]
fn a_mux_that_forgets_nothing_keeps_the_session_and_says_why() {
    let (mux, triton, id) = running();
    mux.end(&triton, &id);
    mux.forgets_nothing(&triton, true);

    let refused = mux.clone().forget(&triton, &id);

    assert!(
        matches!(refused, Err(MuxError::Failed { .. })),
        "{refused:?}"
    );
    assert_ne!(mux.state(&triton, &id), SessionState::Absent);
    mux.forgets_nothing(&triton, false);
    assert_eq!(mux.clone().forget(&triton, &id), Ok(()));
    assert_eq!(mux.state(&triton, &id), SessionState::Absent);
}

#[test]
fn the_fake_keeps_what_it_was_asked_to_show_and_from_where() {
    let (mut mux, triton, id) = running();
    assert_eq!(mux.switched(), []);

    // No app is there until a test says so. What was asked is kept, shown
    // or not, and also where nobody could be asked.
    let no = mux.switch_to(&triton, &id, Some("block-7"));
    assert!(matches!(no, Ok(Switched::No { .. })), "{no:?}");
    mux.shows(&triton, &["laptop", "desk"]);
    let apps = vec!["laptop".to_owned(), "desk".to_owned()];
    let yes = mux.switch_to(&triton, &id, None);
    assert_eq!(yes, Ok(Switched::Yes { apps }));
    mux.make_unreachable(&triton);
    let away = mux.switch_to(&triton, &id, Some("block-8"));
    assert!(
        matches!(away, Err(MuxError::Unreachable { .. })),
        "{away:?}"
    );

    let asked = |from: Option<&str>| (triton.clone(), id.clone(), from.map(str::to_owned));
    let wanted = [asked(Some("block-7")), asked(None), asked(Some("block-8"))];
    assert_eq!(mux.switched(), wanted);
}

#[test]
fn an_app_shows_every_session_that_has_a_terminal_and_no_other() {
    let (mut mux, triton, id) = running();
    let (ended, stopped) = (summon("7:r3-post:uac@maykr"), summon("8:r3-post:pm@maykr"));
    for id in [&ended, &stopped] {
        mux.start(&triton, id, &spec(id)).unwrap();
    }
    mux.end(&triton, &ended);
    mux.stop(&triton, &stopped).unwrap();
    mux.shows(&triton, &["laptop"]);
    let known = |mux: &FakeMux| -> (Vec<SessionView>, usize) {
        let views = [&id, &ended, &stopped].map(|id| mux.view(&triton, id));
        (views.to_vec(), mux.list(&triton).unwrap().len())
    };
    let before = known(&mux);

    for id in [&id, &ended] {
        let apps = vec!["laptop".to_owned()];
        let shown = mux.switch_to(&triton, id, None);
        assert_eq!(shown, Ok(Switched::Yes { apps }), "{id}");
    }
    // That one is shown changes nothing about it.
    assert_eq!(known(&mux), before);

    // The reason says which it is: no such session, or no app.
    let why = |mux: &mut FakeMux, arena: &ArenaName, id: &SummonId| {
        let answer = mux.switch_to(arena, id, None);
        let Ok(Switched::No { why }) = answer else {
            panic!("{id} is not shown in {arena}, got: {answer:?}");
        };
        why
    };
    let ganymede = arena("ganymede");
    assert!(why(&mut mux, &triton, &stopped).contains(&stopped.to_string()));
    mux.shows(&ganymede, &["desk"]);
    assert!(why(&mut mux, &ganymede, &id).contains(&id.to_string()));
    // The apps go again: those of one Arena, not of the other.
    mux.shows(&triton, &[]);
    let nobody = why(&mut mux, &triton, &id);
    assert!(
        nobody.contains("no app") && nobody.contains("triton"),
        "{nobody}"
    );
    mux.start(&ganymede, &id, &spec(&id)).unwrap();
    let there = mux.switch_to(&ganymede, &id, None);
    assert!(matches!(there, Ok(Switched::Yes { .. })), "{there:?}");
}

#[test]
fn the_sessions_outlive_the_handle_that_started_them() {
    let kept = FakeMux::new();
    let mut given = kept.clone();
    let (triton, id) = (arena("triton"), id());
    given.start(&triton, &id, &spec(&id)).unwrap();
    drop(given);

    assert_eq!(kept.state(&triton, &id), SessionState::Running);
}

#[test]
fn a_crash_after_a_start_leaves_the_session_running() {
    let crash = Crash::new();
    let mux = FakeMux::new().crashing(&crash);
    let (triton, id) = (arena("triton"), id());
    crash.after(1);

    let mut doomed = mux.clone();
    let (at, under) = (triton.clone(), id.clone());
    let crashed = Crash::catch(move || {
        doomed.start(&at, &under, &spec(&under)).unwrap();
        // Never reached.
        doomed.stop(&at, &under).unwrap();
    });

    assert!(crashed.is_err());
    assert_eq!(mux.state(&triton, &id), SessionState::Running);
}

#[test]
fn what_changes_nothing_is_no_side_effect() {
    let crash = Crash::new();
    let mut mux = FakeMux::new().crashing(&crash);
    let (triton, id) = (arena("triton"), id());
    mux.start(&triton, &id, &spec(&id)).unwrap();
    assert_eq!(crash.effects(), 1);

    mux.start(&triton, &id, &spec(&id)).unwrap();
    mux.list(&triton).unwrap();
    mux.state(&triton, &id);
    mux.stop(&triton, &summon("43:r3:uac@maykr")).unwrap();
    assert!(mux.send(&triton, &summon("43:r3:uac@maykr"), "x").is_err());
    assert_eq!(crash.effects(), 1);

    mux.view(&triton, &id);
    mux.screen(&triton, &id).unwrap();
    mux.follow(&triton).map(drop).unwrap();
    // Nor does showing one, whether an app is there for it or not.
    mux.switch_to(&triton, &id, None).unwrap();
    mux.shows(&triton, &["laptop"]);
    mux.switch_to(&triton, &id, None).unwrap();
    // A running session is not forgotten, and a late look types nothing.
    mux.forget(&triton, &id).unwrap();
    let seen = mux.view(&triton, &id).seen.unwrap();
    mux.show(&triton, &id, Shown::Draft);
    mux.send_if_unchanged(&triton, &id, "x", &seen).unwrap();
    assert_eq!(crash.effects(), 1);

    mux.send(&triton, &id, "x").unwrap();
    let seen = mux.view(&triton, &id).seen.unwrap();
    mux.send_if_unchanged(&triton, &id, "y", &seen).unwrap();
    mux.stop(&triton, &id).unwrap();
    assert_eq!(crash.effects(), 4);
    // The stop took it away: there is nothing left to stop or to forget.
    mux.stop(&triton, &id).unwrap();
    mux.forget(&triton, &id).unwrap();
    assert_eq!(crash.effects(), 4);

    mux.start(&triton, &id, &spec(&id)).unwrap();
    mux.end(&triton, &id);
    // One that ended by itself is not stopped any more, and forgotten once.
    mux.stop(&triton, &id).unwrap();
    assert_eq!(crash.effects(), 5);
    mux.forget(&triton, &id).unwrap();
    mux.forget(&triton, &id).unwrap();
    assert_eq!(crash.effects(), 6);
}
