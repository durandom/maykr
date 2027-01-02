//! Who may order a plan: what a bead waits for, and below which bead it
//! lies. An agent orders what is not approved, across Missions too. It
//! changes nothing of what a go or a hold covers.

use maykr_core::steering::{Action, Guarded, Refusal, Steering};
use maykr_core::{
    Actor, BeadError, BeadFilter, BeadId, BeadKind, BeadStore, BeadUpdate, ChangeKind, ChangeSeq,
    field,
};
use maykr_testkit::FakeBeadStore;

use super::{add, add_as, agent, all_changes, effective, parsed, refused, show, steer, t};

type Store = Guarded<FakeBeadStore>;

/// What the Slayer said on a bead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Said {
    Nothing,
    Go,
    Hold,
    GoAndHold,
    /// A go, and the bead was given another title since.
    VoidGo,
}

const SAID: [Said; 5] = [
    Said::Nothing,
    Said::Go,
    Said::Hold,
    Said::GoAndHold,
    Said::VoidGo,
];

impl Said {
    fn go(self) -> bool {
        matches!(self, Self::Go | Self::GoAndHold)
    }

    fn hold(self) -> bool {
        matches!(self, Self::Hold | Self::GoAndHold)
    }

    fn on(self, store: &mut Store, bead: &BeadId) {
        if self.go() || self == Self::VoidGo {
            steer(store, Action::Go, bead);
        }
        if self.hold() {
            steer(store, Action::Hold, bead);
        }
        if self == Self::VoidGo {
            let update = BeadUpdate::new().title("Something else");
            store.update(&Actor::Slayer, bead, update, t(2)).unwrap();
        }
    }
}

/// Everybody who is not the Slayer.
fn others() -> [Actor; 3] {
    [
        agent("uac@maykr"),
        agent("sentinel@maykr/bead-2"),
        Actor::Daemon,
    ]
}

/// Two Missions. Below the first lie the epic `part` with the task `low`,
/// and the task `beside`; below the second the task `theirs`. `loose` lies
/// below nothing.
struct Plan {
    store: Store,
    mission: BeadId,
    part: BeadId,
    low: BeadId,
    beside: BeadId,
    other: BeadId,
    theirs: BeadId,
    loose: BeadId,
}

fn plan() -> Plan {
    let mut store = Guarded::new(FakeBeadStore::new(), Steering::default());
    let mission = add(&mut store, BeadKind::Epic, "A Mission", None);
    let part = add(&mut store, BeadKind::Epic, "A part", Some(&mission));
    let low = add(&mut store, BeadKind::Task, "Low", Some(&part));
    let beside = add(&mut store, BeadKind::Task, "Beside", Some(&mission));
    let other = add(&mut store, BeadKind::Epic, "Another Mission", None);
    let theirs = add(&mut store, BeadKind::Task, "Theirs", Some(&other));
    let loose = add(&mut store, BeadKind::Task, "Loose", None);
    Plan {
        store,
        mission,
        part,
        low,
        beside,
        other,
        theirs,
        loose,
    }
}

/// Of every bead a go or a hold covers: both, and whether it would run.
fn steered(store: &Store) -> Vec<String> {
    let all = store.list(&BeadFilter::default()).unwrap();
    let said = all.iter().filter_map(|bead| {
        let found = store.steering().explain(store, &bead.id).unwrap();
        let covered = found.steering.go_in_effect() || found.steering.hold_in_effect();
        covered.then(|| format!("{} {:?} {}", bead.id, found.steering, found.would_run()))
    });
    said.collect()
}

// Dependencies.

/// Adds a dependency and takes it away again, both allowed, and nothing that
/// is approved or held notices.
fn orders(store: &mut Store, actor: &Actor, bead: &BeadId, on: &BeadId) {
    let before = steered(store);
    store.add_dependency(actor, bead, on, t(5)).unwrap();
    assert!(show(store, bead).dependencies.contains(on));
    assert_eq!(steered(store), before);
    store.remove_dependency(actor, bead, on, t(6)).unwrap();
    assert!(show(store, bead).dependencies.is_empty());
    assert_eq!(steered(store), before);
}

/// Expects both to be refused, for the go of `carrier`.
fn orders_not(store: &mut Store, actor: &Actor, bead: &BeadId, on: &BeadId, carrier: &BeadId) {
    let before = all_changes(store);
    let wanted = Refusal::ApprovedOrder {
        bead: bead.clone(),
        on: on.clone(),
        carrier: carrier.clone(),
    };
    let added = store.add_dependency(actor, bead, on, t(5));
    assert_eq!(refused(added), wanted);
    let removed = store.remove_dependency(actor, bead, on, t(5));
    assert_eq!(refused(removed), wanted);
    assert_eq!(all_changes(store), before);
}

#[test]
fn the_bead_that_waits_decides_across_missions() {
    for mine in SAID {
        for theirs in SAID {
            for actor in others() {
                let mut p = plan();
                mine.on(&mut p.store, &p.mission);
                theirs.on(&mut p.store, &p.other);
                if mine.go() {
                    orders_not(&mut p.store, &actor, &p.low, &p.theirs, &p.mission);
                    orders_not(&mut p.store, &actor, &p.mission, &p.other, &p.mission);
                } else {
                    orders(&mut p.store, &actor, &p.low, &p.theirs);
                    orders(&mut p.store, &actor, &p.mission, &p.other);
                }
            }
            // The Slayer may in every case.
            let mut p = plan();
            mine.on(&mut p.store, &p.mission);
            theirs.on(&mut p.store, &p.other);
            let slayer = Actor::Slayer;
            (p.store.add_dependency(&slayer, &p.low, &p.theirs, t(5))).unwrap();
            (p.store.remove_dependency(&slayer, &p.low, &p.theirs, t(6))).unwrap();
        }
    }
}

#[test]
fn inside_one_mission_a_plan_and_approved_work_are_ordered() {
    for said in SAID {
        for actor in others() {
            let mut p = plan();
            said.on(&mut p.store, &p.mission);
            (p.store.add_dependency(&actor, &p.low, &p.beside, t(5))).unwrap();
            assert!(show(&p.store, &p.low).dependencies.contains(&p.beside));
            (p.store.remove_dependency(&actor, &p.low, &p.beside, t(6))).unwrap();
            assert!(show(&p.store, &p.low).dependencies.is_empty());
        }
    }
}

#[test]
fn a_bead_below_nothing_may_wait_and_be_waited_for() {
    for actor in others() {
        let mut p = plan();
        steer(&mut p.store, Action::Go, &p.other);
        orders(&mut p.store, &actor, &p.loose, &p.low);
        orders(&mut p.store, &actor, &p.loose, &p.theirs);
        orders(&mut p.store, &actor, &p.low, &p.loose);
        orders_not(&mut p.store, &actor, &p.theirs, &p.loose, &p.other);
    }
}

#[test]
fn a_bead_a_narrow_go_does_not_cover_is_ordered_and_one_it_covers_is_not() {
    let mut p = plan();
    (p.store.add_label(&Actor::Slayer, &p.mission, "risky", t(0))).unwrap();
    steer(&mut p.store, Action::Go, &p.mission);
    let uac = agent("uac@maykr");
    let later = add_as(
        &mut p.store,
        &uac,
        BeadKind::Task,
        "Later",
        Some(&p.mission),
    );
    orders(&mut p.store, &uac, &later, &p.low);
    orders_not(&mut p.store, &uac, &p.low, &later, &p.mission);
}

#[test]
fn a_go_of_its_own_is_another_go_than_that_of_the_mission() {
    let mut p = plan();
    steer(&mut p.store, Action::Go, &p.mission);
    steer(&mut p.store, Action::Go, &p.part);
    let uac = agent("uac@maykr");
    orders_not(&mut p.store, &uac, &p.low, &p.beside, &p.part);
    orders_not(&mut p.store, &uac, &p.beside, &p.low, &p.mission);
}

// Moves.

fn moves(store: &mut Store, actor: &Actor, bead: &BeadId, parent: Option<&BeadId>) {
    let before = steered(store);
    let seen = ChangeSeq(all_changes(store).len() as u64);
    let was = show(store, bead).parent;
    store.set_parent(actor, bead, parent, t(5)).unwrap();
    assert_eq!(show(store, bead).parent.as_ref(), parent);
    assert_eq!(steered(store), before);
    let changes = store.changes_since(seen).unwrap();
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!((&changes[0].bead, &changes[0].actor), (bead, actor));
    let what = ChangeKind::FieldSet {
        field: field::PARENT.to_owned(),
        before: was.map(|id| id.to_string()),
        after: parent.map(BeadId::to_string),
    };
    assert_eq!(changes[0].what, what);
}

/// Expects a move to be refused, for what `carrier` says on `covered`.
fn moves_not(
    store: &mut Store,
    actor: &Actor,
    (bead, parent): (&BeadId, Option<&BeadId>),
    steering: Action,
    (covered, carrier): (&BeadId, &BeadId),
) {
    let before = all_changes(store);
    let wanted = Refusal::SteeredMove {
        bead: bead.clone(),
        parent: parent.cloned(),
        covered: covered.clone(),
        steering,
        carrier: carrier.clone(),
    };
    let moved = store.set_parent(actor, bead, parent, t(5));
    assert_eq!(refused(moved), wanted);
    assert_eq!(all_changes(store), before);
}

#[test]
fn a_plan_moves_below_another_mission_out_of_one_and_into_one() {
    for actor in others() {
        let mut p = plan();
        moves(&mut p.store, &actor, &p.part, Some(&p.other));
        assert_eq!(show(&p.store, &p.low).parent, Some(p.part.clone()));
        moves(&mut p.store, &actor, &p.part, None);
        moves(&mut p.store, &actor, &p.loose, Some(&p.low));
        moves(&mut p.store, &actor, &p.part, Some(&p.theirs));
    }
}

/// Where a go or a hold may stand, and the bead it stands in the way for
/// when `part` moves from the first Mission below `theirs`.
#[test]
fn a_go_or_a_hold_at_either_end_leaves_the_move_to_the_slayer() {
    for said in SAID {
        for place in 0..5 {
            let put = |p: &mut Plan| {
                let (on, covered) = match place {
                    0 => (&p.part, &p.part),
                    1 => (&p.mission, &p.part),
                    2 => (&p.low, &p.low),
                    3 => (&p.theirs, &p.theirs),
                    _ => (&p.other, &p.theirs),
                };
                let (on, covered) = (on.clone(), covered.clone());
                said.on(&mut p.store, &on);
                (covered, on)
            };
            for actor in others() {
                let mut p = plan();
                let (covered, carrier) = put(&mut p);
                let to = p.theirs.clone();
                let moved = (&p.part, Some(&to));
                let why = (&covered, &carrier);
                if said.go() {
                    moves_not(&mut p.store, &actor, moved, Action::Go, why);
                } else if said.hold() {
                    moves_not(&mut p.store, &actor, moved, Action::Hold, why);
                } else {
                    moves(&mut p.store, &actor, &p.part, Some(&to));
                }
                // To none, only what it leaves and takes along counts.
                let steers = said.go() || said.hold();
                if place < 3 && steers {
                    let what = if said.go() { Action::Go } else { Action::Hold };
                    moves_not(&mut p.store, &actor, (&p.part, None), what, why);
                } else {
                    moves(&mut p.store, &actor, &p.part, None);
                }
            }
            let mut p = plan();
            put(&mut p);
            let slayer = Actor::Slayer;
            (p.store.set_parent(&slayer, &p.part, Some(&p.theirs), t(5))).unwrap();
            (p.store.set_parent(&slayer, &p.part, None, t(6))).unwrap();
        }
    }
}

#[test]
fn a_move_by_the_slayer_gives_and_takes_a_go() {
    let mut p = plan();
    steer(&mut p.store, Action::Go, &p.other);
    let slayer = Actor::Slayer;
    (p.store.set_parent(&slayer, &p.part, Some(&p.other), t(5))).unwrap();
    assert!(effective(&p.store, &p.low).go_in_effect());
    (p.store.set_parent(&slayer, &p.part, None, t(6))).unwrap();
    assert!(!effective(&p.store, &p.low).go_in_effect());
}

/// A narrow go names the beads it covers. One of them that the Slayer took
/// out would be covered again below the same bead, also where the new parent
/// itself is not covered.
#[test]
fn an_agent_does_not_move_a_bead_back_under_a_narrow_go_that_names_it() {
    for actor in others() {
        let mut p = plan();
        (p.store.add_label(&Actor::Slayer, &p.mission, "risky", t(0))).unwrap();
        steer(&mut p.store, Action::Go, &p.mission);
        (p.store.set_parent(&Actor::Slayer, &p.part, None, t(2))).unwrap();
        let later = add_as(
            &mut p.store,
            &actor,
            BeadKind::Epic,
            "Later",
            Some(&p.mission),
        );
        assert!(!effective(&p.store, &p.part).go_in_effect());
        assert!(!effective(&p.store, &later).go_in_effect());

        let (moved, why) = ((&p.part, Some(&later)), (&p.part, &p.mission));
        moves_not(&mut p.store, &actor, moved, Action::Go, why);
        // One it does not name comes below it and is not covered.
        moves(&mut p.store, &actor, &p.loose, Some(&later));
    }
}

#[test]
fn a_move_to_where_the_bead_lies_is_no_move() {
    let mut p = plan();
    steer(&mut p.store, Action::Go, &p.mission);
    let before = all_changes(&p.store);
    let uac = agent("uac@maykr");
    (p.store.set_parent(&uac, &p.part, Some(&p.mission), t(5))).unwrap();
    (p.store.set_parent(&uac, &p.mission, None, t(5))).unwrap();
    assert_eq!(all_changes(&p.store), before);
}

#[test]
fn what_the_store_says_of_a_move_comes_through_the_guard() {
    for actor in [Actor::Slayer, agent("uac@maykr"), Actor::Daemon] {
        let mut p = plan();
        assert_eq!(
            p.store.set_parent(&actor, &p.mission, Some(&p.low), t(5)),
            Err(BeadError::BelowItself {
                id: p.mission.clone(),
                parent: p.low.clone(),
            })
        );
        let nobody: BeadId = parsed("no-such-bead");
        let not_found = Err(BeadError::NotFound { id: nobody.clone() });
        let to_nobody = p.store.set_parent(&actor, &p.low, Some(&nobody), t(5));
        assert_eq!(to_nobody, not_found);
        let of_nobody = p.store.set_parent(&actor, &nobody, None, t(5));
        assert_eq!(of_nobody, not_found);
    }
}

#[test]
fn a_refusal_names_the_bead_in_the_way_and_what_the_slayer_would_run() {
    let [bead, on, carrier, low]: [BeadId; 4] =
        ["maykr-12", "maykr-13", "maykr-1", "maykr-12.1"].map(parsed);
    let order = Refusal::ApprovedOrder {
        bead: bead.clone(),
        on: on.clone(),
        carrier: carrier.clone(),
    };
    assert_eq!(
        order.to_string(),
        "the go on maykr-1 covers maykr-12 and not maykr-13: only the Slayer changes whether \
         maykr-12 waits for it, with `maykr dep add|remove maykr-12 maykr-13`"
    );
    let moved = |parent: Option<&BeadId>, steering| Refusal::SteeredMove {
        bead: bead.clone(),
        parent: parent.cloned(),
        covered: low.clone(),
        steering,
        carrier: carrier.clone(),
    };
    assert_eq!(
        moved(Some(&on), Action::Go).to_string(),
        "the go on maykr-1 covers maykr-12.1, and a move of maykr-12 would give a go or a hold or \
         take one away: only the Slayer makes it, with `maykr update maykr-12 --parent maykr-13`"
    );
    assert_eq!(
        moved(None, Action::Hold).to_string(),
        "the hold on maykr-1 covers maykr-12.1, and a move of maykr-12 would give a go or a hold \
         or take one away: only the Slayer makes it, with `maykr update maykr-12 --no-parent`"
    );
}
