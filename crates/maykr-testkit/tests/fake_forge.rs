//! The in-memory forge passes the contract of the Forge facade, and gives a
//! test the handles a real forge has no verbs for.

use maykr_core::{BeadId, CommitId, Forge, ForgeError, Lander, MayLand, Put, Standing};
use maykr_testkit::{Crash, FakeForge, FakeForgeBench, REFUSED_BECAUSE};

maykr_testkit::forge_contract!(|| Box::new(FakeForgeBench::new()));

fn commit(digit: char) -> CommitId {
    let text: String = std::iter::repeat_n(digit, 40).collect();
    text.parse().expect("a commit id")
}

fn bead(text: &str) -> BeadId {
    text.parse().expect("a bead id")
}

/// What may land of a head on the main line as it is, whatever was scripted
/// for it.
fn may(forge: &FakeForge, name: &str, digit: char) -> MayLand {
    MayLand {
        bead: bead(name),
        head: commit(digit),
        onto: forge.tip(),
        tree: "a tree".to_owned(),
        remote: "the fake".to_owned(),
        branch: "main".to_owned(),
    }
}

fn land(forge: &FakeForge, may: &MayLand) -> Result<Put, ForgeError> {
    forge.clone().land(may, &mut || true)
}

#[test]
fn a_head_nothing_was_scripted_for_lands_and_the_test_sees_it() {
    let forge = FakeForge::new();

    let put = land(&forge, &may(&forge, "maykr-12", '1'));

    assert_eq!(put, Ok(Put::Done));
    let tip = forge.tip();
    assert_eq!(forge.landings(), [(bead("maykr-12"), commit('1'), tip)]);
}

#[test]
fn a_test_scripts_a_conflict_and_a_refusal_and_takes_them_back() {
    let forge = FakeForge::new();
    let onto = forge.base().unwrap();
    forge.conflict(&commit('1'));
    forge.refuse(&commit('2'));

    let conflict = forge.standing(&bead("maykr-12"), &commit('1'), &onto);
    let refused = land(&forge, &may(&forge, "maykr-13", '2'));

    assert_eq!(conflict, Ok(Standing::Conflict));
    let reason = REFUSED_BECAUSE.to_owned();
    assert_eq!(refused, Ok(Put::Refused { reason }));
    assert_eq!(forge.landings(), []);

    forge.accept(&commit('1'));
    let put = land(&forge, &may(&forge, "maykr-12", '1'));
    assert_eq!(put, Ok(Put::Done));
}

#[test]
fn a_landing_made_again_is_not_among_the_landings_twice() {
    let forge = FakeForge::new();
    let may = may(&forge, "maykr-12", '1');
    for _ in 0..3 {
        assert_eq!(land(&forge, &may), Ok(Put::Done));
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
    let forge = FakeForge::new();
    let onto = forge.base().unwrap();
    forge.make_unavailable();
    let cut = land(&forge, &may(&forge, "maykr-12", '1'));
    assert!(matches!(cut, Err(ForgeError::Unavailable { .. })));
    assert_eq!(forge.tip(), onto, "what is true, not what can be known");

    forge.make_available();

    assert_eq!(forge.base(), Ok(onto));
    assert_eq!(forge.landings(), []);
}

#[test]
fn a_landing_is_a_side_effect_a_crash_can_follow() {
    let crash = Crash::new();
    let forge = FakeForge::new().crashing(&crash);
    let may = may(&forge, "maykr-12", '1');
    crash.after(1);

    let died = Crash::catch(|| land(&forge, &may));

    assert!(died.is_err());
    // It landed all the same, and the forge tells so without landing again.
    let commit = forge.tip();
    assert_ne!(commit, may.onto);
    let seen = forge.standing(&may.bead, &may.head, &may.onto);
    assert_eq!(seen, Ok(Standing::Landed { commit }));
    assert_eq!(land(&forge, &may), Ok(Put::Done));
    assert_eq!(forge.landings().len(), 1);
    assert_eq!(crash.effects(), 1);
}

#[test]
fn a_refusal_and_a_look_are_no_side_effects() {
    let crash = Crash::new();
    let forge = FakeForge::new().crashing(&crash);
    forge.refuse(&commit('1'));
    let may = may(&forge, "maykr-12", '1');

    land(&forge, &may).unwrap();
    forge.standing(&may.bead, &may.head, &may.onto).unwrap();

    assert_eq!(crash.effects(), 0);
}
