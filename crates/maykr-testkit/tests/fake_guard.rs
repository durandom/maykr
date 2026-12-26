//! The in-memory guard passes the contract of the Guard facade, and gives a
//! test the handles a real guard has no verbs for.

use maykr_core::Guard;
use maykr_core::guard::{NoAnswer, Question, Verdict};
use maykr_testkit::{FakeGuard, FakeGuardBench};

maykr_testkit::guard_contract!(|| Box::new(FakeGuardBench::new()));

#[test]
fn a_clone_is_a_handle_to_the_same_guard_and_silence_can_be_undone() {
    let kept = FakeGuard::new();
    let given: Box<dyn Guard> = Box::new(kept.clone());
    let question = Question {
        command: "git status".to_owned(),
        dir: "/work".into(),
    };

    kept.fail_with(Some("the test took it away"));
    let silence = NoAnswer {
        reason: "the test took it away".to_owned(),
    };
    assert_eq!(given.ask(&question), Err(silence));
    kept.fail_with(None);

    assert_eq!(given.ask(&question), Ok(Verdict::Go));
    assert_eq!(kept.asked(), [question.clone(), question]);
}
