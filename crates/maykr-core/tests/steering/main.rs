//! The exit test of `PLAN.md` step 5: what is in effect on a bead and where it
//! comes from, go bound to content, preview and apply, explain, and the write
//! guard that keeps every actor but the Slayer from steering.

mod adopt;
mod binding;
mod effective;
mod explain;
mod guard;
mod hold;
mod marks;
mod narrow;
mod order;
mod preview;
mod x2;

use std::str::FromStr;

use maykr_core::steering::{Action, Effective, Go, Guarded, Refusal, Steering};
use maykr_core::{
    Actor, Bead, BeadError, BeadId, BeadKind, BeadStore, Change, ChangeSeq, NewBead, ParseError,
    Timestamp,
};
use maykr_testkit::FakeBeadStore;

const T0: Timestamp = Timestamp::from_unix_millis(1_798_000_000_000);

/// A time some seconds after `T0`.
const fn t(seconds: u64) -> Timestamp {
    Timestamp::from_unix_millis(T0.unix_millis() + seconds * 1000)
}

/// Parses a value the test takes for granted.
fn parsed<T>(text: &str) -> T
where
    T: FromStr<Err = ParseError>,
{
    text.parse().unwrap_or_else(|e| panic!("{text:?}: {e}"))
}

/// An agent in a seat, in a session.
fn agent(seat: &str) -> Actor {
    Actor::Seat {
        seat: parsed(seat),
        session: Some(parsed("s-1")),
    }
}

/// Creates a bead as the Slayer, at the top or below another bead.
fn add(store: &mut dyn BeadStore, kind: BeadKind, title: &str, parent: Option<&BeadId>) -> BeadId {
    add_as(store, &Actor::Slayer, kind, title, parent)
}

fn add_as(
    store: &mut dyn BeadStore,
    actor: &Actor,
    kind: BeadKind,
    title: &str,
    parent: Option<&BeadId>,
) -> BeadId {
    let mut new = NewBead::new(kind, title)
        .description("What it is about.")
        .acceptance("The check is green.");
    new.parent = parent.cloned();
    store.create(actor, new, T0).expect("create")
}

/// Previews an action and applies it, as the Slayer.
fn steer(store: &mut dyn BeadStore, action: Action, bead: &BeadId) {
    steer_with(&Steering::default(), store, action, bead);
}

fn steer_with(steering: &Steering, store: &mut dyn BeadStore, action: Action, bead: &BeadId) {
    let preview = steering.preview(store, action, bead).expect("preview");
    steering
        .apply(store, &preview.token, &Actor::Slayer, t(1))
        .expect("apply");
}

fn effective(store: &dyn BeadStore, bead: &BeadId) -> Effective {
    Steering::default()
        .effective(store, bead)
        .expect("effective")
}

fn go_from(source: &BeadId) -> Go {
    Go::InEffect {
        source: source.clone(),
    }
}

fn show(store: &dyn BeadStore, bead: &BeadId) -> Bead {
    store.show(bead).expect("show")
}

fn all_changes(store: &dyn BeadStore) -> Vec<Change> {
    store.changes_since(ChangeSeq(0)).expect("changes")
}

/// Expects a write to be refused by the guard. Returns the refusal.
fn refused<T: std::fmt::Debug>(result: Result<T, BeadError>) -> Refusal {
    match result {
        Err(BeadError::Refused(refusal)) => refusal,
        other => panic!("must be refused by the guard, got: {other:?}"),
    }
}

/// A Mission, the epic `mission` with the tasks `one` and `two` below it, and
/// the task `outside` that lies below nothing. Nothing is steered. The store
/// is the guarded one, as every caller holds it.
struct World {
    store: Guarded<FakeBeadStore>,
    mission: BeadId,
    one: BeadId,
    two: BeadId,
    outside: BeadId,
}

fn world() -> World {
    let mut store = Guarded::new(FakeBeadStore::new(), Steering::default());
    let mission = add(&mut store, BeadKind::Epic, "Ship the skeleton", None);
    let one = add(
        &mut store,
        BeadKind::Task,
        "Add the workspace",
        Some(&mission),
    );
    let two = add(&mut store, BeadKind::Task, "Add the check", Some(&mission));
    let outside = add(&mut store, BeadKind::Task, "Tidy the notes", None);
    World {
        store,
        mission,
        one,
        two,
        outside,
    }
}
