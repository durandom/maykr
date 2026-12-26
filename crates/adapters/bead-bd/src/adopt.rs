//! How old beads come into a store: one import of `bd`, tried on a copy
//! first.
//!
//! The store in use has no way back. A record the adapter cannot read stops
//! it for good, and what records an import writes is the tool's to say. So
//! the import is done on a copy beside the store, the copy is opened as a
//! daemon that starts opens one, and only then is it done in earnest.
//!
//! The tool writes an import in pieces of some hundred beads, and first
//! what a bead waits for. One that is cut short leaves whole pieces. The
//! next adoption brings the rest and nothing twice: a second record of the
//! same creation would be one the adapter cannot read, so no bead that is
//! there ever comes into an import.
//!
//! An import leaves many times its size behind: the engine keeps what every
//! single write replaced. So the store is cleaned after one in earnest. The
//! tool's clean keeps every bead, the journal and the engine's own history,
//! and one that is killed leaves the store as it was: `docs/build/pieces.md`.

use std::path::Path;

use maykr_core::protocol::ADOPTED;
use maykr_core::{Actor, Adopted, Adoption, Bead, BeadError, BeadId, Link, OldBead, Timestamp};
use maykr_daemon::{copy_tree, utc};
use serde_json::{Value, json};

use crate::envelope::Envelope;
use crate::journal::{DATA, Projection};
use crate::tool::HOUSEKEEPING;
use crate::{BdStore, StoreError, beside_of, check_label, check_title, forget, unavailable};

/// The import, with its rows on standard input.
const IMPORT: &[&str] = &["import", "--json", "-"];

/// Takes away what nothing in the store refers to any more. Without the
/// first flag the tool also deletes beads that were closed long ago.
const CLEAN: &[&str] = &["gc", "--skip-decay", "--force"];

impl BdStore {
    /// `BeadStore::adopt`.
    pub(crate) fn bring(&self, beads: &[OldBead], at: Timestamp) -> Result<Adopted, BeadError> {
        // An import runs on when the daemon that began it dies. So what is
        // there is read anew, and not taken from what this daemon wrote.
        let (held, head) = {
            let read = self.latest()?;
            let held: Vec<Bead> = read.beads().cloned().collect();
            (held, read.head())
        };
        let adoption = Adoption::of(&held, beads)?;
        if adoption.new.is_empty() {
            return Ok(adoption.made());
        }
        let nothing = |reason: String| unavailable(format!("no old bead was written: {reason}"));
        let mut rows = String::new();
        for bead in &adoption.new {
            as_given(bead).map_err(|error| nothing(format!("{}: {error}", bead.id)))?;
            rows.push_str(&row(bead, at).map_err(nothing)?.to_string());
            rows.push('\n');
        }
        let envelope = Envelope::new(&Actor::Daemon, at);
        let actor = envelope.text().map_err(nothing)?;
        self.rehearse(&actor, &rows, &adoption.new)
            .map_err(|error| nothing(error.to_string()))?;
        // A bead that came since would be made a second time.
        if self.latest()?.head() != head {
            return Err(nothing(
                "the store changed meanwhile, as an import does that a daemon before this one \
                 began; the same adoption again brings the rest"
                    .to_owned(),
            ));
        }

        let done = self.write(envelope, IMPORT, Some(&rows));
        // The journal says what is there, whatever the tool said.
        let read = self.current()?;
        let all = adoption.new.len();
        let came = all - missing(&read, &adoption.new).count();
        let cut_short = match done {
            Ok(_) if came == all => None,
            Ok(_) => Some("the tool left the others out and did not say so".to_owned()),
            Err(error) => Some(why(error)),
        };
        if let Some(reason) = cut_short {
            return Err(unavailable(format!(
                "only {came} of {all} old beads came over: {reason}; the same adoption again brings \
                 the rest"
            )));
        }
        let left_out = left_out(&read, &adoption.new);
        let mut done = adoption.made();
        done.dropped.extend(left_out);
        // The beads are there. That it takes too much room is no reason to
        // say that they are not.
        let cleaned = self.call(HOUSEKEEPING, CLEAN, None);
        done.not_cleaned = cleaned.err().map(|error| error.to_string());
        Ok(done)
    }

    /// Does the import on a copy of the store and reads the copy from its
    /// first record. Whatever comes of it, nothing of the copy stays.
    fn rehearse(&self, actor: &str, rows: &str, new: &[OldBead]) -> Result<(), StoreError> {
        // The name a change of the tool's version gives its copies too: the
        // daemon clears it at the start, when it died in here.
        let copy = beside_of(&self.dir, ".next");
        forget(&copy);
        let tried = self.try_on(&copy, actor, rows, new);
        forget(&copy);
        tried
    }

    fn try_on(
        &self,
        copy: &Path,
        actor: &str,
        rows: &str,
        new: &[OldBead],
    ) -> Result<(), StoreError> {
        let failed = |reason: String| StoreError::Tool { reason };
        copy_tree(&self.dir, copy)
            .map_err(|error| failed(format!("the store cannot be copied: {error}")))?;
        self.tool.run(Some(copy), actor, IMPORT, Some(rows))?;
        let tried = Self::open(&self.tool, copy)?;
        let read = tried.read.borrow();
        match missing(&read, new).next() {
            None => Ok(()),
            Some(id) => Err(failed(format!(
                "the tool did not take {id}, and said so nowhere"
            ))),
        }
    }
}

/// Whether the tool keeps what an old bead says as it says it, and takes
/// its id in every later call. An import asks less than the other calls do.
fn as_given(bead: &OldBead) -> Result<(), String> {
    if bead.id.as_str().starts_with('-') {
        return Err("the tool reads an id with a dash in front as an option".to_owned());
    }
    check_title(&bead.title).map_err(why)?;
    let mut labels = bead.labels.iter();
    labels.try_for_each(|label| check_label(label).map_err(why))
}

/// What an error says, without the words every one of a store begins with.
fn why(error: BeadError) -> String {
    match error {
        BeadError::Unavailable { reason } => reason,
        error => error.to_string(),
    }
}

/// The beads that are not there.
fn missing<'a>(read: &'a Projection, new: &'a [OldBead]) -> impl Iterator<Item = &'a BeadId> {
    let ids = new.iter().map(|bead| &bead.id);
    ids.filter(|id| read.get(id).is_none())
}

/// The links that were to be made and are not there. The tool counts more
/// as a ring than the facade does, and leaves such a link out.
fn left_out(read: &Projection, new: &[OldBead]) -> Vec<Link> {
    let mut found = Vec::new();
    for bead in new {
        let Some(held) = read.get(&bead.id).map(|held| &held.bead) else {
            continue;
        };
        let parent = bead.parent.iter();
        let parent = parent.filter(|on| held.parent.as_ref() != Some(on));
        let waits = bead.dependencies.difference(&held.dependencies);
        found.extend(parent.chain(waits).map(|to| Link {
            from: bead.id.clone(),
            to: to.clone(),
        }));
    }
    found
}

/// An old bead as one row of the import.
fn row(bead: &OldBead, at: Timestamp) -> Result<Value, String> {
    let now = utc(at.unix_millis());
    let mut labels = bead.labels.clone();
    labels.insert(ADOPTED.to_owned());
    let link =
        |on: &BeadId, kind: &str| json!({ "issue_id": bead.id, "depends_on_id": on, "type": kind });
    let parent = bead.parent.iter().map(|on| link(on, "parent-child"));
    let waits = bead.dependencies.iter().map(|on| link(on, "blocks"));
    let links: Vec<Value> = parent.chain(waits).collect();
    let mut comments = Vec::new();
    for comment in &bead.comments {
        comments.push(json!({
            // The record of a comment names its author, not who imports it.
            "author": Envelope::new(&Actor::Daemon, comment.at).text()?,
            "text": comment.text,
            "created_at": utc(comment.at.unix_millis()),
        }));
    }
    let mut row = json!({
        "_type": "issue",
        "id": bead.id,
        "title": bead.title,
        "description": bead.description,
        "acceptance_criteria": bead.acceptance,
        "issue_type": bead.kind,
        "priority": 2,
        "status": if bead.closed { "closed" } else { "open" },
        "created_at": now,
        "updated_at": now,
        "labels": labels,
        "metadata": { DATA: { ADOPTED: bead.was } },
        "dependencies": links,
        "comments": comments,
    });
    if bead.closed {
        row["closed_at"] = json!(now);
    }
    Ok(row)
}
