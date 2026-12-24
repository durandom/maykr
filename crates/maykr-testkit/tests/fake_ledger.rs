//! The in-memory ledger passes the contract of the Ledger facade, survives
//! whoever wrote to it, and fails a save when a test says so.

use maykr_core::{ChangeSeq, Intent, Ledger, LedgerError, LedgerState, Timestamp};
use maykr_testkit::{Crash, FakeLedger};

maykr_testkit::ledger_contract!(|| Box::new(FakeLedger::new()));

const T0: Timestamp = Timestamp::from_unix_millis(1_798_000_000_000);

/// A state whose cursor is `cursor`, with one intent derived from that change.
fn state(cursor: u64) -> LedgerState {
    let mut state = LedgerState {
        cursor: ChangeSeq(cursor),
        ..LedgerState::default()
    };
    let id = format!("{cursor}:r3:uac@maykr")
        .parse()
        .expect("a summon id");
    let bead = "maykr-1".parse().expect("a bead id");
    state
        .intents
        .insert(id, Intent::new(bead, "Coordinate it.", T0));
    state
}

#[test]
fn what_was_saved_outlives_the_handle_that_saved_it() {
    let kept = FakeLedger::new();
    let mut given = kept.clone();
    given.save(&state(7)).unwrap();
    drop(given);

    assert_eq!(kept.load().unwrap(), state(7));
    // A new handle, as a rebuilt engine would hold it.
    assert_eq!(kept.clone().load().unwrap(), state(7));
}

#[test]
fn a_save_that_fails_leaves_cursor_and_intents_as_they_were() {
    let mut ledger = FakeLedger::new();
    ledger.save(&state(7)).unwrap();

    ledger.fail_on_save(1);
    let failed = ledger.save(&state(8));

    assert!(matches!(failed, Err(LedgerError::Unavailable { .. })));
    // Neither the new cursor nor the new intent: one step, or nothing.
    assert_eq!(ledger.load().unwrap(), state(7));
    assert_eq!(ledger.saved(), 1);
}

#[test]
fn the_save_that_fails_is_the_one_named_and_only_that_one() {
    let mut ledger = FakeLedger::new();
    ledger.fail_on_save(3);

    assert_eq!(ledger.save(&state(1)), Ok(()));
    assert_eq!(ledger.save(&state(2)), Ok(()));
    assert!(ledger.save(&state(3)).is_err());
    assert_eq!(ledger.state(), state(2));
    assert_eq!(ledger.save(&state(4)), Ok(()));
    assert_eq!(ledger.save(&state(5)), Ok(()));
    assert_eq!(ledger.state(), state(5));
    assert_eq!(ledger.saved(), 4);
}

#[test]
fn a_test_puts_an_older_state_back() {
    let mut ledger = FakeLedger::new();
    ledger.save(&state(9)).unwrap();
    ledger.set(state(3));
    assert_eq!(ledger.load().unwrap(), state(3));
}

#[test]
fn a_crash_after_a_save_leaves_what_was_saved() {
    let crash = Crash::new();
    let ledger = FakeLedger::new().crashing(&crash);
    crash.after(1);

    let mut doomed = ledger.clone();
    let crashed = Crash::catch(move || {
        doomed.save(&state(7)).unwrap();
        // Never reached.
        doomed.save(&state(8)).unwrap();
    });

    assert!(crashed.is_err());
    assert_eq!(ledger.state(), state(7));
    assert!(!crash.is_armed(), "it comes once");
}

#[test]
fn a_failed_save_is_no_side_effect() {
    let crash = Crash::new();
    let mut ledger = FakeLedger::new().crashing(&crash);
    ledger.fail_on_save(1);
    assert!(ledger.save(&state(1)).is_err());
    assert_eq!(crash.effects(), 0);
    ledger.save(&state(1)).unwrap();
    assert_eq!(crash.effects(), 1);
}

#[test]
fn a_crash_that_was_called_off_does_not_come() {
    let crash = Crash::new();
    let mut ledger = FakeLedger::new().crashing(&crash);
    crash.after(1);
    crash.disarm();
    assert!(!crash.is_armed());
    assert_eq!(Crash::catch(|| ledger.save(&state(1))), Ok(Ok(())));
    assert_eq!(crash.effects(), 1);
}

#[test]
fn any_other_panic_goes_through_the_catch() {
    let caught = std::panic::catch_unwind(|| Crash::catch(|| panic!("a failed assertion")));
    let payload = caught.expect_err("the panic is not swallowed");
    assert_eq!(payload.downcast_ref::<&str>(), Some(&"a failed assertion"));
}
