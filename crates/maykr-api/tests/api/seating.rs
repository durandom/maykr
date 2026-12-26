//! The mux of a Project also lists the terminal the Slayer sits in, as the
//! running session of the seat he took. It is looked at and typed into
//! through the Terminals facade, and nothing in it is started or stopped.
//! A session the daemon opened for him is one of the mux's own.

use maykr_api::Seating;
use maykr_core::{
    Attached, BeadId, LaunchSpec, LedgerState, Mux, MuxError, Seated, SessionState, Source,
    SummonId, Switched, TerminalId, Terminals,
};
use maykr_testkit::mux_contract::Shown;
use maykr_testkit::{FakeMux, FakeTerminals};

use super::{ganymede, parsed, t, triton, uac};

const NAME: &str = "terminal:1";
const PROGRAM: u32 = 4711;
const POINTER: &str = "A new summon waits for your seat.";

fn tracker() -> BeadId {
    parsed("maykr-1")
}

/// A mux, the terminals of its Arenas, and the Slayer in one of them: his
/// program runs in the terminal `NAME` on ganymede.
struct Bench {
    inner: FakeMux,
    terminals: FakeTerminals,
    found: TerminalId,
    /// The id his session is listed under.
    id: SummonId,
}

fn bench() -> Bench {
    let terminals = FakeTerminals::new();
    terminals.open(&ganymede(), NAME, PROGRAM);
    let found = terminals.find(&ganymede(), NAME, &[PROGRAM]);
    Bench {
        inner: FakeMux::new(),
        found: found.expect("the arena answers").expect("the terminal"),
        terminals,
        id: parsed("7:by-hand:uac@maykr"),
    }
}

impl Bench {
    /// The ledger of a Project whose coordinating seat the Slayer took.
    fn ledger(&self) -> LedgerState {
        let mut ledger = LedgerState::default();
        let taken = Seated {
            id: self.id.clone(),
            session: parsed("h-1"),
            arena: ganymede(),
            terminal: Some(self.found.clone()),
            tracker: tracker(),
            since: t(0),
            choice: None,
        };
        ledger.seated.insert(uac(), taken);
        ledger
    }

    /// The mux as the daemon opens it for the Project.
    fn mux(&self) -> Seating<FakeMux> {
        let terminals: Box<dyn Terminals> = Box::new(self.terminals.clone());
        Seating::new(self.inner.clone(), Some(terminals), Some(&self.ledger()))
    }

    fn typed(&self) -> Vec<String> {
        self.terminals.sent(&ganymede(), NAME)
    }
}

#[test]
fn a_taken_seat_is_listed_as_a_running_session_of_its_seat_beside_the_others() {
    let b = bench();
    let own: SummonId = parsed("3:r4-assign:sentinel@maykr/maykr-2");
    let spec = LaunchSpec::for_summon(&own, &parsed("maykr-2"));
    b.inner
        .clone()
        .start(&ganymede(), &own, &spec)
        .expect("start");

    let listed = b.mux().list(&ganymede()).expect("the arena answers");

    let by_hand = listed.iter().find(|session| session.id == b.id);
    let by_hand = by_hand.expect("the terminal is listed");
    assert!(by_hand.running);
    assert_eq!(by_hand.spec.seat, uac());
    assert_eq!(by_hand.spec.bead, tracker());
    assert!(listed.iter().any(|session| session.id == own));
    assert_eq!(b.mux().state(&ganymede(), &b.id), SessionState::Running);
    // In another Arena it is not.
    assert_eq!(b.mux().list(&triton()), Ok(Vec::new()));
    assert_eq!(b.mux().state(&triton(), &b.id), SessionState::Absent);
}

#[test]
fn a_closed_terminal_is_not_listed_and_is_absent() {
    let b = bench();
    b.terminals.close(&ganymede(), NAME);

    assert_eq!(b.mux().list(&ganymede()), Ok(Vec::new()));
    assert_eq!(b.mux().state(&ganymede(), &b.id), SessionState::Absent);
}

#[test]
fn a_terminal_a_restarted_server_brought_back_is_not_listed() {
    let b = bench();
    b.terminals.restart(&ganymede());

    assert_eq!(b.mux().list(&ganymede()), Ok(Vec::new()));
}

#[test]
fn while_the_terminal_cannot_be_asked_about_the_arena_does_not_say_what_runs() {
    let b = bench();
    b.terminals.make_unreachable(&ganymede());

    // The mux itself answers. Whether the seat is filled is not known:
    // so nothing is, and nothing is started for it.
    let listed = b.mux().list(&ganymede());

    assert!(matches!(listed, Err(MuxError::Unreachable { .. })));
    let state = b.mux().state(&ganymede(), &b.id);
    assert!(matches!(state, SessionState::Unknown { .. }));
}

#[test]
fn without_terminals_to_ask_a_taken_seat_is_unknown_and_not_free() {
    let b = bench();
    let mux = Seating::new(b.inner.clone(), None, Some(&b.ledger()));

    assert!(matches!(
        mux.list(&ganymede()),
        Err(MuxError::Unreachable { .. })
    ));
}

#[test]
fn the_view_of_a_taken_seat_never_says_that_nobody_looks() {
    let b = bench();
    // The fake says that no client shows the terminal.
    let own = b.terminals.view(&ganymede(), &b.found);
    assert_eq!(own.attached.what, Attached::No);

    let view = b.mux().view(&ganymede(), &b.id);

    assert_eq!(view.state, SessionState::Running);
    assert_eq!(view.attached.source, Source::Nobody);
    assert_eq!(view.attached.what, Attached::Unknown);
    // The rest is what the terminal shows.
    assert_eq!(view.input, own.input);
    assert_eq!(view.seen, own.seen);
}

#[test]
fn a_text_is_typed_into_the_terminal_only_while_it_stands_as_it_was_seen() {
    let b = bench();
    let mut mux = b.mux();
    let seen = mux.view(&ganymede(), &b.id).seen.expect("seen");

    let sent = mux.send_if_unchanged(&ganymede(), &b.id, POINTER, &seen);
    assert_eq!(sent, Ok(maykr_core::Sent::Typed));
    assert_eq!(b.typed(), [POINTER]);

    // The Slayer begins to type.
    b.terminals.show(&ganymede(), NAME, Shown::Draft);
    let seen_before = seen;
    let sent = mux.send_if_unchanged(&ganymede(), &b.id, POINTER, &seen_before);
    assert_eq!(sent, Ok(maykr_core::Sent::Changed));
    assert_eq!(b.typed(), [POINTER]);

    // And closes the terminal.
    b.terminals.close(&ganymede(), NAME);
    let sent = mux.send_if_unchanged(&ganymede(), &b.id, POINTER, &seen_before);
    assert_eq!(sent, Err(MuxError::NotRunning { id: b.id.clone() }));
}

#[test]
fn nothing_is_typed_blindly_started_stopped_or_forgotten_in_a_taken_seat() {
    let b = bench();
    let mut mux = b.mux();
    let spec = LaunchSpec::for_summon(&b.id, &tracker());

    assert!(mux.send(&ganymede(), &b.id, POINTER).is_err());
    assert!(mux.start(&ganymede(), &b.id, &spec).is_err());
    assert!(mux.stop(&ganymede(), &b.id).is_err());
    assert_eq!(mux.forget(&ganymede(), &b.id), Ok(()));

    assert_eq!(b.typed(), Vec::<String>::new());
    assert_eq!(b.inner.started(), []);
    assert_eq!(b.inner.stopped(), []);
    assert_eq!(mux.state(&ganymede(), &b.id), SessionState::Running);
}

#[test]
fn the_mux_below_is_not_asked_to_act_on_a_taken_seat() {
    let b = bench();
    let mut mux = b.mux();
    let spec = LaunchSpec::for_summon(&b.id, &tracker());
    // It would say that its Arena is away. It is not asked: the terminal
    // is no session of its own, and the refusal is the daemon's.
    b.inner.make_unreachable(&ganymede());
    let refused = |done: Result<(), MuxError>| matches!(done, Err(MuxError::Failed { .. }));

    assert!(refused(mux.send(&ganymede(), &b.id, POINTER)));
    assert!(refused(mux.start(&ganymede(), &b.id, &spec).map(|_| ())));
    assert!(refused(mux.stop(&ganymede(), &b.id)));
    assert!(refused(mux.screen(&ganymede(), &b.id).map(|_| ())));
    assert_eq!(mux.forget(&ganymede(), &b.id), Ok(()));

    assert_eq!(b.typed(), Vec::<String>::new());
}

/// The Slayer opened that terminal himself: the daemon neither knows an app
/// that has it nor takes him there.
#[test]
fn a_seat_taken_by_hand_is_not_gone_to() {
    let b = bench();
    b.inner.shows(&ganymede(), &["laptop"]);

    let answer = b.mux().switch_to(&ganymede(), &b.id, Some("block-7"));

    let why = "the Slayer sits in that terminal".to_owned();
    assert_eq!(answer, Ok(Switched::No { why }));
    // The mux below knows of no such session, and is not asked.
    assert_eq!(b.inner.switched(), []);

    // He sits there and nowhere else: in another Arena the mux answers.
    let answer = b.mux().switch_to(&triton(), &b.id, None);
    assert!(matches!(answer, Ok(Switched::No { .. })), "{answer:?}");
    assert_eq!(b.inner.switched(), [(triton(), b.id.clone(), None)]);
}

#[test]
fn every_other_session_goes_straight_through() {
    let b = bench();
    let mut mux = b.mux();
    let own: SummonId = parsed("3:r4-assign:sentinel@maykr/maykr-2");
    let spec = LaunchSpec::for_summon(&own, &parsed("maykr-2"));

    mux.start(&ganymede(), &own, &spec).expect("start");
    mux.send(&ganymede(), &own, POINTER).expect("send");
    assert_eq!(b.inner.sent(&ganymede(), &own), [POINTER]);
    assert_eq!(mux.view(&ganymede(), &own), b.inner.view(&ganymede(), &own));
    b.inner.shows(&ganymede(), &["laptop"]);
    let shown = mux.switch_to(&ganymede(), &own, Some("block-7"));
    assert!(matches!(shown, Ok(Switched::Yes { .. })), "{shown:?}");
    let asked = (ganymede(), own.clone(), Some("block-7".to_owned()));
    assert_eq!(b.inner.switched(), [asked]);
    mux.stop(&ganymede(), &own).expect("stop");
    assert_eq!(b.inner.stopped(), [(ganymede(), own)]);
}

#[test]
fn a_mux_that_cannot_be_asked_says_so_whatever_sits_by_hand() {
    let b = bench();
    b.inner.make_unreachable(&ganymede());

    assert!(matches!(
        b.mux().list(&ganymede()),
        Err(MuxError::Unreachable { .. })
    ));
}

/// The daemon opened a session for the coordinating seat: it runs in the
/// mux below, and the ledger holds the seat as filled by it. Gives that
/// ledger and the id of the session.
fn opened(b: &Bench) -> (LedgerState, SummonId) {
    let id: SummonId = parsed("7:opened:uac@maykr");
    let spec = LaunchSpec::for_summon(&id, &tracker());
    (b.inner.clone())
        .start(&ganymede(), &id, &spec)
        .expect("start");
    let mut ledger = LedgerState::default();
    let filled = Seated {
        id: id.clone(),
        session: parsed("o-1"),
        arena: ganymede(),
        terminal: None,
        tracker: tracker(),
        since: t(0),
        choice: None,
    };
    ledger.seated.insert(uac(), filled);
    (ledger, id)
}

#[test]
fn a_session_the_daemon_opened_is_listed_once_also_without_terminals_to_ask() {
    let b = bench();
    let (ledger, id) = opened(&b);
    // This daemon has no hand on a terminal it did not start.
    let mux = Seating::new(b.inner.clone(), None, Some(&ledger));

    let listed = mux.list(&ganymede()).expect("the arena answers");

    let ids: Vec<&SummonId> = listed.iter().map(|session| &session.id).collect();
    assert_eq!(ids, [&id]);
    assert!(listed[0].running);
    assert_eq!(mux.state(&ganymede(), &id), SessionState::Running);
}

#[test]
fn a_session_the_daemon_opened_is_typed_into_looked_at_and_stopped_as_its_own() {
    let b = bench();
    let (ledger, id) = opened(&b);
    let terminals: Box<dyn Terminals> = Box::new(b.terminals.clone());
    let mut mux = Seating::new(b.inner.clone(), Some(terminals), Some(&ledger));

    // The mux says who looks at it: nothing of the Slayer's terminals does.
    assert_eq!(mux.view(&ganymede(), &id), b.inner.view(&ganymede(), &id));
    let seen = mux.view(&ganymede(), &id).seen.expect("seen");
    let sent = mux.send_if_unchanged(&ganymede(), &id, POINTER, &seen);
    assert_eq!(sent, Ok(maykr_core::Sent::Typed));
    mux.send(&ganymede(), &id, POINTER).expect("send");
    assert_eq!(b.inner.sent(&ganymede(), &id), [POINTER, POINTER]);
    assert!(mux.screen(&ganymede(), &id).is_ok());
    // And gone to: that is what the Slayer had it opened for.
    b.inner.shows(&ganymede(), &["laptop"]);
    let shown = mux.switch_to(&ganymede(), &id, None);
    assert!(matches!(shown, Ok(Switched::Yes { .. })), "{shown:?}");
    mux.stop(&ganymede(), &id).expect("stop");
    assert_eq!(b.inner.stopped(), [(ganymede(), id.clone())]);
    assert_eq!(b.inner.state(&ganymede(), &id), SessionState::Absent);
    // Nothing of it is left to forget, and that is fine.
    mux.forget(&ganymede(), &id).expect("forget");
    assert_eq!(b.typed(), Vec::<String>::new());
}
