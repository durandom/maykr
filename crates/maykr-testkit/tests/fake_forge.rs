//! The in-memory forge passes the contract of the Forge facade, and gives a
//! test the handles a real forge has no verbs for.

use maykr_core::{BeadId, CommitId, Forge, ForgeError, LandingResult};
use maykr_testkit::{Crash, FakeForge, FakeForgeBench};

maykr_testkit::forge_contract!(|| Box::new(FakeForgeBench::new()));

fn commit(digit: char) -> CommitId {
    let text: String = std::iter::repeat_n(digit, 40).collect();
    text.parse().expect("a commit id")
}

fn bead(text: &str) -> BeadId {
    text.parse().expect("a bead id")
}

#[test]
fn a_head_nothing_was_scripted_for_lands_and_the_test_sees_it() {
    let mut forge = FakeForge::new();
    let onto = forge.base().unwrap();

    let result = forge.land(&bead("maykr-12"), &commit('1'), &onto);

    let tip = forge.tip();
    assert_eq!(
        result,
        Ok(LandingResult::Landed {
            commit: tip.clone()
        })
    );
    assert_eq!(forge.landings(), [(bead("maykr-12"), commit('1'), tip)]);
}

#[test]
fn a_test_scripts_a_conflict_and_a_refusal_and_takes_them_back() {
    let mut forge = FakeForge::new();
    let onto = forge.base().unwrap();
    forge.conflict(&commit('1'));
    forge.refuse(&commit('2'));

    let conflict = forge.land(&bead("maykr-12"), &commit('1'), &onto);
    let refused = forge.land(&bead("maykr-13"), &commit('2'), &onto);

    assert_eq!(conflict, Ok(LandingResult::Conflict));
    assert_eq!(refused, Ok(LandingResult::Refused));
    assert_eq!(forge.landings(), []);

    forge.accept(&commit('1'));
    let result = forge.land(&bead("maykr-12"), &commit('1'), &onto);
    assert!(matches!(result, Ok(LandingResult::Landed { .. })));
}

#[test]
fn a_landing_asked_for_again_is_not_among_the_landings_twice() {
    let mut forge = FakeForge::new();
    let onto = forge.base().unwrap();
    for _ in 0..3 {
        forge.land(&bead("maykr-12"), &commit('1'), &onto).unwrap();
    }

    assert_eq!(forge.landings().len(), 1);
}

#[test]
fn a_clone_is_a_handle_to_the_same_main_line() {
    let forge = FakeForge::new();
    let handle = forge.clone();

    let moved = handle.advance();

    assert_eq!(forge.base(), Ok(moved));
}

#[test]
fn a_forge_that_is_back_has_its_main_line_as_it_was() {
    let mut forge = FakeForge::new();
    let onto = forge.base().unwrap();
    forge.make_unavailable();
    let cut = forge.land(&bead("maykr-12"), &commit('1'), &onto);
    assert!(matches!(cut, Err(ForgeError::Unavailable { .. })));
    assert_eq!(forge.tip(), onto, "what is true, not what can be known");

    forge.make_available();

    assert_eq!(forge.base(), Ok(onto));
    assert_eq!(forge.landings(), []);
}

#[test]
fn a_landing_is_a_side_effect_a_crash_can_follow() {
    let crash = Crash::new();
    let mut forge = FakeForge::new().crashing(&crash);
    let onto = forge.base().unwrap();
    crash.after(1);

    let died = Crash::catch(|| forge.land(&bead("maykr-12"), &commit('1'), &onto));

    assert!(died.is_err());
    // It landed all the same, and asking again tells so without landing
    // again.
    let commit_on_main = forge.tip();
    assert_ne!(commit_on_main, onto);
    let again = forge.land(&bead("maykr-12"), &commit('1'), &onto);
    assert_eq!(
        again,
        Ok(LandingResult::Landed {
            commit: commit_on_main
        })
    );
    assert_eq!(forge.landings().len(), 1);
    assert_eq!(crash.effects(), 1);
}

#[test]
fn a_conflict_is_no_side_effect() {
    let crash = Crash::new();
    let mut forge = FakeForge::new().crashing(&crash);
    let onto = forge.base().unwrap();
    forge.conflict(&commit('1'));

    forge.land(&bead("maykr-12"), &commit('1'), &onto).unwrap();

    assert_eq!(crash.effects(), 0);
}
