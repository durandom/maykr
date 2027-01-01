//! The contract of the Ledger facade (`maykr_core::Ledger`): what every ledger
//! must do, the in-memory fake and a real adapter alike.
//!
//! Each case is one behaviour. `ledger_contract!` turns every case into a
//! test of its own:
//!
//! ```text
//! maykr_testkit::ledger_contract!(|| Box::new(MyLedger::new()));
//! ```
//!
//! The expression is called once per case and must give a new ledger nothing
//! was saved to.

use maykr_core::harness::Choice;
use maykr_core::{
    BeadId, ChangeSeq, Fact, FactIntent, InboxKind, Intent, Ledger, LedgerState, Pointer, Reaction,
    ReactionIntent, Receipt, Refused, Rest, RuleId, SessionEnd, Stall, Stalled, SummonId,
    Timestamp, ToldOfSilence, Watched,
};

/// Lists the cases once; see `bead_contract`.
macro_rules! cases {
    ($($name:ident),+ $(,)?) => {
        /// Every case of the contract, by name.
        pub const CASES: &[(&str, fn(&mut dyn Ledger))] = &[
            $((stringify!($name), $name)),+
        ];

        /// Expands to one test per case of the Ledger contract. The argument
        /// is an expression that can be called without arguments and gives a
        /// new ledger in a box.
        #[macro_export]
        macro_rules! ledger_contract {
            ($make:expr) => {
                $(
                    #[test]
                    fn $name() {
                        $crate::ledger_contract::run_case(stringify!($name), &mut *($make)());
                    }
                )+
            };
        }
    };
}

cases![
    a_new_ledger_holds_nothing,
    save_keeps_cursor_intents_and_attempts_together,
    an_intent_comes_back_with_everything_it_carried,
    what_was_seen_of_a_session_comes_back,
    save_puts_the_new_state_in_place_of_the_old,
    load_changes_nothing,
    saving_the_same_state_again_is_harmless,
];

/// Runs one case of the contract against a new ledger. Panics when the
/// ledger breaks the contract, and when there is no case of that name.
pub fn run_case(name: &str, ledger: &mut dyn Ledger) {
    let Some((_, case)) = CASES.iter().find(|(case, _)| *case == name) else {
        panic!("the Ledger contract has no case {name:?}");
    };
    case(ledger);
}

// What the cases share.

const T0: Timestamp = Timestamp::from_unix_millis(1_798_000_000_000);

const fn t(seconds: u64) -> Timestamp {
    Timestamp::from_unix_millis(T0.unix_millis() + seconds * 1000)
}

fn bead(text: &str) -> BeadId {
    text.parse().expect("a bead id")
}

fn rule(text: &str) -> RuleId {
    text.parse().expect("a rule id")
}

fn summon(text: &str) -> SummonId {
    text.parse().expect("a summon id")
}

/// A state with a cursor, two intents and attempts on two beads.
fn some_state() -> LedgerState {
    let mut state = LedgerState {
        cursor: ChangeSeq(42),
        ..LedgerState::default()
    };
    state.intents.insert(
        summon("41:r3:uac@maykr"),
        Intent::new(bead("maykr-1"), "Coordinate it.", t(1)),
    );
    state.intents.insert(
        summon("42:r4-assign:sentinel@maykr/maykr-12"),
        Intent::new(bead("maykr-12"), "Claim it and do the work.", t(2)),
    );
    let first = state.attempts.entry(bead("maykr-1")).or_default();
    first.insert(rule("r3"), 1);
    let second = state.attempts.entry(bead("maykr-12")).or_default();
    second.insert(rule("r4-assign"), 2);
    second.insert(rule("r7"), 1);
    state.reactions.push(ReactionIntent::new(
        ChangeSeq(40),
        Reaction::StopSession {
            bead: bead("maykr-12"),
        },
        "The Slayer put a hold on it.",
        t(3),
    ));
    state.reactions.push(ReactionIntent::new(
        ChangeSeq(42),
        Reaction::NotifySlayer {
            bead: bead("maykr-1"),
            kind: InboxKind::Notice,
        },
        "A lease ran out.",
        t(4),
    ));
    state.facts.push(FactIntent {
        bead: bead("maykr-12"),
        fact: Fact::SessionEnded {
            seat: "sentinel@maykr/maykr-12".parse().expect("a seat address"),
            end: SessionEnd::Crashed,
        },
        at: t(5),
        after: ChangeSeq(42),
    });
    if let Some(told) = state.reactions.first_mut() {
        told.deadline = Some(t(700));
        told.told = true;
    }
    // A landing that is under way, on the base it was begun on.
    let commit = |digit: char| -> maykr_core::CommitId {
        let text: String = std::iter::repeat_n(digit, 40).collect();
        text.parse().expect("a commit id")
    };
    let mut landing = ReactionIntent::new(
        ChangeSeq(43),
        Reaction::Land {
            bead: bead("maykr-12"),
            head: commit('1'),
        },
        "The gate is green.",
        t(6),
    );
    landing.base = Some(commit('a'));
    state.reactions.push(landing);
    state.closing.push(bead("maykr-11"));
    state.offered.insert(bead("maykr-12"), commit('1'));
    state.expired.insert(bead("maykr-1"), t(600));
    // Two heads the gate cannot start on, one of them for a fault of its own.
    let missing = maykr_core::Stuck {
        reason: "the head is not there".to_owned(),
        fault_since: None,
        told: false,
        prompts: 2,
        woken_for: Some(ChangeSeq(41)),
    };
    let fault = maykr_core::Stuck {
        reason: "the gate is not available".to_owned(),
        fault_since: Some(t(7)),
        told: true,
        ..maykr_core::Stuck::default()
    };
    state.stuck.insert(bead("maykr-12"), missing);
    state.stuck.insert(bead("maykr-13"), fault);
    let seat: maykr_core::SeatAddress = "uac@maykr".parse().expect("a seat address");
    let handled = state.handled.entry(seat.clone()).or_default();
    handled.extend([ChangeSeq(7), ChangeSeq(30)]);
    state.mail_woken.insert(seat.clone(), ChangeSeq(31));
    state.ending.insert(seat, t(8));
    for (bead, until, told) in [("maykr-12", None, false), ("maykr-13", Some(t(900)), true)] {
        let seat: maykr_core::SeatAddress = format!("sentinel@maykr/{bead}")
            .parse()
            .expect("a seat address");
        let kept = maykr_core::KeptWorktree { until, told };
        state.worktrees.insert(seat, kept);
    }
    state.hops.insert(bead("maykr-12"), 3);
    // A seat the Slayer took by hand, with the terminal that holds it.
    let taken = maykr_core::Seated {
        id: summon("41:by-hand:pm@maykr"),
        session: "s7".parse().expect("a session id"),
        arena: "ganymede".parse().expect("an arena name"),
        terminal: Some(maykr_core::TerminalId {
            name: "terminal:7".to_owned(),
            instance: "ganymede-0".to_owned(),
            program: maykr_core::Program {
                pid: 4711,
                name: "harness".to_owned(),
            },
        }),
        tracker: bead("maykr-1"),
        since: t(9),
        choice: None,
    };
    let seat = "pm@maykr".parse().expect("a seat address");
    state.seated.insert(seat, taken);
    // And one the daemon opened for the Slayer: no terminal of his holds it.
    let opened = maykr_core::Seated {
        id: summon("41:opened:uac@maykr"),
        session: "s8".parse().expect("a session id"),
        arena: "ganymede".parse().expect("an arena name"),
        terminal: None,
        tracker: bead("maykr-1"),
        since: t(10),
        choice: Some(Choice {
            interactive: true,
            harness: "some-agent".to_owned(),
            yolo: true,
        }),
    };
    let seat = "uac@maykr".parse().expect("a seat address");
    state.seated.insert(seat, opened);
    let cut_off = "second-arena".parse().expect("the name of an Arena");
    state.unreachable.insert(cut_off);
    let refuses = "third-arena".parse().expect("the name of an Arena");
    let why = "the terminal \"notes\" is none of this mux".to_owned();
    state.refused.insert(refuses, why);
    // One that runs, and one the mux has had nothing of for a while.
    state.ran.insert(summon("41:r3:uac@maykr"), None);
    let gone = summon("42:r4-assign:sentinel@maykr/maykr-12");
    state.ran.insert(gone.clone(), Some(t(11)));
    // How the one was started, and the other, of which less is known.
    let all = maykr_core::StartedAs {
        at: t(4),
        harness: Some("some-agent".to_owned()),
        model: Some("large".to_owned()),
        effort: Some("high".to_owned()),
    };
    let little = maykr_core::StartedAs {
        at: t(5),
        harness: None,
        model: None,
        effort: None,
    };
    state.started.insert(summon("41:r3:uac@maykr"), all);
    state.started.insert(gone, little);
    state
}

fn a_new_ledger_holds_nothing(ledger: &mut dyn Ledger) {
    let state = ledger.load().unwrap();
    assert_eq!(state.cursor, ChangeSeq(0));
    assert!(state.intents.is_empty());
    assert!(state.attempts.is_empty());
    assert!(state.reactions.is_empty());
    assert_eq!(state, LedgerState::default());
}

/// The essential property, as far as a single save shows it: what is saved
/// in one step is read back as one state.
fn save_keeps_cursor_intents_and_attempts_together(ledger: &mut dyn Ledger) {
    let state = some_state();
    ledger.save(&state).unwrap();
    assert_eq!(ledger.load().unwrap(), state);
}

fn an_intent_comes_back_with_everything_it_carried(ledger: &mut dyn Ledger) {
    let mut state = LedgerState::default();
    let pending = Intent::new(bead("maykr-1"), "Coordinate it.", t(1));
    let received = Intent {
        starts: 2,
        fired_at: Some(t(5)),
        receipt: Some(Receipt {
            session: "s-7".parse().expect("a session id"),
            at: t(6),
        }),
        ..Intent::new(bead("maykr-12"), "Claim it and do the work.", t(2))
    };
    let refused = Intent {
        starts: 1,
        fired_at: Some(t(7)),
        refused: Some(Refused::OwnedByOther {
            owner: "sentinel@maykr/maykr-13".parse().expect("a seat address"),
        }),
        ..Intent::new(bead("maykr-13"), "Claim it and do the work.", t(3))
    };
    let stalled = Intent {
        starts: 1,
        fired_at: Some(t(8)),
        stalled: Some(Stalled {
            why: Stall::ReceiptOverdue,
            since: t(900),
        }),
        ..Intent::new(bead("maykr-14"), "Fix it.", t(4))
    };
    let pointed = Intent {
        fired_at: Some(t(70)),
        pointer: Some(Pointer {
            since: t(9),
            typed: 2,
            last: Some(t(70)),
        }),
        stalled: Some(Stalled {
            why: Stall::NotDelivered,
            since: t(200),
        }),
        ..Intent::new(bead("maykr-15"), "Coordinate it.", t(9))
    };
    // Every reason a summon can stand still for has its place.
    let crowded = Intent {
        at_cap: true,
        ..Intent::new(bead("maykr-18"), "Claim it and do the work.", t(13))
    };
    let spent = Intent {
        starts: 3,
        fired_at: Some(t(80)),
        stalled: Some(Stalled {
            why: Stall::StartsSpent,
            since: t(90),
        }),
        ..Intent::new(bead("maykr-16"), "Claim it and do the work.", t(10))
    };
    let nobody = Intent {
        stalled: Some(Stalled {
            why: Stall::NoSeat,
            since: t(12),
        }),
        ..Intent::new(bead("maykr-17"), "Claim it and do the work.", t(11))
    };
    state
        .intents
        .insert(summon("6:r7:sentinel@maykr/maykr-16"), spent);
    state
        .intents
        .insert(summon("7:r4-assign:ghost@maykr/maykr-17"), nobody);
    state
        .intents
        .insert(summon("8:r4-assign:sentinel@maykr/maykr-18"), crowded);
    state.intents.insert(summon("5:r3:uac@maykr"), pointed);
    state.intents.insert(summon("1:r3:uac@maykr"), pending);
    state
        .intents
        .insert(summon("2:r4-assign:sentinel@maykr/maykr-12"), received);
    state
        .intents
        .insert(summon("3:r4-assign:sentinel@maykr/maykr-13"), refused);
    state
        .intents
        .insert(summon("4:r8-gate-red:sentinel@maykr/maykr-14"), stalled);

    ledger.save(&state).unwrap();

    assert_eq!(ledger.load().unwrap(), state);
}

fn what_was_seen_of_a_session_comes_back(ledger: &mut dyn Ledger) {
    let mut state = LedgerState::default();
    let at_work = Watched {
        brief: t(1),
        looked: t(60),
        rest: None,
        reminded: None,
        told: None,
    };
    let silent = |told| Watched {
        rest: Some(Rest {
            stamp: "1798000000123456000".to_owned(),
            since: t(70),
        }),
        reminded: Some(t(190)),
        told: Some(told),
        ..at_work.clone()
    };
    let why = "it waits for a permission".to_owned();
    for (bead, watched) in [
        ("maykr-12", at_work.clone()),
        ("maykr-13", silent(ToldOfSilence::Coordinator)),
        ("maykr-14", silent(ToldOfSilence::Slayer { why })),
    ] {
        let seat = format!("sentinel@maykr/{bead}").parse();
        state.watched.insert(seat.expect("a seat address"), watched);
    }

    ledger.save(&state).unwrap();

    assert_eq!(ledger.load().unwrap(), state);
}

fn save_puts_the_new_state_in_place_of_the_old(ledger: &mut dyn Ledger) {
    ledger.save(&some_state()).unwrap();

    // A later state: the cursor moved on, one intent is gone, one is new.
    let mut later = LedgerState {
        cursor: ChangeSeq(50),
        ..LedgerState::default()
    };
    later.intents.insert(
        summon("50:r9:uac@maykr"),
        Intent::new(bead("maykr-12"), "See what is ready next.", t(9)),
    );
    ledger.save(&later).unwrap();

    // Nothing of the first state is left: no intent, no attempt, no
    // reaction.
    assert_eq!(ledger.load().unwrap(), later);
}

fn load_changes_nothing(ledger: &mut dyn Ledger) {
    let state = some_state();
    ledger.save(&state).unwrap();
    for _ in 0..3 {
        assert_eq!(ledger.load().unwrap(), state);
    }
}

fn saving_the_same_state_again_is_harmless(ledger: &mut dyn Ledger) {
    let state = some_state();
    for _ in 0..3 {
        ledger.save(&state).unwrap();
    }
    assert_eq!(ledger.load().unwrap(), state);
}
