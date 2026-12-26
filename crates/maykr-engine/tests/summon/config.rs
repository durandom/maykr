//! What the engine refuses to be built with.

use maykr_core::Tier;
use maykr_core::rule::{RuleSet, SeatScope};
use maykr_core::steering::{Guarded, Steering};
use maykr_engine::{ConfigError, Engine, ModelChoice};
use maykr_testkit::{FakeForge, FakeGate, FakeLedger, FakeMux, SharedBeadStore};

use super::{config, parsed, tiers};

#[test]
fn a_role_with_one_seat_for_the_project_cannot_claim_its_bead() {
    let mut config = config();
    let role = config.roles.get_mut(&parsed("uac")).unwrap();
    assert_eq!(role.scope, SeatScope::Project);
    role.claims = true;
    assert_eq!(
        config.check(),
        Err(ConfigError::ClaimWithoutBead {
            role: parsed("uac")
        })
    );

    let store = Guarded::new(SharedBeadStore::new(), Steering::default());
    let built = Engine::new(
        store,
        FakeMux::new(),
        FakeLedger::new(),
        (FakeGate::new(), FakeForge::new()),
        RuleSet::default_set(),
        config,
    );

    let refused = built.map(drop).unwrap_err();
    assert_eq!(
        refused.to_string(),
        "the role uac has one seat for the Project and so no bead of its own to claim"
    );
}

#[test]
fn a_role_on_a_tier_needs_a_harness_with_a_model_for_it() {
    let mut config = config();
    let role = config.roles.get_mut(&parsed("sentinel")).unwrap();
    assert_eq!(role.tiers, None);
    role.model = ModelChoice::Tier(Tier::Balanced);
    let nothing = config.clone();
    // Nor does the table of another harness help: the sessions the daemon
    // starts by itself run on the one the role names.
    let role = config.roles.get_mut(&parsed("sentinel")).unwrap();
    let mut elsewhere = tiers();
    elsewhere.harness = "third-agent".to_owned();
    role.tiers = Some(elsewhere);

    for config in [nothing, config] {
        let refused = config.check().unwrap_err();

        assert_eq!(
            refused.to_string(),
            "the role sentinel runs on the tier balanced, and its harness has no model for a tier"
        );
    }
}

#[test]
fn the_test_configuration_is_valid() {
    assert_eq!(config().check(), Ok(()));
}
