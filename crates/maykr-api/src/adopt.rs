//! Old beads come into a Project: what goes with the verb of the work
//! store. The caller hears what came of it, and the tracker keeps it.

use std::collections::BTreeSet;

use maykr_core::steering::Guarded;
use maykr_core::{Actor, Backlog, BeadError, BeadId, BeadStore, LeftOut, Timestamp};

use crate::response::{AdoptedView, ApiError};

/// How many names one line on the tracker has. The answer has them all.
const NAMED: usize = 20;

/// Copies the old beads into the store.
pub(crate) fn bring<S: BeadStore>(
    store: &mut Guarded<S>,
    backlog: &Backlog,
    now: Timestamp,
) -> Result<AdoptedView, BeadError> {
    let done = store.adopt(&backlog.beads, now)?;
    // The first bead with an id is the one that came.
    let mut new: BTreeSet<&BeadId> = done.new.iter().collect();
    let came = backlog.beads.iter().filter(|bead| new.remove(&bead.id));
    let closed = came.filter(|bead| bead.closed).count();
    Ok(AdoptedView {
        open: count(done.new.len() - closed),
        closed: count(closed),
        there: count(done.there.len()),
        taken: done.taken,
        dropped: done.dropped,
        not_cleaned: done.not_cleaned,
    })
}

/// Writes on the tracker what came of an adoption, also when nothing new
/// came: it was asked for.
pub(crate) fn tell<S: BeadStore>(
    store: &mut Guarded<S>,
    tracker: &BeadId,
    adopted: &AdoptedView,
    left_out: &[LeftOut],
    now: Timestamp,
) -> Result<(), ApiError> {
    let text = words(adopted, left_out);
    let told = store.comment(&Actor::Daemon, tracker, None, &text, now);
    told.map_err(|error| {
        let error = ApiError::from(error);
        let message = format!(
            "the old beads are there, but not the comment on {tracker} that says so: {}. The same \
             request again writes it and brings no bead twice",
            error.message
        );
        ApiError::new(error.code, message)
    })
}

/// What came of an adoption, for whoever reads the tracker.
fn words(adopted: &AdoptedView, left_out: &[LeftOut]) -> String {
    let AdoptedView {
        open,
        closed,
        there,
        taken,
        dropped,
        // The one who asked is told. It says nothing about the beads.
        not_cleaned: _,
    } = adopted;
    let mut lines = vec![format!(
        "Old beads came over: {} ({open} open, {closed} closed). There already: {there}.",
        adopted.came()
    )];
    let mut line = |start: &str, names: Vec<String>| {
        if !names.is_empty() {
            lines.push(format!("{start}: {}.", some_of(&names)));
        }
    };
    let left = left_out
        .iter()
        .map(|left| format!("{} {}", left.count, left.what));
    line("Left out", left.collect());
    let ids = taken.iter().map(ToString::to_string);
    line("Left out, their id is in use here", ids.collect());
    let links = dropped
        .iter()
        .map(|link| format!("{} to {}", link.from, link.to));
    line("Links that were not made", links.collect());
    lines.join("\n")
}

fn some_of(names: &[String]) -> String {
    let mut text = names[..names.len().min(NAMED)].join(", ");
    if let Some(more @ 1..) = names.len().checked_sub(NAMED) {
        text.push_str(&format!(" and {more} more"));
    }
    text
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}
