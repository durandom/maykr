//! The contract of the Mux facade (`vega_core::Mux`): what every mux must do,
//! the in-memory fake and a real adapter alike.
//!
//! Each case is one behaviour. `mux_contract!` turns every case into a test
//! of its own:
//!
//! ```text
//! vega_testkit::mux_contract!(|| Box::new(MyBench::new()));
//! ```
//!
//! A mux observes things it cannot make happen: a session ends, an Arena is
//! gone. So the cases run on a bench (`MuxBench`) that can. The expression is
//! called once per case and must give a new bench without sessions.

use std::time::{Duration, Instant};

use std::collections::BTreeMap;
use std::path::PathBuf;

use vega_core::{ArenaName, BeadId, Ending, LaunchSpec, Mux, MuxError, Session, SessionState};
use vega_core::{Run, SeatAddress, Secret, Started, SummonId};

/// How long a mux may take to say that an Arena cannot be reached. The
/// daemon asks every Arena on every tick: an answer may be "unknown", it may
/// not be a wait without end.
pub const UNREACHABLE_WITHIN: Duration = Duration::from_secs(10);

/// What the contract needs besides the mux itself.
pub trait MuxBench {
    fn mux(&mut self) -> &mut dyn Mux;

    /// An Arena that can be reached and has no sessions.
    fn arena(&self) -> ArenaName;

    /// Another such Arena.
    fn other_arena(&self) -> ArenaName;

    /// An Arena that cannot be reached.
    fn unreachable_arena(&self) -> ArenaName;

    /// Makes the session end by itself, as when its process exits.
    fn end(&mut self, arena: &ArenaName, id: &SummonId);
}

/// Lists the cases once; see `bead_contract`.
macro_rules! cases {
    ($($name:ident),+ $(,)?) => {
        /// Every case of the contract, by name.
        pub const CASES: &[(&str, fn(&mut dyn MuxBench))] = &[
            $((stringify!($name), $name)),+
        ];

        /// Expands to one test per case of the Mux contract. The argument is
        /// an expression that can be called without arguments and gives a new
        /// bench in a box.
        ///
        /// A second argument, `unless <expression>`, is for an adapter whose
        /// tool is not installed everywhere. The expression is called
        /// without arguments before each case; when it gives a reason, the
        /// case is not run and says so.
        #[macro_export]
        macro_rules! mux_contract {
            ($make:expr) => {
                $crate::mux_contract!($make, unless || None::<String>);
            };
            ($make:expr, unless $skip:expr) => {
                $(
                    #[test]
                    fn $name() {
                        if let Some(reason) = ($skip)() {
                            eprintln!("{} was not run: {reason}", stringify!($name));
                            return;
                        }
                        $crate::mux_contract::run_case(stringify!($name), &mut *($make)());
                    }
                )+
            };
        }
    };
}

cases![
    start_starts_a_session_that_runs,
    start_of_the_same_id_again_does_nothing_and_says_it_exists,
    list_gives_the_sessions_of_the_arena_with_what_they_were_started_with,
    list_says_who_a_session_is_and_nothing_of_how_it_is_run,
    a_session_lives_in_the_arena_it_was_started_in,
    an_id_never_started_is_certainly_absent,
    a_session_that_ended_is_ended_and_still_listed,
    start_after_the_session_ended_starts_a_new_one,
    send_reaches_a_running_session,
    send_to_a_session_that_does_not_run_is_refused,
    stop_ends_a_running_session,
    stop_is_safe_to_repeat,
    an_arena_that_cannot_be_reached_is_unknown_not_absent,
    nothing_is_done_in_an_arena_that_cannot_be_reached,
];

/// Runs one case of the contract on a new bench. Panics when the mux breaks
/// the contract, and when there is no case of that name.
pub fn run_case(name: &str, bench: &mut dyn MuxBench) {
    let Some((_, case)) = CASES.iter().find(|(case, _)| *case == name) else {
        panic!("the Mux contract has no case {name:?}");
    };
    case(bench);
}

// What the cases share.

fn seat(text: &str) -> SeatAddress {
    text.parse().expect("a seat address")
}

fn bead(text: &str) -> BeadId {
    text.parse().expect("a bead id")
}

/// The id of a summon for a seat, from change `seq` and rule `r4-assign`.
fn summon(seq: u64, to: &str) -> SummonId {
    format!("{seq}:r4-assign:{to}")
        .parse()
        .expect("a summon id")
}

const SENTINEL: &str = "sentinel@vega/vega-12";
const UAC: &str = "uac@vega";

fn spec(id: &SummonId, on: &str) -> LaunchSpec {
    LaunchSpec::for_summon(id, &bead(on))
}

/// Starts a session and expects it to be a new one.
fn started(bench: &mut dyn MuxBench, arena: &ArenaName, id: &SummonId) {
    let spec = spec(id, "vega-12");
    assert_eq!(bench.mux().start(arena, id, &spec), Ok(Started::New));
}

/// The sessions of an Arena, in the order of their ids.
fn listed(bench: &mut dyn MuxBench, arena: &ArenaName) -> Vec<Session> {
    let mut sessions = bench.mux().list(arena).expect("list");
    sessions.sort_by(|a, b| a.id.cmp(&b.id));
    sessions
}

fn unreachable(result: Result<impl std::fmt::Debug, MuxError>, arena: &ArenaName) {
    match result {
        Err(MuxError::Unreachable { arena: named, .. }) => assert_eq!(&named, arena),
        other => panic!("{arena} cannot be reached, got: {other:?}"),
    }
}

/// Asks, and holds the mux to the time it has for an Arena that cannot be
/// reached.
fn in_time<T>(ask: impl FnOnce() -> T) -> T {
    let asked = Instant::now();
    let answer = ask();
    let took = asked.elapsed();
    assert!(
        took <= UNREACHABLE_WITHIN,
        "the answer took {took:?}, more than {UNREACHABLE_WITHIN:?}"
    );
    answer
}

/// The session ended by itself; with which exit code is the bench's affair.
fn exited(state: &SessionState) -> bool {
    matches!(state, SessionState::Ended(Ending::Exited { .. }))
}

// start, list, state

fn start_starts_a_session_that_runs(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    let id = summon(42, SENTINEL);
    assert_eq!(bench.mux().state(&arena, &id), SessionState::Absent);

    started(bench, &arena, &id);

    assert_eq!(bench.mux().state(&arena, &id), SessionState::Running);
}

fn start_of_the_same_id_again_does_nothing_and_says_it_exists(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    let id = summon(42, SENTINEL);
    started(bench, &arena, &id);

    // Another launch spec, to see that the first one stays.
    let other = spec(&id, "vega-99");
    for _ in 0..3 {
        assert_eq!(
            bench.mux().start(&arena, &id, &other),
            Ok(Started::AlreadyExists)
        );
    }

    let sessions = listed(bench, &arena);
    assert_eq!(sessions.len(), 1, "{sessions:?}");
    assert_eq!(sessions[0].spec, spec(&id, "vega-12"));
    assert!(sessions[0].running);
}

fn list_gives_the_sessions_of_the_arena_with_what_they_were_started_with(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    assert_eq!(listed(bench, &arena), []);

    let first = summon(7, UAC);
    let second = summon(42, SENTINEL);
    let uac = spec(&first, "vega-1");
    let sentinel = spec(&second, "vega-12");
    bench.mux().start(&arena, &first, &uac).unwrap();
    bench.mux().start(&arena, &second, &sentinel).unwrap();

    let wanted = [
        Session {
            id: first.clone(),
            spec: uac.clone(),
            running: true,
        },
        Session {
            id: second,
            spec: sentinel,
            running: true,
        },
    ];
    assert_eq!(listed(bench, &arena), wanted);
    // What a session is started with is handed on as it was given.
    assert_eq!(uac.role, seat(UAC).role);
    assert_eq!(uac.seat, seat(UAC));
    assert_eq!(uac.bead, bead("vega-1"));
    assert_eq!(uac.brief, first);
}

/// A launch spec with everything a real session is run with. Its program
/// is one that every Arena has and that runs until it is stopped.
pub fn full_spec(id: &SummonId, on: &str) -> LaunchSpec {
    let mut spec = spec(id, on);
    spec.run = Run {
        command: vec!["cat".to_owned()],
        dir: Some(PathBuf::from("/")),
        env: BTreeMap::from([("VEGA2_TEST_NOTE".to_owned(), "a b; $c".to_owned())]),
        token: Some(Secret::new(TOKEN)),
        daemon: Some("tcp:ganymede:7411".to_owned()),
    };
    spec
}

/// The token of `full_spec`. No token of a daemon looks like it.
pub const TOKEN: &str = "contract-token-not-a-secret";

fn list_says_who_a_session_is_and_nothing_of_how_it_is_run(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    let id = summon(42, SENTINEL);
    let full = full_spec(&id, "vega-12");
    assert_eq!(bench.mux().start(&arena, &id, &full), Ok(Started::New));
    assert_eq!(bench.mux().state(&arena, &id), SessionState::Running);

    let sessions = listed(bench, &arena);

    assert_eq!(sessions.len(), 1, "{sessions:?}");
    assert_eq!(sessions[0].spec, full.who());
    assert_eq!(sessions[0].spec.run, Run::default(), "no token is kept");
    // Started again while it runs: nothing is done, with any launch spec.
    assert_eq!(
        bench.mux().start(&arena, &id, &spec(&id, "vega-12")),
        Ok(Started::AlreadyExists)
    );
}

fn a_session_lives_in_the_arena_it_was_started_in(bench: &mut dyn MuxBench) {
    let (arena, other) = (bench.arena(), bench.other_arena());
    let id = summon(42, SENTINEL);
    started(bench, &arena, &id);

    assert_eq!(listed(bench, &other), []);
    assert_eq!(bench.mux().state(&other, &id), SessionState::Absent);
    assert_eq!(listed(bench, &arena).len(), 1);
}

fn an_id_never_started_is_certainly_absent(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    started(bench, &arena, &summon(42, SENTINEL));

    let never = summon(43, SENTINEL);
    assert_eq!(bench.mux().state(&arena, &never), SessionState::Absent);
}

fn a_session_that_ended_is_ended_and_still_listed(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    let id = summon(42, SENTINEL);
    let stays = summon(7, UAC);
    started(bench, &arena, &id);
    started(bench, &arena, &stays);

    bench.end(&arena, &id);

    let state = bench.mux().state(&arena, &id);
    assert!(exited(&state), "it ended by itself, got: {state:?}");
    assert_eq!(bench.mux().state(&arena, &stays), SessionState::Running);
    let running: Vec<(SummonId, bool)> = listed(bench, &arena)
        .into_iter()
        .map(|session| (session.id, session.running))
        .collect();
    assert_eq!(running, [(stays, true), (id, false)]);
}

fn start_after_the_session_ended_starts_a_new_one(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    let id = summon(42, SENTINEL);
    started(bench, &arena, &id);
    bench.end(&arena, &id);

    started(bench, &arena, &id);

    assert_eq!(bench.mux().state(&arena, &id), SessionState::Running);
    assert_eq!(listed(bench, &arena).len(), 1, "one session under one id");
}

// send, stop

fn send_reaches_a_running_session(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    let id = summon(42, SENTINEL);
    started(bench, &arena, &id);

    assert_eq!(bench.mux().send(&arena, &id, "Look at vega-12."), Ok(()));
    assert_eq!(bench.mux().send(&arena, &id, "And again."), Ok(()));

    assert_eq!(bench.mux().state(&arena, &id), SessionState::Running);
}

fn send_to_a_session_that_does_not_run_is_refused(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    let ended = summon(42, SENTINEL);
    let never = summon(43, SENTINEL);
    started(bench, &arena, &ended);
    bench.end(&arena, &ended);

    for id in [ended, never] {
        assert_eq!(
            bench.mux().send(&arena, &id, "Anyone?"),
            Err(MuxError::NotRunning { id: id.clone() })
        );
    }
}

fn stop_ends_a_running_session(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    let id = summon(42, SENTINEL);
    let stays = summon(7, UAC);
    started(bench, &arena, &id);
    started(bench, &arena, &stays);

    assert_eq!(bench.mux().stop(&arena, &id), Ok(()));

    let stopped = SessionState::Ended(Ending::Stopped);
    assert_eq!(bench.mux().state(&arena, &id), stopped);
    assert_eq!(bench.mux().state(&arena, &stays), SessionState::Running);
}

fn stop_is_safe_to_repeat(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    let id = summon(42, SENTINEL);
    started(bench, &arena, &id);

    for _ in 0..3 {
        assert_eq!(bench.mux().stop(&arena, &id), Ok(()));
    }
    let stopped = SessionState::Ended(Ending::Stopped);
    assert_eq!(bench.mux().state(&arena, &id), stopped);

    // A session that ended by itself, and one that never was. A stop after
    // the end does not change how it ended.
    let ended = summon(43, SENTINEL);
    started(bench, &arena, &ended);
    bench.end(&arena, &ended);
    assert_eq!(bench.mux().stop(&arena, &ended), Ok(()));
    let state = bench.mux().state(&arena, &ended);
    assert!(exited(&state), "it had ended by itself, got: {state:?}");
    let never = summon(44, SENTINEL);
    assert_eq!(bench.mux().stop(&arena, &never), Ok(()));
    assert_eq!(bench.mux().state(&arena, &never), SessionState::Absent);
}

// an Arena that cannot be reached

fn an_arena_that_cannot_be_reached_is_unknown_not_absent(bench: &mut dyn MuxBench) {
    let gone = bench.unreachable_arena();
    let id = summon(42, SENTINEL);

    match in_time(|| bench.mux().state(&gone, &id)) {
        SessionState::Unknown { reason } => assert!(!reason.is_empty(), "it says why"),
        other => panic!("nothing is known about {gone}, got: {other:?}"),
    }
    unreachable(in_time(|| bench.mux().list(&gone)), &gone);
}

fn nothing_is_done_in_an_arena_that_cannot_be_reached(bench: &mut dyn MuxBench) {
    let (arena, gone) = (bench.arena(), bench.unreachable_arena());
    let id = summon(42, SENTINEL);
    let launch = spec(&id, "vega-12");

    unreachable(in_time(|| bench.mux().start(&gone, &id, &launch)), &gone);
    unreachable(in_time(|| bench.mux().send(&gone, &id, "Anyone?")), &gone);
    unreachable(in_time(|| bench.mux().stop(&gone, &id)), &gone);

    // The Arenas that can be reached are not touched by it.
    assert_eq!(listed(bench, &arena), []);
    started(bench, &arena, &id);
    assert_eq!(bench.mux().state(&arena, &id), SessionState::Running);
}
