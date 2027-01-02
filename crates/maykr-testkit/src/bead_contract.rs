//! The contract of the Bead facade (`maykr_core::BeadStore`): what every work
//! store must do, the in-memory fake and a real adapter alike.
//!
//! Each case is one behaviour. `bead_store_contract!` turns every case into a
//! test of its own, so a failure names the behaviour that broke:
//!
//! ```text
//! maykr_testkit::bead_store_contract!(|| Box::new(MyStore::new()));
//! ```
//!
//! The expression is called once per case and must give a new, empty store
//! each time.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use maykr_core::pieces::{Limits, pieces};
use maykr_core::protocol::ADOPTED;
use maykr_core::{
    Actor, Adopted, Bead, BeadError, BeadFilter, BeadId, BeadKind, BeadState, BeadStore,
    BeadUpdate, Change, ChangeKind, ChangeSeq, ClaimNumber, Comment, Fact, LandingResult, Link,
    NewBead, OldBead, OldComment, Owner, Report, SeatAddress, SessionEnd, Timestamp, Verdict,
    field,
};

/// Lists the cases once. From the list come `CASES` and the tests that
/// `bead_store_contract!` expands to, so a case cannot be left out of either:
/// a case function that is not listed is dead code and fails the check.
macro_rules! cases {
    ($($name:ident),+ $(,)?) => {
        /// Every case of the contract, by name.
        pub const CASES: &[(&str, fn(&mut dyn BeadStore))] = &[
            $((stringify!($name), $name)),+
        ];

        /// Expands to one test per case of the Bead contract. The argument is
        /// an expression that can be called without arguments and gives a new,
        /// empty store in a box.
        ///
        /// A second argument, `unless <expression>`, is for an adapter whose
        /// tool is not installed everywhere. The expression is called
        /// without arguments before each case; when it gives a reason, the
        /// case is not run and says so.
        ///
        /// A mark in front of the expression goes on every case:
        /// `#[ignore = "..."]` keeps a contract that needs a real tool out of
        /// the everyday check. See `docs/build/fast.md`.
        #[macro_export]
        macro_rules! bead_store_contract {
            (#[$mark:meta] $make:expr) => {
                $crate::bead_store_contract!(#[$mark] $make, unless || None::<String>);
            };
            (#[$mark:meta] $make:expr, unless $skip:expr) => {
                $(
                    #[test]
                    #[$mark]
                    fn $name() {
                        if let Some(reason) = ($skip)() {
                            $crate::not_run(&reason);
                            return;
                        }
                        $crate::bead_contract::run_case(stringify!($name), &mut *($make)());
                    }
                )+
            };
            ($make:expr) => {
                $crate::bead_store_contract!(#[cfg(test)] $make, unless || None::<String>);
            };
            ($make:expr, unless $skip:expr) => {
                $crate::bead_store_contract!(#[cfg(test)] $make, unless $skip);
            };
        }
    };
}

cases![
    create_gives_every_bead_its_own_id,
    create_stores_what_it_was_given,
    create_records_one_created_change,
    create_below_an_unknown_parent_is_not_found,
    show_of_an_unknown_id_is_not_found,
    list_returns_every_bead_in_creation_order,
    list_filters_by_kind,
    list_filters_by_parent,
    list_filters_by_label,
    update_changes_the_named_fields_and_records_before_and_after,
    update_leaves_the_other_fields_alone,
    update_sets_changes_and_removes_metadata,
    update_keeps_metadata_apart_from_a_field_of_the_same_name,
    update_that_changes_nothing_records_nothing,
    comment_is_appended_to_the_log,
    comment_to_a_seat_names_the_addressee,
    add_label_puts_it_on_the_bead_and_records_it,
    add_label_that_is_already_there_records_nothing,
    remove_label_takes_it_off_and_records_it,
    remove_label_that_is_not_there_records_nothing,
    a_steer_label_is_stored_from_any_actor,
    add_dependency_makes_the_bead_wait_and_records_it,
    add_dependency_that_is_already_there_records_nothing,
    remove_dependency_ends_the_wait_and_records_it,
    remove_dependency_that_is_not_there_records_nothing,
    a_dependency_needs_both_beads,
    a_bead_cannot_depend_on_itself,
    a_dependency_cycle_is_refused,
    a_move_takes_along_what_lies_below_and_is_one_change,
    a_bead_moves_to_none_and_from_none,
    a_move_to_where_the_bead_lies_records_nothing,
    a_bead_never_comes_to_lie_below_itself,
    a_move_needs_both_beads,
    a_move_does_not_make_two_beads_wait_for_each_other,
    a_closed_bead_moves_and_a_closed_one_takes_a_bead,
    close_closes_the_bead_and_records_it,
    close_of_a_closed_bead_records_nothing,
    close_is_refused_while_a_child_is_not_closed,
    reopen_opens_a_closed_bead_and_records_it,
    reopen_of_an_open_bead_records_nothing,
    a_closed_parent_takes_new_and_reopened_children,
    a_closed_bead_still_takes_comments_labels_and_updates,
    assign_hands_the_bead_to_a_seat_and_records_it,
    assign_to_the_same_seat_again_records_nothing,
    assign_to_another_seat_replaces_the_first,
    list_filters_by_assigned_seat,
    claim_makes_the_seat_the_owner_and_records_it,
    claim_records_the_owner_apart_from_the_actor,
    claim_of_an_owned_bead_is_refused_and_names_the_owner,
    claim_after_the_lease_ran_out_succeeds_and_the_old_number_is_dead,
    claim_numbers_rise_with_every_new_owner,
    claim_of_a_closed_bead_is_refused,
    renew_moves_the_end_of_the_lease_and_records_it,
    renew_to_the_same_end_records_nothing,
    renew_with_a_number_that_is_not_current_is_refused,
    renew_after_the_lease_ran_out_succeeds_while_nobody_else_claimed,
    release_frees_the_bead_and_records_it,
    release_with_an_old_number_is_refused,
    renew_and_release_need_an_owner,
    close_ends_the_claim,
    an_owned_child_keeps_its_parent_from_closing,
    list_filters_by_state,
    list_needs_every_condition_of_the_filter_met,
    ready_returns_open_work_beads_in_creation_order,
    ready_never_returns_an_idea_a_decision_or_a_tracker,
    ready_skips_a_bead_that_waits_for_one_that_is_not_closed,
    ready_skips_an_owned_bead_even_when_its_lease_ran_out,
    ready_skips_a_closed_bead,
    ready_ignores_steering_assignment_and_children,
    record_fact_records_one_change_by_the_actor_given,
    every_fact_is_recorded_as_the_change_of_its_kind,
    record_fact_leaves_the_bead_as_it_is,
    the_same_fact_recorded_twice_is_two_changes,
    a_fact_is_stored_from_any_actor,
    an_adopted_bead_keeps_its_id_and_everything_it_says,
    an_adopted_bead_is_marked_and_has_neither_owner_nor_seat,
    a_closed_bead_comes_over_closed_also_above_an_open_one,
    an_old_comment_keeps_its_time_and_is_the_daemons,
    adopting_again_brings_only_what_is_not_there_and_touches_nothing,
    an_id_that_is_in_use_is_left_alone_and_named,
    a_link_to_a_bead_that_did_not_come_over_is_dropped_and_named,
    a_link_to_an_id_in_use_is_dropped_and_named,
    a_link_the_store_would_refuse_is_dropped_and_named,
    old_beads_in_pieces_come_to_what_one_call_makes_of_them,
    an_adopted_bead_takes_every_later_write_and_a_child,
    a_tracker_is_never_adopted,
    every_verb_refuses_an_unknown_id,
    every_writing_verb_records_its_changes_in_rising_order,
    changes_are_numbered_in_strictly_rising_order,
    changes_since_a_cursor_are_exactly_the_later_ones,
    a_change_carries_its_actor_and_its_time,
];

/// Runs one case of the contract against a new, empty store. Panics when the
/// store breaks the contract, and when there is no case of that name.
pub fn run_case(name: &str, store: &mut dyn BeadStore) {
    let Some((_, case)) = CASES.iter().find(|(case, _)| *case == name) else {
        panic!("the Bead contract has no case {name:?}");
    };
    case(store);
}

// What the cases share.

const T0: Timestamp = Timestamp::from_unix_millis(1_798_000_000_000);

/// A time some seconds after `T0`.
const fn t(seconds: u64) -> Timestamp {
    Timestamp::from_unix_millis(T0.unix_millis() + seconds * 1000)
}

fn seat(text: &str) -> SeatAddress {
    text.parse().expect("a seat address")
}

/// An agent in a seat, without a session.
fn agent(text: &str) -> Actor {
    Actor::Seat {
        seat: seat(text),
        session: None,
    }
}

/// An id no store has given out.
fn unknown() -> BeadId {
    "no-such-bead".parse().expect("a bead id")
}

/// Creates a bead of a kind, as the Slayer, at `T0`.
fn add(store: &mut dyn BeadStore, kind: BeadKind, title: &str) -> BeadId {
    store
        .create(&Actor::Slayer, NewBead::new(kind, title), T0)
        .expect("create")
}

fn task(store: &mut dyn BeadStore, title: &str) -> BeadId {
    add(store, BeadKind::Task, title)
}

/// Creates a bead below another one.
fn child(store: &mut dyn BeadStore, kind: BeadKind, title: &str, parent: &BeadId) -> BeadId {
    let new = NewBead::new(kind, title).parent(parent.clone());
    store.create(&Actor::Slayer, new, T0).expect("create")
}

fn all_changes(store: &dyn BeadStore) -> Vec<Change> {
    store.changes_since(ChangeSeq(0)).expect("changes")
}

/// The number of the latest change: the cursor for "what happens from here on".
fn cursor(store: &dyn BeadStore) -> ChangeSeq {
    all_changes(store).last().map_or(ChangeSeq(0), |c| c.seq)
}

fn changes_after(store: &dyn BeadStore, cursor: ChangeSeq) -> Vec<Change> {
    store.changes_since(cursor).expect("changes")
}

/// What the changes after the cursor did, without who and when.
fn done_after(store: &dyn BeadStore, cursor: ChangeSeq) -> Vec<ChangeKind> {
    changes_after(store, cursor)
        .into_iter()
        .map(|c| c.what)
        .collect()
}

fn ids(beads: &[Bead]) -> Vec<BeadId> {
    beads.iter().map(|b| b.id.clone()).collect()
}

fn listed(store: &dyn BeadStore, filter: BeadFilter) -> Vec<BeadId> {
    ids(&store.list(&filter).expect("list"))
}

fn not_found(id: &BeadId) -> BeadError {
    BeadError::NotFound { id: id.clone() }
}

// create, show

fn create_gives_every_bead_its_own_id(store: &mut dyn BeadStore) {
    let mut seen = Vec::new();
    for n in 0..20 {
        let id = task(store, &format!("Task {n}"));
        assert!(!seen.contains(&id), "{id} was given out twice");
        seen.push(id);
    }
}

fn create_stores_what_it_was_given(store: &mut dyn BeadStore) {
    let epic = add(store, BeadKind::Epic, "Build the loop");
    let new = NewBead::new(BeadKind::Bug, "The check hangs")
        .description("It never returns on an empty workspace.")
        .acceptance("The check returns within a minute.")
        .parent(epic.clone());
    let id = store.create(&agent("uac@maykr"), new, t(5)).unwrap();

    let bead = store.show(&id).unwrap();
    assert_eq!(bead.id, id);
    assert_eq!(bead.kind, BeadKind::Bug);
    assert_eq!(bead.state, BeadState::Open);
    assert_eq!(bead.title, "The check hangs");
    assert_eq!(bead.description, "It never returns on an empty workspace.");
    assert_eq!(bead.acceptance, "The check returns within a minute.");
    assert_eq!(bead.parent, Some(epic.clone()));
    assert!(bead.labels.is_empty());
    assert!(bead.metadata.is_empty());
    assert!(bead.dependencies.is_empty());
    assert_eq!(bead.assigned, None);
    assert_eq!(bead.owner, None);
    assert!(bead.comments.is_empty());

    let plain = store.show(&epic).unwrap();
    assert_eq!(plain.kind, BeadKind::Epic);
    assert_eq!(plain.title, "Build the loop");
    assert_eq!(plain.description, "");
    assert_eq!(plain.acceptance, "");
    assert_eq!(plain.parent, None);
}

fn create_records_one_created_change(store: &mut dyn BeadStore) {
    let before = cursor(store);
    let new = NewBead::new(BeadKind::Decision, "Which mux first?").description("Two options.");
    let id = store.create(&agent("pm@maykr"), new, t(3)).unwrap();

    let changes = changes_after(store, before);
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!(changes[0].bead, id);
    assert_eq!(changes[0].actor, agent("pm@maykr"));
    assert_eq!(changes[0].at, t(3));
    assert_eq!(
        changes[0].what,
        ChangeKind::Created {
            kind: BeadKind::Decision
        }
    );
}

fn create_below_an_unknown_parent_is_not_found(store: &mut dyn BeadStore) {
    let new = NewBead::new(BeadKind::Task, "Orphan").parent(unknown());
    assert_eq!(
        store.create(&Actor::Slayer, new, T0),
        Err(not_found(&unknown()))
    );
    assert_eq!(all_changes(store), []);
    assert_eq!(listed(store, BeadFilter::default()), []);
}

fn show_of_an_unknown_id_is_not_found(store: &mut dyn BeadStore) {
    assert_eq!(store.show(&unknown()), Err(not_found(&unknown())));
    task(store, "Another bead");
    assert_eq!(store.show(&unknown()), Err(not_found(&unknown())));
}

// list

fn list_returns_every_bead_in_creation_order(store: &mut dyn BeadStore) {
    assert_eq!(listed(store, BeadFilter::default()), []);
    let kinds = [
        BeadKind::Tracker,
        BeadKind::Idea,
        BeadKind::Epic,
        BeadKind::Task,
        BeadKind::Bug,
        BeadKind::Decision,
    ];
    let made: Vec<BeadId> = kinds
        .iter()
        .map(|kind| add(store, *kind, kind.as_str()))
        .collect();
    assert_eq!(listed(store, BeadFilter::default()), made);

    let beads = store.list(&BeadFilter::default()).unwrap();
    for bead in &beads {
        assert_eq!(Ok(bead), store.show(&bead.id).as_ref());
    }

    // Every bead: a closed one too.
    store.close(&Actor::Daemon, &made[3], t(1)).unwrap();
    assert_eq!(listed(store, BeadFilter::default()), made);
}

fn list_filters_by_kind(store: &mut dyn BeadStore) {
    let task_1 = task(store, "One");
    let bug = add(store, BeadKind::Bug, "Two");
    let task_2 = task(store, "Three");

    let of = |kind| BeadFilter {
        kind: Some(kind),
        ..BeadFilter::default()
    };
    assert_eq!(listed(store, of(BeadKind::Task)), [task_1, task_2]);
    assert_eq!(listed(store, of(BeadKind::Bug)), [bug]);
    assert_eq!(listed(store, of(BeadKind::Epic)), []);
}

fn list_filters_by_parent(store: &mut dyn BeadStore) {
    let epic = add(store, BeadKind::Epic, "Epic");
    let other = add(store, BeadKind::Epic, "Other epic");
    let task_1 = child(store, BeadKind::Task, "One", &epic);
    let below_task = child(store, BeadKind::Bug, "Below one", &task_1);
    let task_2 = child(store, BeadKind::Task, "Two", &epic);
    let elsewhere = child(store, BeadKind::Task, "Three", &other);

    let below = |parent: &BeadId| BeadFilter {
        parent: Some(parent.clone()),
        ..BeadFilter::default()
    };
    // Only the beads directly below, not their children.
    assert_eq!(listed(store, below(&epic)), [task_1.clone(), task_2]);
    assert_eq!(
        listed(store, below(&task_1)),
        std::slice::from_ref(&below_task)
    );
    assert_eq!(listed(store, below(&other)), [elsewhere]);
    assert_eq!(listed(store, below(&below_task)), []);
    // A parent nobody knows has no children; that is not an error.
    assert_eq!(listed(store, below(&unknown())), []);
}

fn list_filters_by_label(store: &mut dyn BeadStore) {
    let one = task(store, "One");
    let two = task(store, "Two");
    let three = task(store, "Three");
    for id in [&one, &three] {
        store.add_label(&Actor::Slayer, id, "risky", T0).unwrap();
    }
    store.add_label(&Actor::Slayer, &two, "docs", T0).unwrap();
    store.add_label(&Actor::Slayer, &three, "docs", T0).unwrap();

    let with = |label: &str| BeadFilter {
        label: Some(label.to_owned()),
        ..BeadFilter::default()
    };
    assert_eq!(listed(store, with("risky")), [one, three.clone()]);
    assert_eq!(listed(store, with("docs")), [two, three]);
    assert_eq!(listed(store, with("risk")), []);
}

// update

fn field_set(field: impl Into<String>, before: Option<&str>, after: Option<&str>) -> ChangeKind {
    ChangeKind::FieldSet {
        field: field.into(),
        before: before.map(str::to_owned),
        after: after.map(str::to_owned),
    }
}

fn update_changes_the_named_fields_and_records_before_and_after(store: &mut dyn BeadStore) {
    let new = NewBead::new(BeadKind::Task, "Old title").description("Old text");
    let id = store.create(&Actor::Slayer, new, T0).unwrap();
    let before = cursor(store);

    let update = BeadUpdate::new()
        .title("New title")
        .description("New text")
        .acceptance("The check is green.");
    store.update(&agent("pm@maykr"), &id, update, t(1)).unwrap();

    let bead = store.show(&id).unwrap();
    assert_eq!(bead.title, "New title");
    assert_eq!(bead.description, "New text");
    assert_eq!(bead.acceptance, "The check is green.");

    // One change per field, in the order title, description, acceptance.
    let changes = changes_after(store, before);
    let done: Vec<ChangeKind> = changes.iter().map(|c| c.what.clone()).collect();
    assert_eq!(
        done,
        [
            field_set(field::TITLE, Some("Old title"), Some("New title")),
            field_set(field::DESCRIPTION, Some("Old text"), Some("New text")),
            field_set(field::ACCEPTANCE, Some(""), Some("The check is green.")),
        ]
    );
    for change in &changes {
        assert_eq!(change.bead, id);
        assert_eq!(change.actor, agent("pm@maykr"));
        assert_eq!(change.at, t(1));
    }
    assert!(changes[0].seq < changes[1].seq && changes[1].seq < changes[2].seq);
}

fn update_leaves_the_other_fields_alone(store: &mut dyn BeadStore) {
    let new = NewBead::new(BeadKind::Task, "Title")
        .description("Text")
        .acceptance("Done when green.");
    let id = store.create(&Actor::Slayer, new, T0).unwrap();
    let other = task(store, "Other");
    let was = store.show(&id).unwrap();
    let before = cursor(store);

    let update = BeadUpdate::new().description("Better text");
    store.update(&Actor::Slayer, &id, update, t(1)).unwrap();

    let expected = Bead {
        description: "Better text".to_owned(),
        ..was
    };
    assert_eq!(store.show(&id).unwrap(), expected);
    assert_eq!(store.show(&other).unwrap().description, "");
    assert_eq!(
        done_after(store, before),
        [field_set(
            field::DESCRIPTION,
            Some("Text"),
            Some("Better text")
        )]
    );
}

fn update_sets_changes_and_removes_metadata(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let head = field::metadata("head");

    let before = cursor(store);
    let update = BeadUpdate::new().set_metadata("head", "abc");
    store.update(&Actor::Daemon, &id, update, t(1)).unwrap();
    assert_eq!(store.show(&id).unwrap().metadata["head"], "abc");
    assert_eq!(
        done_after(store, before),
        [field_set(&head, None, Some("abc"))]
    );

    let before = cursor(store);
    let update = BeadUpdate::new().set_metadata("head", "def");
    store.update(&Actor::Daemon, &id, update, t(2)).unwrap();
    assert_eq!(store.show(&id).unwrap().metadata["head"], "def");
    assert_eq!(
        done_after(store, before),
        [field_set(&head, Some("abc"), Some("def"))]
    );

    let before = cursor(store);
    let update = BeadUpdate::new().remove_metadata("head");
    store.update(&Actor::Daemon, &id, update, t(3)).unwrap();
    assert!(store.show(&id).unwrap().metadata.is_empty());
    assert_eq!(
        done_after(store, before),
        [field_set(&head, Some("def"), None)]
    );

    // Several entries in one call: one change each, in the order of the keys,
    // after the changes to the plain fields.
    let before = cursor(store);
    let update = BeadUpdate::new()
        .set_metadata("branch", "maykr-12")
        .set_metadata("attempt", "1")
        .title("Renamed");
    store.update(&Actor::Daemon, &id, update, t(4)).unwrap();
    assert_eq!(
        done_after(store, before),
        [
            field_set(field::TITLE, Some("Task"), Some("Renamed")),
            field_set(field::metadata("attempt"), None, Some("1")),
            field_set(field::metadata("branch"), None, Some("maykr-12")),
        ]
    );
    let bead = store.show(&id).unwrap();
    assert_eq!(bead.metadata.len(), 2);
    assert_eq!(bead.metadata["attempt"], "1");
    assert_eq!(bead.metadata["branch"], "maykr-12");
}

fn update_keeps_metadata_apart_from_a_field_of_the_same_name(store: &mut dyn BeadStore) {
    let id = task(store, "The title");
    let before = cursor(store);

    let update = BeadUpdate::new().set_metadata("title", "not the title");
    store.update(&Actor::Slayer, &id, update, t(1)).unwrap();

    let bead = store.show(&id).unwrap();
    assert_eq!(bead.title, "The title");
    assert_eq!(bead.metadata["title"], "not the title");
    assert_eq!(
        done_after(store, before),
        [field_set("metadata.title", None, Some("not the title"))]
    );
}

fn update_that_changes_nothing_records_nothing(store: &mut dyn BeadStore) {
    let new = NewBead::new(BeadKind::Task, "Title").description("Text");
    let id = store.create(&Actor::Slayer, new, T0).unwrap();
    let update = BeadUpdate::new().set_metadata("head", "abc");
    store.update(&Actor::Slayer, &id, update, T0).unwrap();
    let was = store.show(&id).unwrap();
    let before = cursor(store);

    let same = BeadUpdate::new()
        .title("Title")
        .description("Text")
        .acceptance("")
        .set_metadata("head", "abc")
        .remove_metadata("never-set");
    store.update(&agent("uac@maykr"), &id, same, t(1)).unwrap();
    store
        .update(&agent("uac@maykr"), &id, BeadUpdate::new(), t(2))
        .unwrap();

    assert_eq!(changes_after(store, before), []);
    assert_eq!(store.show(&id).unwrap(), was);
}

// comment

fn comment_is_appended_to_the_log(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let before = cursor(store);

    store
        .comment(&Actor::Slayer, &id, None, "Why this way?", t(1))
        .unwrap();
    let uac = agent("uac@maykr");
    store.comment(&uac, &id, None, "Because.", t(2)).unwrap();
    // The same words again are a new comment, not "nothing changed".
    store.comment(&uac, &id, None, "Because.", t(3)).unwrap();

    let changes = changes_after(store, before);
    assert_eq!(changes.len(), 3, "{changes:?}");
    for change in &changes {
        assert_eq!(change.bead, id);
        assert_eq!(change.what, ChangeKind::CommentAdded { to: None });
    }
    assert_eq!(changes[0].actor, Actor::Slayer);
    assert_eq!(changes[1].actor, uac);

    let comment = |n: usize, author: &Actor, text: &str, at| Comment {
        seq: changes[n].seq,
        author: author.clone(),
        at,
        to: None,
        text: text.to_owned(),
    };
    assert_eq!(
        store.show(&id).unwrap().comments,
        [
            comment(0, &Actor::Slayer, "Why this way?", t(1)),
            comment(1, &uac, "Because.", t(2)),
            comment(2, &uac, "Because.", t(3)),
        ]
    );
}

fn comment_to_a_seat_names_the_addressee(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let other = task(store, "Other");
    let before = cursor(store);
    let sentinel = agent("sentinel@maykr/maykr-12");
    let uac = seat("uac@maykr");

    store
        .comment(&sentinel, &id, Some(&uac), "Which base?", t(1))
        .unwrap();

    let changes = changes_after(store, before);
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!(changes[0].actor, sentinel);
    assert_eq!(
        changes[0].what,
        ChangeKind::CommentAdded {
            to: Some(uac.clone())
        }
    );
    let comments = store.show(&id).unwrap().comments;
    assert_eq!(comments.len(), 1);
    assert_eq!(comments[0].to, Some(uac));
    assert_eq!(comments[0].text, "Which base?");
    assert!(store.show(&other).unwrap().comments.is_empty());
}

// label

fn label_added(label: &str) -> ChangeKind {
    ChangeKind::LabelAdded {
        label: label.to_owned(),
    }
}

fn label_removed(label: &str) -> ChangeKind {
    ChangeKind::LabelRemoved {
        label: label.to_owned(),
    }
}

fn labels(store: &dyn BeadStore, id: &BeadId) -> Vec<String> {
    let bead = store.show(id).expect("show");
    bead.labels.into_iter().collect()
}

fn add_label_puts_it_on_the_bead_and_records_it(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let other = task(store, "Other");
    let before = cursor(store);

    store
        .add_label(&agent("uac@maykr"), &id, "risky", t(1))
        .unwrap();
    store.add_label(&Actor::Slayer, &id, "docs", t(2)).unwrap();

    assert_eq!(labels(store, &id), ["docs", "risky"]);
    assert_eq!(labels(store, &other), [] as [&str; 0]);
    let changes = changes_after(store, before);
    assert_eq!(changes.len(), 2, "{changes:?}");
    assert_eq!(changes[0].bead, id);
    assert_eq!(changes[0].actor, agent("uac@maykr"));
    assert_eq!(changes[0].at, t(1));
    assert_eq!(changes[0].what, label_added("risky"));
    assert_eq!(changes[1].actor, Actor::Slayer);
    assert_eq!(changes[1].what, label_added("docs"));
}

fn add_label_that_is_already_there_records_nothing(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    store.add_label(&Actor::Slayer, &id, "risky", t(1)).unwrap();
    let before = cursor(store);

    store.add_label(&Actor::Slayer, &id, "risky", t(2)).unwrap();
    store
        .add_label(&agent("uac@maykr"), &id, "risky", t(3))
        .unwrap();

    assert_eq!(changes_after(store, before), []);
    assert_eq!(labels(store, &id), ["risky"]);
}

fn remove_label_takes_it_off_and_records_it(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    store.add_label(&Actor::Slayer, &id, "risky", t(1)).unwrap();
    store.add_label(&Actor::Slayer, &id, "docs", t(1)).unwrap();
    let before = cursor(store);

    store
        .remove_label(&agent("uac@maykr"), &id, "risky", t(2))
        .unwrap();

    assert_eq!(labels(store, &id), ["docs"]);
    let changes = changes_after(store, before);
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!(changes[0].bead, id);
    assert_eq!(changes[0].actor, agent("uac@maykr"));
    assert_eq!(changes[0].at, t(2));
    assert_eq!(changes[0].what, label_removed("risky"));
}

fn remove_label_that_is_not_there_records_nothing(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    store.add_label(&Actor::Slayer, &id, "docs", t(1)).unwrap();
    let before = cursor(store);

    store
        .remove_label(&Actor::Slayer, &id, "risky", t(2))
        .unwrap();

    assert_eq!(changes_after(store, before), []);
    assert_eq!(labels(store, &id), ["docs"]);
}

/// The store holds no policy: who may steer is decided above it.
fn a_steer_label_is_stored_from_any_actor(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let before = cursor(store);
    let sentinel = agent("sentinel@maykr/maykr-12");

    store.add_label(&sentinel, &id, "steer:go", t(1)).unwrap();
    store
        .add_label(&Actor::Daemon, &id, "steer:hold", t(2))
        .unwrap();
    assert_eq!(labels(store, &id), ["steer:go", "steer:hold"]);
    store
        .remove_label(&sentinel, &id, "steer:hold", t(3))
        .unwrap();
    assert_eq!(labels(store, &id), ["steer:go"]);

    let changes = changes_after(store, before);
    let by: Vec<(&Actor, &ChangeKind)> = changes.iter().map(|c| (&c.actor, &c.what)).collect();
    assert_eq!(
        by,
        [
            (&sentinel, &label_added("steer:go")),
            (&Actor::Daemon, &label_added("steer:hold")),
            (&sentinel, &label_removed("steer:hold")),
        ]
    );
}

// dependency

fn dependencies(store: &dyn BeadStore, id: &BeadId) -> Vec<BeadId> {
    let bead = store.show(id).expect("show");
    bead.dependencies.into_iter().collect()
}

fn add_dependency_makes_the_bead_wait_and_records_it(store: &mut dyn BeadStore) {
    let first = task(store, "First");
    let second = task(store, "Second");
    let before = cursor(store);
    let uac = agent("uac@maykr");

    store.add_dependency(&uac, &second, &first, t(1)).unwrap();

    assert_eq!(dependencies(store, &second), std::slice::from_ref(&first));
    // The wait has a direction: the first bead waits for nothing.
    assert_eq!(dependencies(store, &first), []);
    let changes = changes_after(store, before);
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!(changes[0].bead, second);
    assert_eq!(changes[0].actor, uac);
    assert_eq!(changes[0].at, t(1));
    assert_eq!(changes[0].what, ChangeKind::DependencyAdded { on: first });
}

fn add_dependency_that_is_already_there_records_nothing(store: &mut dyn BeadStore) {
    let first = task(store, "First");
    let second = task(store, "Second");
    let slayer = Actor::Slayer;
    store
        .add_dependency(&slayer, &second, &first, t(1))
        .unwrap();
    let before = cursor(store);

    store
        .add_dependency(&slayer, &second, &first, t(2))
        .unwrap();

    assert_eq!(changes_after(store, before), []);
    assert_eq!(dependencies(store, &second), [first]);
}

fn remove_dependency_ends_the_wait_and_records_it(store: &mut dyn BeadStore) {
    let first = task(store, "First");
    let other = task(store, "Other");
    let second = task(store, "Second");
    let slayer = Actor::Slayer;
    store
        .add_dependency(&slayer, &second, &first, t(1))
        .unwrap();
    store
        .add_dependency(&slayer, &second, &other, t(1))
        .unwrap();
    let before = cursor(store);
    let uac = agent("uac@maykr");

    store
        .remove_dependency(&uac, &second, &first, t(2))
        .unwrap();

    assert_eq!(dependencies(store, &second), [other]);
    let changes = changes_after(store, before);
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!(changes[0].bead, second);
    assert_eq!(changes[0].actor, uac);
    assert_eq!(changes[0].at, t(2));
    assert_eq!(changes[0].what, ChangeKind::DependencyRemoved { on: first });
}

fn remove_dependency_that_is_not_there_records_nothing(store: &mut dyn BeadStore) {
    let first = task(store, "First");
    let second = task(store, "Second");
    let slayer = Actor::Slayer;
    store
        .add_dependency(&slayer, &second, &first, t(1))
        .unwrap();
    let before = cursor(store);

    // The other direction was never there.
    store
        .remove_dependency(&slayer, &first, &second, t(2))
        .unwrap();

    assert_eq!(changes_after(store, before), []);
    assert_eq!(dependencies(store, &second), [first]);
}

fn a_dependency_needs_both_beads(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let before = cursor(store);
    let slayer = Actor::Slayer;

    assert_eq!(
        store.add_dependency(&slayer, &id, &unknown(), t(1)),
        Err(not_found(&unknown()))
    );
    assert_eq!(
        store.add_dependency(&slayer, &unknown(), &id, t(1)),
        Err(not_found(&unknown()))
    );
    assert_eq!(
        store.remove_dependency(&slayer, &id, &unknown(), t(1)),
        Err(not_found(&unknown()))
    );
    assert_eq!(
        store.remove_dependency(&slayer, &unknown(), &id, t(1)),
        Err(not_found(&unknown()))
    );
    assert_eq!(changes_after(store, before), []);
    assert_eq!(dependencies(store, &id), []);
}

fn a_bead_cannot_depend_on_itself(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let before = cursor(store);

    assert_eq!(
        store.add_dependency(&Actor::Slayer, &id, &id, t(1)),
        Err(BeadError::DependencyCycle {
            id: id.clone(),
            on: id.clone()
        })
    );
    assert_eq!(changes_after(store, before), []);
    assert_eq!(dependencies(store, &id), []);
}

fn a_dependency_cycle_is_refused(store: &mut dyn BeadStore) {
    let a = task(store, "A");
    let b = task(store, "B");
    let c = task(store, "C");
    let slayer = Actor::Slayer;
    // C waits for B, B waits for A.
    store.add_dependency(&slayer, &b, &a, t(1)).unwrap();
    store.add_dependency(&slayer, &c, &b, t(1)).unwrap();
    let before = cursor(store);

    let cycle = |id: &BeadId, on: &BeadId| {
        Err(BeadError::DependencyCycle {
            id: id.clone(),
            on: on.clone(),
        })
    };
    assert_eq!(store.add_dependency(&slayer, &a, &b, t(2)), cycle(&a, &b));
    assert_eq!(store.add_dependency(&slayer, &a, &c, t(2)), cycle(&a, &c));
    assert_eq!(changes_after(store, before), []);
    assert_eq!(dependencies(store, &a), []);

    // Waiting for the same bead on two paths is no cycle.
    store.add_dependency(&slayer, &c, &a, t(3)).unwrap();
    // Once B no longer waits for A, A may wait for B.
    store.remove_dependency(&slayer, &b, &a, t(4)).unwrap();
    store.add_dependency(&slayer, &a, &b, t(5)).unwrap();
    assert_eq!(dependencies(store, &a), [b]);
}

// moves

fn parent(store: &dyn BeadStore, id: &BeadId) -> Option<BeadId> {
    store.show(id).unwrap().parent
}

fn moved(before: Option<&BeadId>, after: Option<&BeadId>) -> ChangeKind {
    let text = |id: Option<&BeadId>| id.map(BeadId::to_string);
    field_set(
        field::PARENT,
        text(before).as_deref(),
        text(after).as_deref(),
    )
}

fn below(store: &dyn BeadStore, parent: &BeadId) -> Vec<BeadId> {
    let filter = BeadFilter {
        parent: Some(parent.clone()),
        ..BeadFilter::default()
    };
    listed(store, filter)
}

fn a_move_takes_along_what_lies_below_and_is_one_change(store: &mut dyn BeadStore) {
    let old = add(store, BeadKind::Epic, "Old Mission");
    let epic = child(store, BeadKind::Epic, "Part", &old);
    let low = child(store, BeadKind::Task, "Low", &epic);
    // Made after what comes below it.
    let new = add(store, BeadKind::Epic, "New Mission");
    let before = cursor(store);

    let uac = agent("uac@maykr");
    store.set_parent(&uac, &epic, Some(&new), t(1)).unwrap();

    assert_eq!(parent(store, &epic), Some(new.clone()));
    assert_eq!(parent(store, &low), Some(epic.clone()));
    assert_eq!(below(store, &old), []);
    assert_eq!(below(store, &new), std::slice::from_ref(&epic));
    let changes = changes_after(store, before);
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!(changes[0].bead, epic);
    assert_eq!((&changes[0].actor, changes[0].at), (&uac, t(1)));
    assert_eq!(changes[0].what, moved(Some(&old), Some(&new)));
    // The order of creation and the ids are what they were.
    let all = listed(store, BeadFilter::default());
    assert_eq!(all, [old.clone(), epic, low, new.clone()]);
    store.close(&Actor::Slayer, &old, t(2)).unwrap();
    let closed = store.close(&Actor::Slayer, &new, t(3));
    assert!(matches!(closed, Err(BeadError::OpenChildren { .. })));
}

fn a_bead_moves_to_none_and_from_none(store: &mut dyn BeadStore) {
    let mission = add(store, BeadKind::Epic, "Mission");
    let task = child(store, BeadKind::Task, "Task", &mission);
    let loose = add(store, BeadKind::Task, "Loose");
    let before = cursor(store);

    let slayer = Actor::Slayer;
    store.set_parent(&slayer, &task, None, t(1)).unwrap();
    assert_eq!(parent(store, &task), None);
    store
        .set_parent(&slayer, &task, Some(&mission), t(2))
        .unwrap();
    store
        .set_parent(&slayer, &loose, Some(&mission), t(3))
        .unwrap();

    assert_eq!(below(store, &mission), [task, loose]);
    assert_eq!(
        done_after(store, before),
        [
            moved(Some(&mission), None),
            moved(None, Some(&mission)),
            moved(None, Some(&mission)),
        ]
    );
}

fn a_move_to_where_the_bead_lies_records_nothing(store: &mut dyn BeadStore) {
    let mission = add(store, BeadKind::Epic, "Mission");
    let task = child(store, BeadKind::Task, "Task", &mission);
    let before = cursor(store);

    let slayer = Actor::Slayer;
    store
        .set_parent(&slayer, &task, Some(&mission), t(1))
        .unwrap();
    store.set_parent(&slayer, &mission, None, t(1)).unwrap();

    assert_eq!(parent(store, &task), Some(mission));
    assert_eq!(changes_after(store, before), []);
}

fn a_bead_never_comes_to_lie_below_itself(store: &mut dyn BeadStore) {
    let top = add(store, BeadKind::Epic, "Top");
    let epic = child(store, BeadKind::Epic, "Epic", &top);
    let low = child(store, BeadKind::Task, "Low", &epic);
    let before = cursor(store);

    for (id, below) in [(&top, &top), (&top, &epic), (&top, &low), (&epic, &low)] {
        assert_eq!(
            store.set_parent(&Actor::Slayer, id, Some(below), t(1)),
            Err(BeadError::BelowItself {
                id: id.clone(),
                parent: below.clone(),
            })
        );
    }

    assert_eq!(parent(store, &top), None);
    assert_eq!(parent(store, &epic), Some(top));
    assert_eq!(changes_after(store, before), []);
}

fn a_move_needs_both_beads(store: &mut dyn BeadStore) {
    let mission = add(store, BeadKind::Epic, "Mission");
    let task = child(store, BeadKind::Task, "Task", &mission);
    let before = cursor(store);

    let nobody = unknown();
    for (id, below) in [
        (&task, Some(&nobody)),
        (&nobody, Some(&mission)),
        (&nobody, None),
    ] {
        assert_eq!(
            store.set_parent(&Actor::Slayer, id, below, t(1)),
            Err(not_found(&nobody))
        );
    }

    assert_eq!(parent(store, &task), Some(mission));
    assert_eq!(changes_after(store, before), []);
}

/// A bead closes after all that lie below it, so a bead and one above it
/// that wait for each other would never end.
fn a_move_does_not_make_two_beads_wait_for_each_other(store: &mut dyn BeadStore) {
    let slayer = Actor::Slayer;
    let top = add(store, BeadKind::Epic, "Top");
    let mission = child(store, BeadKind::Epic, "Mission", &top);
    let epic = add(store, BeadKind::Epic, "Epic");
    let low = child(store, BeadKind::Task, "Low", &epic);
    let between = task(store, "Between");

    let pairs = [
        (&epic, &mission),
        (&low, &mission),
        (&low, &top),
        (&mission, &epic),
        (&mission, &low),
        (&top, &epic),
    ];
    for (waits, on) in pairs {
        store.add_dependency(&slayer, waits, on, t(1)).unwrap();
        let before = cursor(store);
        assert_eq!(
            store.set_parent(&slayer, &epic, Some(&mission), t(2)),
            Err(BeadError::WaitsAcross {
                id: epic.clone(),
                parent: mission.clone(),
                waits: waits.clone(),
                on: on.clone(),
            })
        );
        assert_eq!(changes_after(store, before), []);
        store.remove_dependency(&slayer, waits, on, t(3)).unwrap();
    }

    // Also through another bead.
    store.add_dependency(&slayer, &low, &between, t(4)).unwrap();
    store
        .add_dependency(&slayer, &between, &mission, t(4))
        .unwrap();
    let refused = store.set_parent(&slayer, &epic, Some(&mission), t(5));
    assert!(matches!(refused, Err(BeadError::WaitsAcross { .. })));
    store
        .remove_dependency(&slayer, &between, &mission, t(6))
        .unwrap();

    // What lies beside them may wait, and be waited for.
    let beside = child(store, BeadKind::Task, "Beside", &mission);
    store.add_dependency(&slayer, &beside, &epic, t(7)).unwrap();
    store
        .set_parent(&slayer, &epic, Some(&mission), t(8))
        .unwrap();
    assert_eq!(parent(store, &epic), Some(mission));
    assert_eq!(dependencies(store, &beside), [epic]);
}

fn a_closed_bead_moves_and_a_closed_one_takes_a_bead(store: &mut dyn BeadStore) {
    let slayer = Actor::Slayer;
    let mission = add(store, BeadKind::Epic, "Mission");
    let done = task(store, "Done");
    let open = task(store, "Open");
    store.close(&slayer, &done, t(1)).unwrap();
    store
        .set_parent(&slayer, &done, Some(&mission), t(2))
        .unwrap();
    assert_eq!(state(store, &done), BeadState::Closed);
    store.close(&slayer, &mission, t(3)).unwrap();

    store
        .set_parent(&slayer, &open, Some(&mission), t(4))
        .unwrap();
    assert_eq!(state(store, &mission), BeadState::Closed);
    assert_eq!(below(store, &mission), [done, open]);
}

// close, reopen

fn state(store: &dyn BeadStore, id: &BeadId) -> BeadState {
    store.show(id).expect("show").state
}

fn close_closes_the_bead_and_records_it(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let other = task(store, "Other");
    let before = cursor(store);

    store.close(&Actor::Daemon, &id, t(1)).unwrap();

    assert_eq!(state(store, &id), BeadState::Closed);
    assert_eq!(state(store, &other), BeadState::Open);
    let changes = changes_after(store, before);
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!(changes[0].bead, id);
    assert_eq!(changes[0].actor, Actor::Daemon);
    assert_eq!(changes[0].at, t(1));
    assert_eq!(changes[0].what, ChangeKind::Closed);
}

fn close_of_a_closed_bead_records_nothing(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    store.close(&Actor::Daemon, &id, t(1)).unwrap();
    let before = cursor(store);

    store.close(&Actor::Slayer, &id, t(2)).unwrap();

    assert_eq!(changes_after(store, before), []);
    assert_eq!(state(store, &id), BeadState::Closed);
}

fn close_is_refused_while_a_child_is_not_closed(store: &mut dyn BeadStore) {
    let epic = add(store, BeadKind::Epic, "Epic");
    let one = child(store, BeadKind::Task, "One", &epic);
    let two = child(store, BeadKind::Bug, "Two", &epic);
    let before = cursor(store);
    let slayer = Actor::Slayer;

    // The error names the children in the way, in the order they were created.
    let open = |open: &[&BeadId]| {
        Err(BeadError::OpenChildren {
            id: epic.clone(),
            open: open.iter().map(|id| (*id).clone()).collect(),
        })
    };
    assert_eq!(store.close(&slayer, &epic, t(1)), open(&[&one, &two]));
    assert_eq!(changes_after(store, before), []);
    assert_eq!(state(store, &epic), BeadState::Open);

    store.close(&slayer, &one, t(2)).unwrap();
    assert_eq!(store.close(&slayer, &epic, t(3)), open(&[&two]));
    assert_eq!(state(store, &epic), BeadState::Open);

    store.close(&slayer, &two, t(4)).unwrap();
    store.close(&slayer, &epic, t(5)).unwrap();
    assert_eq!(state(store, &epic), BeadState::Closed);
}

fn reopen_opens_a_closed_bead_and_records_it(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    store.close(&Actor::Daemon, &id, t(1)).unwrap();
    let before = cursor(store);

    store.reopen(&Actor::Slayer, &id, t(2)).unwrap();

    assert_eq!(state(store, &id), BeadState::Open);
    let changes = changes_after(store, before);
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!(changes[0].bead, id);
    assert_eq!(changes[0].actor, Actor::Slayer);
    assert_eq!(changes[0].at, t(2));
    assert_eq!(changes[0].what, ChangeKind::Reopened);
}

fn reopen_of_an_open_bead_records_nothing(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let before = cursor(store);

    store.reopen(&Actor::Slayer, &id, t(1)).unwrap();

    assert_eq!(changes_after(store, before), []);
    assert_eq!(state(store, &id), BeadState::Open);
}

/// The rule about children guards the moment of closing, nothing more.
fn a_closed_parent_takes_new_and_reopened_children(store: &mut dyn BeadStore) {
    let epic = add(store, BeadKind::Epic, "Epic");
    let one = child(store, BeadKind::Task, "One", &epic);
    let below_one = child(store, BeadKind::Task, "Below one", &one);
    let slayer = Actor::Slayer;
    store.close(&slayer, &below_one, t(1)).unwrap();
    store.close(&slayer, &one, t(1)).unwrap();
    store.close(&slayer, &epic, t(1)).unwrap();

    // A bug found later goes below the closed epic.
    let late = child(store, BeadKind::Bug, "Found later", &epic);
    assert_eq!(state(store, &late), BeadState::Open);
    store.reopen(&slayer, &below_one, t(2)).unwrap();
    assert_eq!(state(store, &below_one), BeadState::Open);
    assert_eq!(state(store, &one), BeadState::Closed);
    assert_eq!(state(store, &epic), BeadState::Closed);

    // Only the beads directly below count: the epic can be reopened and
    // closed again once its own children are closed, whatever lies deeper.
    store.reopen(&slayer, &epic, t(3)).unwrap();
    assert_eq!(
        store.close(&slayer, &epic, t(4)),
        Err(BeadError::OpenChildren {
            id: epic.clone(),
            open: vec![late.clone()]
        })
    );
    store.close(&slayer, &late, t(5)).unwrap();
    store.close(&slayer, &epic, t(6)).unwrap();
    assert_eq!(state(store, &below_one), BeadState::Open);
}

fn a_closed_bead_still_takes_comments_labels_and_updates(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let other = task(store, "Other");
    store.close(&Actor::Daemon, &id, t(1)).unwrap();
    let before = cursor(store);
    let daemon = Actor::Daemon;

    let update = BeadUpdate::new().set_metadata("landed", "abc");
    store.update(&daemon, &id, update, t(2)).unwrap();
    store
        .comment(&Actor::Slayer, &id, None, "Thanks.", t(3))
        .unwrap();
    store.add_label(&daemon, &id, "docs", t(4)).unwrap();
    store.add_dependency(&daemon, &id, &other, t(5)).unwrap();

    assert_eq!(changes_after(store, before).len(), 4);
    let bead = store.show(&id).unwrap();
    assert_eq!(bead.state, BeadState::Closed);
    assert_eq!(bead.metadata["landed"], "abc");
    assert_eq!(bead.comments.len(), 1);
    assert!(bead.labels.contains("docs"));
    assert!(bead.dependencies.contains(&other));
}

// assign

fn assign_hands_the_bead_to_a_seat_and_records_it(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let other = task(store, "Other");
    let before = cursor(store);
    let uac = agent("uac@maykr");
    let sentinel = seat("sentinel@maykr/maykr-12");

    store.assign(&uac, &id, &sentinel, t(1)).unwrap();

    let bead = store.show(&id).unwrap();
    assert_eq!(bead.assigned, Some(sentinel.clone()));
    // Being handed a bead is not owning it.
    assert_eq!(bead.owner, None);
    assert_eq!(bead.state, BeadState::Open);
    assert_eq!(store.show(&other).unwrap().assigned, None);
    let changes = changes_after(store, before);
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!(changes[0].bead, id);
    assert_eq!(changes[0].actor, uac);
    assert_eq!(changes[0].at, t(1));
    assert_eq!(changes[0].what, ChangeKind::Assigned { seat: sentinel });
}

fn assign_to_the_same_seat_again_records_nothing(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let sentinel = seat("sentinel@maykr/maykr-12");
    store
        .assign(&agent("uac@maykr"), &id, &sentinel, t(1))
        .unwrap();
    let before = cursor(store);

    store
        .assign(&agent("uac@maykr"), &id, &sentinel, t(2))
        .unwrap();
    store.assign(&Actor::Slayer, &id, &sentinel, t(3)).unwrap();

    assert_eq!(changes_after(store, before), []);
    assert_eq!(store.show(&id).unwrap().assigned, Some(sentinel));
}

fn assign_to_another_seat_replaces_the_first(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let first = seat("sentinel@maykr/maykr-12");
    let second = seat("planner@maykr");
    store
        .assign(&agent("uac@maykr"), &id, &first, t(1))
        .unwrap();
    let before = cursor(store);

    store
        .assign(&agent("uac@maykr"), &id, &second, t(2))
        .unwrap();

    assert_eq!(store.show(&id).unwrap().assigned, Some(second.clone()));
    assert_eq!(
        done_after(store, before),
        [ChangeKind::Assigned { seat: second }]
    );
}

fn list_filters_by_assigned_seat(store: &mut dyn BeadStore) {
    let one = task(store, "One");
    let two = task(store, "Two");
    let three = task(store, "Three");
    let _nobody = task(store, "Four");
    let uac = agent("uac@maykr");
    let sentinel = seat("sentinel@maykr/maykr-12");
    let planner = seat("planner@maykr");
    store.assign(&uac, &one, &sentinel, t(1)).unwrap();
    store.assign(&uac, &two, &planner, t(1)).unwrap();
    store.assign(&uac, &three, &sentinel, t(1)).unwrap();

    let to = |seat: &SeatAddress| BeadFilter {
        assigned: Some(seat.clone()),
        ..BeadFilter::default()
    };
    assert_eq!(listed(store, to(&sentinel)), [one, three]);
    assert_eq!(listed(store, to(&planner)), [two]);
    // A seat address is matched whole: the role's seat on another bead is another seat.
    assert_eq!(listed(store, to(&seat("sentinel@maykr/maykr-13"))), []);
    assert_eq!(listed(store, to(&seat("sentinel@maykr"))), []);
}

// claim, renew, release

const SENTINEL: &str = "sentinel@maykr/maykr-12";
const OTHER: &str = "sentinel@maykr/maykr-13";

/// The lease used where its length does not matter: ten minutes from `T0`.
const LEASE: Timestamp = t(600);

/// The first moment after a time: one millisecond later.
fn just_after(time: Timestamp) -> Timestamp {
    Timestamp::from_unix_millis(time.unix_millis() + 1)
}

/// Claims a bead for a seat, with the seat itself as the actor.
fn claim(
    store: &mut dyn BeadStore,
    id: &BeadId,
    owner: &str,
    lease_until: Timestamp,
    at: Timestamp,
) -> Result<ClaimNumber, BeadError> {
    store.claim(&agent(owner), id, &seat(owner), lease_until, at)
}

fn owner(store: &dyn BeadStore, id: &BeadId) -> Option<Owner> {
    store.show(id).expect("show").owner
}

fn stale(id: &BeadId, given: ClaimNumber, current: ClaimNumber) -> BeadError {
    BeadError::StaleClaim {
        id: id.clone(),
        given,
        current,
    }
}

fn claim_makes_the_seat_the_owner_and_records_it(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let other = task(store, "Other");
    let before = cursor(store);

    let number = claim(store, &id, SENTINEL, LEASE, t(1)).unwrap();

    let bead = store.show(&id).unwrap();
    let expected = Owner {
        seat: seat(SENTINEL),
        claim: number,
        lease_until: LEASE,
    };
    assert_eq!(bead.owner, Some(expected));
    assert_eq!(bead.state, BeadState::InProgress);
    // Owning a bead is not being handed it.
    assert_eq!(bead.assigned, None);
    assert_eq!(owner(store, &other), None);
    assert_eq!(state(store, &other), BeadState::Open);

    let changes = changes_after(store, before);
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!(changes[0].bead, id);
    assert_eq!(changes[0].actor, agent(SENTINEL));
    assert_eq!(changes[0].at, t(1));
    assert_eq!(
        changes[0].what,
        ChangeKind::Claimed {
            owner: seat(SENTINEL),
            claim: number,
            lease_until: LEASE
        }
    );
}

/// The store does not decide who may claim for whom.
fn claim_records_the_owner_apart_from_the_actor(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let before = cursor(store);

    let number = store
        .claim(&Actor::Daemon, &id, &seat(SENTINEL), LEASE, t(1))
        .unwrap();

    assert_eq!(owner(store, &id).unwrap().seat, seat(SENTINEL));
    let changes = changes_after(store, before);
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!(changes[0].actor, Actor::Daemon);
    assert_eq!(
        changes[0].what,
        ChangeKind::Claimed {
            owner: seat(SENTINEL),
            claim: number,
            lease_until: LEASE
        }
    );
}

fn claim_of_an_owned_bead_is_refused_and_names_the_owner(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let number = claim(store, &id, SENTINEL, LEASE, t(1)).unwrap();
    let held = Owner {
        seat: seat(SENTINEL),
        claim: number,
        lease_until: LEASE,
    };
    let before = cursor(store);

    let refused = Err(BeadError::AlreadyOwned {
        id: id.clone(),
        owner: held.clone(),
    });
    assert_eq!(claim(store, &id, OTHER, t(900), t(2)), refused);
    // The lease holds up to and including its last moment.
    assert_eq!(claim(store, &id, OTHER, t(900), LEASE), refused);
    // The owner's own seat is refused too: it renews, it does not claim again.
    assert_eq!(claim(store, &id, SENTINEL, t(900), t(3)), refused);
    // So is the daemon: the store knows no actor that may take a held bead.
    let by_daemon = store.claim(&Actor::Daemon, &id, &seat(OTHER), t(900), t(4));
    assert_eq!(by_daemon, refused);

    assert_eq!(changes_after(store, before), []);
    assert_eq!(owner(store, &id), Some(held));
}

fn claim_after_the_lease_ran_out_succeeds_and_the_old_number_is_dead(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let old = claim(store, &id, SENTINEL, LEASE, t(1)).unwrap();
    let before = cursor(store);

    let late = just_after(LEASE);
    let new = claim(store, &id, OTHER, t(1200), late).unwrap();

    assert!(new > old, "{new} must be greater than {old}");
    let taken = Owner {
        seat: seat(OTHER),
        claim: new,
        lease_until: t(1200),
    };
    assert_eq!(owner(store, &id), Some(taken.clone()));
    assert_eq!(state(store, &id), BeadState::InProgress);
    assert_eq!(
        done_after(store, before),
        [ChangeKind::Claimed {
            owner: seat(OTHER),
            claim: new,
            lease_until: t(1200)
        }]
    );

    // The old owner can neither renew nor release.
    let before = cursor(store);
    let old_owner = agent(SENTINEL);
    assert_eq!(
        store.renew(&old_owner, &id, old, t(1800), t(700)),
        Err(stale(&id, old, new))
    );
    assert_eq!(
        store.release(&old_owner, &id, old, t(700)),
        Err(stale(&id, old, new))
    );
    assert_eq!(changes_after(store, before), []);
    assert_eq!(owner(store, &id), Some(taken));
}

fn claim_numbers_rise_with_every_new_owner(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let slayer = Actor::Slayer;
    let mut numbers = Vec::new();

    // Released, then claimed by the same seat and by another one.
    let n = claim(store, &id, SENTINEL, t(100), t(1)).unwrap();
    numbers.push(n);
    store.release(&agent(SENTINEL), &id, n, t(2)).unwrap();
    let n = claim(store, &id, SENTINEL, t(100), t(3)).unwrap();
    numbers.push(n);
    store.release(&agent(SENTINEL), &id, n, t(4)).unwrap();
    numbers.push(claim(store, &id, OTHER, t(100), t(5)).unwrap());
    // Taken over after the lease ran out.
    numbers.push(claim(store, &id, SENTINEL, t(300), t(200)).unwrap());
    // Closed and reopened.
    store.close(&slayer, &id, t(210)).unwrap();
    store.reopen(&slayer, &id, t(220)).unwrap();
    numbers.push(claim(store, &id, OTHER, t(400), t(230)).unwrap());

    for pair in numbers.windows(2) {
        assert!(pair[0] < pair[1], "{} then {}", pair[0], pair[1]);
    }
}

fn claim_of_a_closed_bead_is_refused(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    store.close(&Actor::Daemon, &id, t(1)).unwrap();
    let before = cursor(store);

    assert_eq!(
        claim(store, &id, SENTINEL, LEASE, t(2)),
        Err(BeadError::Closed { id: id.clone() })
    );
    assert_eq!(changes_after(store, before), []);
    assert_eq!(owner(store, &id), None);
    assert_eq!(state(store, &id), BeadState::Closed);
}

fn renew_moves_the_end_of_the_lease_and_records_it(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let number = claim(store, &id, SENTINEL, LEASE, t(1)).unwrap();
    let before = cursor(store);
    let sentinel = agent(SENTINEL);

    store
        .renew(&sentinel, &id, number, t(1200), t(300))
        .unwrap();

    let renewed = Owner {
        seat: seat(SENTINEL),
        claim: number,
        lease_until: t(1200),
    };
    assert_eq!(owner(store, &id), Some(renewed));
    let changes = changes_after(store, before);
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!(changes[0].bead, id);
    assert_eq!(changes[0].actor, sentinel);
    assert_eq!(changes[0].at, t(300));
    assert_eq!(
        changes[0].what,
        ChangeKind::Renewed {
            claim: number,
            lease_until: t(1200)
        }
    );

    // The new end counts: the old one has passed, the bead is still held.
    let refused = claim(store, &id, OTHER, t(2000), just_after(LEASE));
    assert!(
        matches!(refused, Err(BeadError::AlreadyOwned { .. })),
        "{refused:?}"
    );
}

fn renew_to_the_same_end_records_nothing(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let number = claim(store, &id, SENTINEL, LEASE, t(1)).unwrap();
    let before = cursor(store);

    store
        .renew(&agent(SENTINEL), &id, number, LEASE, t(2))
        .unwrap();

    assert_eq!(changes_after(store, before), []);
    assert_eq!(owner(store, &id).unwrap().lease_until, LEASE);
}

fn renew_with_a_number_that_is_not_current_is_refused(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let old = claim(store, &id, SENTINEL, LEASE, t(1)).unwrap();
    store.release(&agent(SENTINEL), &id, old, t(2)).unwrap();
    let current = claim(store, &id, OTHER, LEASE, t(3)).unwrap();
    let held = owner(store, &id);
    let before = cursor(store);

    let old_owner = agent(SENTINEL);
    assert_eq!(
        store.renew(&old_owner, &id, old, t(1200), t(4)),
        Err(stale(&id, old, current))
    );
    // A number never given out is no better than an old one.
    let never = ClaimNumber(current.0 + 1);
    assert_eq!(
        store.renew(&old_owner, &id, never, t(1200), t(4)),
        Err(stale(&id, never, current))
    );
    // Not even the owner's seat gets by with the wrong number.
    assert_eq!(
        store.renew(&agent(OTHER), &id, old, t(1200), t(4)),
        Err(stale(&id, old, current))
    );

    assert_eq!(changes_after(store, before), []);
    assert_eq!(owner(store, &id), held);
}

/// The number is the only fence; the store does not time the owner out.
fn renew_after_the_lease_ran_out_succeeds_while_nobody_else_claimed(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let number = claim(store, &id, SENTINEL, LEASE, t(1)).unwrap();
    let before = cursor(store);

    let late = t(900);
    store
        .renew(&agent(SENTINEL), &id, number, t(1500), late)
        .unwrap();

    assert_eq!(owner(store, &id).unwrap().lease_until, t(1500));
    assert_eq!(
        done_after(store, before),
        [ChangeKind::Renewed {
            claim: number,
            lease_until: t(1500)
        }]
    );
}

fn release_frees_the_bead_and_records_it(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let number = claim(store, &id, SENTINEL, LEASE, t(1)).unwrap();
    let before = cursor(store);
    let sentinel = agent(SENTINEL);

    store.release(&sentinel, &id, number, t(2)).unwrap();

    assert_eq!(owner(store, &id), None);
    assert_eq!(state(store, &id), BeadState::Open);
    let changes = changes_after(store, before);
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!(changes[0].bead, id);
    assert_eq!(changes[0].actor, sentinel);
    assert_eq!(changes[0].at, t(2));
    assert_eq!(changes[0].what, ChangeKind::Released);

    // Free at once: the next owner need not wait for the old lease to end.
    let next = claim(store, &id, OTHER, LEASE, t(3)).unwrap();
    assert!(next > number);
    assert_eq!(owner(store, &id).unwrap().seat, seat(OTHER));
}

fn release_with_an_old_number_is_refused(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let old = claim(store, &id, SENTINEL, LEASE, t(1)).unwrap();
    store.release(&agent(SENTINEL), &id, old, t(2)).unwrap();
    let current = claim(store, &id, OTHER, LEASE, t(3)).unwrap();
    let held = owner(store, &id);
    let before = cursor(store);

    assert_eq!(
        store.release(&agent(SENTINEL), &id, old, t(4)),
        Err(stale(&id, old, current))
    );

    assert_eq!(changes_after(store, before), []);
    assert_eq!(owner(store, &id), held);
    assert_eq!(state(store, &id), BeadState::InProgress);
}

fn renew_and_release_need_an_owner(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let sentinel = agent(SENTINEL);
    let not_owned = Err(BeadError::NotOwned { id: id.clone() });

    // Never claimed.
    let guess = ClaimNumber(1);
    assert_eq!(store.renew(&sentinel, &id, guess, LEASE, t(1)), not_owned);
    assert_eq!(store.release(&sentinel, &id, guess, t(1)), not_owned);

    // Claimed and given up: the number died with the release.
    let number = claim(store, &id, SENTINEL, LEASE, t(2)).unwrap();
    store.release(&sentinel, &id, number, t(3)).unwrap();
    let before = cursor(store);
    assert_eq!(store.renew(&sentinel, &id, number, LEASE, t(4)), not_owned);
    assert_eq!(store.release(&sentinel, &id, number, t(4)), not_owned);

    assert_eq!(changes_after(store, before), []);
    assert_eq!(owner(store, &id), None);
}

fn close_ends_the_claim(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let number = claim(store, &id, SENTINEL, LEASE, t(1)).unwrap();
    let before = cursor(store);

    store.close(&Actor::Daemon, &id, t(2)).unwrap();

    assert_eq!(owner(store, &id), None);
    assert_eq!(state(store, &id), BeadState::Closed);
    let changes = changes_after(store, before);
    let done: Vec<&ChangeKind> = changes.iter().map(|c| &c.what).collect();
    assert_eq!(done, [&ChangeKind::Released, &ChangeKind::Closed]);
    for change in &changes {
        assert_eq!(change.bead, id);
        assert_eq!(change.actor, Actor::Daemon);
        assert_eq!(change.at, t(2));
    }

    // The old owner holds nothing, also after a reopen.
    let sentinel = agent(SENTINEL);
    let not_owned = Err(BeadError::NotOwned { id: id.clone() });
    assert_eq!(store.renew(&sentinel, &id, number, t(900), t(3)), not_owned);
    store.reopen(&Actor::Slayer, &id, t(4)).unwrap();
    assert_eq!(owner(store, &id), None);
    assert_eq!(state(store, &id), BeadState::Open);
    assert_eq!(store.renew(&sentinel, &id, number, t(900), t(5)), not_owned);
}

fn an_owned_child_keeps_its_parent_from_closing(store: &mut dyn BeadStore) {
    let epic = add(store, BeadKind::Epic, "Epic");
    let one = child(store, BeadKind::Task, "One", &epic);
    claim(store, &one, SENTINEL, LEASE, t(1)).unwrap();

    assert_eq!(
        store.close(&Actor::Slayer, &epic, t(2)),
        Err(BeadError::OpenChildren {
            id: epic.clone(),
            open: vec![one]
        })
    );
    assert_eq!(state(store, &epic), BeadState::Open);
}

fn list_filters_by_state(store: &mut dyn BeadStore) {
    let open = task(store, "Open");
    let owned = task(store, "Owned");
    let closed = task(store, "Closed");
    let back = task(store, "Released again");
    let number = claim(store, &owned, SENTINEL, LEASE, t(1)).unwrap();
    store.close(&Actor::Daemon, &closed, t(1)).unwrap();
    let given_up = claim(store, &back, OTHER, LEASE, t(1)).unwrap();
    store.release(&agent(OTHER), &back, given_up, t(2)).unwrap();

    let in_state = |state| BeadFilter {
        state: Some(state),
        ..BeadFilter::default()
    };
    assert_eq!(
        listed(store, in_state(BeadState::Open)),
        [open.clone(), back.clone()]
    );
    assert_eq!(
        listed(store, in_state(BeadState::InProgress)),
        std::slice::from_ref(&owned)
    );
    assert_eq!(listed(store, in_state(BeadState::Closed)), [closed]);

    // A bead is in progress exactly while it has an owner, whatever the lease says.
    let long_after = t(100_000);
    store
        .comment(&Actor::Slayer, &open, None, "Later.", long_after)
        .unwrap();
    assert_eq!(
        listed(store, in_state(BeadState::InProgress)),
        std::slice::from_ref(&owned)
    );
    store
        .release(&agent(SENTINEL), &owned, number, long_after)
        .unwrap();
    assert_eq!(listed(store, in_state(BeadState::InProgress)), []);
    assert_eq!(
        listed(store, in_state(BeadState::Open)),
        [open, owned, back]
    );
}

fn list_needs_every_condition_of_the_filter_met(store: &mut dyn BeadStore) {
    let epic = add(store, BeadKind::Epic, "Epic");
    let uac = agent("uac@maykr");
    let sentinel = seat(SENTINEL);
    // Five beads below the epic. The first meets every condition; each of the
    // others misses exactly one.
    let hit = child(store, BeadKind::Task, "Hit", &epic);
    let wrong_kind = child(store, BeadKind::Bug, "A bug", &epic);
    let no_label = child(store, BeadKind::Task, "No label", &epic);
    let closed = child(store, BeadKind::Task, "Closed", &epic);
    let not_assigned = child(store, BeadKind::Task, "Not assigned", &epic);
    let elsewhere = task(store, "Not below the epic");
    for id in [&hit, &wrong_kind, &closed, &not_assigned, &elsewhere] {
        store.add_label(&uac, id, "risky", t(1)).unwrap();
    }
    for id in [&hit, &wrong_kind, &no_label, &closed, &elsewhere] {
        store.assign(&uac, id, &sentinel, t(1)).unwrap();
    }
    store.close(&uac, &closed, t(2)).unwrap();

    let filter = BeadFilter {
        kind: Some(BeadKind::Task),
        label: Some("risky".to_owned()),
        parent: Some(epic),
        state: Some(BeadState::Open),
        assigned: Some(sentinel),
    };
    assert_eq!(listed(store, filter), [hit]);
}

// ready

fn ready(store: &dyn BeadStore) -> Vec<BeadId> {
    ids(&store.ready().expect("ready"))
}

fn ready_returns_open_work_beads_in_creation_order(store: &mut dyn BeadStore) {
    assert_eq!(ready(store), []);
    let bug = add(store, BeadKind::Bug, "Bug");
    let epic = add(store, BeadKind::Epic, "Epic");
    let one = task(store, "Task");
    let below = child(store, BeadKind::Task, "Task below the epic", &epic);

    assert_eq!(ready(store), [bug, epic, one, below]);
    for bead in store.ready().unwrap() {
        assert_eq!(Ok(&bead), store.show(&bead.id).as_ref());
    }
}

fn ready_never_returns_an_idea_a_decision_or_a_tracker(store: &mut dyn BeadStore) {
    let uac = agent("uac@maykr");
    for kind in [BeadKind::Idea, BeadKind::Decision, BeadKind::Tracker] {
        let id = add(store, kind, kind.as_str());
        // Nothing done to such a bead makes it work.
        store
            .add_label(&Actor::Slayer, &id, "steer:go", t(1))
            .unwrap();
        store.assign(&uac, &id, &seat("pm@maykr"), t(1)).unwrap();
    }
    assert_eq!(ready(store), []);

    let work = task(store, "Task");
    assert_eq!(ready(store), [work]);
}

fn ready_skips_a_bead_that_waits_for_one_that_is_not_closed(store: &mut dyn BeadStore) {
    let first = task(store, "First");
    let question = add(store, BeadKind::Decision, "Which base?");
    let second = task(store, "Second");
    let slayer = Actor::Slayer;
    store
        .add_dependency(&slayer, &second, &first, t(1))
        .unwrap();
    assert_eq!(ready(store), std::slice::from_ref(&first));

    // In progress is not closed: the second still waits, the first is owned.
    let number = claim(store, &first, SENTINEL, LEASE, t(2)).unwrap();
    assert_eq!(ready(store), []);
    store
        .release(&agent(SENTINEL), &first, number, t(3))
        .unwrap();

    store.close(&slayer, &first, t(4)).unwrap();
    assert_eq!(ready(store), std::slice::from_ref(&second));

    // Every dependency counts, of whatever kind: here a decision.
    store
        .add_dependency(&slayer, &second, &question, t(5))
        .unwrap();
    assert_eq!(ready(store), []);
    store.close(&slayer, &question, t(6)).unwrap();
    assert_eq!(ready(store), std::slice::from_ref(&second));

    // A dependency that is opened again is waited for again.
    store.reopen(&slayer, &first, t(7)).unwrap();
    assert_eq!(ready(store), std::slice::from_ref(&first));
    // Without the dependency there is nothing to wait for.
    store
        .remove_dependency(&slayer, &second, &first, t(8))
        .unwrap();
    assert_eq!(ready(store), [first, second]);
}

/// Unknown stops: the store does not hand a bead out again because time
/// passed. Whoever knows the owner is gone releases it or claims it anew.
fn ready_skips_an_owned_bead_even_when_its_lease_ran_out(store: &mut dyn BeadStore) {
    let owned = task(store, "Owned");
    let free = task(store, "Free");
    let number = claim(store, &owned, SENTINEL, LEASE, t(1)).unwrap();
    assert_eq!(ready(store), std::slice::from_ref(&free));

    // Long after the lease: a write with a late time changes nothing about it.
    let late = t(100_000);
    store
        .comment(&Actor::Daemon, &free, None, "Still here.", late)
        .unwrap();
    assert_eq!(ready(store), std::slice::from_ref(&free));

    store.release(&Actor::Daemon, &owned, number, late).unwrap();
    assert_eq!(ready(store), [owned, free]);
}

fn ready_skips_a_closed_bead(store: &mut dyn BeadStore) {
    let done = task(store, "Done");
    let open = task(store, "Open");
    store.close(&Actor::Daemon, &done, t(1)).unwrap();
    assert_eq!(ready(store), std::slice::from_ref(&open));

    store.reopen(&Actor::Slayer, &done, t(2)).unwrap();
    assert_eq!(ready(store), [done, open]);
}

/// Readiness is one fact, steering and assignment are others: the store does
/// not fold them. A hold is honoured above the store.
fn ready_ignores_steering_assignment_and_children(store: &mut dyn BeadStore) {
    let epic = add(store, BeadKind::Epic, "Epic with an open child");
    let held = child(store, BeadKind::Task, "On hold", &epic);
    let assigned = child(store, BeadKind::Task, "Assigned", &epic);
    let plain = child(store, BeadKind::Task, "No go yet", &epic);
    store
        .add_label(&Actor::Slayer, &held, "steer:hold", t(1))
        .unwrap();
    store
        .assign(&agent("uac@maykr"), &assigned, &seat(SENTINEL), t(1))
        .unwrap();

    assert_eq!(ready(store), [epic, held, assigned, plain]);
}

// facts

const HEAD: &str = "0123456789abcdef0123456789abcdef01234567";
const BASE: &str = "89abcdef0123456789abcdef0123456789abcdef";

fn crashed() -> Fact {
    Fact::SessionEnded {
        seat: seat(SENTINEL),
        end: SessionEnd::Crashed,
    }
}

fn record_fact_records_one_change_by_the_actor_given(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let before = cursor(store);

    store
        .record_fact(&Actor::Daemon, &id, crashed(), t(7))
        .unwrap();

    let changes = changes_after(store, before);
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!(changes[0].bead, id);
    assert_eq!(changes[0].actor, Actor::Daemon);
    assert_eq!(changes[0].at, t(7));
    assert_eq!(
        changes[0].what,
        ChangeKind::SessionEnded {
            seat: seat(SENTINEL),
            end: SessionEnd::Crashed
        }
    );
    assert!(changes[0].seq > before, "numbered like any change");
}

fn every_fact_is_recorded_as_the_change_of_its_kind(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let head = || HEAD.parse().expect("a commit id");
    let base = || BASE.parse().expect("a commit id");
    let done = || SessionEnd::Reported {
        report: Report::Done { head: Some(head()) },
    };
    let landed = || LandingResult::Landed { commit: head() };
    let facts = [
        (
            Fact::SessionEnded {
                seat: seat(SENTINEL),
                end: done(),
            },
            ChangeKind::SessionEnded {
                seat: seat(SENTINEL),
                end: done(),
            },
        ),
        (
            Fact::GateVerdict {
                head: head(),
                base: base(),
                verdict: Verdict::Red,
                evidence: Some("gate/maykr-12/1.log".to_owned()),
            },
            ChangeKind::GateVerdict {
                head: head(),
                base: base(),
                verdict: Verdict::Red,
                evidence: Some("gate/maykr-12/1.log".to_owned()),
            },
        ),
        (
            Fact::LandingResult { result: landed() },
            ChangeKind::LandingResult { result: landed() },
        ),
        (Fact::LeaseExpired, ChangeKind::LeaseExpired),
        (Fact::TimerFired, ChangeKind::TimerFired),
        (Fact::BecameReady, ChangeKind::BecameReady),
    ];
    for (fact, change) in facts {
        let before = cursor(store);
        store.record_fact(&Actor::Daemon, &id, fact, t(1)).unwrap();
        assert_eq!(done_after(store, before), [change]);
    }
}

/// A fact says what was found. What follows from it is not the store's to
/// decide: the owner of an expired lease is still the owner.
fn record_fact_leaves_the_bead_as_it_is(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    store
        .claim(&agent(SENTINEL), &id, &seat(SENTINEL), LEASE, t(1))
        .unwrap();
    let before = store.show(&id).unwrap();

    let daemon = Actor::Daemon;
    store
        .record_fact(&daemon, &id, Fact::LeaseExpired, t(900))
        .unwrap();
    store.record_fact(&daemon, &id, crashed(), t(901)).unwrap();
    let landed = Fact::LandingResult {
        result: LandingResult::Landed {
            commit: HEAD.parse().expect("a commit id"),
        },
    };
    store.record_fact(&daemon, &id, landed, t(902)).unwrap();

    assert_eq!(store.show(&id).unwrap(), before);
}

fn the_same_fact_recorded_twice_is_two_changes(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let before = cursor(store);
    for second in [1, 2] {
        store
            .record_fact(&Actor::Daemon, &id, Fact::TimerFired, t(second))
            .unwrap();
    }
    assert_eq!(
        done_after(store, before),
        [ChangeKind::TimerFired, ChangeKind::TimerFired]
    );
}

/// The store holds no policy: who may record a fact is the write guard's to
/// say.
fn a_fact_is_stored_from_any_actor(store: &mut dyn BeadStore) {
    let id = task(store, "Task");
    let before = cursor(store);
    let actors = [Actor::Slayer, agent(SENTINEL), Actor::Daemon];
    for actor in &actors {
        store
            .record_fact(actor, &id, Fact::LeaseExpired, t(1))
            .unwrap();
    }
    let changes = changes_after(store, before);
    let by: Vec<&Actor> = changes.iter().map(|c| &c.actor).collect();
    assert_eq!(by, actors.iter().collect::<Vec<_>>());
}

// adopt

fn id(text: &str) -> BeadId {
    text.parse().expect("a bead id")
}

/// An old task, open, that says nothing but its title.
fn old(text: &str) -> OldBead {
    OldBead::new(id(text), BeadKind::Task, format!("Old {text}"))
}

/// An old task that lies below another bead.
fn old_below(text: &str, parent: &str) -> OldBead {
    OldBead {
        parent: Some(id(parent)),
        ..old(text)
    }
}

/// An old task that waits for other beads.
fn old_waiting(text: &str, on: &[&str]) -> OldBead {
    OldBead {
        dependencies: on.iter().copied().map(id).collect(),
        ..old(text)
    }
}

fn link(from: &str, to: &str) -> Link {
    Link {
        from: id(from),
        to: id(to),
    }
}

/// What an adoption gives that made these beads and left nothing.
fn all_new(made: &[&str]) -> Adopted {
    Adopted {
        new: made.iter().copied().map(id).collect(),
        ..Adopted::default()
    }
}

fn an_adopted_bead_keeps_its_id_and_everything_it_says(store: &mut dyn BeadStore) {
    let here = task(store, "Made here before");
    let epic = OldBead::new(id("shop-7qd"), BeadKind::Epic, "Open the shop");
    let first = old_below("shop-7qd.1", "shop-7qd");
    let bug = OldBead {
        description: "Two rows, one shown.\n\n- a line that starts with a dash".to_owned(),
        acceptance: "Both rows are \"there\".".to_owned(),
        parent: Some(id("shop-7qd")),
        dependencies: BTreeSet::from([id("shop-7qd.1"), id("shop-old_idea")]),
        labels: BTreeSet::from(["risky".to_owned(), "cart, and more".to_owned()]),
        was: "bug, open, priority 1".to_owned(),
        ..OldBead::new(
            id("shop-7qd.2"),
            BeadKind::Bug,
            "The cart loses a row, \u{fc}ber Nacht",
        )
    };
    let idea = OldBead::new(id("shop-old_idea"), BeadKind::Idea, "Sell on Sundays");
    let before = cursor(store);

    let done = store.adopt(&[bug, epic, first, idea], t(5)).unwrap();

    // The new ones are named in the order they were given.
    let made = ["shop-7qd.2", "shop-7qd", "shop-7qd.1", "shop-old_idea"];
    assert_eq!(done, all_new(&made));
    let expected = Bead {
        id: id("shop-7qd.2"),
        kind: BeadKind::Bug,
        state: BeadState::Open,
        title: "The cart loses a row, \u{fc}ber Nacht".to_owned(),
        description: "Two rows, one shown.\n\n- a line that starts with a dash".to_owned(),
        acceptance: "Both rows are \"there\".".to_owned(),
        parent: Some(id("shop-7qd")),
        labels: [ADOPTED, "cart, and more", "risky"]
            .map(str::to_owned)
            .into(),
        metadata: BTreeMap::from([(ADOPTED.to_owned(), "bug, open, priority 1".to_owned())]),
        dependencies: BTreeSet::from([id("shop-7qd.1"), id("shop-old_idea")]),
        assigned: None,
        owner: None,
        comments: Vec::new(),
    };
    assert_eq!(store.show(&id("shop-7qd.2")), Ok(expected));
    let epic = store.show(&id("shop-7qd")).unwrap();
    assert_eq!((epic.kind, epic.parent), (BeadKind::Epic, None));
    assert_eq!(
        store.show(&id("shop-old_idea")).unwrap().kind,
        BeadKind::Idea
    );

    // They stand after what was here, each once, and each was created once.
    let listed = listed(store, BeadFilter::default());
    assert_eq!((listed.len(), &listed[0]), (5, &here));
    let changes = changes_after(store, before);
    let created = |change: &&Change| matches!(change.what, ChangeKind::Created { .. });
    let created: BTreeSet<&BeadId> = changes.iter().filter(created).map(|c| &c.bead).collect();
    assert_eq!(created, done.new.iter().collect());
    assert_rising(&changes);
}

fn an_adopted_bead_is_marked_and_has_neither_owner_nor_seat(store: &mut dyn BeadStore) {
    task(store, "Made here");
    let before = cursor(store);
    let bead = OldBead {
        labels: BTreeSet::from(["docs".to_owned()]),
        was: "feature, in progress".to_owned(),
        ..old("shop-1")
    };

    store.adopt(&[bead], t(3)).unwrap();

    let bead = store.show(&id("shop-1")).unwrap();
    assert_eq!(bead.labels, [ADOPTED, "docs"].map(str::to_owned).into());
    assert_eq!(bead.metadata[ADOPTED], "feature, in progress");
    assert_eq!(bead.metadata.len(), 1);
    assert_eq!((bead.owner, bead.assigned), (None, None));
    let adopted = BeadFilter {
        label: Some(ADOPTED.to_owned()),
        ..BeadFilter::default()
    };
    assert_eq!(listed(store, adopted), [id("shop-1")]);

    // Every change is the daemon's, at the time it was handed.
    let changes = changes_after(store, before);
    for change in &changes {
        assert_eq!((&change.actor, change.at), (&Actor::Daemon, t(3)));
        assert_eq!(change.bead, id("shop-1"));
    }
    let done: Vec<ChangeKind> = changes.into_iter().map(|change| change.what).collect();
    assert_eq!(
        done,
        [
            ChangeKind::Created {
                kind: BeadKind::Task
            },
            field_set(field::metadata(ADOPTED), None, Some("feature, in progress")),
            label_added(ADOPTED),
            label_added("docs"),
        ]
    );
}

/// `close` refuses this and an old store may hold it all the same: what was
/// closed there does not come back as work.
fn a_closed_bead_comes_over_closed_also_above_an_open_one(store: &mut dyn BeadStore) {
    let closed = |bead: OldBead| OldBead {
        closed: true,
        ..bead
    };
    let beads = [
        closed(old("shop-1")),
        old_below("shop-1.1", "shop-1"),
        closed(old_waiting("shop-2", &["shop-1.1"])),
        old_waiting("shop-3", &["shop-2"]),
    ];
    let before = cursor(store);

    store.adopt(&beads, t(1)).unwrap();

    let state = |text: &str| store.show(&id(text)).unwrap().state;
    assert_eq!(state("shop-1"), BeadState::Closed);
    assert_eq!(state("shop-1.1"), BeadState::Open);
    assert_eq!(state("shop-2"), BeadState::Closed);
    // The open ones could be worked on: what they wait for is closed.
    let ready: BTreeSet<BeadId> = ready(store).into_iter().collect();
    assert_eq!(ready, BTreeSet::from([id("shop-1.1"), id("shop-3")]));
    let changes = changes_after(store, before);
    let closed = |change: &&Change| change.what == ChangeKind::Closed;
    let closed: BTreeSet<&BeadId> = changes.iter().filter(closed).map(|c| &c.bead).collect();
    assert_eq!(closed, BTreeSet::from([&id("shop-1"), &id("shop-2")]));
}

/// Nobody can say here who the old author was to maykr. The daemon brings
/// the text, and the time is the one it was written at.
fn an_old_comment_keeps_its_time_and_is_the_daemons(store: &mut dyn BeadStore) {
    let written = |seconds: u64, text: &str| OldComment {
        at: Timestamp::from_unix_millis(1_700_000_000_123 + seconds * 1000),
        text: text.to_owned(),
    };
    let comments = vec![
        written(0, "ada: Which rows?"),
        written(60, "- bob: \"Both\",\nand the third."),
        // Two at the same time stay in their order.
        written(60, "ada: Seen."),
    ];
    let bead = OldBead {
        comments: comments.clone(),
        ..old("shop-1")
    };

    store.adopt(&[bead], t(9)).unwrap();

    let held = store.show(&id("shop-1")).unwrap().comments;
    assert_eq!(held.len(), 3, "{held:?}");
    for (held, given) in held.iter().zip(&comments) {
        assert_eq!((&held.text, held.at), (&given.text, given.at));
        assert_eq!((&held.author, &held.to), (&Actor::Daemon, &None));
    }
    assert!(held[0].seq < held[1].seq && held[1].seq < held[2].seq);
    // The change of a comment has the number and the time of the comment.
    let changes = all_changes(store);
    for comment in &held {
        let change = changes.iter().find(|change| change.seq == comment.seq);
        let change = change.expect("the change that added the comment");
        assert_eq!(change.what, ChangeKind::CommentAdded { to: None });
        assert_eq!((&change.actor, change.at), (&Actor::Daemon, comment.at));
    }
}

fn adopting_again_brings_only_what_is_not_there_and_touches_nothing(store: &mut dyn BeadStore) {
    store.adopt(&[old("shop-1"), old("shop-2")], t(1)).unwrap();
    // Since then one was rewritten and lost its label, the other was closed.
    let update = BeadUpdate::new().title("Rewritten here");
    store
        .update(&agent("uac@maykr"), &id("shop-1"), update, t(2))
        .unwrap();
    store
        .remove_label(&Actor::Slayer, &id("shop-1"), ADOPTED, t(3))
        .unwrap();
    store.close(&Actor::Daemon, &id("shop-2"), t(4)).unwrap();
    let held = [id("shop-1"), id("shop-2")].map(|id| store.show(&id).unwrap());
    let before = cursor(store);

    // The old store went on: another title, a comment, a link, two more.
    let changed = OldBead {
        title: "Another title over there".to_owned(),
        comments: vec![OldComment {
            at: t(0),
            text: "ada: More.".to_owned(),
        }],
        ..old_waiting("shop-1", &["shop-3"])
    };
    let later = [
        changed,
        old("shop-2"),
        old_below("shop-3", "shop-1"),
        // A link to a bead that came over before is made.
        old_waiting("shop-4", &["shop-2"]),
    ];
    let done = store.adopt(&later, t(5)).unwrap();

    let there = Adopted {
        there: vec![id("shop-1"), id("shop-2")],
        ..all_new(&["shop-3", "shop-4"])
    };
    assert_eq!(done, there);
    for bead in &held {
        assert_eq!(store.show(&bead.id).as_ref(), Ok(bead));
    }
    let three = store.show(&id("shop-3")).unwrap();
    assert_eq!(three.parent, Some(id("shop-1")));
    let four = store.show(&id("shop-4")).unwrap();
    assert_eq!(four.dependencies, BTreeSet::from([id("shop-2")]));
    let changes = changes_after(store, before);
    let touched: BTreeSet<&BeadId> = changes.iter().map(|change| &change.bead).collect();
    assert_eq!(touched, BTreeSet::from([&id("shop-3"), &id("shop-4")]));

    // Once more, and with nothing at all: nothing is written.
    let before = cursor(store);
    let done = store.adopt(&later, t(6)).unwrap();
    let all = ["shop-1", "shop-2", "shop-3", "shop-4"].map(id);
    assert_eq!((done.new, done.there), (vec![], all.to_vec()));
    assert_eq!(store.adopt(&[], t(7)), Ok(Adopted::default()));
    assert_eq!(changes_after(store, before), []);
}

fn an_id_that_is_in_use_is_left_alone_and_named(store: &mut dyn BeadStore) {
    let here = task(store, "Made here");
    let held = store.show(&here).unwrap();
    let before = cursor(store);
    let same = OldBead::new(here.clone(), BeadKind::Bug, "Another bead of that id");
    let twice = OldBead::new(id("shop-1"), BeadKind::Bug, "The same id a second time");

    let done = store.adopt(&[same, old("shop-1"), twice], t(1)).unwrap();

    let expected = Adopted {
        taken: vec![here.clone(), id("shop-1")],
        ..all_new(&["shop-1"])
    };
    assert_eq!(done, expected);
    assert_eq!(store.show(&here), Ok(held));
    assert_eq!(store.show(&id("shop-1")).unwrap().title, "Old shop-1");
    let changes = changes_after(store, before);
    assert!(changes.iter().all(|change| change.bead == id("shop-1")));
}

fn a_link_to_a_bead_that_did_not_come_over_is_dropped_and_named(store: &mut dyn BeadStore) {
    let both = OldBead {
        parent: Some(id("shop-gone")),
        ..old_waiting("shop-1", &["shop-2", "shop-mail"])
    };

    let done = store.adopt(&[both, old("shop-2")], t(1)).unwrap();

    // The parents are judged first, then what a bead waits for.
    let expected = Adopted {
        dropped: vec![link("shop-1", "shop-gone"), link("shop-1", "shop-mail")],
        ..all_new(&["shop-1", "shop-2"])
    };
    assert_eq!(done, expected);
    let bead = store.show(&id("shop-1")).unwrap();
    assert_eq!(bead.parent, None);
    assert_eq!(bead.dependencies, BTreeSet::from([id("shop-2")]));
}

/// The bead of that id is another one. A link to it would tie old work to
/// work it never had to do with.
fn a_link_to_an_id_in_use_is_dropped_and_named(store: &mut dyn BeadStore) {
    let here = add(store, BeadKind::Epic, "Made here");
    let same = OldBead::new(here.clone(), BeadKind::Epic, "The old epic");
    let beads = [
        same,
        old_below("shop-1", here.as_str()),
        old_waiting("shop-2", &[here.as_str()]),
    ];

    let done = store.adopt(&beads, t(1)).unwrap();

    let expected = Adopted {
        taken: vec![here.clone()],
        dropped: vec![link("shop-1", here.as_str()), link("shop-2", here.as_str())],
        ..all_new(&["shop-1", "shop-2"])
    };
    assert_eq!(done, expected);
    assert_eq!(store.show(&id("shop-1")).unwrap().parent, None);
    assert!(store.show(&id("shop-2")).unwrap().dependencies.is_empty());
}

/// An old store may hold links this one lets nobody make: a bead that waits
/// for itself, for the bead above it or for one below it, a ring, a bead
/// below itself. The rest of the bead comes over.
fn a_link_the_store_would_refuse_is_dropped_and_named(store: &mut dyn BeadStore) {
    let both = |text: &str, parent: &str, on: &[&str]| OldBead {
        parent: Some(id(parent)),
        ..old_waiting(text, on)
    };
    let beads = [
        // Itself, twice over.
        both("shop-1", "shop-1", &["shop-1"]),
        // Two beads that lie below each other: the first link stands.
        old_below("shop-2", "shop-3"),
        old_below("shop-3", "shop-2"),
        // A ring over three beads: the link that closes it goes.
        old_waiting("shop-4", &["shop-5"]),
        old_waiting("shop-5", &["shop-6"]),
        old_waiting("shop-6", &["shop-4"]),
        // Below shop-8 and shop-9: it waits for both, and the upper for it.
        both("shop-7", "shop-8", &["shop-8", "shop-9"]),
        old_below("shop-8", "shop-9"),
        old_waiting("shop-9", &["shop-7"]),
    ];

    let done = store.adopt(&beads, t(1)).unwrap();

    let all = [1, 2, 3, 4, 5, 6, 7, 8, 9].map(|n| format!("shop-{n}"));
    let expected = Adopted {
        dropped: vec![
            link("shop-1", "shop-1"),
            link("shop-3", "shop-2"),
            link("shop-1", "shop-1"),
            link("shop-6", "shop-4"),
            link("shop-7", "shop-8"),
            link("shop-7", "shop-9"),
            link("shop-9", "shop-7"),
        ],
        ..all_new(&all.each_ref().map(String::as_str))
    };
    assert_eq!(done, expected);
    let shown = |text: &str| store.show(&id(text)).unwrap();
    let parents = all.each_ref().map(|text| shown(text).parent);
    let mut wanted = [const { None }; 9];
    wanted[1] = Some(id("shop-3"));
    wanted[6] = Some(id("shop-8"));
    wanted[7] = Some(id("shop-9"));
    assert_eq!(parents, wanted);
    let waits = all.each_ref().map(|text| shown(text).dependencies);
    let mut wanted = [const { BTreeSet::new() }; 9];
    wanted[3] = BTreeSet::from([id("shop-5")]);
    wanted[4] = BTreeSet::from([id("shop-6")]);
    assert_eq!(waits, wanted);
}

/// Every bead in a piece of its own, handed in twice over but for the last:
/// a call that broke off is asked again.
fn old_beads_in_pieces_come_to_what_one_call_makes_of_them(store: &mut dyn BeadStore) {
    let closed = |bead: OldBead| OldBead {
        closed: true,
        ..bead
    };
    let beads = vec![
        old_waiting("shop-1", &["shop-4", "shop-3"]),
        old_below("shop-2", "shop-3"),
        // An epic that is done, above and behind ones that are not.
        closed(old_below("shop-3", "shop-5")),
        closed(old_waiting("shop-4", &["shop-5"])),
        old("shop-5"),
        // A ring: the link that closes it is not made.
        old_waiting("shop-6", &["shop-7"]),
        old_waiting("shop-7", &["shop-8"]),
        old_waiting("shop-8", &["shop-6"]),
    ];
    let limits = Limits {
        work: Duration::ZERO,
        length: usize::MAX,
        request: usize::MAX,
    };
    let cut = pieces(beads.clone(), limits, |_| 0).expect("pieces");
    assert_eq!(cut.len(), beads.len());

    let mut dropped = Vec::new();
    for (n, piece) in (0..).zip(&cut) {
        let done = store.adopt(piece, t(n)).unwrap();
        assert_eq!((done.new.len(), done.not_cleaned), (1, None));
        dropped.extend(done.dropped);
        let again = store.adopt(piece, t(n)).unwrap();
        assert_eq!((again.new.len(), again.there.len()), (0, 1));
    }

    assert_eq!(dropped, [link("shop-8", "shop-6")]);
    for given in &beads {
        let held = store.show(&given.id).unwrap();
        let mut waits = given.dependencies.clone();
        if given.id == id("shop-8") {
            waits.clear();
        }
        assert_eq!(
            (held.parent, held.dependencies),
            (given.parent.clone(), waits)
        );
        assert_eq!(held.state == BeadState::Closed, given.closed);
    }
}

/// Nothing sets an adopted bead apart from one made here but its mark.
fn an_adopted_bead_takes_every_later_write_and_a_child(store: &mut dyn BeadStore) {
    let beads = [
        old("shop-7qd"),
        old_below("shop-7qd.1", "shop-7qd"),
        old("shop-2"),
    ];
    store.adopt(&beads, t(1)).unwrap();
    let here = task(store, "Made here");
    let (parent, one, two) = (id("shop-7qd"), id("shop-7qd.1"), id("shop-2"));
    let uac = agent("uac@maykr");
    let sentinel = agent(SENTINEL);
    let before = cursor(store);

    // A child made here gets an id nobody has, also beside an old child.
    let new = NewBead::new(BeadKind::Task, "A new child").parent(parent.clone());
    let child = store.create(&uac, new, t(2)).unwrap();
    assert!(![&parent, &one, &two, &here].contains(&&child), "{child}");
    assert_eq!(store.show(&child).unwrap().parent, Some(parent.clone()));
    let below = BeadFilter {
        parent: Some(parent.clone()),
        ..BeadFilter::default()
    };
    assert_eq!(listed(store, below), [one.clone(), child.clone()]);

    let update = BeadUpdate::new()
        .title("Another title")
        .set_metadata("head", "abc");
    store.update(&uac, &one, update, t(3)).unwrap();
    store.comment(&uac, &one, None, "Mind it.", t(4)).unwrap();
    store.add_label(&uac, &one, "docs", t(5)).unwrap();
    store.remove_label(&uac, &one, "docs", t(6)).unwrap();
    store.add_dependency(&uac, &one, &two, t(7)).unwrap();
    store.add_dependency(&uac, &here, &two, t(8)).unwrap();
    store.remove_dependency(&uac, &one, &two, t(9)).unwrap();
    store.assign(&uac, &one, &seat(SENTINEL), t(10)).unwrap();
    let number = store
        .claim(&sentinel, &one, &seat(SENTINEL), LEASE, t(11))
        .unwrap();
    store.renew(&sentinel, &one, number, t(900), t(12)).unwrap();
    store.release(&sentinel, &one, number, t(13)).unwrap();
    store
        .record_fact(&Actor::Daemon, &one, Fact::TimerFired, t(14))
        .unwrap();
    store.close(&Actor::Daemon, &one, t(15)).unwrap();
    store.reopen(&Actor::Slayer, &one, t(16)).unwrap();

    let bead = store.show(&one).unwrap();
    assert_eq!(bead.title, "Another title");
    assert_eq!(bead.metadata["head"], "abc");
    // The mark stays beside what was set since.
    assert!(bead.metadata.contains_key(ADOPTED));
    assert_eq!(bead.assigned, Some(seat(SENTINEL)));
    assert_eq!((bead.owner, bead.state), (None, BeadState::Open));
    assert_eq!(bead.comments.len(), 1);
    let on_one = changes_after(store, before);
    let on_one = on_one.iter().filter(|change| change.bead == one);
    // The title, the entry, and one change for each verb after them.
    assert_eq!(on_one.count(), 14);
}

/// A Project has one tracker, and the daemon made it. The reader brings the
/// old one as a task; one that comes as a tracker is a mistake, and nothing
/// of the adoption is written.
fn a_tracker_is_never_adopted(store: &mut dyn BeadStore) {
    task(store, "Made here");
    let before = cursor(store);
    let tracker = OldBead::new(id("shop-0"), BeadKind::Tracker, "shop");

    let refused = store.adopt(&[old("shop-1"), tracker], t(1));

    let why = BeadError::SecondTracker { id: id("shop-0") };
    assert_eq!(refused, Err(why));
    assert_eq!(changes_after(store, before), []);
    assert_eq!(store.show(&id("shop-1")), Err(not_found(&id("shop-1"))));
}

// unknown ids

fn every_verb_refuses_an_unknown_id(store: &mut dyn BeadStore) {
    task(store, "A bead, so the store is not empty");
    let before = cursor(store);
    let slayer = Actor::Slayer;
    let id = unknown();
    let sentinel = seat(SENTINEL);
    let number = ClaimNumber(1);

    let refused = [
        ("show", store.show(&id).map(drop)),
        (
            "update",
            store.update(&slayer, &id, BeadUpdate::new().title("New"), t(1)),
        ),
        ("comment", store.comment(&slayer, &id, None, "Hello?", t(1))),
        ("add_label", store.add_label(&slayer, &id, "risky", t(1))),
        (
            "remove_label",
            store.remove_label(&slayer, &id, "risky", t(1)),
        ),
        ("set_parent", store.set_parent(&slayer, &id, None, t(1))),
        ("assign", store.assign(&slayer, &id, &sentinel, t(1))),
        (
            "claim",
            store.claim(&slayer, &id, &sentinel, LEASE, t(1)).map(drop),
        ),
        ("renew", store.renew(&slayer, &id, number, LEASE, t(1))),
        ("release", store.release(&slayer, &id, number, t(1))),
        ("close", store.close(&slayer, &id, t(1))),
        ("reopen", store.reopen(&slayer, &id, t(1))),
        (
            "record_fact",
            store.record_fact(&Actor::Daemon, &id, Fact::TimerFired, t(1)),
        ),
    ];
    for (verb, result) in refused {
        assert_eq!(result, Err(not_found(&id)), "{verb}");
    }
    assert_eq!(changes_after(store, before), []);
}

// changes

/// One short life of a bead, every writing verb once, each by another actor.
fn every_writing_verb_records_its_changes_in_rising_order(store: &mut dyn BeadStore) {
    let slayer = Actor::Slayer;
    let daemon = Actor::Daemon;
    let pm = agent("pm@maykr");
    let uac = agent("uac@maykr");
    let sentinel = agent(SENTINEL);

    let first = store
        .create(&pm, NewBead::new(BeadKind::Task, "First"), t(1))
        .unwrap();
    let id = store
        .create(&pm, NewBead::new(BeadKind::Task, "Second"), t(2))
        .unwrap();
    let update = BeadUpdate::new()
        .description("Text")
        .set_metadata("branch", "b");
    store.update(&pm, &id, update, t(3)).unwrap();
    store.add_dependency(&pm, &id, &first, t(4)).unwrap();
    store.add_label(&slayer, &id, "steer:go", t(5)).unwrap();
    store.assign(&uac, &id, &seat(SENTINEL), t(6)).unwrap();
    store.remove_dependency(&uac, &id, &first, t(7)).unwrap();
    let number = store
        .claim(&sentinel, &id, &seat(SENTINEL), t(600), t(8))
        .unwrap();
    store
        .comment(&sentinel, &id, Some(&seat("uac@maykr")), "Started.", t(9))
        .unwrap();
    store.renew(&sentinel, &id, number, t(1200), t(10)).unwrap();
    store.release(&sentinel, &id, number, t(11)).unwrap();
    store.remove_label(&slayer, &id, "steer:go", t(12)).unwrap();
    store.close(&daemon, &id, t(13)).unwrap();
    store.reopen(&slayer, &id, t(14)).unwrap();

    let created = ChangeKind::Created {
        kind: BeadKind::Task,
    };
    let text = field_set(field::DESCRIPTION, Some(""), Some("Text"));
    let branch = field_set(field::metadata("branch"), None, Some("b"));
    let waits = ChangeKind::DependencyAdded { on: first.clone() };
    let waits_no_more = ChangeKind::DependencyRemoved { on: first.clone() };
    let assigned = ChangeKind::Assigned {
        seat: seat(SENTINEL),
    };
    let claimed = ChangeKind::Claimed {
        owner: seat(SENTINEL),
        claim: number,
        lease_until: t(600),
    };
    let to_uac = ChangeKind::CommentAdded {
        to: Some(seat("uac@maykr")),
    };
    let renewed = ChangeKind::Renewed {
        claim: number,
        lease_until: t(1200),
    };
    // Who did what, in which second. The first change is on the first bead,
    // all others on the second.
    let expected = [
        (&pm, 1, created.clone()),
        (&pm, 2, created),
        (&pm, 3, text),
        (&pm, 3, branch),
        (&pm, 4, waits),
        (&slayer, 5, label_added("steer:go")),
        (&uac, 6, assigned),
        (&uac, 7, waits_no_more),
        (&sentinel, 8, claimed),
        (&sentinel, 9, to_uac),
        (&sentinel, 10, renewed),
        (&sentinel, 11, ChangeKind::Released),
        (&slayer, 12, label_removed("steer:go")),
        (&daemon, 13, ChangeKind::Closed),
        (&slayer, 14, ChangeKind::Reopened),
    ];
    let changes = all_changes(store);
    assert_eq!(changes.len(), expected.len(), "{changes:#?}");
    for (n, (change, (actor, second, what))) in changes.iter().zip(&expected).enumerate() {
        let on = if n == 0 { &first } else { &id };
        assert_eq!(&change.bead, on, "change {}", change.seq);
        assert_eq!(&change.actor, *actor, "change {}", change.seq);
        assert_eq!(change.at, t(*second), "change {}", change.seq);
        assert_eq!(&change.what, what, "change {}", change.seq);
    }
    assert_rising(&changes);
}

/// Change numbers start above zero and each is greater than the one before.
fn assert_rising(changes: &[Change]) {
    assert!(changes[0].seq > ChangeSeq(0), "numbers start above zero");
    for pair in changes.windows(2) {
        let (earlier, later) = (pair[0].seq, pair[1].seq);
        assert!(earlier < later, "{earlier} then {later}");
    }
}

fn changes_are_numbered_in_strictly_rising_order(store: &mut dyn BeadStore) {
    assert_eq!(all_changes(store), []);
    for n in 0..10 {
        task(store, &format!("Task {n}"));
    }
    let changes = all_changes(store);
    assert_eq!(changes.len(), 10);
    assert_rising(&changes);
}

fn changes_since_a_cursor_are_exactly_the_later_ones(store: &mut dyn BeadStore) {
    for n in 0..6 {
        task(store, &format!("Task {n}"));
    }
    let all = all_changes(store);
    assert_eq!(all.len(), 6);

    for (n, change) in all.iter().enumerate() {
        assert_eq!(
            changes_after(store, change.seq),
            all[n + 1..],
            "after {}",
            change.seq
        );
    }
    assert_eq!(changes_after(store, cursor(store)), []);

    // A cursor is a number, not a change that must exist.
    let beyond = ChangeSeq(all[5].seq.0 + 1000);
    assert_eq!(changes_after(store, beyond), []);

    // Reading changes does not use them up.
    assert_eq!(all_changes(store), all);

    let late = task(store, "Late");
    let new = changes_after(store, all[5].seq);
    assert_eq!(new.len(), 1);
    assert_eq!(new[0].bead, late);
}

fn a_change_carries_its_actor_and_its_time(store: &mut dyn BeadStore) {
    let in_session = Actor::Seat {
        seat: seat("sentinel@maykr/maykr-12"),
        session: Some("s-7".parse().unwrap()),
    };
    let actors = [Actor::Slayer, Actor::Daemon, agent("uac@maykr"), in_session];
    for (n, actor) in (0..).zip(&actors) {
        let new = NewBead::new(BeadKind::Task, "Task");
        store.create(actor, new, t(n)).unwrap();
    }
    let changes = all_changes(store);
    assert_eq!(changes.len(), actors.len());
    for (n, (change, actor)) in (0..).zip(changes.iter().zip(&actors)) {
        assert_eq!(&change.actor, actor);
        assert_eq!(change.at, t(n));
    }
}
