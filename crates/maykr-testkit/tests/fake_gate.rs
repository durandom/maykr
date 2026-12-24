//! The in-memory gate passes the contract of the Gate facade, and gives a
//! test the handles a real gate has no verbs for.

use maykr_core::{CommitId, Gate, GateRun, GateStarted, GateStatus};
use maykr_testkit::{Crash, FakeGate, FakeGateBench};

maykr_testkit::gate_contract!(|| Box::new(FakeGateBench::new()));

fn commit(digit: char) -> CommitId {
    let text: String = std::iter::repeat_n(digit, 40).collect();
    text.parse().expect("a commit id")
}

fn run(head: char, base: char) -> GateRun {
    GateRun {
        bead: "maykr-12".parse().expect("a bead id"),
        head: commit(head),
        base: commit(base),
    }
}

#[test]
fn a_head_nothing_was_scripted_for_passes() {
    let mut gate = FakeGate::new();
    gate.start(&run('1', 'a')).unwrap();

    gate.finish_all();

    assert_eq!(gate.status(&run('1', 'a')), GateStatus::Green);
}

#[test]
fn a_test_scripts_which_head_fails_and_with_what_evidence() {
    let mut gate = FakeGate::new();
    gate.fail(&commit('1'), "gate/1.log");
    gate.start(&run('1', 'a')).unwrap();
    gate.start(&run('2', 'a')).unwrap();
    assert_eq!(gate.running(), [run('1', 'a'), run('2', 'a')]);

    gate.finish_all();

    let red = GateStatus::Red {
        evidence: "gate/1.log".to_owned(),
    };
    assert_eq!(gate.status(&run('1', 'a')), red);
    assert_eq!(gate.status(&run('2', 'a')), GateStatus::Green);
    assert_eq!(gate.running(), []);

    // Scripted to pass from now on: the old verdict stays, a new run on
    // another base passes.
    gate.pass(&commit('1'));
    gate.start(&run('1', 'b')).unwrap();
    gate.finish(&run('1', 'b'));
    assert_eq!(gate.status(&run('1', 'a')), red);
    assert_eq!(gate.status(&run('1', 'b')), GateStatus::Green);
}

#[test]
fn a_test_sees_every_run_that_was_started_once() {
    let mut gate = FakeGate::new();
    gate.start(&run('1', 'a')).unwrap();
    gate.start(&run('1', 'a')).unwrap();
    gate.start(&run('1', 'b')).unwrap();

    assert_eq!(gate.started(), [run('1', 'a'), run('1', 'b')]);
}

#[test]
fn a_clone_is_a_handle_to_the_same_runs() {
    let mut gate = FakeGate::new();
    let handle = gate.clone();
    gate.start(&run('1', 'a')).unwrap();

    handle.finish(&run('1', 'a'));

    assert_eq!(gate.status(&run('1', 'a')), GateStatus::Green);
}

#[test]
fn a_gate_that_is_back_knows_its_runs_again() {
    let mut gate = FakeGate::new();
    gate.start(&run('1', 'a')).unwrap();
    gate.make_unavailable();
    assert!(gate.start(&run('2', 'a')).is_err());

    gate.make_available();

    assert_eq!(gate.status(&run('1', 'a')), GateStatus::Running);
    assert_eq!(gate.start(&run('2', 'a')), Ok(GateStarted::New));
}

#[test]
fn a_started_run_is_a_side_effect_a_crash_can_follow() {
    let crash = Crash::new();
    let mut gate = FakeGate::new().crashing(&crash);
    crash.after(1);

    let died = Crash::catch(|| gate.start(&run('1', 'a')));

    assert!(died.is_err());
    // The run was started all the same, and starting again finds it.
    assert_eq!(gate.status(&run('1', 'a')), GateStatus::Running);
    assert_eq!(gate.start(&run('1', 'a')), Ok(GateStarted::AlreadyExists));
    assert_eq!(crash.effects(), 1);
}
