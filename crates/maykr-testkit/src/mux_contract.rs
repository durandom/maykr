//! The contract of the Mux facade (`maykr_core::Mux`): what every mux must do,
//! the in-memory fake and a real adapter alike.
//!
//! Each case is one behaviour. `mux_contract!` turns every case into a test
//! of its own:
//!
//! ```text
//! maykr_testkit::mux_contract!(|| Box::new(MyBench::new()));
//! ```
//!
//! A mux observes things it cannot make happen: a session ends, an Arena is
//! gone. So the cases run on a bench (`MuxBench`) that can. The expression is
//! called once per case and must give a new bench without sessions.

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use std::collections::BTreeMap;
use std::path::PathBuf;

use maykr_core::{ArenaName, BeadId, Ending, LaunchSpec, Mux, MuxError, Session, SessionState};
use maykr_core::{Attached, BlockedOn, Changed, Dialog, DialogKind, InputBox, ProgramStatus, Sent};
use maykr_core::{ProjectKey, Run, SeatAddress, Secret, Source, Started, SummonId, Switched};

/// How long a mux may take to say that an Arena cannot be reached. The
/// daemon asks every Arena on every tick: an answer may be "unknown", it may
/// not be a wait without end.
pub const UNREACHABLE_WITHIN: Duration = Duration::from_secs(10);

/// How long a mux may take to say whether a session is shown now. A person
/// just pressed a key and waits for it, and so does everybody else who asks
/// the daemon something.
pub const SWITCHED_WITHIN: Duration = Duration::from_secs(2);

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

    /// Makes the program of the session report a status; with `Unknown`
    /// it takes its report back. Comes back when the mux can see it.
    fn report(&mut self, arena: &ArenaName, id: &SummonId, status: ProgramStatus);

    /// Makes the program of the session draw a screen. Comes back when
    /// the mux can see it.
    fn show(&mut self, arena: &ArenaName, id: &SummonId, shown: Shown);

    /// Whether the program of the session was handed `text` as a line of
    /// its input.
    fn received(&mut self, arena: &ArenaName, id: &SummonId, text: &str) -> bool;

    /// Makes a person open terminals of their own beside that of the
    /// session, in every way the mux lets them: next to it in the same
    /// window, and in a window of their own. A mux that holds nothing but
    /// its sessions has no such way.
    fn open_beside(&mut self, arena: &ArenaName, id: &SummonId);

    /// Makes a person open a terminal of their own where the sessions of
    /// this Project would be put. No session of the mux is there yet.
    fn open_by_hand(&mut self, arena: &ArenaName, project: &ProjectKey);

    /// Whether every terminal that was opened so is still open.
    fn beside_is_open(&mut self) -> bool;

    /// Whether the mux follows what changes in this Arena. It may leave
    /// that to whoever asks, and then has to say so.
    fn follows(&self, _arena: &ArenaName) -> bool {
        true
    }
}

/// A screen a bench can make the program of a session draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    /// An input box with nothing in it.
    EmptyInput,
    /// An input box in which the program itself suggests a text, dimmed.
    /// Nobody typed it.
    Suggestion,
    /// An input box with a text someone typed and did not enter.
    Draft,
    /// A dialog of this kind, and no input box.
    Dialog(DialogKind),
    /// Plain output: no input box and no dialog.
    Output,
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
        ///
        /// A mark in front of the expression goes on every case:
        /// `#[ignore = "..."]` keeps a contract that needs a real tool out of
        /// the everyday check. See `docs/build/fast.md`.
        #[macro_export]
        macro_rules! mux_contract {
            (#[$mark:meta] $make:expr) => {
                $crate::mux_contract!(#[$mark] $make, unless || None::<String>);
            };
            (#[$mark:meta] $make:expr, unless $skip:expr) => {
                $(
                    #[test]
                    #[$mark]
                    fn $name() {
                        if let Some(reason) = ($skip)() {
                            $crate::not_run(&reason);
                            return;
                        }
                        $crate::mux_contract::run_case(stringify!($name), &mut *($make)());
                    }
                )+
            };
            ($make:expr) => {
                $crate::mux_contract!(#[cfg(test)] $make, unless || None::<String>);
            };
            ($make:expr, unless $skip:expr) => {
                $crate::mux_contract!(#[cfg(test)] $make, unless $skip);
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
    the_list_says_how_a_session_ended_as_its_state_does,
    start_after_the_session_ended_starts_a_new_one,
    send_reaches_a_running_session,
    send_to_a_session_that_does_not_run_is_refused,
    stop_ends_a_running_session,
    stop_is_safe_to_repeat,
    a_stopped_session_is_absent_and_no_longer_listed,
    stopping_one_session_of_a_project_leaves_the_others_running,
    what_a_person_opened_beside_a_session_is_theirs_and_no_session,
    what_a_person_keeps_where_a_project_would_be_is_told_and_what_the_mux_keeps_is_not,
    an_arena_that_cannot_be_reached_is_unknown_not_absent,
    nothing_is_done_in_an_arena_that_cannot_be_reached,
    a_view_gives_the_status_the_program_reports_and_who_says_so,
    a_status_that_is_taken_back_is_unknown_and_nobody_says_it,
    a_status_that_holds_keeps_its_stamp_and_a_new_report_has_another,
    a_view_tells_an_empty_input_box_from_a_draft_and_from_no_box_at_all,
    a_view_names_the_dialog_on_the_screen,
    a_session_nobody_looks_at_has_no_human_attached_or_says_it_cannot_tell,
    the_view_of_a_session_that_does_not_run_is_all_unknown,
    the_screen_is_read_as_it_stands,
    the_last_screen_of_a_session_that_ended_by_itself_is_still_read,
    a_typing_that_depends_on_the_screen_is_refused_when_the_screen_changed,
    where_no_app_is_a_switch_says_why_and_is_no_error,
    a_switch_to_a_session_that_is_not_there_says_so,
    a_switch_changes_nothing_about_a_session,
    forget_takes_an_ended_session_away_and_leaves_a_running_one,
    following_tells_of_a_start_a_status_an_end_and_a_forgetting,
    an_arena_that_cannot_be_reached_is_neither_viewed_nor_followed,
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

const SENTINEL: &str = "sentinel@maykr/maykr-12";
const UAC: &str = "uac@maykr";

fn spec(id: &SummonId, on: &str) -> LaunchSpec {
    LaunchSpec::for_summon(id, &bead(on))
}

/// Starts a session and expects it to be a new one.
fn started(bench: &mut dyn MuxBench, arena: &ArenaName, id: &SummonId) {
    let spec = spec(id, "maykr-12");
    assert_eq!(bench.mux().start(arena, id, &spec), Ok(Started::New));
}

/// The sessions of an Arena, in the order of their ids.
fn listed(bench: &mut dyn MuxBench, arena: &ArenaName) -> Vec<Session> {
    let mut sessions = bench.mux().list(arena).expect("list");
    sessions.sort_by(|a, b| a.id.cmp(&b.id));
    sessions
}

/// The ids of the sessions of an Arena, in their order.
fn listed_ids(bench: &mut dyn MuxBench, arena: &ArenaName) -> Vec<SummonId> {
    let sessions = listed(bench, arena);
    sessions.into_iter().map(|session| session.id).collect()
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

/// Waits until the program of the session was handed the text.
fn arrives(bench: &mut dyn MuxBench, arena: &ArenaName, id: &SummonId, text: &str) {
    let asked = Instant::now();
    while !bench.received(arena, id, text) {
        assert!(
            asked.elapsed() < Duration::from_secs(10),
            "it never arrived: {text}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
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
    let other = spec(&id, "maykr-99");
    for _ in 0..3 {
        assert_eq!(
            bench.mux().start(&arena, &id, &other),
            Ok(Started::AlreadyExists)
        );
    }

    let sessions = listed(bench, &arena);
    assert_eq!(sessions.len(), 1, "{sessions:?}");
    assert_eq!(sessions[0].spec, spec(&id, "maykr-12"));
    assert!(sessions[0].running);
}

fn list_gives_the_sessions_of_the_arena_with_what_they_were_started_with(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    assert_eq!(listed(bench, &arena), []);

    let first = summon(7, UAC);
    let second = summon(42, SENTINEL);
    let uac = spec(&first, "maykr-1");
    let sentinel = spec(&second, "maykr-12");
    bench.mux().start(&arena, &first, &uac).unwrap();
    bench.mux().start(&arena, &second, &sentinel).unwrap();

    let wanted = [
        Session {
            id: first.clone(),
            spec: uac.clone(),
            running: true,
            ended: None,
        },
        Session {
            id: second,
            spec: sentinel,
            running: true,
            ended: None,
        },
    ];
    assert_eq!(listed(bench, &arena), wanted);
    // What a session is started with is handed on as it was given.
    assert_eq!(uac.role, seat(UAC).role);
    assert_eq!(uac.seat, seat(UAC));
    assert_eq!(uac.bead, bead("maykr-1"));
    assert_eq!(uac.brief, first);
}

/// A launch spec with everything a real session is run with. Its program
/// is one that every Arena has and that runs until it is stopped.
pub fn full_spec(id: &SummonId, on: &str) -> LaunchSpec {
    let mut spec = spec(id, on);
    spec.run = Run {
        command: vec!["cat".to_owned()],
        dir: Some(PathBuf::from("/")),
        env: BTreeMap::from([("MAYKR_TEST_NOTE".to_owned(), "a b; $c".to_owned())]),
        token: Some(Secret::new(TOKEN)),
        daemon: Some("tcp:ganymede:7411".to_owned()),
        opened: None,
        // A mux is handed none (see `Run::model`).
        model: None,
        first: None,
    };
    spec
}

/// The token of `full_spec`. No token of a daemon looks like it.
pub const TOKEN: &str = "contract-token-not-a-secret";

fn list_says_who_a_session_is_and_nothing_of_how_it_is_run(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    let id = summon(42, SENTINEL);
    let full = full_spec(&id, "maykr-12");
    assert_eq!(bench.mux().start(&arena, &id, &full), Ok(Started::New));
    assert_eq!(bench.mux().state(&arena, &id), SessionState::Running);

    let sessions = listed(bench, &arena);

    assert_eq!(sessions.len(), 1, "{sessions:?}");
    assert_eq!(sessions[0].spec, full.who());
    assert_eq!(sessions[0].spec.run, Run::default(), "no token is kept");
    // Started again while it runs: nothing is done, with any launch spec.
    assert_eq!(
        bench.mux().start(&arena, &id, &spec(&id, "maykr-12")),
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

fn the_list_says_how_a_session_ended_as_its_state_does(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    let runs = summon(7, UAC);
    let ended = summon(42, SENTINEL);
    let stopped = summon(43, SENTINEL);
    for id in [&runs, &ended, &stopped] {
        started(bench, &arena, id);
    }
    bench.end(&arena, &ended);
    bench.mux().stop(&arena, &stopped).unwrap();

    let sessions = listed(bench, &arena);

    // One that was stopped is not among them: it is absent.
    let ids: Vec<&SummonId> = sessions.iter().map(|session| &session.id).collect();
    assert_eq!(ids, [&runs, &ended]);
    for session in &sessions {
        let told = session
            .ended
            .map_or(SessionState::Running, SessionState::Ended);
        assert_eq!(told, bench.mux().state(&arena, &session.id), "{session:?}");
        assert_eq!(session.running, session.ended.is_none(), "{session:?}");
    }
    assert!(sessions[1].ended.is_some(), "{sessions:?}");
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

    assert_eq!(bench.mux().send(&arena, &id, "Look at maykr-12."), Ok(()));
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

    assert_eq!(bench.mux().state(&arena, &id), SessionState::Absent);
    assert_eq!(bench.mux().state(&arena, &stays), SessionState::Running);
}

fn stop_is_safe_to_repeat(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    let id = summon(42, SENTINEL);
    started(bench, &arena, &id);

    for _ in 0..3 {
        assert_eq!(bench.mux().stop(&arena, &id), Ok(()));
    }
    assert_eq!(bench.mux().state(&arena, &id), SessionState::Absent);

    // A session that ended by itself, and one that never was. A stop after
    // the end takes nothing away: how it ended is still there to read.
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

fn a_stopped_session_is_absent_and_no_longer_listed(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    let id = summon(42, SENTINEL);
    let stays = summon(7, UAC);
    started(bench, &arena, &id);
    started(bench, &arena, &stays);

    bench.mux().stop(&arena, &id).unwrap();

    // Nothing of it is left to ask about. That it was stopped, and why, is
    // for whoever stopped it to keep.
    assert_eq!(bench.mux().state(&arena, &id), SessionState::Absent);
    assert_eq!(bench.mux().view(&arena, &id).state, SessionState::Absent);
    assert_eq!(listed_ids(bench, &arena), [stays]);
    assert_eq!(
        bench.mux().send(&arena, &id, "Anyone?"),
        Err(MuxError::NotRunning { id: id.clone() })
    );
    // Its id is free: a start under it is a new session.
    started(bench, &arena, &id);
    assert_eq!(bench.mux().state(&arena, &id), SessionState::Running);
}

/// A mux may keep the sessions of a Project together in one place. A stop
/// takes one of them out and leaves the place to the others.
fn stopping_one_session_of_a_project_leaves_the_others_running(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    // The name of the one that is stopped is how the name of another begins.
    let stopped = summon(42, "sentinel@maykr/maykr-1");
    let (uac, sentinel) = (summon(7, UAC), summon(42, SENTINEL));
    let ended = summon(43, SENTINEL);
    for id in [&stopped, &uac, &sentinel, &ended] {
        started(bench, &arena, id);
    }
    bench.end(&arena, &ended);

    bench.mux().stop(&arena, &stopped).unwrap();

    let left = [uac.clone(), sentinel.clone(), ended.clone()];
    assert_eq!(listed_ids(bench, &arena), left);
    for id in [&uac, &sentinel] {
        assert_eq!(bench.mux().state(&arena, id), SessionState::Running);
        // Its program is there, and still does what it is told.
        bench.report(&arena, id, ProgramStatus::Working);
        let status = bench.mux().view(&arena, id).status;
        assert_eq!(status.what, ProgramStatus::Working, "{id}");
    }
    // How another one ended is still known.
    let state = bench.mux().state(&arena, &ended);
    assert!(exited(&state), "it ended by itself, got: {state:?}");

    // One after the other, to the last that runs.
    for id in [&uac, &sentinel] {
        bench.mux().stop(&arena, id).unwrap();
    }
    assert_eq!(listed_ids(bench, &arena), [ended]);
    started(bench, &arena, &stopped);
    assert_eq!(bench.mux().state(&arena, &stopped), SessionState::Running);
}

/// A person may open a terminal where the mux keeps a session. It is
/// theirs: nothing that is done under the id closes it, and it is never
/// taken for the session. So one id has one session, whatever is left of
/// the ones before it.
fn what_a_person_opened_beside_a_session_is_theirs_and_no_session(bench: &mut dyn MuxBench) {
    let (arena, id) = (bench.arena(), summon(42, SENTINEL));
    let alone = std::slice::from_ref(&id);
    started(bench, &arena, &id);
    bench.open_beside(&arena, &id);
    assert_eq!(listed_ids(bench, &arena), alone);

    // Stopped, it is absent, though something runs where it was.
    for _ in 0..2 {
        bench.mux().stop(&arena, &id).unwrap();
        assert_eq!(bench.mux().state(&arena, &id), SessionState::Absent);
        assert_eq!(listed(bench, &arena), []);
        assert!(bench.beside_is_open(), "a stop closed what a person opened");
    }

    // Started again, it is the only one of its id: what is sent goes to it.
    started(bench, &arena, &id);
    let again = bench.mux().start(&arena, &id, &spec(&id, "maykr-12"));
    assert_eq!(again, Ok(Started::AlreadyExists));
    assert_eq!(listed_ids(bench, &arena), alone);
    bench.mux().send(&arena, &id, "Look at maykr-12.").unwrap();
    arrives(bench, &arena, &id, "Look at maykr-12.");

    // Its end is its own, and the next start takes only its place.
    bench.open_beside(&arena, &id);
    bench.end(&arena, &id);
    let state = bench.mux().state(&arena, &id);
    assert!(exited(&state), "it ended by itself, got: {state:?}");
    started(bench, &arena, &id);
    assert_eq!(listed_ids(bench, &arena), alone);
    assert!(
        bench.beside_is_open(),
        "a start closed what a person opened"
    );

    // So does a forgetting.
    bench.open_beside(&arena, &id);
    bench.end(&arena, &id);
    bench.mux().forget(&arena, &id).unwrap();
    assert_eq!(bench.mux().state(&arena, &id), SessionState::Absent);
    assert_eq!(listed(bench, &arena), []);
    assert!(
        bench.beside_is_open(),
        "a forgetting closed what a person opened"
    );
}

// an Arena that cannot be reached

/// The name of a Project nobody else has on a server that tests share.
fn a_new_project() -> ProjectKey {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = format!("by-hand-{}-{n}", std::process::id());
    name.parse().expect("a project key")
}

fn what_a_person_keeps_where_a_project_would_be_is_told_and_what_the_mux_keeps_is_not(
    bench: &mut dyn MuxBench,
) {
    let arena = bench.arena();
    let (ours, theirs) = (a_new_project(), a_new_project());
    assert_eq!(bench.mux().beside(&arena, &ours), Ok(Vec::new()));

    started(bench, &arena, &summon(42, &format!("uac@{ours}")));
    bench.open_by_hand(&arena, &theirs);

    // What the mux keeps there is its own, and what a person keeps under
    // another name is not asked for.
    assert_eq!(bench.mux().beside(&arena, &ours), Ok(Vec::new()));
    let found = bench.mux().beside(&arena, &theirs).expect("an answer");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].name.contains(theirs.as_str()), "{found:?}");
    assert!(found[0].pid.is_some(), "what runs there: {found:?}");
    assert!(bench.beside_is_open(), "a look closes nothing");

    let nereid = bench.unreachable_arena();
    unreachable(in_time(|| bench.mux().beside(&nereid, &ours)), &nereid);
}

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
    let launch = spec(&id, "maykr-12");

    unreachable(in_time(|| bench.mux().start(&gone, &id, &launch)), &gone);
    unreachable(in_time(|| bench.mux().send(&gone, &id, "Anyone?")), &gone);
    unreachable(in_time(|| bench.mux().stop(&gone, &id)), &gone);
    // A mux that shows no session at all says that instead.
    match in_time(|| bench.mux().switch_to(&gone, &id, None)) {
        Ok(Switched::No { why }) => assert!(!why.is_empty(), "it says why"),
        answer => unreachable(answer, &gone),
    }

    // The Arenas that can be reached are not touched by it.
    assert_eq!(listed(bench, &arena), []);
    started(bench, &arena, &id);
    assert_eq!(bench.mux().state(&arena, &id), SessionState::Running);
}

// the view

/// Every status a program can report.
const STATUSES: [ProgramStatus; 8] = [
    ProgramStatus::Working,
    ProgramStatus::Idle,
    ProgramStatus::Done,
    ProgramStatus::Blocked(BlockedOn::Permission),
    ProgramStatus::Blocked(BlockedOn::Question),
    ProgramStatus::Blocked(BlockedOn::Login),
    ProgramStatus::Blocked(BlockedOn::Unsaid),
    ProgramStatus::Error,
];

fn a_view_gives_the_status_the_program_reports_and_who_says_so(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    let id = summon(42, SENTINEL);
    let other = summon(7, UAC);
    started(bench, &arena, &id);
    started(bench, &arena, &other);
    bench.report(&arena, &other, ProgramStatus::Error);

    for status in STATUSES {
        bench.report(&arena, &id, status);

        let view = bench.mux().view(&arena, &id);
        assert_eq!(view.state, SessionState::Running, "{status:?}");
        assert_eq!(view.status.what, status);
        // A status is reported, never read off a screen or guessed.
        assert_eq!(view.status.source, Source::Tool, "{status:?}");
        assert!(view.status.age.is_some(), "{status:?}: since when?");
    }
    // Each session has its own.
    let view = bench.mux().view(&arena, &other);
    assert_eq!(view.status.what, ProgramStatus::Error);
}

fn a_status_that_is_taken_back_is_unknown_and_nobody_says_it(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    let id = summon(42, SENTINEL);
    started(bench, &arena, &id);
    bench.report(&arena, &id, ProgramStatus::Working);

    bench.report(&arena, &id, ProgramStatus::Unknown);

    let view = bench.mux().view(&arena, &id);
    assert_eq!(view.state, SessionState::Running);
    assert_eq!(view.status.what, ProgramStatus::Unknown);
    assert_eq!(view.status.source, Source::Nobody);
    assert_eq!(view.status.age, None);
    assert_eq!(view.status.stamp, None);
}

/// Whoever looks twice knows by the stamp whether the program said
/// something in between. The age does not tell: it is worked out with the
/// clock of whoever looks.
fn a_status_that_holds_keeps_its_stamp_and_a_new_report_has_another(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    let id = summon(42, SENTINEL);
    started(bench, &arena, &id);
    bench.report(&arena, &id, ProgramStatus::Idle);
    let said = |bench: &mut dyn MuxBench| bench.mux().view(&arena, &id).status;

    let first = said(bench);
    assert!(first.stamp.is_some());
    std::thread::sleep(Duration::from_millis(20));
    bench.show(&arena, &id, Shown::EmptyInput);
    assert_eq!(said(bench).stamp, first.stamp);

    // It worked and is at rest again: the same words, said anew.
    bench.report(&arena, &id, ProgramStatus::Working);
    assert_ne!(said(bench).stamp, first.stamp);
    bench.report(&arena, &id, ProgramStatus::Idle);
    let again = said(bench);
    assert_eq!(again.what, first.what);
    assert!(again.stamp.is_some());
    assert_ne!(again.stamp, first.stamp);
}

fn a_view_tells_an_empty_input_box_from_a_draft_and_from_no_box_at_all(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    let id = summon(42, SENTINEL);
    started(bench, &arena, &id);
    let wanted = [
        (Shown::EmptyInput, InputBox::Empty),
        (Shown::Draft, InputBox::Draft),
        // What the program suggests, dimmed, nobody typed.
        (Shown::Suggestion, InputBox::Empty),
        // No box is not an empty box.
        (Shown::Output, InputBox::Unknown),
        (Shown::Dialog(DialogKind::Permission), InputBox::Unknown),
        (Shown::EmptyInput, InputBox::Empty),
    ];

    for (shown, input) in wanted {
        bench.show(&arena, &id, shown);

        let view = bench.mux().view(&arena, &id);
        assert_eq!(view.input.what, input, "{shown:?}");
        if input != InputBox::Unknown {
            assert_ne!(view.input.source, Source::Nobody, "{shown:?}");
            assert!(view.seen.is_some(), "{shown:?}: the screen was read");
        }
    }
}

fn a_view_names_the_dialog_on_the_screen(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    let id = summon(42, SENTINEL);
    started(bench, &arena, &id);
    let kinds = [
        (DialogKind::Trust, BlockedOn::Unsaid),
        (DialogKind::HookReview, BlockedOn::Unsaid),
        (DialogKind::Update, BlockedOn::Unsaid),
        (DialogKind::Permission, BlockedOn::Permission),
        (DialogKind::Question, BlockedOn::Question),
    ];

    for (kind, on) in kinds {
        bench.report(&arena, &id, ProgramStatus::Blocked(on));
        bench.show(&arena, &id, Shown::Dialog(kind));

        let view = bench.mux().view(&arena, &id);
        assert_eq!(view.dialog.what, Dialog::Open(kind));
        assert_ne!(view.dialog.source, Source::Nobody, "{kind:?}");
    }
    // At its start a program has reported nothing, and may sit at a dialog.
    bench.report(&arena, &id, ProgramStatus::Unknown);
    bench.show(&arena, &id, Shown::Dialog(DialogKind::Trust));
    let view = bench.mux().view(&arena, &id);
    assert_eq!(view.dialog.what, Dialog::Open(DialogKind::Trust));
    // Blocked, and nothing on the screen that anyone knows.
    bench.report(&arena, &id, ProgramStatus::Blocked(BlockedOn::Unsaid));
    bench.show(&arena, &id, Shown::Output);
    let view = bench.mux().view(&arena, &id);
    assert_eq!(view.dialog.what, Dialog::Open(DialogKind::Unrecognized));
    // A program that works may write what a dialog says: that is none.
    bench.report(&arena, &id, ProgramStatus::Working);
    bench.show(&arena, &id, Shown::Dialog(DialogKind::Permission));
    let view = bench.mux().view(&arena, &id);
    assert_eq!(view.dialog.what, Dialog::None);
    // The dialog is answered: the program works on and shows its box.
    bench.show(&arena, &id, Shown::EmptyInput);
    let view = bench.mux().view(&arena, &id);
    assert_eq!(view.dialog.what, Dialog::None);
    assert_ne!(view.dialog.source, Source::Nobody);
}

fn a_session_nobody_looks_at_has_no_human_attached_or_says_it_cannot_tell(
    bench: &mut dyn MuxBench,
) {
    let arena = bench.arena();
    let id = summon(42, SENTINEL);
    started(bench, &arena, &id);

    // Asked twice: the mux's own asking is not somebody looking.
    for _ in 0..2 {
        let attached = bench.mux().view(&arena, &id).attached;
        match attached.what {
            Attached::No => assert_ne!(attached.source, Source::Nobody),
            Attached::Unknown => assert_eq!(attached.source, Source::Nobody),
            Attached::Yes => panic!("nobody looks at the session, got: {attached:?}"),
        }
    }
}

fn the_view_of_a_session_that_does_not_run_is_all_unknown(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    let ended = summon(42, SENTINEL);
    let never = summon(43, SENTINEL);
    started(bench, &arena, &ended);
    bench.report(&arena, &ended, ProgramStatus::Working);
    bench.show(&arena, &ended, Shown::EmptyInput);
    bench.end(&arena, &ended);

    let view = bench.mux().view(&arena, &ended);
    assert!(exited(&view.state), "{:?}", view.state);
    // What it said and showed while it ran says nothing about it now.
    assert_eq!(view.status.what, ProgramStatus::Unknown);
    assert_eq!(view.input.what, InputBox::Unknown);
    assert_eq!(view.dialog.what, Dialog::Unknown);
    assert_eq!(view.seen, None);

    let view = bench.mux().view(&arena, &never);
    assert_eq!(view.state, SessionState::Absent);
    assert_eq!(view.status.what, ProgramStatus::Unknown);
    assert_eq!(view.attached.what, Attached::Unknown);
}

fn the_screen_is_read_as_it_stands(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    let id = summon(42, SENTINEL);
    let stopped = summon(43, SENTINEL);
    started(bench, &arena, &id);
    bench.show(&arena, &id, Shown::Draft);

    let screen = bench.mux().screen(&arena, &id).expect("a screen");

    // Whether it is styled the mux says itself; a reader must not guess.
    assert!(!screen.text.trim().is_empty(), "{screen:?}");
    let again = bench.mux().screen(&arena, &id).expect("a screen");
    assert_eq!(again, screen, "nothing changed in between");

    // A stop closes the terminal: nothing of it is left to read.
    started(bench, &arena, &stopped);
    bench.mux().stop(&arena, &stopped).expect("it is stopped");
    for gone in [stopped, summon(44, SENTINEL)] {
        assert_eq!(
            bench.mux().screen(&arena, &gone),
            Err(MuxError::NotRunning { id: gone.clone() })
        );
    }
}

fn the_last_screen_of_a_session_that_ended_by_itself_is_still_read(bench: &mut dyn MuxBench) {
    let (arena, id) = (bench.arena(), summon(42, SENTINEL));
    started(bench, &arena, &id);
    bench.show(&arena, &id, Shown::Output);

    bench.end(&arena, &id);

    // What its program wrote last may be all that says why it ended.
    let last = bench.mux().screen(&arena, &id).expect("the last screen");
    assert!(last.text.contains("output"), "{last:?}");
    // It goes with the session.
    bench.mux().forget(&arena, &id).expect("it is forgotten");
    assert_eq!(
        bench.mux().screen(&arena, &id),
        Err(MuxError::NotRunning { id: id.clone() })
    );
}

fn a_typing_that_depends_on_the_screen_is_refused_when_the_screen_changed(
    bench: &mut dyn MuxBench,
) {
    let arena = bench.arena();
    let id = summon(42, SENTINEL);
    started(bench, &arena, &id);
    bench.show(&arena, &id, Shown::EmptyInput);
    let empty = bench.mux().view(&arena, &id).seen.expect("the screen");

    // Someone begins to type between the look and the typing.
    bench.show(&arena, &id, Shown::Draft);
    let refused = bench
        .mux()
        .send_if_unchanged(&arena, &id, "You have mail.", &empty);

    assert_eq!(refused, Ok(Sent::Changed));
    assert!(!bench.received(&arena, &id, "You have mail."));

    // With nothing in between it is typed and entered.
    bench.show(&arena, &id, Shown::EmptyInput);
    let seen = bench.mux().view(&arena, &id).seen.expect("the screen");
    let typed = bench
        .mux()
        .send_if_unchanged(&arena, &id, "You have mail.", &seen);
    assert_eq!(typed, Ok(Sent::Typed));
    arrives(bench, &arena, &id, "You have mail.");

    // To a session that does not run nothing is typed, whatever was seen.
    bench.end(&arena, &id);
    assert_eq!(
        bench.mux().send_if_unchanged(&arena, &id, "Anyone?", &seen),
        Err(MuxError::NotRunning { id: id.clone() })
    );
}

// switch

/// The terminals a person may ask from: none that is known, and one this
/// mux never heard of.
const ASKED_FROM: [Option<&str>; 2] = [None, Some("a-terminal-of-another-mux")];

/// Asks for the session to be shown, on a bench where no app is connected
/// that could: the answer is no, says why, and comes in time. The quicker of
/// two answers counts: a mux that waits for an app is slow every time, a
/// host with much to do only now and then.
fn is_not_shown(bench: &mut dyn MuxBench, arena: &ArenaName, id: &SummonId) {
    let mut quicker = Duration::MAX;
    for from in ASKED_FROM {
        let asked = Instant::now();
        let answer = bench.mux().switch_to(arena, id, from);
        quicker = quicker.min(asked.elapsed());
        match answer {
            Ok(Switched::No { why }) => assert!(!why.trim().is_empty(), "{id}: it says why"),
            other => panic!("nothing shows {id} in {arena}, got: {other:?}"),
        }
    }
    assert!(
        quicker <= SWITCHED_WITHIN,
        "the answer took {quicker:?}, more than {SWITCHED_WITHIN:?}"
    );
}

fn where_no_app_is_a_switch_says_why_and_is_no_error(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    let (runs, ended) = (summon(7, UAC), summon(42, SENTINEL));
    started(bench, &arena, &runs);
    started(bench, &arena, &ended);
    bench.end(&arena, &ended);

    // The terminal of one that ended by itself is there to be shown, too.
    for id in [&runs, &ended] {
        is_not_shown(bench, &arena, id);
    }
}

fn a_switch_to_a_session_that_is_not_there_says_so(bench: &mut dyn MuxBench) {
    let (arena, other) = (bench.arena(), bench.other_arena());
    let runs = summon(7, UAC);
    let (never, stopped) = (summon(42, SENTINEL), summon(43, SENTINEL));
    started(bench, &arena, &runs);
    started(bench, &arena, &stopped);
    bench.mux().stop(&arena, &stopped).unwrap();

    for id in [&never, &stopped] {
        is_not_shown(bench, &arena, id);
        // Nor is it started to have something to show.
        assert_eq!(bench.mux().state(&arena, id), SessionState::Absent);
    }
    assert_eq!(listed_ids(bench, &arena), std::slice::from_ref(&runs));
    // One that runs is not there for an Arena it does not run in.
    is_not_shown(bench, &other, &runs);
    assert_eq!(listed(bench, &other), []);
}

/// Bringing a session before a person takes nothing from it, whatever came
/// of it: what was known of it before still holds.
fn a_switch_changes_nothing_about_a_session(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    let (runs, ended) = (summon(7, UAC), summon(42, SENTINEL));
    started(bench, &arena, &runs);
    started(bench, &arena, &ended);
    bench.report(&arena, &runs, ProgramStatus::Idle);
    bench.show(&arena, &runs, Shown::EmptyInput);
    bench.show(&arena, &ended, Shown::Output);
    bench.end(&arena, &ended);
    // What it is and what it says. Not how old that is, and not who looks
    // at it: that a switch may change.
    let known = |bench: &mut dyn MuxBench, id: &SummonId| {
        let view = bench.mux().view(&arena, id);
        let said = (view.status.what, view.status.stamp);
        let shown = (view.input.what, view.dialog.what, view.seen);
        (view.state, said, shown, bench.mux().screen(&arena, id))
    };
    let sessions = listed(bench, &arena);
    let before = [known(bench, &runs), known(bench, &ended)];

    for id in [&runs, &ended] {
        for from in ASKED_FROM {
            let answer = bench.mux().switch_to(&arena, id, from);
            assert!(answer.is_ok(), "it is an answer: {answer:?}");
        }
    }

    assert_eq!(listed(bench, &arena), sessions);
    assert_eq!([known(bench, &runs), known(bench, &ended)], before);
    // So a text that depends on what was seen before is typed still.
    let seen = before[0].2.2.clone().expect("the screen");
    let typed = bench
        .mux()
        .send_if_unchanged(&arena, &runs, "You have mail.", &seen);
    assert_eq!(typed, Ok(Sent::Typed));
    arrives(bench, &arena, &runs, "You have mail.");
}

// forget

fn forget_takes_an_ended_session_away_and_leaves_a_running_one(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    let ended = summon(42, SENTINEL);
    let stopped = summon(43, SENTINEL);
    let runs = summon(7, UAC);
    for id in [&ended, &stopped, &runs] {
        started(bench, &arena, id);
    }
    bench.end(&arena, &ended);
    bench.mux().stop(&arena, &stopped).unwrap();
    // The stop took that one away itself.
    assert_eq!(listed_ids(bench, &arena), [runs.clone(), ended.clone()]);

    for id in [&ended, &stopped, &runs] {
        // Safe to repeat, and nothing to do for one that was stopped.
        assert_eq!(bench.mux().forget(&arena, id), Ok(()));
        assert_eq!(bench.mux().forget(&arena, id), Ok(()));
    }

    assert_eq!(bench.mux().state(&arena, &ended), SessionState::Absent);
    assert_eq!(bench.mux().state(&arena, &stopped), SessionState::Absent);
    // A session that runs is not one to forget.
    assert_eq!(bench.mux().state(&arena, &runs), SessionState::Running);
    assert_eq!(listed_ids(bench, &arena), [runs]);
    // One the Arena never had is fine, and a forgotten id starts anew.
    assert_eq!(bench.mux().forget(&arena, &summon(44, SENTINEL)), Ok(()));
    started(bench, &arena, &ended);
    assert_eq!(bench.mux().state(&arena, &ended), SessionState::Running);
}

// follow

/// Reads changes until one for `id` of kind `what` comes; panics when none
/// does within ten seconds. Changes of other sessions and other kinds are
/// passed over: a mux may tell more than it must.
fn awaited(following: &mut dyn maykr_core::Following, id: &SummonId, what: Changed) {
    let asked = Instant::now();
    while asked.elapsed() < Duration::from_secs(10) {
        match following.next(Duration::from_millis(200)) {
            Ok(Some(change)) if change.id == *id && change.what == what => return,
            Ok(_) => {}
            Err(error) => panic!("the following ended: {error}"),
        }
    }
    panic!("no change {what:?} of {id} came within ten seconds");
}

/// A mux that does not follow an Arena says so. It never follows another
/// one in its place: that would tell of the wrong sessions.
fn is_not_followed(bench: &mut dyn MuxBench, not_followed: &ArenaName) {
    match in_time(|| bench.mux().follow(not_followed)) {
        Err(MuxError::Failed { arena, .. }) => assert_eq!(arena, *not_followed),
        Err(other) => panic!("{not_followed} is not followed, got: {other}"),
        Ok(_) => panic!("{not_followed} is not followed, and something was"),
    }
}

fn following_tells_of_a_start_a_status_an_end_and_a_forgetting(bench: &mut dyn MuxBench) {
    let arena = bench.arena();
    if !bench.follows(&arena) {
        return is_not_followed(bench, &arena);
    }
    let id = summon(42, SENTINEL);
    let before = summon(7, UAC);
    started(bench, &arena, &before);
    let mut following = bench.mux().follow(&arena).expect("a following");
    // Nothing happens: soon nothing more is told, and the wait is kept.
    // What a mux tells is a hint to look again, so one too many is fine.
    let asked = Instant::now();
    while following.next(Duration::from_millis(300)) != Ok(None) {
        assert!(asked.elapsed() < Duration::from_secs(5), "it never rests");
    }
    let asked = Instant::now();
    assert_eq!(following.next(Duration::from_millis(300)), Ok(None));
    assert!(asked.elapsed() < Duration::from_secs(2));

    started(bench, &arena, &id);
    awaited(&mut *following, &id, Changed::Started);
    bench.report(&arena, &id, ProgramStatus::Blocked(BlockedOn::Permission));
    awaited(&mut *following, &id, Changed::Status);
    // A session that ran before the following began is told of as well.
    bench.report(&arena, &before, ProgramStatus::Working);
    awaited(&mut *following, &before, Changed::Status);
    bench.end(&arena, &id);
    awaited(&mut *following, &id, Changed::Ended);
    bench.mux().forget(&arena, &id).unwrap();
    awaited(&mut *following, &id, Changed::Forgotten);
    bench.mux().stop(&arena, &before).unwrap();
    awaited(&mut *following, &before, Changed::Ended);
}

fn an_arena_that_cannot_be_reached_is_neither_viewed_nor_followed(bench: &mut dyn MuxBench) {
    let gone = bench.unreachable_arena();
    let id = summon(42, SENTINEL);
    // A look at a session that can be reached, to type with elsewhere.
    let arena = bench.arena();
    started(bench, &arena, &id);
    bench.show(&arena, &id, Shown::EmptyInput);
    let seen = bench.mux().view(&arena, &id).seen.expect("the screen");

    let view = in_time(|| bench.mux().view(&gone, &id));
    assert!(
        matches!(view.state, SessionState::Unknown { .. }),
        "{view:?}"
    );
    assert_eq!(view.status.what, ProgramStatus::Unknown);
    assert_eq!(view.attached.what, Attached::Unknown);
    assert_eq!(view.input.what, InputBox::Unknown);
    assert_eq!(view.dialog.what, Dialog::Unknown);
    unreachable(in_time(|| bench.mux().screen(&gone, &id)), &gone);
    unreachable(in_time(|| bench.mux().forget(&gone, &id)), &gone);
    let typed = in_time(|| bench.mux().send_if_unchanged(&gone, &id, "Anyone?", &seen));
    unreachable(typed, &gone);
    if !bench.follows(&gone) {
        return is_not_followed(bench, &gone);
    }
    match in_time(|| bench.mux().follow(&gone)) {
        Err(MuxError::Unreachable { arena, .. }) => assert_eq!(arena, gone),
        Err(other) => panic!("{gone} cannot be reached, got: {other}"),
        Ok(_) => panic!("{gone} cannot be reached and was followed"),
    }
}
