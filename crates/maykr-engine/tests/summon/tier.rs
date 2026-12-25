//! Which model a session is started with: what its role says, unless a
//! label on the bead of its seat asks for another tier.

use maykr_core::{Actor, ArenaName, BeadId, BeadStore, Models, SummonId, Tier};
use maykr_engine::{ModelChoice, Pending, Step};

use super::{World, parsed, sentinel, summon, t, uac, world};

/// The models of the tests' harness.
fn models() -> Models {
    Models {
        flagship: "large".to_owned(),
        balanced: "medium".to_owned(),
        budget: "small".to_owned(),
    }
}

/// The Sentinels run on what `says` says, and their harness has a model for
/// every tier.
fn sentinels_run(says: ModelChoice) -> World {
    let mut w = world();
    let role = w.config.roles.get_mut(&parsed("sentinel")).unwrap();
    role.model = says;
    role.tiers = Some(models());
    w
}

impl World {
    /// The Slayer puts a label on a bead.
    fn label(&self, bead: &BeadId, label: &str) {
        self.store()
            .add_label(&Actor::Slayer, bead, label, t(0))
            .expect("a label");
    }

    fn unlabel(&self, bead: &BeadId, label: &str) {
        self.store()
            .remove_label(&Actor::Slayer, bead, label, t(0))
            .expect("a label less");
    }

    /// Where the sessions of the seat of a summon run.
    fn arena_of(&self, id: &SummonId) -> &ArenaName {
        &self.config.roles[&id.seat().role].arena
    }

    /// The model the session of a summon was started with.
    fn model_of(&self, id: &SummonId) -> Option<String> {
        let launched = self.mux.launched(self.arena_of(id), id);
        launched.expect("a session was started").run.model
    }
}

// What the role says.

#[test]
fn a_role_that_names_a_model_starts_its_sessions_with_it() {
    let w = sentinels_run(ModelChoice::Named("special".to_owned()));
    let id = w.assign(&w.one);

    let pumped = w.engine().pump(t(1)).unwrap();

    assert_eq!(pumped.summons, [(id.clone(), Step::Started)]);
    assert_eq!(w.model_of(&id).as_deref(), Some("special"));
}

#[test]
fn a_role_that_names_none_leaves_the_model_to_its_harness() {
    let w = sentinels_run(ModelChoice::Harness);
    let id = w.assign(&w.one);

    w.engine().pump(t(1)).unwrap();

    assert_eq!(w.model_of(&id), None);
}

#[test]
fn without_a_label_the_tier_of_the_role_counts() {
    let mut w = sentinels_run(ModelChoice::Tier(Tier::Balanced));
    let role = w.config.roles.get_mut(&parsed("uac")).unwrap();
    role.model = ModelChoice::Tier(Tier::Flagship);
    role.tiers = Some(models());
    let (epic, one) = (w.go_on_a_new_epic("One more Mission"), w.assign(&w.one));

    w.engine().pump(t(1)).unwrap();

    assert_eq!(w.model_of(&epic).as_deref(), Some("large"));
    assert_eq!(w.model_of(&one).as_deref(), Some("medium"));
}

// What a label says.

#[test]
fn a_label_on_its_bead_decides_what_a_sentinel_starts_with() {
    for says in [
        ModelChoice::Tier(Tier::Balanced),
        ModelChoice::Named("special".to_owned()),
        ModelChoice::Harness,
    ] {
        let w = sentinels_run(says);
        w.label(&w.one, "tier:budget");
        w.label(&w.two, "tier:flagship");
        let (one, two) = (w.assign(&w.one), w.assign(&w.two));

        w.engine().pump(t(1)).unwrap();

        assert_eq!(w.model_of(&one).as_deref(), Some("small"));
        assert_eq!(w.model_of(&two).as_deref(), Some("large"));
    }
}

#[test]
fn mail_about_another_bead_does_not_change_the_tier() {
    let w = sentinels_run(ModelChoice::Tier(Tier::Balanced));
    w.label(&w.two, "tier:flagship");
    // The mail is on the bead with the label, for the seat of the other.
    let mail = (w.engine())
        .post(
            &Actor::Slayer,
            &sentinel(&w.one),
            Some(&w.two),
            "Mind this.",
            t(1),
        )
        .unwrap();

    w.engine().pump(t(2)).unwrap();

    let id = summon(mail, "r4-comment", &sentinel(&w.one));
    assert_eq!(w.intent_bead(&id), w.two);
    assert_eq!(w.model_of(&id).as_deref(), Some("medium"));
}

#[test]
fn a_seat_without_a_bead_takes_what_its_role_says_whatever_the_bead_it_is_woken_for() {
    let mut w = world();
    let role = w.config.roles.get_mut(&parsed("uac")).unwrap();
    role.model = ModelChoice::Tier(Tier::Flagship);
    role.tiers = Some(models());
    // Not even a label nobody can read keeps the coordinator from coming.
    w.label(&w.one, "tier:budget");
    w.label(&w.two, "tier:huge");
    let mail = |bead| {
        let sent = (w.engine()).post(&Actor::Slayer, &uac(), Some(bead), "How far?", t(1));
        summon(sent.unwrap(), "r4-comment", &uac())
    };
    let (first, second) = (mail(&w.one), mail(&w.two));

    let pumped = w.engine().pump(t(2)).unwrap();

    let to = first.clone();
    let steps = [
        (first.clone(), Step::Started),
        (second, Step::Delivered { to }),
    ];
    assert_eq!(pumped.summons, steps);
    assert_eq!(w.model_of(&first).as_deref(), Some("large"));
}

#[test]
fn a_label_put_on_while_a_session_runs_counts_at_the_next_start() {
    let w = sentinels_run(ModelChoice::Tier(Tier::Balanced));
    let id = w.assign(&w.one);
    w.engine().pump(t(1)).unwrap();

    w.label(&w.one, "tier:flagship");

    // The session goes on as it is.
    w.engine().pump(t(2)).unwrap();
    assert_eq!(
        w.engine().tick(t(3)).unwrap().summons,
        [(id.clone(), Step::Running)]
    );
    assert_eq!(w.model_of(&id).as_deref(), Some("medium"));
    // It ends before it fetched its brief: the start that follows is on
    // the new tier.
    w.mux.end(w.arena_of(&id), &id);
    assert_eq!(
        w.engine().tick(t(4)).unwrap().summons,
        [(id.clone(), Step::Started)]
    );
    assert_eq!(w.model_of(&id).as_deref(), Some("large"));
}

// Where nobody can say which model is meant.

/// A tick did nothing about the summon but say why.
fn said(w: &World, id: &SummonId, second: u64) -> String {
    let ticked = w.engine().tick(t(second)).unwrap();
    let [(of, Step::Unknown { reason })] = &ticked.summons[..] else {
        panic!("nothing may start, got: {:?}", ticked.summons);
    };
    assert_eq!(of, id);
    // No session, no start used up, no worktree to look after.
    assert_eq!(w.mux.started(), []);
    let intent = w.intent(id);
    assert_eq!((intent.starts, intent.fired_at), (0, None));
    assert!(w.ledger.state().worktrees.is_empty());
    reason.clone()
}

#[test]
fn a_bead_with_two_tier_labels_starts_nothing_and_says_why() {
    let w = sentinels_run(ModelChoice::Tier(Tier::Balanced));
    w.label(&w.one, "tier:budget");
    w.label(&w.one, "tier:flagship");
    let id = w.assign(&w.one);
    w.engine().pump(t(1)).unwrap();

    let reason = said(&w, &id, 2);

    for must in [w.one.as_str(), "tier:budget", "tier:flagship"] {
        assert!(reason.contains(must), "{must}: {reason}");
    }
    // One label is taken off: the summon is still there, and starts.
    w.unlabel(&w.one, "tier:flagship");
    w.engine().tick(t(3)).unwrap();
    assert_eq!(w.model_of(&id).as_deref(), Some("small"));
    assert_eq!(w.intent(&id).starts, 1);
}

#[test]
fn a_label_that_names_no_tier_starts_nothing_and_says_why() {
    for label in ["tier:huge", "Tier:budget"] {
        let w = sentinels_run(ModelChoice::Named("special".to_owned()));
        w.label(&w.one, label);
        let id = w.assign(&w.one);
        w.engine().pump(t(1)).unwrap();

        let reason = said(&w, &id, 2);

        for must in [w.one.as_str(), label] {
            assert!(reason.contains(must), "{must}: {reason}");
        }
    }
}

#[test]
fn a_label_nobody_can_read_keeps_no_other_bead_from_starting() {
    let w = sentinels_run(ModelChoice::Tier(Tier::Balanced));
    w.label(&w.one, "tier:huge");
    let (one, two) = (w.assign(&w.one), w.assign(&w.two));

    let pumped = w.engine().pump(t(1)).unwrap();

    let [(first, Step::Unknown { .. }), (second, Step::Started)] = &pumped.summons[..] else {
        panic!(
            "one says why and the other starts, got: {:?}",
            pumped.summons
        );
    };
    assert_eq!((first, second), (&one, &two));
    assert_eq!(w.model_of(&two).as_deref(), Some("medium"));
    // The save of the start that was made holds nothing of the other: only
    // the seat that got a session has a worktree to look after.
    let kept: Vec<_> = w.ledger.state().worktrees.into_keys().collect();
    assert_eq!(kept, [sentinel(&w.two)]);
}

#[test]
fn a_tier_label_starts_nothing_where_the_harness_has_no_model_for_a_tier() {
    let w = world();
    w.label(&w.one, "tier:budget");
    let id = w.assign(&w.one);
    w.engine().pump(t(1)).unwrap();

    let reason = said(&w, &id, 2);

    for must in [w.one.as_str(), "tier:budget", "sentinel"] {
        assert!(reason.contains(must), "{must}: {reason}");
    }
    // Without the label the harness chooses, as for every other bead.
    w.unlabel(&w.one, "tier:budget");
    w.engine().tick(t(3)).unwrap();
    assert_eq!(w.model_of(&id), None);
}

#[test]
fn a_work_store_that_cannot_be_asked_starts_no_session_on_a_guess() {
    // Each time another question of the beat goes unanswered. Whatever is
    // started then runs on what the label says: never on what the role
    // would say of a bead whose labels nobody could read.
    let mut stopped = 0;
    for question in 1.. {
        let mut w = sentinels_run(ModelChoice::Tier(Tier::Balanced));
        w.label(&w.one, "tier:budget");
        let id = w.assign(&w.one);
        // The summon stands in the ledger and waits for a place.
        w.config.cap = 0;
        w.engine().pump(t(1)).unwrap();
        w.config.cap = 3;

        w.store.fail_on_show(question);
        let _ = w.engine().tick(t(2));

        let all_answered = w.store.will_fail_a_show();
        if w.mux.started().is_empty() {
            assert!(!all_answered, "nothing stood in the way");
            // Unknown stops, and uses no start up.
            let intent = w.intent(&id);
            assert_eq!((intent.starts, intent.fired_at), (0, None));
            stopped += 1;
        } else {
            assert_eq!(w.model_of(&id).as_deref(), Some("small"), "{question}");
        }
        if all_answered {
            break;
        }
    }
    // What the bead of the seat carries is one of the questions.
    assert!(stopped > 0);
}

#[test]
fn mail_reaches_a_session_that_runs_whatever_its_bead_says_by_then() {
    let w = sentinels_run(ModelChoice::Tier(Tier::Balanced));
    let at_work = w.at_work(&w.one, "s-1");
    // It came past the API, as from an import: no session could start now.
    w.label(&w.one, "tier:huge");
    let seat = sentinel(&w.one);
    let mail = (w.engine())
        .post(&Actor::Slayer, &seat, Some(&w.one), "Mind this.", t(3))
        .unwrap();

    let pumped = w.engine().pump(t(4)).unwrap();

    // None has to: the one that runs is pointed to it.
    let about = summon(mail, "r4-comment", &seat);
    assert_eq!(pumped.summons, [(about, Step::Delivered { to: at_work })]);
}

#[test]
fn a_summon_that_waits_is_not_asked_what_it_would_run_on() {
    let mut w = sentinels_run(ModelChoice::Tier(Tier::Balanced));
    w.config.cap = 0;
    w.label(&w.one, "tier:huge");
    let id = w.assign(&w.one);

    let pumped = w.engine().pump(t(1)).unwrap();

    let waits = Step::Pending(Pending::AtCap { running: 0, cap: 0 });
    assert_eq!(pumped.summons, [(id, waits)]);
}

#[test]
fn a_summon_its_label_stops_is_not_said_to_wait_for_a_place_any_more() {
    let mut w = sentinels_run(ModelChoice::Tier(Tier::Balanced));
    w.label(&w.one, "tier:huge");
    let id = w.assign(&w.one);
    // No place is free: that is what it waits for, and the view says so.
    w.config.cap = 0;
    w.engine().pump(t(1)).unwrap();
    let waits = |w: &World| w.engine().waits().unwrap().waits;
    let on: Vec<String> = waits(&w).into_iter().map(|wait| wait.on).collect();
    assert_eq!(on, ["a place"]);

    // A place is free now, and its label is in the way.
    w.config.cap = 3;
    let reason = said(&w, &id, 2);

    assert!(reason.contains("tier:huge"), "{reason}");
    assert!(!w.intent(&id).at_cap);
    assert_eq!(waits(&w), []);
    // Should every place be taken again, it waits for one again.
    w.config.cap = 0;
    w.engine().tick(t(3)).unwrap();
    assert!(w.intent(&id).at_cap);
}
