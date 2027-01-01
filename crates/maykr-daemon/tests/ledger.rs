//! The ledger of a Project as a file in the daemon's state tree: it passes
//! the Ledger contract, outlives the daemon, and never takes a file it
//! cannot read for an empty ledger.

mod scratch;

use std::fs;
use std::os::unix::fs::PermissionsExt;

use maykr_core::harness::Choice;
use maykr_core::{
    BeadId, ChangeSeq, Intent, Ledger, LedgerError, LedgerState, SummonId, Timestamp,
};
use maykr_daemon::FileLedger;
use scratch::Scratch;

/// A ledger with the directory it lives in, which goes when the ledger does.
struct Kept {
    ledger: FileLedger,
    _scratch: Scratch,
}

impl Ledger for Kept {
    fn load(&self) -> Result<LedgerState, LedgerError> {
        self.ledger.load()
    }

    fn save(&mut self, state: &LedgerState) -> Result<(), LedgerError> {
        self.ledger.save(state)
    }
}

fn kept() -> Box<Kept> {
    let scratch = Scratch::new("ledger");
    let ledger = FileLedger::new(scratch.path().join("projects/maykr/ledger.json"));
    Box::new(Kept {
        ledger,
        _scratch: scratch,
    })
}

maykr_testkit::ledger_contract!(kept);

fn some_state() -> LedgerState {
    let mut state = LedgerState {
        cursor: ChangeSeq(7),
        ..LedgerState::default()
    };
    let summon: SummonId = "7:r3:uac@maykr".parse().expect("a summon id");
    let bead: BeadId = "maykr-1".parse().expect("a bead id");
    let at = Timestamp::from_unix_millis(1_798_000_000_000);
    state
        .intents
        .insert(summon, Intent::new(bead, "Coordinate it.", at));
    state
}

#[test]
fn a_ledger_opened_again_holds_what_the_daemon_before_it_saved() {
    let scratch = Scratch::new("ledger");
    let path = scratch.path().join("ledger.json");
    let state = some_state();
    FileLedger::new(&path).save(&state).unwrap();
    // A new value over the same file is the daemon after a restart.
    assert_eq!(FileLedger::new(&path).load().unwrap(), state);
}

#[test]
fn the_file_is_for_the_daemon_alone() {
    let scratch = Scratch::new("ledger");
    let path = scratch.path().join("state/ledger.json");
    FileLedger::new(&path).save(&some_state()).unwrap();
    let mode = fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn a_save_that_was_cut_off_leaves_the_state_before_it() {
    let scratch = Scratch::new("ledger");
    let path = scratch.path().join("ledger.json");
    let mut ledger = FileLedger::new(&path);
    let state = some_state();
    ledger.save(&state).unwrap();
    // What a daemon that died in the middle of a save leaves: half a file
    // beside the ledger, never in its place.
    fs::write(FileLedger::beside(&path), "{\"cursor\": 9, \"inte").unwrap();
    assert_eq!(ledger.load().unwrap(), state);
    // And the next save goes through all the same.
    let mut next = state.clone();
    next.cursor = ChangeSeq(8);
    ledger.save(&next).unwrap();
    assert_eq!(ledger.load().unwrap(), next);
}

#[test]
fn a_save_moves_the_new_file_into_place_and_leaves_none_beside_it() {
    let scratch = Scratch::new("ledger");
    let path = scratch.path().join("ledger.json");
    let mut ledger = FileLedger::new(&path);
    ledger.save(&some_state()).unwrap();
    // The new text is written beside the ledger and moved over it: after
    // the save the file beside is gone. A copy would leave it, and would
    // have a moment in which the ledger is half written.
    assert!(!FileLedger::beside(&path).exists());
    let names: Vec<_> = fs::read_dir(scratch.path()).unwrap().flatten().collect();
    assert_eq!(names.len(), 1, "{names:?}");
}

#[test]
fn a_file_nobody_can_read_is_not_an_empty_ledger() {
    let scratch = Scratch::new("ledger");
    let path = scratch.path().join("ledger.json");
    fs::write(&path, "not a ledger").unwrap();
    let ledger = FileLedger::new(&path);
    // Unknown stops: a cursor of 0 here would read every change again and
    // start every session a second time.
    let Err(LedgerError::Unavailable { reason }) = ledger.load() else {
        panic!("a broken file was taken for a ledger");
    };
    assert!(reason.contains("ledger.json"), "{reason}");
}

#[test]
fn a_ledger_from_before_the_watch_still_loads() {
    let scratch = Scratch::new("ledger");
    let path = scratch.path().join("ledger.json");
    fs::write(&path, "{\"format\": 1, \"cursor\": 3}").unwrap();
    // What it does not name is what a daemon that begins now has.
    let wanted = LedgerState {
        cursor: ChangeSeq(3),
        ..LedgerState::default()
    };
    assert_eq!(FileLedger::new(&path).load(), Ok(wanted));
}

#[test]
fn a_ledger_of_a_newer_daemon_is_not_read_by_an_older_one() {
    let scratch = Scratch::new("ledger");
    let path = scratch.path().join("ledger.json");
    fs::write(&path, "{\"format\": 99, \"cursor\": 3}").unwrap();
    assert!(FileLedger::new(&path).load().is_err());
}

#[test]
fn a_ledger_from_before_seats_were_taken_still_loads() {
    let scratch = Scratch::new("ledger");
    let path = scratch.path().join("ledger.json");
    // What a daemon wrote that knew no seat taken by hand.
    let old = r#"{"format": 1, "cursor": 7, "ending": {"uac@maykr": 1798000000000}}"#;
    fs::write(&path, old).unwrap();
    let state = FileLedger::new(&path).load().unwrap();
    assert_eq!(state.cursor, ChangeSeq(7));
    assert_eq!(state.ending.len(), 1);
    assert!(state.seated.is_empty());
}

/// What a daemon wrote of a seat taken by hand before it could open one
/// itself.
const TAKEN: &str = r#"{"id":"7:by-hand:uac@maykr","session":"s7","arena":"ganymede","terminal":"terminal:7","instance":"ganymede-0","program":4711,"program_name":"harness","tracker":"maykr-1","since":1798000000000}"#;

fn with_seat(seated: &str) -> String {
    format!(r#"{{"format":1,"cursor":7,"seated":{{"uac@maykr":{seated}}}}}"#)
}

#[test]
fn a_ledger_with_a_seat_taken_by_hand_still_loads() {
    let scratch = Scratch::new("ledger");
    let path = scratch.path().join("ledger.json");
    fs::write(&path, with_seat(TAKEN)).unwrap();
    let mut ledger = FileLedger::new(&path);

    let state = ledger.load().unwrap();

    let seat = "uac@maykr".parse().expect("a seat address");
    let terminal = state.seated[&seat].terminal.clone().expect("a terminal");
    assert_eq!(terminal.name, "terminal:7");
    assert_eq!(terminal.instance, "ganymede-0");
    assert_eq!(terminal.program.pid, 4711);
    assert_eq!(terminal.program.name, "harness");
    // And it is written as it was: a daemon from before reads it, as long
    // as no seat is one the daemon opened.
    ledger.save(&state).unwrap();
    let written = fs::read_to_string(&path).unwrap();
    assert!(written.contains(TAKEN), "{written}");
}

/// What a daemon wrote of a session it had opened before it kept what the
/// Slayer chose for it.
const OPENED: &str = r#"{"id":"7:opened:uac@maykr","session":"s8","arena":"ganymede","tracker":"maykr-1","since":1798000000000}"#;

#[test]
fn a_ledger_that_does_not_say_what_an_opened_session_runs_as_still_loads() {
    let scratch = Scratch::new("ledger");
    let path = scratch.path().join("ledger.json");
    let seat = "uac@maykr".parse().expect("a seat address");
    let load = |seated: &str| {
        fs::write(&path, with_seat(seated)).unwrap();
        FileLedger::new(&path).load().unwrap().seated[&seat].clone()
    };

    let before = load(OPENED);
    assert_eq!((before.terminal, before.choice), (None, None));

    // The form it has now.
    let chosen = r#""choice":{"harness":"some-agent","yolo":true}}"#;
    let talked = OPENED.replace("1798000000000}", &format!("1798000000000,{chosen}"));
    let chosen = r#""choice":{"harness":"some-agent","yolo":true,"interactive":false}}"#;
    let now = OPENED.replace("1798000000000}", &format!("1798000000000,{chosen}"));
    let choice = Choice {
        interactive: false,
        harness: "some-agent".to_owned(),
        yolo: true,
    };
    // Before there was a choice he talked with every one he opened.
    assert!(load(&talked).choice.expect("a choice").interactive);
    let read = load(&now);
    assert_eq!(read.choice, Some(choice));
    let mut state = LedgerState {
        cursor: ChangeSeq(7),
        ..LedgerState::default()
    };
    state.seated.insert(seat, read);
    FileLedger::new(&path).save(&state).unwrap();
    let written = fs::read_to_string(&path).unwrap();
    assert!(written.contains(&now), "{written}");
}

#[test]
fn a_seat_with_half_a_terminal_is_not_read_as_one_the_daemon_opened() {
    let scratch = Scratch::new("ledger");
    let path = scratch.path().join("ledger.json");
    let half = TAKEN.replace(r#""program":4711,"#, "");
    assert_ne!(half, TAKEN);
    fs::write(&path, with_seat(&half)).unwrap();

    let read = FileLedger::new(&path).load();

    // Unknown stops: a seat without a terminal is one the daemon stops.
    let Err(LedgerError::Unavailable { reason }) = read else {
        panic!("half a terminal was read: {read:?}");
    };
    assert!(reason.contains("7:by-hand:uac@maykr"), "{reason}");
}

#[test]
fn a_ledger_that_does_not_say_how_a_session_was_started_still_loads() {
    let scratch = Scratch::new("ledger");
    let path = scratch.path().join("ledger.json");
    let old = r#"{"format":1,"cursor":7,"ran":{"41:r3:uac@maykr":null}}"#;
    fs::write(&path, old).unwrap();

    let state = FileLedger::new(&path).load().unwrap();

    assert_eq!(state.ran.len(), 1);
    assert!(state.started.is_empty());
}
