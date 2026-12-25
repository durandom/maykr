//! Which model a session is started with: what its role says, unless a
//! label on the bead of its seat asks for another tier.

use maykr_core::SummonId;
use maykr_engine::{ModelChoice, Step};

use super::{World, parsed, t, triton, world};

impl World {
    /// What the file of the Sentinel says about its model.
    fn sentinels_run(&mut self, model: ModelChoice) {
        let role = self.config.roles.get_mut(&parsed("sentinel"));
        role.expect("the role").model = model;
    }

    /// The model the Sentinel's session of a summon was started with.
    fn model_of(&self, id: &SummonId) -> Option<String> {
        let launched = self.mux.launched(&triton(), id);
        launched.expect("a session was started").run.model
    }
}

#[test]
fn a_role_that_names_a_model_starts_its_sessions_with_it() {
    let mut w = world();
    w.sentinels_run(ModelChoice::Named("large".to_owned()));
    let id = w.assign(&w.one);

    let pumped = w.engine().pump(t(1)).unwrap();

    assert_eq!(pumped.summons, [(id.clone(), Step::Started)]);
    assert_eq!(w.model_of(&id).as_deref(), Some("large"));
}

#[test]
fn a_role_that_names_none_leaves_the_model_to_its_harness() {
    let w = world();
    let id = w.assign(&w.one);

    w.engine().pump(t(1)).unwrap();

    assert_eq!(w.model_of(&id), None);
}
