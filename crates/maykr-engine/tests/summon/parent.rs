//! Who stands above a seat: the owner of the nearest bead above its own, at
//! last the coordinating role, and above that nobody.

use maykr_core::{
    Actor, BeadFilter, BeadId, BeadKind, BeadStore, SeatAddress, StartedAs, SummonId,
};
use maykr_engine::ModelChoice;

use super::{World, parsed, sentinel, t, tiers, triton, uac, world};

impl World {
    /// The parent of a seat, or `None` where nobody can tell.
    fn parent(&self, seat: &SeatAddress) -> Option<Option<SeatAddress>> {
        let beads = self.store.list(&BeadFilter::default()).expect("the beads");
        self.engine().parent(seat, &beads).ok()
    }

    /// A seat claims a bead, and owns it from then on.
    fn owned_by(&self, bead: &BeadId, seat: &SeatAddress) {
        self.store()
            .claim(&Actor::Daemon, bead, seat, t(600), t(0))
            .expect("claim");
    }

    fn started_as(&self, id: &SummonId) -> Option<StartedAs> {
        self.ledger.state().started.get(id).cloned()
    }
}

#[test]
fn the_parent_of_a_seat_is_the_owner_of_the_bead_above() {
    let w = world();
    let pm: SeatAddress = parsed("pm@maykr");
    w.owned_by(&w.mission, &pm);

    assert_eq!(w.parent(&sentinel(&w.one)), Some(Some(pm)));
}

#[test]
fn a_level_nobody_owns_is_passed_over() {
    let w = world();
    let pm: SeatAddress = parsed("pm@maykr");
    w.owned_by(&w.mission, &pm);
    let part = w.add(BeadKind::Epic, "A part of it", Some(&w.mission));
    let task = w.add(BeadKind::Task, "Do the part", Some(&part));

    assert_eq!(w.parent(&sentinel(&task)), Some(Some(pm)));

    // The nearest owner goes before one further up.
    let near = sentinel(&part);
    w.owned_by(&part, &near);
    assert_eq!(w.parent(&sentinel(&task)), Some(Some(near)));
}

#[test]
fn nobody_is_the_parent_of_itself() {
    let w = world();
    let pm: SeatAddress = parsed("pm@maykr");
    w.owned_by(&w.mission, &pm);

    assert_eq!(w.parent(&pm), Some(Some(uac())));
}

#[test]
fn at_last_it_is_the_coordinating_role_whose_own_parent_is_nobody() {
    let w = world();

    assert_eq!(w.parent(&sentinel(&w.one)), Some(Some(uac())));
    assert_eq!(w.parent(&parsed("pm@maykr")), Some(Some(uac())));
    assert_eq!(w.parent(&uac()), Some(None));
}

#[test]
fn the_parent_of_a_seat_whose_bead_is_not_there_is_not_known() {
    let w = world();
    assert_eq!(w.parent(&sentinel(&parsed("maykr-999"))), None);
}

// How a session was started.

#[test]
fn the_ledger_keeps_how_a_session_was_started_until_its_arena_has_it_no_more() {
    let mut w = world();
    let role = w.config.roles.get_mut(&parsed("sentinel")).unwrap();
    role.model = ModelChoice::Named("special".to_owned());
    role.tiers = Some(tiers());
    let id = w.assign(&w.one);

    w.engine().pump(t(1)).unwrap();

    let wanted = StartedAs {
        at: t(1),
        harness: Some("some-agent".to_owned()),
        model: Some("special".to_owned()),
        effort: Some("high".to_owned()),
    };
    assert_eq!(w.started_as(&id), Some(wanted.clone()));
    // Another configuration changes nothing about one that runs.
    w.config.roles.get_mut(&parsed("sentinel")).unwrap().tiers = None;
    w.engine().tick(t(2)).unwrap();
    assert_eq!(w.started_as(&id), Some(wanted));

    // The ledger does not grow with every session there ever was.
    w.mux.vanish(&triton(), &id);
    w.ledger.set({
        let mut state = w.ledger.state();
        state.ran.remove(&id);
        state.intents.remove(&id);
        state
    });
    w.engine().tick(t(3)).unwrap();
    assert_eq!(w.started_as(&id), None);
}

#[test]
fn what_was_left_to_the_harness_is_not_written_down_as_known() {
    let w = world();
    let id = w.assign(&w.one);

    w.engine().pump(t(1)).unwrap();

    let started = w.started_as(&id).expect("it was started");
    assert_eq!(started.at, t(1));
    let said = (started.harness, started.model, started.effort);
    assert_eq!(said, (None, None, None));
}

#[test]
fn a_start_that_never_reached_its_arena_leaves_nothing_behind() {
    let w = world();
    w.mux.make_unreachable(&triton());
    let id = w.assign(&w.one);

    w.engine().pump(t(1)).unwrap();

    assert_eq!(w.started_as(&id), None);
}
