//! The write guard before old beads: no old steering comes over, and no old
//! bead comes to lie where a go lets work begin.

use std::collections::BTreeSet;

use maykr_core::steering::{Action, Refusal, STEER_GO, STEER_HOLD};
use maykr_core::{Actor, BeadId, BeadKind, BeadStore, BeadUpdate, OldBead};

use super::{World, add, all_changes, effective, parsed, refused, show, steer, t, world};

fn old(id: &str) -> OldBead {
    OldBead::new(parsed(id), BeadKind::Task, format!("Old {id}"))
}

fn old_below(id: &str, parent: &str) -> OldBead {
    OldBead {
        parent: Some(parsed(parent)),
        ..old(id)
    }
}

/// A world with the old epic `shop-1` and the old task `shop-2` below it.
fn adopted() -> (World, BeadId) {
    let mut w = world();
    let epic = OldBead::new(parsed("shop-1"), BeadKind::Epic, "Open the shop");
    let beads = [epic, old_below("shop-2", "shop-1")];
    w.store.adopt(&beads, t(1)).expect("a first adoption");
    (w, parsed("shop-1"))
}

/// What the old store holds later: a bead below a bead that came over
/// before, and one below that.
fn later() -> [OldBead; 3] {
    [
        old_below("shop-4", "shop-3"),
        old_below("shop-3", "shop-2"),
        old("shop-5"),
    ]
}

#[test]
fn an_adoption_with_an_old_go_is_refused_as_a_whole() {
    for label in [STEER_GO, STEER_HOLD, " Steer:GO", "steer:anything"] {
        let mut w = world();
        let before = all_changes(&w.store);
        let steered = OldBead {
            labels: BTreeSet::from(["docs".to_owned(), label.to_owned()]),
            ..old("shop-2")
        };

        let refusal = refused(w.store.adopt(&[old("shop-1"), steered], t(1)));

        let label = label.to_owned();
        assert_eq!(refusal, Refusal::ReservedLabel { label });
        assert_eq!(all_changes(&w.store), before, "nothing is written");
    }
}

#[test]
fn an_old_bead_below_a_go_refuses_the_adoption_and_nothing_is_written() {
    let (mut w, epic) = adopted();
    steer(&mut w.store, Action::Go, &epic);
    let before = all_changes(&w.store);

    let refusal = refused(w.store.adopt(&later(), t(2)));

    // The go is found on the epic, two beads up.
    let expected = Refusal::OldBeadBelowGo {
        bead: parsed("shop-3"),
        parent: parsed("shop-2"),
        carrier: epic,
    };
    assert_eq!(refusal, expected);
    assert_eq!(all_changes(&w.store), before);
    assert_eq!(
        refusal.to_string(),
        "old bead shop-3 would come to lie below shop-2, where the go on shop-1 lets work \
         begin: put a hold on shop-2 or clear that go, adopt, look at what came, and lift the \
         hold then"
    );

    // Beads that lie somewhere else are not in the way of the go, and what
    // is there already is not judged again.
    w.store.adopt(&[old("shop-5")], t(3)).unwrap();
    let again = [old_below("shop-2", "shop-1"), old("shop-6")];
    w.store.adopt(&again, t(4)).unwrap();
}

#[test]
fn below_a_hold_it_comes_over() {
    // A hold on the parent, or above it: hold wins over the go.
    for held in ["shop-1", "shop-2"] {
        let (mut w, epic) = adopted();
        steer(&mut w.store, Action::Go, &epic);
        steer(&mut w.store, Action::Hold, &parsed(held));

        w.store.adopt(&later(), t(2)).unwrap();

        let found = effective(&w.store, &parsed("shop-4"));
        assert!(found.go_in_effect() && !found.may_work());
        assert_eq!(found.hold, Some(parsed(held)));
    }

    // Without a go nothing is in the way, nor with one that is void.
    let (mut w, _) = adopted();
    w.store.adopt(&later(), t(2)).unwrap();
    assert!(!effective(&w.store, &parsed("shop-4")).go_in_effect());
    let (mut w, epic) = adopted();
    steer(&mut w.store, Action::Go, &epic);
    let update = BeadUpdate::new().title("Close the shop");
    w.store.update(&Actor::Slayer, &epic, update, t(2)).unwrap();
    w.store.adopt(&later(), t(3)).unwrap();
}

/// The bead of that id is not the old parent, so the link is not made and
/// its go covers nothing old.
#[test]
fn a_go_on_a_bead_that_was_made_here_is_in_nobodys_way() {
    let mut w = world();
    let mission = w.mission.clone();
    steer(&mut w.store, Action::Go, &mission);

    let below = old_below("shop-1", mission.as_str());
    let done = w.store.adopt(&[below], t(1)).unwrap();

    assert_eq!(done.dropped.len(), 1);
    assert_eq!(show(&w.store, &parsed("shop-1")).parent, None);
    assert!(!effective(&w.store, &parsed("shop-1")).go_in_effect());
    // Nor does work made here lose anything.
    add(&mut w.store, BeadKind::Task, "One more", Some(&mission));
}
