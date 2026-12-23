//! The in-memory mux passes the contract of the Mux facade, and gives a test
//! the handles a real mux has no verbs for.

use vega_core::SummonId;
use vega_core::{ArenaName, BeadId, Ending, LaunchSpec, Mux, MuxError, SessionState, Started};
use vega_testkit::{Crash, FakeMux, FakeMuxBench};

vega_testkit::mux_contract!(|| Box::new(FakeMuxBench::new()));

/// A contract that is told not to run makes no bench and runs no case.
mod not_run {
    use vega_testkit::mux_contract::MuxBench;

    fn no_bench() -> Box<dyn MuxBench> {
        panic!("a case that was not to run made its bench")
    }

    vega_testkit::mux_contract!(no_bench, unless || Some("this test says so"));
}

fn arena(name: &str) -> ArenaName {
    name.parse().expect("an arena name")
}

fn summon(text: &str) -> SummonId {
    text.parse().expect("a summon id")
}

fn spec(id: &SummonId) -> LaunchSpec {
    let bead: BeadId = "vega-12".parse().expect("a bead id");
    LaunchSpec::for_summon(id, &bead)
}

fn id() -> SummonId {
    summon("42:r4-assign:sentinel@vega/vega-12")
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
    let full = vega_testkit::mux_contract::full_spec(&id, "vega-12");
    assert_eq!(mux.launched(&triton, &id), None);

    mux.start(&triton, &id, &full).unwrap();

    assert_eq!(mux.launched(&triton, &id), Some(full.clone()));
    assert_eq!(mux.list(&triton).unwrap()[0].spec, full.who());
    let token = full.run.token.as_ref().map(|token| token.expose());
    assert_eq!(token, Some(vega_testkit::mux_contract::TOKEN));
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
fn a_forgotten_session_is_certainly_absent() {
    let (mux, triton, id) = running();
    mux.forget(&triton, &id);
    assert_eq!(mux.state(&triton, &id), SessionState::Absent);
    assert_eq!(mux.list(&triton).unwrap(), []);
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
    mux.stop(&triton, &summon("43:r3:uac@vega")).unwrap();
    assert!(mux.send(&triton, &summon("43:r3:uac@vega"), "x").is_err());
    assert_eq!(crash.effects(), 1);

    mux.send(&triton, &id, "x").unwrap();
    mux.stop(&triton, &id).unwrap();
    assert_eq!(crash.effects(), 3);
}
