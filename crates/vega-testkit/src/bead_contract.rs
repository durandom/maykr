//! The contract of the Bead facade (`vega_core::BeadStore`): what every work
//! store must do, the in-memory fake and a real adapter alike.
//!
//! Each case is one behaviour. `bead_store_contract!` turns every case into a
//! test of its own, so a failure names the behaviour that broke:
//!
//! ```text
//! vega_testkit::bead_store_contract!(|| Box::new(MyStore::new()));
//! ```
//!
//! The expression is called once per case and must give a new, empty store
//! each time.

use vega_core::{
    Actor, Bead, BeadError, BeadFilter, BeadId, BeadKind, BeadState, BeadStore, Change, ChangeKind,
    ChangeSeq, NewBead, SeatAddress, Timestamp,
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
        #[macro_export]
        macro_rules! bead_store_contract {
            ($make:expr) => {
                $(
                    #[test]
                    fn $name() {
                        $crate::bead_contract::run_case(stringify!($name), &mut *($make)());
                    }
                )+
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

/// Runs the whole contract, each case against a store of its own. Prefer
/// `bead_store_contract!`: it gives one named test per case.
pub fn run_contract(make: impl Fn() -> Box<dyn BeadStore>) {
    for (_, case) in CASES {
        case(&mut *make());
    }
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
    let id = store.create(&agent("uac@vega"), new, t(5)).unwrap();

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
    let id = store.create(&agent("pm@vega"), new, t(3)).unwrap();

    let changes = changes_after(store, before);
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!(changes[0].bead, id);
    assert_eq!(changes[0].actor, agent("pm@vega"));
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

// changes

fn changes_are_numbered_in_strictly_rising_order(store: &mut dyn BeadStore) {
    assert_eq!(all_changes(store), []);
    for n in 0..10 {
        task(store, &format!("Task {n}"));
    }
    let changes = all_changes(store);
    assert_eq!(changes.len(), 10);
    assert!(changes[0].seq > ChangeSeq(0), "numbers start above zero");
    for pair in changes.windows(2) {
        assert!(
            pair[0].seq < pair[1].seq,
            "{} then {}",
            pair[0].seq,
            pair[1].seq
        );
    }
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
        seat: seat("sentinel@vega/vega-12"),
        session: Some("s-7".parse().unwrap()),
    };
    let actors = [Actor::Slayer, Actor::Daemon, agent("uac@vega"), in_session];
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
