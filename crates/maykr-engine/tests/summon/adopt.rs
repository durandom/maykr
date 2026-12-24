//! Old beads come into a Project that runs: nobody is woken for them and
//! nothing starts, whatever stands on them.

use maykr_core::steering::{Action, Guarded, Steering};
use maykr_core::{
    BeadId, BeadKind, BeadStore, ChangeKind, OldBead, OldComment, SummonId, Timestamp,
};
use maykr_engine::{Pending, Step};

use super::{World, parsed, t, world};

/// The daemon brings old beads, as it writes everything: through the guard.
fn adopt(w: &World, beads: &[OldBead], at: Timestamp) {
    let mut store = Guarded::new(w.store(), Steering::default());
    let done = store.adopt(beads, at).expect("an adoption");
    assert_eq!(done.new.len(), beads.len());
}

/// An open bead that waited for a closed one, both below `parent`. The log
/// of the open one holds what would wake a seat if an agent said it here.
fn waited(parent: &str) -> [OldBead; 2] {
    let old = |id: &str| OldBead {
        parent: Some(parsed(parent)),
        ..OldBead::new(parsed(id), BeadKind::Task, format!("Old {id}"))
    };
    let done = OldBead {
        closed: true,
        ..old("shop-2")
    };
    let open = OldBead {
        dependencies: [parsed("shop-2")].into(),
        comments: vec![OldComment {
            at: t(0),
            text: "ada: uac@maykr, please start this.".to_owned(),
        }],
        ..old("shop-3")
    };
    [done, open]
}

fn epic() -> OldBead {
    OldBead::new(parsed("shop-1"), BeadKind::Epic, "Open the shop")
}

/// Everything a running daemon does in a while. Gives the summons it found.
fn runs_on(w: &World) -> Vec<(SummonId, Step)> {
    let mut found = Vec::new();
    for second in 2..6 {
        let pumped = w.engine().pump(t(second)).unwrap();
        assert_eq!(pumped.reactions, []);
        assert_eq!(pumped.undeliverable, []);
        found.extend(pumped.summons);
        let ticked = w.engine().tick(t(second)).unwrap();
        assert_eq!(ticked.stalled, []);
        found.extend(ticked.summons);
    }
    assert_eq!(
        w.ledger.state().cursor,
        w.last_change(),
        "all of it is read"
    );
    found
}

fn became_ready(w: &World, bead: &str) -> usize {
    let facts = w.facts(&parsed::<BeadId>(bead));
    let ready = facts.iter().filter(|f| **f == ChangeKind::BecameReady);
    ready.count()
}

#[test]
fn an_adoption_wakes_nobody_and_starts_nothing() {
    let w = world();
    let [done, open] = waited("shop-1");
    adopt(&w, &[epic(), done, open], t(1));

    assert_eq!(runs_on(&w), []);

    // The daemon says what it finds: the open bead can be worked on. The
    // rule on it asks for a go, and there is none.
    assert_eq!(became_ready(&w, "shop-3"), 1);
    assert_eq!(w.mux.started(), []);
    assert_eq!(w.engine().inbox_slayer().unwrap(), []);
}

/// The way the guard asks for: go is on the epic since the first adoption,
/// and what comes later comes below a hold.
#[test]
fn old_beads_below_a_hold_start_nothing() {
    let w = world();
    adopt(&w, &[epic()], t(1));
    w.steer(Action::Go, &parsed("shop-1"));
    w.steer(Action::Hold, &parsed("shop-1"));
    w.catch_up();

    adopt(&w, &waited("shop-1"), t(1));

    // The coordinating role would hear that a bead is ready. It is told
    // when the hold is gone.
    let summons = runs_on(&w);
    assert!(!summons.is_empty());
    for (id, step) in &summons {
        assert_eq!(id.rule().as_str(), "ready-unassigned");
        let by = parsed("shop-1");
        assert_eq!(*step, Step::Pending(Pending::Held { by }));
    }
    assert_eq!(became_ready(&w, "shop-3"), 1);
    assert_eq!(w.mux.started(), []);
    assert_eq!(w.engine().inbox_slayer().unwrap(), []);
}
